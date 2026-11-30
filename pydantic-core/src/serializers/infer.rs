use std::borrow::Cow;
use std::cell::RefCell;

use pyo3::exceptions::PyTypeError;
use pyo3::intern;
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::sync::critical_section::with_critical_section;
use pyo3::types::PyComplex;
use pyo3::types::{PyByteArray, PyBytes, PyDict, PyFrozenSet, PyIterator, PyList, PyMapping, PySet, PyString, PyTuple};

use pyo3::IntoPyObjectExt;
use serde::ser::{Error, Serialize, SerializeSeq, Serializer};

use crate::common::counter::get_counter_type;
use crate::common::deque::{deque_maxlen, new_deque};
use crate::common::frozendict::{frozendict_items, new_frozendict};
use crate::common::ordered_dict::get_ordered_dict_type;
use crate::input::{EitherTimedelta, Int};
use crate::serializers::SerializationState;
use crate::serializers::errors::unwrap_ser_error;
use crate::serializers::extra::IncludeExclude;
use crate::serializers::shared::DoSerialize;
use crate::serializers::shared::SerializeMap;
use crate::serializers::shared::{
    JsonKeyTracker, dict_snapshot_has_unique_json_keys, serialize_to_json, serialize_to_python,
};
use crate::serializers::type_serializers;
use crate::serializers::type_serializers::any::AnySerializer;
use crate::serializers::type_serializers::format::serialize_via_str;
use crate::tools::{py_err, safe_repr};

use super::SchemaSerializer;
use super::config::InfNanMode;
use super::errors::SERIALIZATION_ERR_MARKER;
use super::errors::{PydanticSerializationError, py_err_se_err};
use super::extra::SerMode;
use super::filter::{AnyFilter, SchemaFilter};
use super::ob_type::ObType;

pub(crate) fn infer_to_python<'py>(
    value: &Bound<'py, PyAny>,
    state: &mut SerializationState<'py>,
) -> PyResult<Py<PyAny>> {
    infer_to_python_known(state.extra.ob_type_lookup.get_type(value), value, state)
}

/// Whether values of this type can't contain other values, and so can't be part of a reference cycle
/// (which means that they don't need to go through the recursion guard, only the depth limit applies).
fn is_leaf(ob_type: ObType) -> bool {
    matches!(ob_type, ObType::None | ObType::Bool | ObType::Int | ObType::Str)
}

// arbitrary ids to identify that we recursed through infer_to_{python,json}_known
// We just need them to be different from definition ref slot ids, which start at 0
const INFER_DEF_REF_ID: usize = usize::MAX;

pub(crate) fn infer_to_python_known<'py>(
    ob_type: ObType,
    value: &Bound<'py, PyAny>,
    state: &mut SerializationState<'py>,
) -> PyResult<Py<PyAny>> {
    let py = value.py();

    let is_json = matches!(state.extra.mode, SerMode::Json);

    if is_leaf(ob_type) {
        // returned as is in both modes; if the depth limit is reached, the value is also returned as is in python mode
        if is_json {
            state.check_recursion_depth()?;
        }
        return Ok(value.clone().unbind());
    }

    let mut guard = match state.recursion_guard(value, INFER_DEF_REF_ID) {
        Ok(v) => v,
        Err(e) => {
            return if is_json {
                Err(e)
            } else {
                // if recursion is detected by we're serializing to python, we just return the value
                Ok(value.clone().unbind())
            };
        }
    };
    let state = guard.state();

    macro_rules! serialize_seq {
        ($t:ty) => {{
            let state = &mut state.scoped_include_exclude(IncludeExclude::empty());
            value
                .cast::<$t>()?
                .iter()
                .map(|v| infer_to_python(&v, state))
                .collect::<PyResult<Vec<Py<PyAny>>>>()?
        }};
    }

    macro_rules! serialize_seq_filter {
        ($t:ty) => {{
            let py_seq = value.cast::<$t>()?;
            serialize_seq_filter!(@iter py_seq.len(), py_seq.iter().map(PyResult::Ok))
        }};
        // `$iter` must yield `PyResult<Bound<PyAny>>` items
        (@iter $len:expr, $iter:expr) => {{
            let len = $len;
            let mut items = Vec::with_capacity(len);
            let any_filter = AnyFilter::new();
            let filter = any_filter.for_sequence(state, Some(len));

            for (index, element) in $iter.enumerate() {
                let element: Bound<'_, PyAny> = element?;
                if let Some(next_include_exclude) = filter.index_filter(index)? {
                    let state = &mut state.scoped_include_exclude(next_include_exclude);
                    items.push(infer_to_python(&element, state)?);
                }
            }
            items
        }};
    }

    let value = match state.extra.mode {
        SerMode::Json => match ob_type {
            // `bool` and `None` can't be subclasses, `ObType::Int`, `ObType::Float`, `ObType::Str` refer to exact types
            ObType::None | ObType::Bool | ObType::Int | ObType::Str => value.clone().unbind(),
            // have to do this to make sure subclasses of for example str are upcast to `str`
            ObType::IntSubclass => {
                if let Ok(i) = value.extract::<Int>() {
                    i.into_py_any(py)?
                } else {
                    return py_err!(PyTypeError; "Expected int, got {}", safe_repr(value));
                }
            }
            ObType::Float | ObType::FloatSubclass => {
                let v = value.extract::<f64>()?;
                match type_serializers::float::inf_nan_to_python(py, v, state.config.inf_nan_mode) {
                    Some(v) => v,
                    // (not `==`, which also matches `FloatSubclass`)
                    None if matches!(ob_type, ObType::Float) => value.clone().unbind(),
                    None => v.into_py_any(py)?,
                }
            }
            ObType::Decimal | ObType::Fraction => value.str()?.into_any().unbind(),
            ObType::StrSubclass => PyString::new(py, value.cast::<PyString>()?.to_str()?).into(),
            ObType::Bytes => state
                .config
                .bytes_mode
                .bytes_to_string(py, value.cast::<PyBytes>()?.as_bytes())?
                .into_py_any(py)?,
            ObType::Bytearray => {
                let py_byte_array = value.cast::<PyByteArray>()?;
                with_critical_section(py_byte_array, || {
                    // SAFETY: `py_byte_array` is protected by a critical section,
                    // which guarantees no mutation, and `bytes_to_string` does not
                    // run any code which could cause the critical section to be
                    // released.
                    let bytes = unsafe { py_byte_array.as_bytes() };
                    state.config.bytes_mode.bytes_to_string(py, bytes)?.into_py_any(py)
                })?
            }
            ObType::Tuple => {
                let elements = serialize_seq_filter!(PyTuple);
                PyList::new(py, elements)?.into()
            }
            ObType::List => {
                let elements = serialize_seq_filter!(PyList);
                PyList::new(py, elements)?.into()
            }
            ObType::Set => {
                let elements = serialize_seq!(PySet);
                PyList::new(py, elements)?.into()
            }
            ObType::Frozenset => {
                let elements = serialize_seq!(PyFrozenSet);
                PyList::new(py, elements)?.into()
            }
            ObType::Deque => {
                let elements = serialize_seq_filter!(@iter value.len()?, value.try_iter()?);
                PyList::new(py, elements)?.into()
            }
            ObType::Dict | ObType::Counter => {
                let dict = value.cast::<PyDict>()?.copy()?;
                serialize_pairs(dict.iter().map(Ok), state, serialize_to_python(py), true)?
            }
            ObType::Frozendict => {
                serialize_pairs(frozendict_items(value)?.map(Ok), state, serialize_to_python(py), true)?
            }
            ObType::OrderedDict => {
                let mapping = value.cast::<PyMapping>()?;
                serialize_pairs(mapping_pairs(mapping)?, state, serialize_to_python(py), true)?
            }
            ObType::Datetime => {
                let datetime = state.config.temporal_mode.datetime_to_json(value.py(), value.cast()?)?;
                datetime.into_py_any(py)?
            }
            ObType::Date => {
                let date = state.config.temporal_mode.date_to_json(value.py(), value.cast()?)?;
                date.into_py_any(py)?
            }
            ObType::Time => {
                let time = state.config.temporal_mode.time_to_json(value.py(), value.cast()?)?;
                time.into_py_any(py)?
            }
            ObType::Timedelta => {
                let either_delta = EitherTimedelta::try_from(value)?;
                state
                    .config
                    .timedelta_mode
                    .timedelta_to_json(value.py(), either_delta)?
            }
            ObType::Url
            | ObType::MultiHostUrl
            | ObType::Path
            | ObType::Ipv4Address
            | ObType::Ipv6Address
            | ObType::Ipv4Network
            | ObType::Ipv6Network => serialize_via_str(value, serialize_to_python(py))?,
            ObType::Uuid => {
                let uuid = super::type_serializers::uuid::uuid_to_string(value)?;
                uuid.into_py_any(py)?
            }
            ObType::PydanticSerializable => serialize_pydantic_serializable(value, state, serialize_to_python(py))?,
            ObType::Dataclass => infer_serialize_dataclass(value, state, serialize_to_python(py))?,
            ObType::Enum => {
                let v = value.getattr(intern!(py, "value"))?;
                infer_to_python(&v, state)?
            }
            ObType::Generator => {
                let py_seq = value.cast::<PyIterator>()?;
                let mut items = Vec::new();
                let any_filter = AnyFilter::new();
                let filter = any_filter.for_sequence(state, None);

                for (index, r) in py_seq.try_iter()?.enumerate() {
                    let element = r?;
                    if let Some(next_include_exclude) = filter.index_filter(index)? {
                        let state = &mut state.scoped_include_exclude(next_include_exclude);
                        items.push(infer_to_python(&element, state)?);
                    }
                }
                PyList::new(py, items)?.into()
            }
            ObType::Complex => {
                let v = value.cast::<PyComplex>()?;
                let complex_str = type_serializers::complex::complex_to_str(v);
                complex_str.into_py_any(py)?
            }
            ObType::Pattern => serialize_pattern(value, serialize_to_python(py))?,
            ObType::Unknown => {
                if let Some(fallback) = &state.extra.fallback {
                    let next_value = fallback.call1((value,))?;
                    let next_result = infer_to_python(&next_value, state);
                    return next_result;
                } else if state.extra.serialize_unknown {
                    serialize_unknown(value).into_py_any(py)?
                } else {
                    return Err(unknown_type_error(value));
                }
            }
        },
        _ => match ob_type {
            ObType::Tuple => {
                let elements = serialize_seq_filter!(PyTuple);
                PyTuple::new(py, elements)?.into()
            }
            ObType::List => {
                let elements = serialize_seq_filter!(PyList);
                PyList::new(py, elements)?.into()
            }
            ObType::Set => {
                let elements = serialize_seq!(PySet);
                PySet::new(py, &elements)?.into()
            }
            ObType::Frozenset => {
                let elements = serialize_seq!(PyFrozenSet);
                PyFrozenSet::new(py, &elements)?.into()
            }
            ObType::Deque => {
                let elements = serialize_seq_filter!(@iter value.len()?, value.try_iter()?);
                new_deque(py, PyList::new(py, elements)?, deque_maxlen(value)?)?
            }
            ObType::Dict => {
                let dict = value.cast::<PyDict>()?;
                serialize_pairs(dict.iter().map(Ok), state, serialize_to_python(py), false)?
            }
            ObType::Frozendict => {
                let new_dict =
                    serialize_pairs(frozendict_items(value)?.map(Ok), state, serialize_to_python(py), false)?;
                new_frozendict(new_dict.bind(py))?.unbind()
            }
            ObType::OrderedDict => {
                let mapping = value.cast::<PyMapping>()?;
                let new_dict = serialize_pairs(mapping_pairs(mapping)?, state, serialize_to_python(py), false)?;
                get_ordered_dict_type(py)?.call1((new_dict,))?.unbind()
            }
            ObType::Counter => {
                let dict = value.cast::<PyDict>()?;
                let new_dict = serialize_pairs(dict.iter().map(Ok), state, serialize_to_python(py), false)?;
                get_counter_type(py)?.call1((new_dict,))?.unbind()
            }
            ObType::PydanticSerializable => serialize_pydantic_serializable(value, state, serialize_to_python(py))?,
            ObType::Dataclass => infer_serialize_dataclass(value, state, serialize_to_python(py))?,
            ObType::Generator => {
                let iter = super::type_serializers::generator::SerializationIterator::new(
                    value.cast()?,
                    super::type_serializers::any::AnySerializer::get(),
                    SchemaFilter::default(),
                    state,
                );
                iter.into_py_any(py)?
            }
            ObType::Complex => {
                let v = value.cast::<PyComplex>()?;
                v.into_py_any(py)?
            }
            ObType::Fraction => value.str()?.into_any().unbind(),
            ObType::Unknown => {
                if let Some(fallback) = &state.extra.fallback {
                    let next_value = fallback.call1((value,))?;
                    let next_result = infer_to_python(&next_value, state);
                    return next_result;
                }
                value.clone().unbind()
            }
            _ => value.clone().unbind(),
        },
    };
    Ok(value)
}

pub(crate) struct SerializeInfer<'slf, 'py> {
    value: &'slf Bound<'py, PyAny>,
    state: RefCell<&'slf mut SerializationState<'py>>,
}

impl<'slf, 'py> SerializeInfer<'slf, 'py> {
    pub(crate) fn new(value: &'slf Bound<'py, PyAny>, state: &'slf mut SerializationState<'py>) -> Self {
        Self {
            value,
            state: RefCell::new(state),
        }
    }
}

impl Serialize for SerializeInfer<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let state = &mut self.state.borrow_mut();
        let ob_type = state.extra.ob_type_lookup.get_type(self.value);
        infer_serialize_known(ob_type, self.value, serializer, state)
    }
}

pub(crate) fn infer_serialize<'py, S: Serializer>(
    value: &Bound<'py, PyAny>,
    serializer: S,
    state: &mut SerializationState<'py>,
) -> Result<S::Ok, S::Error> {
    infer_serialize_known(state.extra.ob_type_lookup.get_type(value), value, serializer, state)
}

pub(crate) fn infer_serialize_known<'py, S: Serializer>(
    ob_type: ObType,
    value: &Bound<'py, PyAny>,
    serializer: S,
    state: &mut SerializationState<'py>,
) -> Result<S::Ok, S::Error> {
    let extra_serialize_unknown = state.extra.serialize_unknown;
    let on_recursion_error = |e: PyErr, serializer: S| {
        if extra_serialize_unknown {
            serializer.serialize_str("...")
        } else {
            Err(py_err_se_err(e))
        }
    };

    if is_leaf(ob_type) {
        if let Err(e) = state.check_recursion_depth() {
            return on_recursion_error(e, serializer);
        }
        return infer_serialize_known_unguarded(ob_type, value, serializer, state);
    }

    let mut guard = match state.recursion_guard(value, INFER_DEF_REF_ID) {
        Ok(v) => v,
        Err(e) => return on_recursion_error(e, serializer),
    };
    infer_serialize_known_unguarded(ob_type, value, serializer, guard.state())
}

fn infer_serialize_known_unguarded<'py, S: Serializer>(
    ob_type: ObType,
    value: &Bound<'py, PyAny>,
    serializer: S,
    state: &mut SerializationState<'py>,
) -> Result<S::Ok, S::Error> {
    macro_rules! serialize {
        ($t:ty) => {
            match value.extract::<$t>() {
                Ok(v) => v.serialize(serializer),
                Err(e) => Err(py_err_se_err(e)),
            }
        };
    }

    macro_rules! serialize_seq {
        ($t:ty) => {{
            let state = &mut state.scoped_include_exclude(IncludeExclude::empty());
            let py_seq = value.cast::<$t>().map_err(py_err_se_err)?;
            let mut seq = serializer.serialize_seq(Some(py_seq.len()))?;
            for element in py_seq.iter() {
                let item_serializer = SerializeInfer::new(&element, state);
                seq.serialize_element(&item_serializer)?
            }
            seq.end()
        }};
    }

    macro_rules! serialize_seq_filter {
        ($t:ty) => {{
            let py_seq = value.cast::<$t>().map_err(py_err_se_err)?;
            serialize_seq_filter!(@iter py_seq.len(), py_seq.iter().map(PyResult::Ok))
        }};
        // `$iter` must yield `PyResult<Bound<PyAny>>` items
        (@iter $len:expr, $iter:expr) => {{
            let len = $len;
            let mut seq = serializer.serialize_seq(Some(len))?;
            let any_filter = AnyFilter::new();
            let filter = any_filter.for_sequence(state, Some(len));

            for (index, element) in $iter.enumerate() {
                let element: Bound<'_, PyAny> = element.map_err(py_err_se_err)?;
                if let Some(next_include_exclude) = filter.index_filter(index).map_err(py_err_se_err)? {
                    let state = &mut state.scoped_include_exclude(next_include_exclude);
                    let item_serializer = SerializeInfer::new(&element, state);
                    seq.serialize_element(&item_serializer)?;
                }
            }
            seq.end()
        }};
    }

    match ob_type {
        ObType::None => serializer.serialize_none(),
        ObType::Int | ObType::IntSubclass => serialize!(Int),
        ObType::Bool => serialize!(bool),
        ObType::Complex => {
            let v = value.cast::<PyComplex>().map_err(py_err_se_err)?;
            let complex_str = type_serializers::complex::complex_to_str(v);
            Ok(serializer.collect_str::<String>(&complex_str)?)
        }
        ObType::Float | ObType::FloatSubclass => {
            let v = value.extract::<f64>().map_err(py_err_se_err)?;
            type_serializers::float::serialize_f64(v, serializer, state.config.inf_nan_mode)
        }
        ObType::Decimal | ObType::Fraction => {
            let s = value.str().map_err(py_err_se_err)?;
            serializer.serialize_str(s.to_str().map_err(py_err_se_err)?)
        }
        ObType::Str | ObType::StrSubclass => {
            let py_str = value.cast::<PyString>().map_err(py_err_se_err)?;
            serialize_to_json(serializer)
                .serialize_str(py_str)
                .map_err(unwrap_ser_error)
        }
        ObType::Bytes => {
            let py_bytes = value.cast::<PyBytes>().map_err(py_err_se_err)?;
            state.config.bytes_mode.serialize_bytes(py_bytes.as_bytes(), serializer)
        }
        ObType::Bytearray => {
            let py_byte_array = value.cast::<PyByteArray>().map_err(py_err_se_err)?;
            with_critical_section(py_byte_array, || {
                // SAFETY: `py_byte_array` is protected by a critical section,
                // which guarantees no mutation, and `serialize_bytes` does not
                // run any code which could cause the critical section to be
                // released.
                let bytes = unsafe { py_byte_array.as_bytes() };
                state.config.bytes_mode.serialize_bytes(bytes, serializer)
            })
        }
        ObType::Dict | ObType::Counter => {
            let dict = value
                .cast::<PyDict>()
                .map_err(py_err_se_err)?
                .copy()
                .map_err(py_err_se_err)?;
            let check_json_keys = !dict_snapshot_has_unique_json_keys(&dict);
            serialize_pairs(
                dict.iter().map(Ok),
                state,
                serialize_to_json(serializer),
                check_json_keys,
            )
            .map_err(unwrap_ser_error)
        }
        ObType::Frozendict => {
            let pairs = frozendict_items(value).map_err(py_err_se_err)?;
            serialize_pairs(pairs.map(Ok), state, serialize_to_json(serializer), true).map_err(unwrap_ser_error)
        }
        ObType::OrderedDict => {
            let mapping = value.cast::<PyMapping>().map_err(py_err_se_err)?;
            let pairs = mapping_pairs(mapping).map_err(py_err_se_err)?;
            serialize_pairs(pairs, state, serialize_to_json(serializer), true).map_err(unwrap_ser_error)
        }
        ObType::List => serialize_seq_filter!(PyList),
        ObType::Tuple => serialize_seq_filter!(PyTuple),
        ObType::Set => serialize_seq!(PySet),
        ObType::Frozenset => serialize_seq!(PyFrozenSet),
        ObType::Deque => serialize_seq_filter!(
            @iter value.len().map_err(py_err_se_err)?,
            value.try_iter().map_err(py_err_se_err)?
        ),
        ObType::Datetime => {
            let py_datetime = value.cast().map_err(py_err_se_err)?;
            state.config.temporal_mode.datetime_serialize(py_datetime, serializer)
        }
        ObType::Date => {
            let py_date = value.cast().map_err(py_err_se_err)?;
            state.config.temporal_mode.date_serialize(py_date, serializer)
        }
        ObType::Time => {
            let py_time = value.cast().map_err(py_err_se_err)?;
            state.config.temporal_mode.time_serialize(py_time, serializer)
        }
        ObType::Timedelta => {
            let either_delta = EitherTimedelta::try_from(value).map_err(py_err_se_err)?;
            state
                .config
                .timedelta_mode
                .timedelta_serialize(either_delta, serializer)
        }
        ObType::Url
        | ObType::MultiHostUrl
        | ObType::Path
        | ObType::Ipv4Address
        | ObType::Ipv6Address
        | ObType::Ipv4Network
        | ObType::Ipv6Network => serialize_via_str(value, serialize_to_json(serializer)).map_err(unwrap_ser_error),
        ObType::PydanticSerializable => {
            serialize_pydantic_serializable(value, state, serialize_to_json(serializer)).map_err(unwrap_ser_error)
        }
        ObType::Dataclass => {
            infer_serialize_dataclass(value, state, serialize_to_json(serializer)).map_err(unwrap_ser_error)
        }
        ObType::Uuid => {
            let uuid = super::type_serializers::uuid::uuid_to_string(value).map_err(py_err_se_err)?;
            serializer.serialize_str(&uuid)
        }
        ObType::Enum => {
            let v = value.getattr(intern!(value.py(), "value")).map_err(py_err_se_err)?;
            infer_serialize(&v, serializer, state)
        }
        ObType::Generator => {
            let py_seq = value.cast::<PyIterator>().map_err(py_err_se_err)?;
            let mut seq = serializer.serialize_seq(None)?;
            let any_filter = AnyFilter::new();
            let filter = any_filter.for_sequence(state, None);
            for (index, r) in py_seq.try_iter().map_err(py_err_se_err)?.enumerate() {
                let element = r.map_err(py_err_se_err)?;
                let op_next = filter.index_filter(index).map_err(py_err_se_err)?;
                if let Some(next_include_exclude) = op_next {
                    let state = &mut state.scoped_include_exclude(next_include_exclude);
                    let item_serializer = SerializeInfer::new(&element, state);
                    seq.serialize_element(&item_serializer)?;
                }
            }
            seq.end()
        }
        ObType::Pattern => serialize_pattern(value, serialize_to_json(serializer)).map_err(unwrap_ser_error),
        ObType::Unknown => {
            if let Some(fallback) = &state.extra.fallback {
                let next_value = fallback.call1((value,)).map_err(py_err_se_err)?;
                infer_serialize(&next_value, serializer, state)
            } else if state.extra.serialize_unknown {
                serializer.serialize_str(&serialize_unknown(value))
            } else {
                let msg = format!(
                    "{}Unable to serialize unknown type: {}",
                    SERIALIZATION_ERR_MARKER,
                    safe_repr(&value.get_type()),
                );
                Err(S::Error::custom(msg))
            }
        }
    }
}

fn unknown_type_error(value: &Bound<'_, PyAny>) -> PyErr {
    PydanticSerializationError::new_err(format!(
        "Unable to serialize unknown type: {}",
        safe_repr(&value.get_type())
    ))
}

fn serialize_unknown<'py>(value: &Bound<'py, PyAny>) -> Cow<'py, str> {
    if let Ok(s) = value.str() {
        s.to_string_lossy().into_owned().into()
    } else if let Ok(name) = value.get_type().qualname() {
        format!("<Unserializable {name} object>").into()
    } else {
        "<Unserializable object>".into()
    }
}

pub(crate) fn infer_json_key<'a, 'py>(
    key: &'a Bound<'py, PyAny>,
    state: &mut SerializationState<'py>,
) -> PyResult<Cow<'a, str>> {
    let ob_type = state.extra.ob_type_lookup.get_type(key);
    infer_json_key_known(ob_type, key, state)
}

pub(crate) fn infer_json_key_known<'a, 'py>(
    ob_type: ObType,
    key: &'a Bound<'py, PyAny>,
    state: &mut SerializationState<'py>,
) -> PyResult<Cow<'a, str>> {
    match ob_type {
        ObType::None => super::type_serializers::simple::none_json_key(),
        ObType::Int | ObType::IntSubclass | ObType::Decimal | ObType::Fraction => {
            super::type_serializers::simple::to_str_json_key(key)
        }
        ObType::Float | ObType::FloatSubclass => {
            let v = key.extract::<f64>()?;
            if (v.is_nan() || v.is_infinite()) && state.config.inf_nan_mode == InfNanMode::Null {
                super::type_serializers::simple::none_json_key()
            } else {
                super::type_serializers::simple::to_str_json_key(key)
            }
        }
        ObType::Bool => super::type_serializers::simple::bool_json_key(key),
        ObType::Str | ObType::StrSubclass => key.cast::<PyString>()?.to_cow(),
        ObType::Bytes => state
            .config
            .bytes_mode
            .bytes_to_string(key.py(), key.cast::<PyBytes>()?.as_bytes()),
        ObType::Bytearray => {
            let py_byte_array = key.cast::<PyByteArray>()?;
            with_critical_section(py_byte_array, || {
                // SAFETY: `py_byte_array` is protected by a critical section,
                // which guarantees no mutation, and `bytes_to_string` does not
                // run any code which could cause the critical section to be
                // released.
                let bytes = unsafe { py_byte_array.as_bytes() };
                state.config.bytes_mode.bytes_to_string(key.py(), bytes)
            })
            .map(|cow| Cow::Owned(cow.into_owned()))
        }
        ObType::Datetime => state.config.temporal_mode.datetime_json_key(key.cast()?),
        ObType::Date => state.config.temporal_mode.date_json_key(key.cast()?),
        ObType::Time => state.config.temporal_mode.time_json_key(key.cast()?),
        ObType::Uuid => {
            let uuid = super::type_serializers::uuid::uuid_to_string(key)?;
            Ok(Cow::Owned(uuid))
        }
        ObType::Timedelta => {
            let either_delta = EitherTimedelta::try_from(key)?;
            state.config.timedelta_mode.timedelta_json_key(&either_delta)
        }
        ObType::Url
        | ObType::MultiHostUrl
        | ObType::Path
        | ObType::Ipv4Address
        | ObType::Ipv6Address
        | ObType::Ipv4Network
        | ObType::Ipv6Network => {
            // FIXME it would be nice to have a "PyCow" which carries ownership of the Python type too
            Ok(Cow::Owned(key.str()?.to_string_lossy().into_owned()))
        }
        ObType::Tuple => {
            let mut key_build = super::type_serializers::tuple::KeyBuilder::new();
            for element in key.cast::<PyTuple>()?.iter_borrowed() {
                key_build.push(&infer_json_key(&element, state)?);
            }
            Ok(Cow::Owned(key_build.finish()))
        }
        ObType::List
        | ObType::Set
        | ObType::Frozenset
        | ObType::Deque
        | ObType::Dict
        | ObType::Frozendict
        | ObType::OrderedDict
        | ObType::Counter
        | ObType::Generator => {
            py_err!(PyTypeError; "`{ob_type}` not valid as object key")
        }
        ObType::Dataclass | ObType::PydanticSerializable => {
            // check that the instance is hashable
            key.hash()?;
            let key = key.str()?.to_string();
            Ok(Cow::Owned(key))
        }
        ObType::Enum => {
            let k = key.getattr(intern!(key.py(), "value"))?;
            infer_json_key(&k, state).map(|cow| Cow::Owned(cow.into_owned()))
        }
        ObType::Complex => {
            let v = key.cast::<PyComplex>()?;
            Ok(type_serializers::complex::complex_to_str(v).into())
        }
        ObType::Pattern => Ok(Cow::Owned(
            key.getattr(intern!(key.py(), "pattern"))?
                .str()?
                .to_string_lossy()
                .into_owned(),
        )),
        ObType::Unknown => {
            if let Some(fallback) = &state.extra.fallback {
                let next_key = fallback.call1((key,))?;
                infer_json_key(&next_key, state).map(|cow| Cow::Owned(cow.into_owned()))
            } else if state.extra.serialize_unknown {
                Ok(serialize_unknown(key))
            } else {
                Err(unknown_type_error(key))
            }
        }
    }
}

/// Get the `SchemaSerializer` stored as `__pydantic_serializer__` on `value`'s type, or `None`
/// if there's no such attribute (e.g. for stdlib dataclasses).
///
/// If the type isn't fully built yet, pydantic stores a placeholder (`MockValSer`) that rebuilds the
/// type lazily when one of its attributes is accessed from Python. Casting it from Rust bypasses that
/// mechanism, so we explicitly call its `rebuild()` method, which rebuilds the whole type and either
/// returns the built serializer or raises a meaningful error.
pub(crate) fn get_pydantic_serializer<'py>(
    value: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, SchemaSerializer>>> {
    let py = value.py();
    let Some(py_serializer) = value.getattr_opt(intern!(py, "__pydantic_serializer__"))? else {
        return Ok(None);
    };
    if let Ok(serializer) = py_serializer.cast_exact::<SchemaSerializer>() {
        return Ok(Some(serializer.clone()));
    }
    if py_serializer.hasattr(intern!(py, "rebuild"))? {
        // The call stack is unrelated to where the type was defined, so don't use a parent frame namespace:
        let kwargs = PyDict::new(py);
        kwargs.set_item(intern!(py, "parent_namespace_depth"), 0)?;
        let rebuilt = py_serializer.call_method(intern!(py, "rebuild"), (), Some(&kwargs))?;
        if !rebuilt.is_none() {
            return Ok(Some(rebuilt.cast_into_exact()?));
        }
    }
    Ok(Some(py_serializer.cast_into_exact()?))
}

/// Serialize `value` as if it had a `__pydantic_serializer__` attribute
///
/// `do_serialize` should be a closure which performs serialization without type inference
fn serialize_pydantic_serializable<'py, S: DoSerialize>(
    value: &Bound<'py, PyAny>,
    state: &mut SerializationState<'py>,
    do_serialize: S,
) -> Result<S::Ok, S::Error> {
    match get_pydantic_serializer(value)? {
        Some(serializer) => call_pydantic_serializer(&serializer, value, state, do_serialize),
        // `ObType::PydanticSerializable` was inferred from the attribute being present
        None => Err(unknown_type_error(value).into()),
    }
}

pub(crate) fn call_pydantic_serializer<'py, S: DoSerialize>(
    serializer: &Bound<'py, SchemaSerializer>,
    value: &Bound<'py, PyAny>,
    state: &mut SerializationState<'py>,
    do_serialize: S,
) -> Result<S::Ok, S::Error> {
    let state = &mut state.scoped_set(|s| &mut s.config, serializer.get().config);

    // Avoid falling immediately back into inference because we need to use the serializer
    // to drive the next step of serialization
    do_serialize.serialize_no_infer(&serializer.get().serializer, value, state)
}

fn serialize_pattern<S: DoSerialize>(value: &Bound<'_, PyAny>, do_serialize: S) -> Result<S::Ok, S::Error> {
    let pattern = value.getattr(intern!(value.py(), "pattern"))?;
    serialize_via_str(&pattern, do_serialize)
}

/// Serializes `value` as a dataclass where all fields are serialized using type inference.
fn infer_serialize_dataclass<'py, S: DoSerialize>(
    value: &Bound<'py, PyAny>,
    state: &mut SerializationState<'py>,
    do_serialize: S,
) -> Result<S::Ok, S::Error> {
    let py = value.py();
    let fields = value
        .getattr(intern!(py, "__dataclass_fields__"))?
        .cast_into::<PyDict>()
        .map_err(PyErr::from)?;
    let field_type_marker = get_field_marker(py)?;

    let next = move |(field_name, field): (Bound<'py, PyAny>, Bound<'py, PyAny>)| -> PyResult<Option<(Bound<'py, PyAny>, Bound<'py, PyAny>)>> {
        let field_type = field.getattr(intern!(py, "_field_type"))?;
        if field_type.is(field_type_marker) {
            let value = value.getattr(field_name.cast::<PyString>()?)?;
            Ok(Some((field_name, value)))
        } else {
            Ok(None)
        }
    };

    let (fields, check_json_keys) = if S::IS_JSON || matches!(state.extra.mode, SerMode::Json) {
        let snapshot = fields.copy()?;
        let check_json_keys = !dict_snapshot_has_unique_json_keys(&snapshot);
        (snapshot, check_json_keys)
    } else {
        (fields, false)
    };
    let pairs_iter = fields.iter().filter_map(move |field| next(field).transpose());

    serialize_pairs(pairs_iter, state, do_serialize, check_json_keys)
}

/// needed to match the logic from dataclasses.fields `tuple(f for f in fields.values() if f._field_type is _FIELD)`
fn get_field_marker(py: Python<'_>) -> PyResult<&Bound<'_, PyAny>> {
    static DC_FIELD_MARKER: PyOnceLock<Py<PyAny>> = PyOnceLock::new();

    DC_FIELD_MARKER.import(py, "dataclasses", "_FIELD")
}

// Used for `ObType::OrderedDict`, as iterating over an `OrderedDict` through the `dict` C API
// does not account for reorderings (e.g. `move_to_end()`):
fn mapping_pairs<'py>(
    mapping: &Bound<'py, PyMapping>,
) -> PyResult<impl Iterator<Item = PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)>>> {
    Ok(mapping.items()?.into_iter().map(|item| item.extract()))
}

fn serialize_pairs<'py, S: DoSerialize>(
    pairs_iter: impl Iterator<Item = PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)>>,
    state: &mut SerializationState<'py>,
    do_serialize: S,
    check_json_keys: bool,
) -> Result<S::Ok, S::Error> {
    let mut map_serializer = do_serialize.serialize_map()?;
    let mut key_tracker = if check_json_keys {
        JsonKeyTracker::new()
    } else {
        JsonKeyTracker::UniqueStrings
    };
    let filter = AnyFilter::new();
    let any_ser = AnySerializer::get();

    for result in pairs_iter {
        let (key, value) = result?;
        if let Some(next_include_exclude) = filter.key_filter(&key, state)? {
            let state = &mut state.scoped_include_exclude(next_include_exclude);
            map_serializer.serialize_entry(&key, any_ser, &value, any_ser, state, &mut key_tracker)?;
        }
    }
    map_serializer.end()
}
