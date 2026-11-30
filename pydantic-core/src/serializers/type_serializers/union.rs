use pyo3::intern;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyTuple};
use smallvec::SmallVec;
use std::borrow::Cow;
use std::sync::Arc;
use std::sync::OnceLock;

use crate::build_tools::py_schema_err;
use crate::common::union::{Discriminator, SMALL_UNION_THRESHOLD};
use crate::definitions::DefinitionsBuilder;
use crate::serializers::PydanticSerializationUnexpectedValue;
use crate::serializers::SerializationState;
use crate::serializers::errors::{is_duplicate_json_key, serialize_py_err};
use crate::serializers::extra::IncludeExclude;
use crate::serializers::extra::ScopedSetState;
use crate::tools::PyHashTable;
use crate::tools::SchemaDict;

use super::{
    BuildSerializer, CombinedSerializer, SerCheck, TypeSerializer, infer_json_key, infer_serialize, infer_to_python,
};

#[derive(Debug)]
pub struct UnionSerializer {
    choices: UnionChoices,
    name: String,
}

impl BuildSerializer for UnionSerializer {
    const EXPECTED_TYPE: &'static str = "union";

    fn build(
        schema: &Bound<'_, PyDict>,
        config: Option<&Bound<'_, PyDict>>,
        definitions: &mut DefinitionsBuilder<Arc<CombinedSerializer>>,
    ) -> PyResult<Arc<CombinedSerializer>> {
        let py = schema.py();
        let choices = schema
            .get_as_req::<Bound<'_, PyList>>(intern!(py, "choices"))?
            .iter()
            .map(|choice| {
                let choice = match choice.cast::<PyTuple>() {
                    Ok(py_tuple) => py_tuple.get_item(0)?,
                    Err(_) => choice,
                };
                CombinedSerializer::build(choice.cast()?, config, definitions)
            })
            .collect::<PyResult<_>>()?;
        let choices = match UnionChoices::from_choices(choices)? {
            FromChoicesOutput::Single(s) => return Ok(s),
            FromChoicesOutput::Multiple(m) => m,
        };

        let descr = choices
            .choices
            .iter()
            .map(|v| v.get_name())
            .collect::<Vec<_>>()
            .join(", ");

        Ok(CombinedSerializer::Union(Self {
            choices,
            name: format!("Union[{descr}]"),
        })
        .into())
    }
}

impl_py_gc_traverse!(UnionSerializer { choices });

impl TypeSerializer for UnionSerializer {
    fn to_python<'py>(&self, value: &Bound<'py, PyAny>, state: &mut SerializationState<'py>) -> PyResult<Py<PyAny>> {
        self.choices
            .serialize(
                |comb_serializer, state| comb_serializer.to_python(value, state),
                state,
                false,
            )?
            .map_or_else(|| infer_to_python(value, state), Ok)
    }

    fn json_key<'a, 'py>(
        &self,
        key: &'a Bound<'py, PyAny>,
        state: &mut SerializationState<'py>,
    ) -> PyResult<Cow<'a, str>> {
        self.choices
            .serialize(
                |comb_serializer, state| comb_serializer.json_key(key, state),
                state,
                true,
            )?
            .map_or_else(|| infer_json_key(key, state), Ok)
    }

    fn serde_serialize<'py, S: serde::ser::Serializer>(
        &self,
        value: &Bound<'py, PyAny>,
        serializer: S,
        state: &mut SerializationState<'py>,
    ) -> Result<S::Ok, S::Error> {
        match self.choices.serialize(
            |comb_serializer, state| comb_serializer.to_python(value, state),
            state,
            false,
        ) {
            Ok(Some(v)) => {
                let state = &mut state.scoped_include_exclude(IncludeExclude::empty());
                infer_serialize(v.bind(value.py()), serializer, state)
            }
            Ok(None) => infer_serialize(value, serializer, state),
            Err(err) => Err(serialize_py_err(err, value.py())),
        }
    }

    fn get_name(&self) -> &str {
        &self.name
    }

    fn retry_with_lax_check(&self) -> bool {
        self.choices.retry_with_lax_check()
    }
}

#[derive(Debug)]
pub struct TaggedUnionSerializer {
    discriminator: Box<Discriminator>,
    lookup: PyHashTable<usize>,
    choices: UnionChoices,
    name: OnceLock<String>,
}

impl BuildSerializer for TaggedUnionSerializer {
    const EXPECTED_TYPE: &'static str = "tagged-union";

    fn build(
        schema: &Bound<'_, PyDict>,
        config: Option<&Bound<'_, PyDict>>,
        definitions: &mut DefinitionsBuilder<Arc<CombinedSerializer>>,
    ) -> PyResult<Arc<CombinedSerializer>> {
        let py = schema.py();
        let discriminator = Discriminator::new(&schema.get_as_req(intern!(py, "discriminator"))?)?;

        let choices_map: Bound<PyDict> = schema.get_as_req(intern!(py, "choices"))?;
        let mut lookup = PyHashTable::with_capacity(choices_map.len());
        let mut choices = Vec::with_capacity(choices_map.len());

        for (idx, (choice_key, choice_schema)) in choices_map.into_iter().enumerate() {
            let serializer = CombinedSerializer::build(choice_schema.cast()?, config, definitions)?;
            choices.push(serializer);

            // Keys should be unique, because they came from a dict
            lookup.insert_unique(choice_key, idx)?;
        }

        let choices = match UnionChoices::from_choices(choices)? {
            FromChoicesOutput::Single(s) => {
                return Ok(s);
            }
            FromChoicesOutput::Multiple(m) => m,
        };

        Ok(CombinedSerializer::TaggedUnion(Self {
            discriminator: Box::new(discriminator),
            lookup,
            choices,
            name: OnceLock::new(),
        })
        .into())
    }
}

impl_py_gc_traverse!(TaggedUnionSerializer {
    discriminator,
    lookup,
    choices
});

impl TypeSerializer for TaggedUnionSerializer {
    fn to_python<'py>(&self, value: &Bound<'py, PyAny>, state: &mut SerializationState<'py>) -> PyResult<Py<PyAny>> {
        self.tagged_union_serialize(
            value,
            |comb_serializer, state| comb_serializer.to_python(value, state),
            state,
            false,
        )?
        .map_or_else(|| infer_to_python(value, state), Ok)
    }

    fn json_key<'a, 'py>(
        &self,
        key: &'a Bound<'py, PyAny>,
        state: &mut SerializationState<'py>,
    ) -> PyResult<Cow<'a, str>> {
        self.tagged_union_serialize(
            key,
            |comb_serializer, state| comb_serializer.json_key(key, state),
            state,
            true,
        )?
        .map_or_else(|| infer_json_key(key, state), Ok)
    }

    fn serde_serialize<'py, S: serde::ser::Serializer>(
        &self,
        value: &Bound<'py, PyAny>,
        serializer: S,
        state: &mut SerializationState<'py>,
    ) -> Result<S::Ok, S::Error> {
        match self.tagged_union_serialize(
            value,
            |comb_serializer, state| comb_serializer.to_python(value, state),
            state,
            false,
        ) {
            Ok(Some(v)) => {
                let state = &mut state.scoped_include_exclude(IncludeExclude::empty());
                infer_serialize(v.bind(value.py()), serializer, state)
            }
            Ok(None) => infer_serialize(value, serializer, state),
            Err(err) => Err(serialize_py_err(err, value.py())),
        }
    }

    fn get_name(&self) -> &str {
        self.name.get_or_init(|| {
            let mut descr = String::new();
            descr.push_str("TaggedUnion[");
            // TODO: there's probably a "joined" wrapper we could add to make this kind of pattern cleaner
            let mut first = true;
            for s in &self.choices.choices {
                if first {
                    first = false;
                } else {
                    descr.push_str(", ");
                }
                descr.push_str(s.get_name());
            }
            descr.push(']');
            descr
        })
    }

    fn retry_with_lax_check(&self) -> bool {
        self.choices.retry_with_lax_check()
    }
}

impl TaggedUnionSerializer {
    fn get_discriminator_value<'py>(&self, value: &Bound<'py, PyAny>) -> Option<Bound<'py, PyAny>> {
        let py = value.py();
        match &*self.discriminator {
            Discriminator::LookupPaths(lookup_paths) => {
                // FIXME: should we be emitting warnings for failed discriminator lookups?

                // we're pretty lax here, we allow either dict[key] or object.key, as we very well could
                // be doing a discriminator lookup on a typed dict, and there's no good way to check that
                // at this point. we could be more strict and only do this in lax mode...
                if let Ok(value_dict) = value.cast::<PyDict>() {
                    lookup_paths
                        .iter()
                        .find_map(|lookup_key| lookup_key.py_get_dict_item(value_dict).ok().flatten())
                } else {
                    lookup_paths
                        .iter()
                        .find_map(|lookup_key| lookup_key.simple_py_get_attr(value).ok().flatten())
                }
            }
            Discriminator::Function(func) => func.bind(py).call1((value,)).ok(),
        }
    }

    fn tagged_union_serialize<'py, S>(
        &self,
        value: &Bound<'py, PyAny>,
        // if this returns `Ok(v)`, we picked a union variant to serialize, where
        // `S` is intermediate state which can be passed on to the finalizer
        mut selector: impl FnMut(&CombinedSerializer, &mut SerializationState<'py>) -> PyResult<S>,
        state: &mut SerializationState<'py>,
        serializing_key: bool,
    ) -> PyResult<Option<S>> {
        let choice = if let Some(tag) = self.get_discriminator_value(value)
            && let Some(&serializer_index) = self.lookup.get(&tag)?
        {
            &self.choices.choices[serializer_index]
        } else {
            // No tag found, fall back to left-to-right inference
            if in_top_level_union(state) {
                register_tagged_union_fallback_warning(value, state);
            }
            return self.choices.serialize(selector, state, serializing_key);
        };

        // Try a first pass with the appropriate checking level
        let check_level = initial_check_level(state);
        let result = selector(choice, &mut scoped_check_level(state, check_level));
        let err = match result {
            Ok(v) => return Ok(Some(v)),
            Err(err) if is_duplicate_key_choice_error(choice, &err, check_level, state, serializing_key) => {
                return Err(err);
            }
            Err(err) => err,
        };

        // If not in a nested union, try lax check
        if in_top_level_union(state) && self.retry_with_lax_check() {
            match selector(choice, &mut scoped_check_level(state, SerCheck::Lax)) {
                Ok(v) => return Ok(Some(v)),
                Err(err) if is_duplicate_json_key(&err, value.py()) => return Err(err),
                Err(_) => {}
            }
        }

        // The discriminator matched a specific variant but serialization failed.
        if in_top_level_union(state) {
            // Register a warning for the matched variant only, then
            // fall through to inference instead of trying all other variants.
            if let Ok(unexpected_value) = err.value(value.py()).cast::<PydanticSerializationUnexpectedValue>() {
                state.warnings.register_warning(unexpected_value.borrow().clone());
            } else {
                state
                    .warnings
                    .register_warning(PydanticSerializationUnexpectedValue::new_from_msg(Some(
                        err.to_string(),
                    )));
            }
            return Ok(None);
        }

        // In a nested union, propagate the error so the parent can retry
        Err(err)
    }
}

/// Whether currently in a top-level union serialization
fn in_top_level_union(state: &SerializationState<'_>) -> bool {
    state.check == SerCheck::None
}

/// Check level to use for the first pass of union serialization
/// - If we're in a nested union (state.check != None), we use the current check level
/// - If we're in a top-level union (state.check == None), we use strict checking
fn initial_check_level(state: &SerializationState<'_>) -> SerCheck {
    if in_top_level_union(state) {
        SerCheck::Strict
    } else {
        state.check
    }
}

fn is_duplicate_key_choice_error(
    choice: &CombinedSerializer,
    err: &PyErr,
    check: SerCheck,
    state: &SerializationState<'_>,
    serializing_key: bool,
) -> bool {
    // A strict built-in scalar serializer cannot serialize a mapping. Its usual
    // type mismatch is lazy, so avoid creating a Python exception to classify it.
    if check == SerCheck::Strict
        && !serializing_key
        && !state.extra.serialize_as_any
        && matches!(
            choice,
            CombinedSerializer::None(_)
                | CombinedSerializer::Bool(_)
                | CombinedSerializer::Int(_)
                | CombinedSerializer::Float(_)
                | CombinedSerializer::Str(_)
        )
    {
        return false;
    }
    is_duplicate_json_key(err, state.py())
}

#[derive(Debug)]
struct UnionChoices {
    choices: Vec<Arc<CombinedSerializer>>,
}

impl_py_gc_traverse!(UnionChoices { choices });

enum FromChoicesOutput {
    Single(Arc<CombinedSerializer>),
    Multiple(UnionChoices),
}

impl UnionChoices {
    fn from_choices(choices: Vec<Arc<CombinedSerializer>>) -> PyResult<FromChoicesOutput> {
        match choices.len() {
            0 => py_schema_err!("One or more union choices required"),
            1 => Ok(FromChoicesOutput::Single(choices.into_iter().next().unwrap())),
            _ => Ok(FromChoicesOutput::Multiple(Self { choices })),
        }
    }

    fn retry_with_lax_check(&self) -> bool {
        self.choices.iter().any(|c| c.retry_with_lax_check())
    }

    /// Try to serialize using the union choices from left to right
    fn serialize<'py, S>(
        &self,
        mut selector: impl FnMut(&CombinedSerializer, &mut SerializationState<'py>) -> PyResult<S>,
        state: &mut SerializationState<'py>,
        serializing_key: bool,
    ) -> PyResult<Option<S>> {
        // try the serializers in left to right order with strict checking
        let mut errors: SmallVec<[PyErr; SMALL_UNION_THRESHOLD]> = SmallVec::new();

        // First try left-to-right with checks enabled, collecting errors
        // - at strict level if we're in a top-level union (state.check == None)
        // - otherwise, use the current check level
        {
            let state = &mut scoped_check_level(state, initial_check_level(state));
            for comb_serializer in &self.choices {
                match selector(comb_serializer, state) {
                    Ok(v) => return Ok(Some(v)),
                    Err(err)
                        if is_duplicate_key_choice_error(
                            comb_serializer,
                            &err,
                            state.check,
                            state,
                            serializing_key,
                        ) =>
                    {
                        return Err(err);
                    }
                    Err(err) => errors.push(err),
                }
            }
        }

        // in a nested union, we immediately bail out with the collected errors
        if !in_top_level_union(state) {
            debug_assert_eq!(errors.len(), self.choices.len());
            return Err(PydanticSerializationUnexpectedValue::new_from_union_errors(
                state.py(),
                &errors,
            ));
        }

        // otherwise, in a top level union, we retry with lax checking if any choice supports it
        if self.retry_with_lax_check() {
            let state = &mut scoped_check_level(state, SerCheck::Lax);
            for comb_serializer in &self.choices {
                match selector(comb_serializer, state) {
                    Ok(v) => return Ok(Some(v)),
                    Err(err) if is_duplicate_json_key(&err, state.py()) => return Err(err),
                    Err(_) => {}
                }
            }
        }

        // ... and if that still didn't work, we register all collected errors as warnings
        register_union_serialization_warnings(state, &errors);

        // ... before falling back to inference
        Ok(None)
    }
}

/// Set the serialization check level for the duration of the scoped state, helper just to reduce boilerplate
fn scoped_check_level<'scope, 'py>(
    state: &'scope mut SerializationState<'py>,
    check_level: SerCheck,
) -> ScopedSetState<'scope, 'py, impl for<'s> Fn(&'s mut SerializationState<'py>) -> &'s mut SerCheck, SerCheck> {
    state.scoped_set(|s| &mut s.check, check_level)
}

/// Register warnings from errors encountered during union serialization
#[cold]
fn register_union_serialization_warnings(state: &mut SerializationState<'_>, errors: &[PyErr]) {
    let py = state.py();
    for err in errors {
        if let Ok(unexpected_value) = err.value(py).cast::<PydanticSerializationUnexpectedValue>() {
            state.warnings.register_warning(unexpected_value.borrow().clone());
        } else {
            state
                .warnings
                .register_warning(PydanticSerializationUnexpectedValue::new_from_msg(Some(
                    err.to_string(),
                )));
        }
    }
}

#[cold]
fn register_tagged_union_fallback_warning<'py>(value: &Bound<'py, PyAny>, state: &mut SerializationState<'py>) {
    state.warnings.register_warning(
        PydanticSerializationUnexpectedValue::new(
            Some("Defaulting to left to right union serialization - failed to get discriminator value for tagged union serialization".to_string()),
            None,
            None,
            Some(value.clone().unbind()),
        )
    );
}
