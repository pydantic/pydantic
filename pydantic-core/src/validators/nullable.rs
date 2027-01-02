use std::sync::Arc;

use pyo3::intern;
use pyo3::prelude::*;
use pyo3::types::PyDict;

use crate::errors::{ValError, ValResult};
use crate::input::Input;
use crate::tools::SchemaDict;

use super::ValidationState;
use super::none::is_none_json_key;
use super::{BuildValidator, CombinedValidator, DefinitionsBuilder, Validator, build_validator};

#[derive(Debug)]
pub struct NullableValidator {
    validator: Arc<CombinedValidator>,
    name: String,
}

impl BuildValidator for NullableValidator {
    const EXPECTED_TYPE: &'static str = "nullable";

    fn build(
        schema: &Bound<'_, PyDict>,
        config: Option<&Bound<'_, PyDict>>,
        definitions: &mut DefinitionsBuilder<Arc<CombinedValidator>>,
    ) -> PyResult<Arc<CombinedValidator>> {
        let schema = schema.get_as_req(intern!(schema.py(), "schema"))?;
        let validator = build_validator(&schema, config, definitions)?;
        let name = format!("{}[{}]", Self::EXPECTED_TYPE, validator.get_name());
        Ok(CombinedValidator::Nullable(Self { validator, name }).into())
    }
}

impl_py_gc_traverse!(NullableValidator { validator });

impl NullableValidator {
    /// The validator a non-null value goes through.
    pub(crate) fn stream_inner(&self) -> &Arc<CombinedValidator> {
        &self.validator
    }
}

impl Validator for NullableValidator {
    fn validate<'py>(
        &self,
        py: Python<'py>,
        input: &(impl Input<'py> + ?Sized),
        state: &mut ValidationState<'_, 'py>,
    ) -> ValResult<Py<PyAny>> {
        if input.is_none() {
            return Ok(py.None());
        }
        match self.validator.validate(py, input, state) {
            // The inner validator takes precedence, so that `"None"` is still a valid key for `dict[str | None, ...]`:
            Err(ValError::LineErrors(_)) if state.is_json_key() && is_none_json_key(input) => Ok(py.None()),
            result => result,
        }
    }

    fn get_name(&self) -> &str {
        &self.name
    }
}
