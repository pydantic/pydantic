use std::error::Error;
use std::fmt;
use std::str::FromStr;

use pyo3::exceptions::PyException;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyString};
use pyo3::{PyErrArguments, PyTraverseError, PyVisit, intern};

use crate::ValidationError;
use crate::errors::{ErrorInputConverter, PyLineError, ValError};
use crate::input::InputType;
use crate::py_gc::PyGcTraverse;
use crate::tools::SchemaDict;

pub fn schema_or_config<'py, T>(
    schema: &Bound<'py, PyDict>,
    config: Option<&Bound<'py, PyDict>>,
    schema_key: &Bound<'py, PyString>,
    config_key: &Bound<'py, PyString>,
) -> PyResult<Option<T>>
where
    T: FromPyObjectOwned<'py>,
{
    match schema.get_as(schema_key)? {
        Some(v) => Ok(Some(v)),
        None => match config {
            Some(config) => config.get_as(config_key),
            None => Ok(None),
        },
    }
}

pub fn schema_or_config_same<'py, T>(
    schema: &Bound<'py, PyDict>,
    config: Option<&Bound<'py, PyDict>>,
    key: &Bound<'py, PyString>,
) -> PyResult<Option<T>>
where
    T: FromPyObjectOwned<'py>,
{
    schema_or_config(schema, config, key, key)
}

/// The config that a schema is built with, given the config of its parent.
///
/// Models, dataclasses and typed dicts ignore the parent config, the config from their schema is always used.
/// Pydantic models and dataclasses never use the parent config. A stdlib dataclass or a `TypedDict` without
/// its own config should use it (see the "Configuration propagation" section of the docs), but Pydantic already
/// does this during schema generation, by setting the parent config on their schema.
///
/// For serializers, see also `CombinedSerializer::effective_config()`.
pub fn effective_config<'py>(
    schema: &Bound<'py, PyDict>,
    parent_config: Option<&Bound<'py, PyDict>>,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    match config_owner(schema)? {
        Some(owner) => owner.get_as(intern!(schema.py(), "config")),
        None => Ok(parent_config.cloned()),
    }
}

/// The model, dataclass or typed dict schema providing the config that a schema is built with,
/// or `None` if the config of the parent is used.
///
/// This is the schema itself for a model-like schemas (Pydantic models, dataclasses and typed dicts). When model validators
/// are used, the function validator schema wraps the core schema of the model-like class.
///
/// ```python
/// {'type': 'function-after', 'ref': ..., 'schema': {'type': 'model', 'config': ...}}
/// ```
///
/// During schema generation, the `ref` of the model-like schema is moved one level up, but `config` stays. So to figure out
/// the correct config to apply, we need to recurse into the wrapped schemas.
//
// Note that this is far from ideal: having function validator schemas wrapping other schemas is a common source of pain,
// and we have to do assumptions on inner schemas containing `ref` to not confuse with field validators (which use the same
// core schema type). Ideally, model validators would be incorporated inside the model-like schemas.
pub fn config_owner<'py>(schema: &Bound<'py, PyDict>) -> PyResult<Option<Bound<'py, PyDict>>> {
    let py = schema.py();
    let type_: Bound<'_, PyString> = schema.get_as_req(intern!(py, "type"))?;
    match type_.to_str()? {
        "model" | "dataclass" | "typed-dict" => Ok(Some(schema.clone())),
        "function-before" | "function-after" | "function-wrap" if schema.contains(intern!(py, "ref"))? => {
            let mut inner: Bound<'py, PyDict> = schema.get_as_req(intern!(py, "schema"))?;
            loop {
                if inner.contains(intern!(py, "ref"))? {
                    return Ok(None);
                }
                let inner_type: Bound<'_, PyString> = inner.get_as_req(intern!(py, "type"))?;
                match inner_type.to_str()? {
                    "model" | "dataclass" => return Ok(Some(inner)),
                    "function-before" | "function-after" | "function-wrap" => {
                        inner = inner.get_as_req(intern!(py, "schema"))?;
                    }
                    _ => return Ok(None),
                }
            }
        }
        _ => Ok(None),
    }
}

pub fn is_strict(schema: &Bound<'_, PyDict>, config: Option<&Bound<'_, PyDict>>) -> PyResult<bool> {
    let py = schema.py();
    Ok(schema_or_config_same(schema, config, intern!(py, "strict"))?.unwrap_or(false))
}

enum SchemaErrorEnum {
    Message(String),
    ValidationError(ValidationError),
}

// we could perhaps do clever things here to store each schema error, or have different types for the top
// level error group, and other errors, we could perhaps also support error groups!?
#[pyclass(extends=PyException, module="pydantic_core._pydantic_core")]
pub struct SchemaError(SchemaErrorEnum);

impl fmt::Debug for SchemaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SchemaError({:?})", self.message())
    }
}

impl fmt::Display for SchemaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl Error for SchemaError {
    #[cfg_attr(has_coverage_attribute, coverage(off))]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        None
    }
}

impl SchemaError {
    pub fn new_err<A>(args: A) -> PyErr
    where
        A: PyErrArguments + Send + Sync + 'static,
    {
        PyErr::new::<SchemaError, A>(args)
    }

    pub fn from_val_error(py: Python, error: ValError) -> PyErr {
        match error {
            ValError::LineErrors(raw_errors) => {
                let mut converter = ErrorInputConverter::default();
                let line_errors = match raw_errors
                    .into_iter()
                    .map(|e| PyLineError::from_val_line_error(py, e, &mut converter))
                    .collect::<PyResult<_>>()
                {
                    Ok(errors) => errors,
                    Err(err) => return err,
                };
                let validation_error = ValidationError::new(
                    line_errors,
                    PyString::new(py, "Schema").into(),
                    InputType::Python,
                    false,
                );
                let schema_error = SchemaError(SchemaErrorEnum::ValidationError(validation_error));
                match Py::new(py, schema_error) {
                    Ok(err) => PyErr::from_value(err.into_bound(py).into_any()),
                    Err(err) => err,
                }
            }
            ValError::InternalErr(err) => err,
            ValError::Omit => Self::new_err("Unexpected Omit error."),
            ValError::UseDefault => Self::new_err("Unexpected UseDefault error."),
        }
    }

    fn message(&self) -> &str {
        match &self.0 {
            SchemaErrorEnum::Message(message) => message.as_str(),
            SchemaErrorEnum::ValidationError(_) => "<ValidationError>",
        }
    }
}

#[pymethods]
impl SchemaError {
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        match &self.0 {
            SchemaErrorEnum::Message(_) => Ok(()),
            SchemaErrorEnum::ValidationError(err) => err.py_gc_traverse(&visit),
        }
    }

    #[new]
    fn py_new(message: String) -> Self {
        Self(SchemaErrorEnum::Message(message))
    }

    fn error_count(&self) -> usize {
        match &self.0 {
            SchemaErrorEnum::Message(_) => 0,
            SchemaErrorEnum::ValidationError(error) => error.error_count(),
        }
    }

    fn errors(&self, py: Python) -> PyResult<Py<PyList>> {
        match &self.0 {
            SchemaErrorEnum::Message(_) => Ok(PyList::empty(py).unbind()),
            SchemaErrorEnum::ValidationError(error) => error.errors(py, false, false, true),
        }
    }

    fn __str__(&self, py: Python) -> String {
        match &self.0 {
            SchemaErrorEnum::Message(message) => message.clone(),
            SchemaErrorEnum::ValidationError(error) => error.display(py, Some("Invalid Schema:"), false),
        }
    }

    fn __repr__(&self, py: Python) -> String {
        match &self.0 {
            SchemaErrorEnum::Message(message) => format!("SchemaError({message:?})"),
            SchemaErrorEnum::ValidationError(error) => error.display(py, Some("Invalid Schema:"), false),
        }
    }
}

macro_rules! py_schema_error_type {
    ($( $msg_args:expr ),+ ) => {
        crate::tools::py_error_type!(crate::build_tools::SchemaError; $( $msg_args ),+)
    };
}
pub(crate) use py_schema_error_type;

macro_rules! py_schema_err {
    ($( $msg_args:expr ),+ ) => {
        Err(crate::build_tools::py_schema_error_type!($( $msg_args ),+))
    };
}
pub(crate) use py_schema_err;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ExtraBehavior {
    Allow,
    Forbid,
    Ignore,
}

impl ExtraBehavior {
    pub fn from_schema_or_config(
        py: Python,
        schema: &Bound<'_, PyDict>,
        config: Option<&Bound<'_, PyDict>>,
        default: Self,
    ) -> PyResult<Self> {
        let extra_behavior = schema_or_config::<Option<Bound<'_, PyString>>>(
            schema,
            config,
            intern!(py, "extra_behavior"),
            intern!(py, "extra_fields_behavior"),
        )?
        .flatten();
        let res = match extra_behavior.as_ref().map(|s| s.to_str()).transpose()? {
            Some(s) => Self::from_str(s)?,
            None => default,
        };
        Ok(res)
    }
}

impl FromStr for ExtraBehavior {
    type Err = PyErr;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "allow" => Ok(Self::Allow),
            "forbid" => Ok(Self::Forbid),
            "ignore" => Ok(Self::Ignore),
            s => py_schema_err!("Invalid extra_behavior: `{s}`"),
        }
    }
}
