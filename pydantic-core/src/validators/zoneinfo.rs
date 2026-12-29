use std::sync::Arc;

use pyo3::exceptions::{PyKeyError, PyOSError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyDict, PyType};

use crate::build_tools::is_strict;
use crate::errors::{ErrorType, ErrorTypeDefaults, ValError, ValResult};
use crate::input::{Input, InputType, input_as_python_instance};

use super::{BuildValidator, CombinedValidator, DefinitionsBuilder, Exactness, ValidationState, Validator};

static ZONEINFO_TYPE: PyOnceLock<Py<PyType>> = PyOnceLock::new();

fn get_zoneinfo_type(py: Python<'_>) -> PyResult<&Bound<'_, PyType>> {
    ZONEINFO_TYPE.import(py, "zoneinfo", "ZoneInfo")
}

#[derive(Debug, Clone)]
pub struct ZoneInfoValidator {
    strict: bool,
}

impl BuildValidator for ZoneInfoValidator {
    const EXPECTED_TYPE: &'static str = "zoneinfo";

    fn build(
        schema: &Bound<'_, PyDict>,
        config: Option<&Bound<'_, PyDict>>,
        _definitions: &mut DefinitionsBuilder<Arc<CombinedValidator>>,
    ) -> PyResult<Arc<CombinedValidator>> {
        Ok(CombinedValidator::ZoneInfo(Self {
            strict: is_strict(schema, config)?,
        })
        .into())
    }
}

impl_py_gc_traverse!(ZoneInfoValidator {});

impl Validator for ZoneInfoValidator {
    fn validate<'py>(
        &self,
        py: Python<'py>,
        input: &(impl Input<'py> + ?Sized),
        state: &mut ValidationState<'_, 'py>,
    ) -> ValResult<Py<PyAny>> {
        let class = get_zoneinfo_type(py)?;
        if let Some(py_input) = input_as_python_instance(input, class) {
            return Ok(py_input.clone().unbind());
        }

        let is_python_input = state.extra().input_type == InputType::Python;
        if is_python_input && state.strict_or(self.strict) {
            return Err(ValError::new(
                ErrorType::IsInstanceOf {
                    class: class
                        .qualname()
                        .and_then(|name| name.extract())
                        .unwrap_or_else(|_| "ZoneInfo".to_owned()),
                    context: None,
                },
                input,
            ));
        }
        if is_python_input {
            state.floor_exactness(Exactness::Lax);
        }

        let key = input
            .validate_str(true, false)
            .map_err(|_| ValError::new(ErrorTypeDefaults::ZoneinfoType, input))?
            .into_inner();

        let key = key.as_py_string(py, state.cache_str());

        match class.call1((&key,)) {
            Ok(zoneinfo) => Ok(zoneinfo.unbind()),
            // `ZoneInfoNotFoundError` is a `KeyError` subclass. The other exceptions are raised
            // for malformed keys, or keys resolving to something that isn't a valid time zone file:
            Err(err)
                if err.is_instance_of::<PyKeyError>(py)
                    || err.is_instance_of::<PyValueError>(py)
                    || err.is_instance_of::<PyOSError>(py)
                    || err.is_instance_of::<PyTypeError>(py) =>
            {
                Err(ValError::new(
                    ErrorType::ZoneinfoStr {
                        value: key.to_string_lossy().into_owned(),
                        context: None,
                    },
                    input,
                ))
            }
            Err(err) => Err(ValError::InternalErr(err)),
        }
    }

    fn get_name(&self) -> &str {
        Self::EXPECTED_TYPE
    }
}
