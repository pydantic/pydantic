use std::ptr::null_mut;
use std::sync::Arc;

use pyo3::exceptions::PyTypeError;
use pyo3::pybacked::PyBackedStr;
use pyo3::types::{PyDict, PySet, PyString, PyTuple, PyType};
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
struct PrivateAttribute {
    name: Py<PyString>,
    /// The `ModelPrivateAttr` instance.
    attribute: Py<PyAny>,
    default_factory_takes_validated_data: bool,
}

impl_py_gc_traverse!(PrivateAttribute { attribute });

#[derive(Debug)]
pub struct ModelValidator {
    revalidate: Revalidate,
    validator: Arc<CombinedValidator>,
    class: Py<PyType>,
    generic_origin: Option<Py<PyType>>,
    post_init: Option<Py<PyString>>,
    private_attributes: Option<Vec<PrivateAttribute>>,
    frozen: bool,
    custom_init: bool,
    root_model: bool,
    undefined: Py<PyAny>,
    name: String,
}

impl ModelValidator {
    /// Class to instantiate after parsing a streamed document.
    pub(crate) fn stream_class(&self) -> &Py<PyType> {
        &self.class
    }

    /// The fixed schema requirements for streaming.
    pub(crate) fn stream_fields(&self) -> Option<&super::model_fields::ModelFieldsValidator> {
        if self.custom_init || self.root_model || self.post_init.is_some() || self.frozen {
            return None;
        }
        if !matches!(self.revalidate, Revalidate::Never) {
            return None;
        }
        let CombinedValidator::ModelFields(fields) = self.validator.as_ref() else {
            return None;
        };
        Some(fields)
    }
}

impl BuildValidator for ModelValidator {
    const EXPECTED_TYPE: &'static str = "model";

    fn build(
        schema: &Bound<'_, PyDict>,
        config: Option<&Bound<'_, PyDict>>,
        definitions: &mut DefinitionsBuilder<Arc<CombinedValidator>>,
    ) -> PyResult<Arc<CombinedValidator>> {
        let py = schema.py();
        // `config` is the config from this schema, not the one of the parent (see `effective_config()`).

        let class: Bound<'_, PyType> = schema.get_as_req(intern!(py, "cls"))?;
        let generic_origin: Option<Bound<'_, PyType>> = schema.get_as(intern!(py, "generic_origin"))?;
        let sub_schema = schema.get_as_req(intern!(py, "schema"))?;
        let validator = build_validator(&sub_schema, config, definitions)?;
        let name = class.getattr(intern!(py, "__name__"))?.extract()?;

        // The attribute is not set for classes other than Pydantic models:
        let private_attributes = match class.getattr_opt(intern!(py, "__private_attributes__"))? {
            Some(private_attributes) => {
                let private_attributes = private_attributes.cast_into::<PyDict>()?;
                if private_attributes.is_empty() {
                    None
                } else {
                    Some(
                        private_attributes
                            .iter()
                            .map(|(name, attribute)| {
                                Ok(PrivateAttribute {
                                    name: name.cast_into::<PyString>()?.unbind(),
                                    default_factory_takes_validated_data: attribute
                                        .getattr(intern!(py, "default_factory_takes_validated_data"))?
                                        .is_truthy()?,
                                    attribute: attribute.unbind(),
                                })
                            })
                            .collect::<PyResult<Vec<_>>>()?,
                    )
                }
            }
            None => None,
        };

        Ok(CombinedValidator::Model(Self {
            revalidate: Revalidate::from_str(
                schema_or_config_same::<Bound<'_, PyString>>(schema, config, intern!(py, "revalidate_instances"))?
                    .as_ref()
                    .map(|s| s.to_str())
                    .transpose()?,
            )?,
            validator,
            class: class.into(),
            generic_origin: generic_origin.map(std::convert::Into::into),
            post_init: schema.get_as(intern!(py, "post_init"))?,
            private_attributes,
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
    private_attributes,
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
        let (py_instance_input, force_revalidate): (Option<&Bound<'_, PyAny>>, bool) =
            match input_as_python_instance(input, class) {
                Some(x) => (Some(x), false),
                None => {
                    // if the model has a generic origin, we allow input data to be instances of the generic origin rather than the class,
                    // as cases like isinstance(SomeModel[Int], SomeModel[Any]) fail the isinstance check, but are valid, we just have to enforce
                    // that the data is revalidated, hence we set force_revalidate to true
                    if let Some(generic_origin) = generic_origin_class {
                        match input_as_python_instance(input, generic_origin) {
                            Some(x) => (Some(x), true),
                            None => (None, false),
                        }
                    } else {
                        (None, false)
                    }
                }
            };

        if let Some(py_input) = py_instance_input {
            if self.revalidate.should_revalidate(py_input, class) || force_revalidate {
                let fields_set = py_input.getattr(intern!(py, DUNDER_FIELDS_SET_KEY))?;
                if self.root_model {
                    let inner_input = py_input.getattr(root_field_py_str(py))?;
                    self.validate_construct(py, &inner_input, Some(&fields_set), state)
                } else {
                    // get dict here so from_attributes logic doesn't apply
                    let dict = py_input.getattr(intern!(py, DUNDER_DICT))?;
                    let model_extra = py_input.getattr(intern!(py, DUNDER_MODEL_EXTRA_KEY))?;

                    let inner_input = if PyAnyMethods::is_none(&model_extra) {
                        dict
                    } else {
                        let full_model_dict = dict.cast::<PyDict>()?.copy()?;
                        full_model_dict.update(model_extra.cast()?)?;
                        full_model_dict.into_any()
                    };
                    self.validate_construct(py, &inner_input, Some(&fields_set), state)
                }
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
            self.set_root_model_private(self_instance, &output)?;
        } else {
            let (model_dict, model_extra, fields_set) = self.validate_inner_fields(py, input, state)?;
            let model_private = self.init_private_attributes(py, model_dict.cast::<PyDict>()?)?;
            set_model_attrs(self_instance, &model_dict, &model_extra, &model_private, &fields_set)?;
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
            force_setattr(py, &instance, root_field, &output)?;
            self.set_root_model_private(&instance, &output)?;
        } else {
            let (model_dict, model_extra, val_fields_set) = self.validate_inner_fields(py, input, state)?;
            instance = create_class(self.class.bind(py))?;

            let fields_set = existing_fields_set.unwrap_or(&val_fields_set);
            let model_private = self.init_private_attributes(py, model_dict.cast::<PyDict>()?)?;
            set_model_attrs(&instance, &model_dict, &model_extra, &model_private, fields_set)?;
        }
        self.call_post_init(py, instance, input, state.extra())
    }

    /// Build the value of the `__pydantic_private__` attribute: `None` if the model doesn't define any private
    /// attribute, else a dictionary of the private attributes having a default value.
    ///
    /// Keep in sync with `init_private_attributes()` in `pydantic/_internal/_model_construction.py`.
    fn init_private_attributes<'py>(
        &self,
        py: Python<'py>,
        model_dict: &Bound<'py, PyDict>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let Some(private_attributes) = &self.private_attributes else {
            return Ok(py.None().into_bound(py));
        };

        let model_private = PyDict::new(py);
        for private_attribute in private_attributes {
            let kwargs = PyDict::new(py);
            kwargs.set_item(intern!(py, "call_default_factory"), true)?;
            if private_attribute.default_factory_takes_validated_data {
                // The default factory takes the fields and the private attributes set so far:
                let validated_data = model_dict.copy()?;
                validated_data.update(model_private.as_mapping())?;
                kwargs.set_item(intern!(py, "validated_data"), validated_data)?;
            }
            let default =
                private_attribute
                    .attribute
                    .bind(py)
                    .call_method(intern!(py, "get_default"), (), Some(&kwargs))?;
            if !default.is(&self.undefined) {
                model_private.set_item(&private_attribute.name, default)?;
            }
        }
        Ok(model_private.into_any())
    }

    /// Root models only have the `__pydantic_private__` attribute set if they define private attributes.
    fn set_root_model_private(&self, instance: &Bound<'_, PyAny>, root: &Py<PyAny>) -> PyResult<()> {
        if self.private_attributes.is_some() {
            let py = instance.py();
            let model_dict = PyDict::new(py);
            model_dict.set_item(root_field_py_str(py), root)?;
            let model_private = self.init_private_attributes(py, &model_dict)?;
            force_setattr(py, instance, intern!(py, DUNDER_MODEL_PRIVATE_KEY), &model_private)?;
        }
        Ok(())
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

/// based on the following but with the second argument of new_func set to an empty tuple as required
/// https://github.com/PyO3/pyo3/blob/d2caa056e9aacc46374139ef491d112cb8af1a25/src/pyclass_init.rs#L35-L77
pub(crate) fn create_class<'py>(class: &Bound<'py, PyType>) -> PyResult<Bound<'py, PyAny>> {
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

pub(crate) fn set_model_attrs(
    instance: &Bound<'_, PyAny>,
    model_dict: &Bound<'_, PyAny>,
    model_extra: &Bound<'_, PyAny>,
    model_private: &Bound<'_, PyAny>,
    fields_set: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let py = instance.py();
    force_setattr(py, instance, intern!(py, DUNDER_DICT), model_dict)?;
    force_setattr(py, instance, intern!(py, DUNDER_MODEL_EXTRA_KEY), model_extra)?;
    force_setattr(py, instance, intern!(py, DUNDER_MODEL_PRIVATE_KEY), model_private)?;
    force_setattr(py, instance, intern!(py, DUNDER_FIELDS_SET_KEY), fields_set)?;
    Ok(())
}

pub(super) fn force_setattr<'py, N, V>(py: Python<'py>, obj: &Bound<'py, PyAny>, attr_name: N, value: V) -> PyResult<()>
where
    N: IntoPyObject<'py>,
    V: IntoPyObject<'py>,
{
    // `PyObject_GenericSetAttr()` must not be called on a class: it would replace the value in the class `__dict__`
    // without calling `PyType_Modified()`, and the type attribute cache would keep a pointer to the freed value.
    // Raise the same error as `object.__setattr__()`.
    if obj.is_instance_of::<PyType>() {
        return py_err!(PyTypeError; "can't apply this __setattr__ to {} object", obj.get_type().name()?);
    }
    let attr_name = attr_name.into_pyobject_or_pyerr(py)?;
    let value = value.into_pyobject_or_pyerr(py)?;
    unsafe {
        py_error_on_minusone(
            py,
            ffi::PyObject_GenericSetAttr(obj.as_ptr(), attr_name.as_ptr(), value.as_ptr()),
        )
    }
}
