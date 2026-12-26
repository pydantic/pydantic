use std::ptr::null_mut;
use std::sync::Arc;

use pyo3::exceptions::{PyAttributeError, PyTypeError};
use pyo3::pybacked::PyBackedStr;
use pyo3::types::{PyDict, PyList, PySet, PyString, PyTuple, PyType};
use pyo3::{BoundObject, IntoPyObjectExt, ffi};
use pyo3::{intern, prelude::*};

use super::function::convert_err;
use super::validation_state::Exactness;
use super::{
    BuildValidator, CombinedValidator, DefinitionsBuilder, Extra, ValidationState, Validator, build_validator,
};
use crate::PydanticUndefinedType;
use crate::build_tools::py_schema_err;
use crate::build_tools::schema_or_config_same;
use crate::errors::{ErrorType, ErrorTypeDefaults, ValError, ValResult};
use crate::fields_set::FieldsSet;
use crate::input::{Input, input_as_python_instance, py_error_on_minusone};
use crate::tools::{ROOT_FIELD, SchemaDict, py_err, root_field_py_str};

const DUNDER_DICT: &str = "__dict__";
const DUNDER_FIELDS_SET_KEY: &str = "__pydantic_fields_set__";
const DUNDER_MODEL_EXTRA_KEY: &str = "__pydantic_extra__";
const DUNDER_MODEL_PRIVATE_KEY: &str = "__pydantic_private__";

#[derive(Debug, Clone)]
pub(super) enum Revalidate {
    Always,
    Never,
    SubclassInstances,
}

impl Revalidate {
    pub fn from_str(s: Option<&str>) -> PyResult<Self> {
        match s {
            Some("always") => Ok(Self::Always),
            Some("never") | None => Ok(Self::Never),
            Some("subclass-instances") => Ok(Self::SubclassInstances),
            Some(s) => py_schema_err!("Invalid revalidate_instances value: {s}"),
        }
    }

    pub fn should_revalidate(&self, input: &Bound<'_, PyAny>, class: &Bound<'_, PyType>) -> bool {
        match self {
            Revalidate::Always => true,
            Revalidate::Never => false,
            Revalidate::SubclassInstances => !input.is_exact_instance(class),
        }
    }
}

#[derive(Debug)]
pub struct ModelValidator {
    revalidate: Revalidate,
    validator: Arc<CombinedValidator>,
    class: Py<PyType>,
    generic_origin: Option<Py<PyType>>,
    post_init: Option<Py<PyString>>,
    frozen: bool,
    custom_init: bool,
    root_model: bool,
    undefined: Py<PyAny>,
    name: String,
}

impl BuildValidator for ModelValidator {
    const EXPECTED_TYPE: &'static str = "model";

    fn build(
        schema: &Bound<'_, PyDict>,
        _config: Option<&Bound<'_, PyDict>>,
        definitions: &mut DefinitionsBuilder<Arc<CombinedValidator>>,
    ) -> PyResult<Arc<CombinedValidator>> {
        let py = schema.py();
        // models ignore the parent config and always use the config from this model
        let config = schema.get_as(intern!(py, "config"))?;

        let class: Bound<'_, PyType> = schema.get_as_req(intern!(py, "cls"))?;
        let generic_origin: Option<Bound<'_, PyType>> = schema.get_as(intern!(py, "generic_origin"))?;
        let sub_schema = schema.get_as_req(intern!(py, "schema"))?;
        let validator = build_validator(&sub_schema, config.as_ref(), definitions)?;
        let name = class.getattr(intern!(py, "__name__"))?.extract()?;

        Ok(CombinedValidator::Model(Self {
            revalidate: Revalidate::from_str(
                schema_or_config_same::<Bound<'_, PyString>>(
                    schema,
                    config.as_ref(),
                    intern!(py, "revalidate_instances"),
                )?
                .as_ref()
                .map(|s| s.to_str())
                .transpose()?,
            )?,
            validator,
            class: class.into(),
            generic_origin: generic_origin.map(std::convert::Into::into),
            post_init: schema.get_as(intern!(py, "post_init"))?,
            frozen: schema.get_as(intern!(py, "frozen"))?.unwrap_or(false),
            custom_init: schema.get_as(intern!(py, "custom_init"))?.unwrap_or(false),
            root_model: schema.get_as(intern!(py, "root_model"))?.unwrap_or(false),
            undefined: PydanticUndefinedType::get(py).clone_ref(schema.py()).into_any(),
            // Get the class's `__name__`, not using `class.qualname()`
            name,
        })
        .into())
    }
}

impl_py_gc_traverse!(ModelValidator {
    class,
    generic_origin,
    validator
});

impl Validator for ModelValidator {
    fn validate<'py>(
        &self,
        py: Python<'py>,
        input: &(impl Input<'py> + ?Sized),
        state: &mut ValidationState<'_, 'py>,
    ) -> ValResult<Py<PyAny>> {
        if let Some(self_instance) = state.self_instance {
            // in the case that self_instance is Some, we're calling validation from within `BaseModel.__init__`
            return self.validate_init(py, self_instance, input, state);
        }

        let class = self.class.bind(py);
        let generic_origin_class = self.generic_origin.as_ref().map(|go| go.bind(py));

        // if we're in strict mode, we require an exact instance of the class (from python, with JSON an object is ok)
        // if we're not in strict mode, instances subclasses are okay, as well as dicts, mappings, from attributes etc.
        // if the input is an instance of the class, we "revalidate" it - e.g. we extract and reuse `__pydantic_fields_set__`
        // but use from attributes to create a new instance of the model field type
        let (py_instance_input, force_revalidate, validate_generic_subclass): (Option<&Bound<'_, PyAny>>, bool, bool) =
            match input_as_python_instance(input, class) {
                Some(x) => (Some(x), false, false),
                None => {
                    // If the model has a generic origin, allow instances of that origin even when
                    // `isinstance(SomeModel[int](), SomeModel[Any])` is false. Parametrizations of
                    // the origin still need revalidation so values can be coerced to this target.
                    // User-defined subclasses are validated once: keep the original instance only
                    // when every validated value is unchanged.
                    if let Some(generic_origin) = generic_origin_class {
                        match input_as_python_instance(input, generic_origin) {
                            Some(x) => {
                                if is_generic_origin_or_parametrization(x, generic_origin)? {
                                    (Some(x), true, false)
                                } else {
                                    (Some(x), false, true)
                                }
                            }
                            None => (None, false, false),
                        }
                    } else {
                        (None, false, false)
                    }
                }
            };

        if let Some(py_input) = py_instance_input {
            if self.revalidate.should_revalidate(py_input, class) || force_revalidate {
                let fields_set = py_input.getattr(intern!(py, DUNDER_FIELDS_SET_KEY))?;
                let inner_input = self.instance_validation_input(py, py_input)?;
                self.validate_construct(py, &inner_input, Some(&fields_set), state)
            } else if validate_generic_subclass {
                self.validate_generic_subclass_instance(py, py_input, input, state)
            } else {
                Ok(input.to_object(py)?.unbind())
            }
        } else {
            // Having to construct a new model is not an exact match
            state.floor_exactness(Exactness::Strict);
            self.validate_construct(py, input, None, state)
        }
    }

    fn validate_assignment<'py>(
        &self,
        py: Python<'py>,
        model: &Bound<'py, PyAny>,
        field_name: &PyBackedStr,
        field_value: &Bound<'py, PyAny>,
        state: &mut ValidationState<'_, 'py>,
    ) -> ValResult<Py<PyAny>> {
        if self.frozen {
            return Err(ValError::new(ErrorTypeDefaults::FrozenInstance, field_value));
        } else if self.root_model {
            if field_name != ROOT_FIELD {
                return Err(ValError::new_with_loc(
                    ErrorType::NoSuchAttribute {
                        attribute: field_name.to_string(),
                        context: None,
                    },
                    field_value,
                    field_name.to_string(),
                ));
            }
            let root_field = root_field_py_str(py);
            let state = &mut state.scoped_set_field_name(Some(root_field.clone()));
            let output = self.validator.validate(py, field_value, state)?;

            force_setattr(py, model, root_field, output)?;
            return Ok(model.into_py_any(py)?);
        }
        let old_dict = model.getattr(intern!(py, DUNDER_DICT))?.cast_into::<PyDict>()?;

        let input_dict = old_dict.copy()?;
        if let Ok(old_extra) = model.getattr(intern!(py, DUNDER_MODEL_EXTRA_KEY))?.cast::<PyDict>() {
            input_dict.update(old_extra.as_mapping())?;
        }
        input_dict.set_item(field_name, field_value)?;

        let output = self
            .validator
            .validate_assignment(py, input_dict.as_any(), field_name, field_value, state)?;

        let (validated_dict, validated_extra, validated_fields_set): (
            Bound<'_, PyDict>,
            Bound<'_, PyAny>,
            Bound<'_, PySet>,
        ) = output.extract(py)?;

        if let Ok(fields_set) = model.getattr(intern!(py, DUNDER_FIELDS_SET_KEY)) {
            let fields_set: FieldsSet<'_> = fields_set.extract()?;
            for field_name in validated_fields_set {
                fields_set.add(&field_name)?;
            }
        }

        force_setattr(py, model, intern!(py, DUNDER_DICT), validated_dict)?;
        force_setattr(py, model, intern!(py, DUNDER_MODEL_EXTRA_KEY), validated_extra)?;
        Ok(model.into_py_any(py)?)
    }

    fn get_name(&self) -> &str {
        &self.name
    }
}

impl ModelValidator {
    /// Validate a generic subclass instance once.
    ///
    /// Keep the original instance when every validated field and extra value is unchanged.
    /// Otherwise construct the target class from those already-validated values so validators
    /// are not run a second time.
    fn validate_generic_subclass_instance<'py>(
        &self,
        py: Python<'py>,
        py_input: &Bound<'py, PyAny>,
        input: &(impl Input<'py> + ?Sized),
        state: &mut ValidationState<'_, 'py>,
    ) -> ValResult<Py<PyAny>> {
        let inner_input = self.instance_validation_input(py, py_input)?;
        let fields_set = py_input.getattr(intern!(py, DUNDER_FIELDS_SET_KEY))?;

        if self.root_model {
            let root_field = root_field_py_str(py);
            let state = &mut state.scoped_set_field_name(Some(root_field.clone()));
            let output = self.validator.validate(py, &inner_input, state)?;
            if strictly_same(&inner_input, output.bind(py))? {
                return Ok(input.to_object(py)?.unbind());
            }

            let instance = create_class(self.class.bind(py))?;
            force_setattr(py, &instance, intern!(py, DUNDER_FIELDS_SET_KEY), &fields_set)?;
            force_setattr(py, &instance, root_field, output)?;
            self.call_post_init(py, instance, input, state.extra())
        } else {
            let (model_dict, model_extra, _) = self.validate_inner_fields(py, &inner_input, state)?;
            let original_dict = py_input.getattr(intern!(py, DUNDER_DICT))?;
            let original_extra = py_input.getattr(intern!(py, DUNDER_MODEL_EXTRA_KEY))?;
            if model_fields_strictly_unchanged(&original_dict, &model_dict)?
                && extras_strictly_unchanged(&original_extra, &model_extra)?
            {
                return Ok(input.to_object(py)?.unbind());
            }

            let instance = create_class(self.class.bind(py))?;
            set_model_attrs(&instance, &model_dict, &model_extra, &fields_set)?;
            self.call_post_init(py, instance, input, state.extra())
        }
    }

    /// Extract the payload used to revalidate an existing model instance.
    ///
    /// The instance `__dict__` is used so `from_attributes` does not apply.
    fn instance_validation_input<'py>(
        &self,
        py: Python<'py>,
        py_input: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        if self.root_model {
            py_input.getattr(root_field_py_str(py))
        } else {
            let dict = py_input.getattr(intern!(py, DUNDER_DICT))?;
            let model_extra = py_input.getattr(intern!(py, DUNDER_MODEL_EXTRA_KEY))?;

            if PyAnyMethods::is_none(&model_extra) {
                Ok(dict)
            } else {
                let full_model_dict = dict.cast::<PyDict>()?.copy()?;
                full_model_dict.update(model_extra.cast()?)?;
                Ok(full_model_dict.into_any())
            }
        }
    }

    /// Validates against the inner validator, returning the `(dict, extra, fields_set)` components.
    ///
    /// Calls `validate_fields()` directly for a bare `ModelFields` validator to avoid a Python tuple
    /// round trip; other (e.g. wrapped) validators go through `Validator::validate()`.
    fn validate_inner_fields<'py>(
        &self,
        py: Python<'py>,
        input: &(impl Input<'py> + ?Sized),
        state: &mut ValidationState<'_, 'py>,
    ) -> ValResult<(Bound<'py, PyAny>, Bound<'py, PyAny>, Bound<'py, PyAny>)> {
        if let CombinedValidator::ModelFields(inner) = self.validator.as_ref() {
            let (model_dict, model_extra, fields_set) = inner.validate_fields(py, input, state)?;
            Ok((
                model_dict.into_any(),
                model_extra.map_or_else(|| py.None().into_bound(py).into_any(), Bound::into_any),
                Bound::new(py, fields_set)?.into_any(),
            ))
        } else {
            let output = self.validator.validate(py, input, state)?;
            Ok(output.extract(py)?)
        }
    }

    /// here we just call the inner validator, then set attributes on `self_instance`
    fn validate_init<'py>(
        &self,
        py: Python<'py>,
        self_instance: &Bound<'py, PyAny>,
        input: &(impl Input<'py> + ?Sized),
        state: &mut ValidationState<'_, 'py>,
    ) -> ValResult<Py<PyAny>> {
        // we need to set `self_instance` to None for nested validators as we don't want to operate on self_instance
        // anymore
        let state = &mut state.scoped_clear_self_instance();

        if self.root_model {
            let root_field = root_field_py_str(py);
            let state = &mut state.scoped_set_field_name(Some(root_field.clone()));
            let output = self.validator.validate(py, input, state)?;

            let fields_set = if input.as_python().is_some_and(|py_input| py_input.is(&self.undefined)) {
                PySet::empty(py)?
            } else {
                PySet::new(py, [root_field])?
            };
            force_setattr(py, self_instance, intern!(py, DUNDER_FIELDS_SET_KEY), &fields_set)?;
            force_setattr(py, self_instance, root_field, &output)?;
        } else {
            let (model_dict, model_extra, fields_set) = self.validate_inner_fields(py, input, state)?;
            set_model_attrs(self_instance, &model_dict, &model_extra, &fields_set)?;
        }
        self.call_post_init(py, self_instance.clone(), input, state.extra())
    }

    fn validate_construct<'py>(
        &self,
        py: Python<'py>,
        input: &(impl Input<'py> + ?Sized),
        existing_fields_set: Option<&Bound<'_, PyAny>>,
        state: &mut ValidationState<'_, 'py>,
    ) -> ValResult<Py<PyAny>> {
        if self.custom_init {
            // If we wanted, we could introspect the __init__ signature, and store the
            // keyword arguments and types, and create a validator for them.
            // Perhaps something similar to `validate_call`? Could probably make
            // this work with from_attributes, and would essentially allow you to
            // handle init vars by adding them to the __init__ signature.
            if let Some(kwargs) = input.as_kwargs(py) {
                return self
                    .class
                    .call(py, (), Some(&kwargs))
                    .map_err(|e| convert_err(py, e, input));
            }
        }

        let instance;

        if self.root_model {
            let root_field = root_field_py_str(py);
            let state = &mut state.scoped_set_field_name(Some(root_field.clone()));
            let output = self.validator.validate(py, input, state)?;
            instance = create_class(self.class.bind(py))?;

            let fields_set = if input.as_python().is_some_and(|py_input| py_input.is(&self.undefined)) {
                PySet::empty(py)?
            } else {
                PySet::new(py, [root_field])?
            };
            force_setattr(py, &instance, intern!(py, DUNDER_FIELDS_SET_KEY), &fields_set)?;
            force_setattr(py, &instance, root_field, output)?;
        } else {
            let (model_dict, model_extra, val_fields_set) = self.validate_inner_fields(py, input, state)?;
            instance = create_class(self.class.bind(py))?;

            let fields_set = existing_fields_set.unwrap_or(&val_fields_set);
            set_model_attrs(&instance, &model_dict, &model_extra, fields_set)?;
        }
        self.call_post_init(py, instance, input, state.extra())
    }

    fn call_post_init<'py>(
        &self,
        py: Python<'py>,
        instance: Bound<'_, PyAny>,
        input: &(impl Input<'py> + ?Sized),
        extra: &Extra<'_, 'py>,
    ) -> ValResult<Py<PyAny>> {
        if let Some(ref post_init) = self.post_init {
            instance
                .call_method1(post_init.bind(py), (extra.context,))
                .map_err(|e| convert_err(py, e, input))?;
        }
        Ok(instance.into())
    }
}

/// Return true when `input` is an instance of the generic origin itself or of a parametrized
/// subclass created for that origin (for example `Model[int]`).
///
/// User-defined subclasses return false so validation can preserve their runtime type when the
/// validated values are unchanged.
pub(super) fn is_generic_origin_or_parametrization(
    input: &Bound<'_, PyAny>,
    generic_origin: &Bound<'_, PyType>,
) -> PyResult<bool> {
    let py = input.py();
    let cls = input.get_type();
    if cls.is(generic_origin) {
        return Ok(true);
    }

    match cls.getattr(intern!(py, "__pydantic_generic_metadata__")) {
        Ok(metadata) => {
            let Ok(metadata_dict) = metadata.cast_into::<PyDict>() else {
                return Ok(true);
            };
            match metadata_dict.get_item(intern!(py, "origin"))? {
                Some(origin) if !PyAnyMethods::is_none(&origin) => Ok(origin.is(generic_origin)),
                _ => Ok(false),
            }
        }
        Err(err) if err.is_instance_of::<PyAttributeError>(py) => {
            // Validators built without Pydantic metadata keep the historical behavior of
            // revalidating any instance of the generic origin.
            Ok(true)
        }
        Err(err) => Err(err),
    }
}

/// Compare two Python values, requiring identical runtime types as well as equality.
///
/// This is stricter than Python `==`, so `1` and `1.0` are treated as different.
fn strictly_same(left: &Bound<'_, PyAny>, right: &Bound<'_, PyAny>) -> PyResult<bool> {
    if left.is(right) {
        return Ok(true);
    }

    if !left.get_type().is(right.get_type()) {
        return Ok(false);
    }

    if let Ok(left_dict) = left.cast::<PyDict>() {
        let right_dict = right.cast::<PyDict>()?;
        if left_dict.len() != right_dict.len() {
            return Ok(false);
        }
        for (key, left_value) in left_dict.iter() {
            match right_dict.get_item(key)? {
                Some(right_value) if strictly_same(&left_value, &right_value)? => {}
                _ => return Ok(false),
            }
        }
        return Ok(true);
    }

    if let Ok(left_list) = left.cast::<PyList>() {
        let right_list = right.cast::<PyList>()?;
        if left_list.len() != right_list.len() {
            return Ok(false);
        }
        for (left_value, right_value) in left_list.iter().zip(right_list.iter()) {
            if !strictly_same(&left_value, &right_value)? {
                return Ok(false);
            }
        }
        return Ok(true);
    }

    if let Ok(left_tuple) = left.cast::<PyTuple>() {
        let right_tuple = right.cast::<PyTuple>()?;
        if left_tuple.len() != right_tuple.len() {
            return Ok(false);
        }
        for (left_value, right_value) in left_tuple.iter().zip(right_tuple.iter()) {
            if !strictly_same(&left_value, &right_value)? {
                return Ok(false);
            }
        }
        return Ok(true);
    }

    // Distinct objects whose equality is undefined or non-bool (`nan`, numpy arrays,
    // raising `__eq__`) are treated as changed so the target instance can be rebuilt.
    Ok(left.eq(right).unwrap_or(false))
}

/// Return true when every validated target field is unchanged from the original instance.
fn model_fields_strictly_unchanged(
    original_dict: &Bound<'_, PyAny>,
    validated_dict: &Bound<'_, PyAny>,
) -> PyResult<bool> {
    let original_dict = original_dict.cast::<PyDict>()?;
    let validated_dict = validated_dict.cast::<PyDict>()?;
    for (key, validated_value) in validated_dict.iter() {
        match original_dict.get_item(key)? {
            Some(original_value) if strictly_same(&original_value, &validated_value)? => {}
            _ => return Ok(false),
        }
    }
    Ok(true)
}

/// Return true when validated extras match the original instance extras.
fn extras_strictly_unchanged(original_extra: &Bound<'_, PyAny>, validated_extra: &Bound<'_, PyAny>) -> PyResult<bool> {
    let original_is_none = PyAnyMethods::is_none(original_extra);
    let validated_is_none = PyAnyMethods::is_none(validated_extra);
    if original_is_none || validated_is_none {
        return Ok(original_is_none && validated_is_none);
    }
    strictly_same(original_extra, validated_extra)
}

/// based on the following but with the second argument of new_func set to an empty tuple as required
/// https://github.com/PyO3/pyo3/blob/d2caa056e9aacc46374139ef491d112cb8af1a25/src/pyclass_init.rs#L35-L77
pub(super) fn create_class<'py>(class: &Bound<'py, PyType>) -> PyResult<Bound<'py, PyAny>> {
    let py = class.py();
    let args = PyTuple::empty(py);
    let raw_type = class.as_type_ptr();
    unsafe {
        // Safety: raw_type is known to be a non-null type object pointer
        match (*raw_type).tp_new {
            // Safety: the result of new_func is guaranteed to be either an owned pointer or null on error returns.
            Some(new_func) => Bound::from_owned_ptr_or_err(
                py,
                // Safety: the non-null pointers are known to be valid, and it's allowed to call tp_new with a
                // null kwargs dict.
                new_func(raw_type, args.as_ptr(), null_mut()),
            ),
            None => py_err!(PyTypeError; "base type without tp_new"),
        }
    }
}

fn set_model_attrs(
    instance: &Bound<'_, PyAny>,
    model_dict: &Bound<'_, PyAny>,
    model_extra: &Bound<'_, PyAny>,
    fields_set: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let py = instance.py();
    force_setattr(py, instance, intern!(py, DUNDER_DICT), model_dict)?;
    force_setattr(py, instance, intern!(py, DUNDER_MODEL_EXTRA_KEY), model_extra)?;
    force_setattr(py, instance, intern!(py, DUNDER_MODEL_PRIVATE_KEY), py.None())?;
    force_setattr(py, instance, intern!(py, DUNDER_FIELDS_SET_KEY), fields_set)?;
    Ok(())
}

pub(super) fn force_setattr<'py, N, V>(py: Python<'py>, obj: &Bound<'py, PyAny>, attr_name: N, value: V) -> PyResult<()>
where
    N: IntoPyObject<'py>,
    V: IntoPyObject<'py>,
{
    let attr_name = attr_name.into_pyobject_or_pyerr(py)?;
    let value = value.into_pyobject_or_pyerr(py)?;
    unsafe {
        py_error_on_minusone(
            py,
            ffi::PyObject_GenericSetAttr(obj.as_ptr(), attr_name.as_ptr(), value.as_ptr()),
        )
    }
}
