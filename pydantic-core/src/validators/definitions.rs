use std::sync::Arc;

use pyo3::intern;
use pyo3::prelude::*;
use pyo3::pybacked::PyBackedStr;
use pyo3::types::PyString;
use pyo3::types::{PyDict, PyList};

use crate::definitions::DefinitionRef;
use crate::errors::{ErrorType, ErrorTypeDefaults, ValError, ValResult};
use crate::input::Input;

use crate::recursion_guard::{RecursionError, RecursionGuard};
use crate::tools::SchemaDict;

use super::{BuildValidator, CombinedValidator, DefinitionsBuilder, ValidationState, Validator, build_validator};

#[derive(Debug, Clone)]
pub struct DefinitionsValidatorBuilder;

impl BuildValidator for DefinitionsValidatorBuilder {
    const EXPECTED_TYPE: &'static str = "definitions";

    fn build(
        schema: &Bound<'_, PyDict>,
        config: Option<&Bound<'_, PyDict>>,
        definitions: &mut DefinitionsBuilder<Arc<CombinedValidator>>,
    ) -> PyResult<Arc<CombinedValidator>> {
        let py = schema.py();

        let schema_definitions: Bound<'_, PyList> = schema.get_as_req(intern!(py, "definitions"))?;

        // Definitions are built when referenced, with the config that applies where the reference is used.
        let mut references = Vec::with_capacity(schema_definitions.len());
        for schema_definition in schema_definitions {
            let schema_definition = schema_definition.cast_into::<PyDict>()?;
            let reference = schema_definition.get_as_req::<String>(intern!(py, "ref"))?;
            definitions.add_definition_schema(reference.clone(), &schema_definition)?;
            references.push(reference);
        }

        let inner_schema = schema.get_as_req(intern!(py, "schema"))?;
        let validator = build_validator(&inner_schema, config, definitions)?;

        for reference in references {
            definitions.build_unreferenced_definition(py, &reference, config)?;
        }

        Ok(validator)
    }
}

#[derive(Debug, Clone)]
pub struct DefinitionRefValidator {
    definition: DefinitionRef<Arc<CombinedValidator>>,
}

impl DefinitionRefValidator {
    pub fn new(definition: DefinitionRef<Arc<CombinedValidator>>) -> Self {
        Self { definition }
    }
}

impl BuildValidator for DefinitionRefValidator {
    const EXPECTED_TYPE: &'static str = "definition-ref";

    fn build(
        schema: &Bound<'_, PyDict>,
        config: Option<&Bound<'_, PyDict>>,
        definitions: &mut DefinitionsBuilder<Arc<CombinedValidator>>,
    ) -> PyResult<Arc<CombinedValidator>> {
        let py = schema.py();
        let schema_ref: Bound<'_, PyString> = schema.get_as_req(intern!(py, "schema_ref"))?;

        let definition = definitions.get_definition(py, schema_ref.to_str()?, config)?;
        Ok(CombinedValidator::DefinitionRef(Self::new(definition)).into())
    }
}

impl_py_gc_traverse!(DefinitionRefValidator {});

fn recursion_error_type(error: RecursionError) -> ErrorType {
    match error {
        RecursionError::Cyclic => ErrorTypeDefaults::RecursionLoop,
        RecursionError::Depth => ErrorTypeDefaults::RecursionDepthExceeded,
    }
}

impl Validator for DefinitionRefValidator {
    fn validate<'py>(
        &self,
        py: Python<'py>,
        input: &(impl Input<'py> + ?Sized),
        state: &mut ValidationState<'_, 'py>,
    ) -> ValResult<Py<PyAny>> {
        // this validator does not yet support partial validation, disable it to avoid incorrect results
        state.allow_partial = false.into();

        self.definition.read(|validator| {
            let validator = validator.unwrap();
            if let Some(id) = input.identity() {
                // Python objects can be cyclic, so need recursion guard
                let mut guard = RecursionGuard::new(state, id, self.definition.id())
                    .map_err(|e| ValError::new(recursion_error_type(e), input))?;
                validator.validate(py, input, guard.state())
            } else {
                validator.validate(py, input, state)
            }
        })
    }

    fn default_value<'py>(
        &self,
        _py: Python<'py>,
        _outer_loc: Option<impl Into<crate::errors::LocItem>>,
        _state: &mut ValidationState<'_, 'py>,
    ) -> ValResult<Option<Py<PyAny>>> {
        self.definition.read(|validator| {
            let validator = validator.unwrap();
            validator.default_value(_py, _outer_loc, _state)
        })
    }

    fn validate_assignment<'py>(
        &self,
        py: Python<'py>,
        obj: &Bound<'py, PyAny>,
        field_name: &PyBackedStr,
        field_value: &Bound<'py, PyAny>,
        state: &mut ValidationState<'_, 'py>,
    ) -> ValResult<Py<PyAny>> {
        self.definition.read(|validator| {
            let validator = validator.unwrap();
            let mut guard = RecursionGuard::new(state, py_identity(obj), self.definition.id())
                .map_err(|e| ValError::new(recursion_error_type(e), obj))?;
            validator.validate_assignment(py, obj, field_name, field_value, guard.state())
        })
    }

    fn get_name(&self) -> &str {
        self.definition.get_or_init_name(|v| v.get_name().into())
    }
}

fn py_identity(obj: &Bound<'_, PyAny>) -> usize {
    obj.as_ptr() as usize
}
