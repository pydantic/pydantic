use std::borrow::Cow;
use std::sync::{Arc, LazyLock};

use pyo3::types::{PyDict, PyString};
use pyo3::{intern, prelude::*};

use crate::definitions::DefinitionsBuilder;
use crate::serializers::SerializationState;
use crate::serializers::errors::PydanticSerializationError;

use super::{
    BuildSerializer, CombinedSerializer, IsType, ObType, SerMode, TypeSerializer, infer_json_key, infer_serialize,
    infer_to_python, py_err_se_err,
};

/// The key of a `ZoneInfo` instance, the only representation that can be validated back.
pub(crate) fn zoneinfo_key<'py>(zoneinfo: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyString>> {
    let key = zoneinfo.getattr(intern!(zoneinfo.py(), "key"))?;
    // Instances created with `ZoneInfo.from_file()` don't have a key, unless explicitly provided:
    if key.is_none() {
        return Err(PydanticSerializationError::new_err(
            "Unable to serialize a `ZoneInfo` instance without a key",
        ));
    }
    Ok(key.cast_into()?)
}

#[derive(Debug)]
pub struct ZoneInfoSerializer;

static ZONEINFO_SERIALIZER: LazyLock<Arc<CombinedSerializer>> =
    LazyLock::new(|| Arc::new(CombinedSerializer::from(ZoneInfoSerializer {})));

impl_py_gc_traverse!(ZoneInfoSerializer {});

impl BuildSerializer for ZoneInfoSerializer {
    const EXPECTED_TYPE: &'static str = "zoneinfo";

    fn build(
        _schema: &Bound<'_, PyDict>,
        _config: Option<&Bound<'_, PyDict>>,
        _definitions: &mut DefinitionsBuilder<Arc<CombinedSerializer>>,
    ) -> PyResult<Arc<CombinedSerializer>> {
        Ok(ZONEINFO_SERIALIZER.clone())
    }
}

impl TypeSerializer for ZoneInfoSerializer {
    fn to_python<'py>(&self, value: &Bound<'py, PyAny>, state: &mut SerializationState<'py>) -> PyResult<Py<PyAny>> {
        match state.extra.ob_type_lookup.is_type(value, ObType::ZoneInfo) {
            IsType::Exact | IsType::Subclass => match state.extra.mode {
                SerMode::Json => Ok(zoneinfo_key(value)?.into_any().unbind()),
                _ => Ok(value.clone().unbind()),
            },
            IsType::False => {
                state.warn_fallback_py(self.get_name(), value)?;
                infer_to_python(value, state)
            }
        }
    }

    fn json_key<'a, 'py>(
        &self,
        key: &'a Bound<'py, PyAny>,
        state: &mut SerializationState<'py>,
    ) -> PyResult<Cow<'a, str>> {
        match state.extra.ob_type_lookup.is_type(key, ObType::ZoneInfo) {
            IsType::Exact | IsType::Subclass => Ok(Cow::Owned(zoneinfo_key(key)?.to_str()?.to_owned())),
            IsType::False => {
                state.warn_fallback_py(self.get_name(), key)?;
                infer_json_key(key, state)
            }
        }
    }

    fn serde_serialize<'py, S: serde::ser::Serializer>(
        &self,
        value: &Bound<'py, PyAny>,
        serializer: S,
        state: &mut SerializationState<'py>,
    ) -> Result<S::Ok, S::Error> {
        match state.extra.ob_type_lookup.is_type(value, ObType::ZoneInfo) {
            IsType::Exact | IsType::Subclass => {
                let key = zoneinfo_key(value).map_err(py_err_se_err)?;
                serializer.serialize_str(key.to_str().map_err(py_err_se_err)?)
            }
            IsType::False => {
                state.warn_fallback_ser::<S>(self.get_name(), value)?;
                infer_serialize(value, serializer, state)
            }
        }
    }

    fn get_name(&self) -> &str {
        Self::EXPECTED_TYPE
    }
}
