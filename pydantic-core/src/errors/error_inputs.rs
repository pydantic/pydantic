//! Sharing of the JSON arrays and objects used as input values of validation errors.
//!
//! A JSON value being validated borrows its strings from the JSON data, so an error can't keep a
//! reference to it: the error takes an owned copy instead, and that copy is later converted to a
//! Python object. Several errors often have the same array or object as input (or one nested in the
//! other), e.g. each missing field of a model has the whole object as input. Copying and converting
//! the value for each of these errors makes the cost of a failed validation grow with the number of
//! errors multiplied by the size of the input.
use std::borrow::Cow;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ahash::AHashMap;
use jiter::JsonValue;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};

use super::InputValue;

/// The address of a JSON array or object, `None` for any other JSON value.
///
/// It identifies the array or object for as long as the JSON value it is part of is alive.
fn json_container_address(value: &JsonValue<'_>) -> Option<usize> {
    match value {
        JsonValue::Array(array) => Some(Arc::as_ptr(array).addr()),
        JsonValue::Object(object) => Some(Arc::as_ptr(object).addr()),
        _ => None,
    }
}

/// The owned copies of the arrays and objects of a JSON value which were used as error inputs, by
/// address of the original.
///
/// Every array and object is copied at most once, however many errors have it as input.
///
/// The addresses are only meaningful while the JSON value is alive, so this must only be used for
/// one JSON value, and not be kept longer than it (see `JsonInput`).
#[derive(Debug, Default)]
pub struct JsonErrorInputs {
    // A mutex and not a `RefCell` because this is also stored in the iterator of the generator validator.
    // The map is only created for the first error, to cost nothing when the validation succeeds.
    copies: Mutex<Option<AHashMap<usize, JsonValue<'static>>>>,
}

impl Clone for JsonErrorInputs {
    fn clone(&self) -> Self {
        Self {
            copies: Mutex::new(self.copies().clone()),
        }
    }
}

impl JsonErrorInputs {
    fn copies(&self) -> MutexGuard<'_, Option<AHashMap<usize, JsonValue<'static>>>> {
        // the lock is never held while running other code, so it can't be poisoned
        self.copies.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Get the owned copy of `value`, making it if this is the first time `value` is seen.
    ///
    /// The arrays and objects inside `value` are recorded as well, so that an error on one of them
    /// shares it with the copy of `value`.
    pub fn get_or_copy(&self, value: &JsonValue<'_>) -> JsonValue<'static> {
        let Some(address) = json_container_address(value) else {
            return value.to_static();
        };
        if let Some(copy) = self.copies().as_ref().and_then(|copies| copies.get(&address)) {
            return copy.clone();
        }
        let copy = match value {
            JsonValue::Array(array) => {
                JsonValue::Array(Arc::new(array.iter().map(|item| self.get_or_copy(item)).collect()))
            }
            JsonValue::Object(object) => JsonValue::Object(Arc::new(
                object
                    .iter()
                    .map(|(key, item)| (Cow::Owned(key.as_ref().to_owned()), self.get_or_copy(item)))
                    .collect(),
            )),
            _ => unreachable!("only arrays and objects have an address"),
        };
        self.copies().get_or_insert_default().insert(address, copy.clone());
        copy
    }
}

/// Converts the input values of the errors of one `ValidationError` to Python objects.
///
/// A JSON array or object which is part of the input of several errors is converted once, and the
/// errors share the resulting Python object (as they do when the input is a Python object).
#[derive(Default)]
pub struct ErrorInputConverter {
    /// The Python objects of the shared arrays and objects, by address. The JSON value is kept so
    /// that its address can't be reused by another value while it is in the map.
    converted: AHashMap<usize, (JsonValue<'static>, Py<PyAny>)>,
}

impl ErrorInputConverter {
    pub fn convert(&mut self, py: Python<'_>, input_value: InputValue) -> PyResult<Py<PyAny>> {
        match input_value {
            InputValue::Python(object) => Ok(object),
            InputValue::Json(value) => self.convert_json(py, &value),
        }
    }

    fn convert_json(&mut self, py: Python<'_>, value: &JsonValue<'static>) -> PyResult<Py<PyAny>> {
        let is_shared = match value {
            JsonValue::Array(array) => Arc::strong_count(array) > 1,
            JsonValue::Object(object) => Arc::strong_count(object) > 1,
            _ => return Ok(value.into_pyobject(py)?.unbind()),
        };
        let address = json_container_address(value).filter(|_| is_shared);
        if let Some(address) = address
            && let Some((_, object)) = self.converted.get(&address)
        {
            return Ok(object.clone_ref(py));
        }
        let object = match value {
            JsonValue::Array(array) => {
                let items = array
                    .iter()
                    .map(|item| self.convert_json(py, item))
                    .collect::<PyResult<Vec<_>>>()?;
                PyList::new(py, items)?.into_any().unbind()
            }
            JsonValue::Object(object) => {
                let dict = PyDict::new(py);
                for (key, item) in object.iter() {
                    dict.set_item(key, self.convert_json(py, item)?)?;
                }
                dict.into_any().unbind()
            }
            _ => unreachable!("other values are converted above"),
        };
        if let Some(address) = address {
            self.converted.insert(address, (value.clone(), object.clone_ref(py)));
        }
        Ok(object)
    }
}
