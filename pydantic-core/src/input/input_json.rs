use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt;

use jiter::{JsonArray, JsonObject, JsonValue};
use num_traits::cast::ToPrimitive;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyString};
use speedate::MicrosecondsPrecisionOverflowBehavior;
use strum::EnumMessage;

use crate::errors::{ErrorType, ErrorTypeDefaults, InputValue, JsonErrorInputs, ValError, ValResult};
use crate::input::return_enums::EitherComplex;
use crate::lookup_key::LookupPath;
use crate::validators::complex::string_to_complex;
use crate::validators::decimal::create_decimal;
use crate::validators::fraction::create_fraction;
use crate::validators::{TemporalUnitMode, ValBytesMode};

use super::datetime::{
    EitherDate, EitherDateTime, EitherTime, bytes_as_date, bytes_as_datetime, bytes_as_time, bytes_as_timedelta,
    float_as_datetime, float_as_duration, float_as_time, int_as_datetime, int_as_duration, int_as_time,
};
use super::input_abstract::{ConsumeIterator, Never, ValMatch};
use super::return_enums::ValidationMatch;
use super::shared::{float_as_int, int_as_bool, str_as_bool, str_as_float, str_as_int};
use super::{
    Arguments, BorrowInput, EitherBytes, EitherFloat, EitherInt, EitherString, EitherTimedelta, GenericIterator, Input,
    KeywordArgs, PositionalArgs, ValidatedDict, ValidatedList, ValidatedSet, ValidatedTuple,
};

/// A JSON value to validate.
///
/// An error can't keep a reference to its input (the JSON value borrows the JSON data), so it takes an
/// owned copy of it. `error_inputs` holds the copies already made of the arrays and objects of the JSON
/// value being validated, so that errors with the same input share one copy of it.
#[derive(Clone, Copy)]
pub struct JsonInput<'a, 'data> {
    value: &'a JsonValue<'data>,
    error_inputs: &'a JsonErrorInputs,
}

impl<'a, 'data> JsonInput<'a, 'data> {
    /// `error_inputs` must only be used for `value` (and the values inside it).
    pub fn new(value: &'a JsonValue<'data>, error_inputs: &'a JsonErrorInputs) -> Self {
        Self { value, error_inputs }
    }

    pub fn value(&self) -> &'a JsonValue<'data> {
        self.value
    }

    /// The input for `value`, which must be part of the same JSON value as `self`.
    pub fn with_value(&self, value: &'a JsonValue<'data>) -> Self {
        Self {
            value,
            error_inputs: self.error_inputs,
        }
    }
}

impl<'py> IntoPyObject<'py> for JsonInput<'_, '_> {
    type Target = PyAny;
    type Output = Bound<'py, PyAny>;
    type Error = PyErr;

    fn into_pyobject(self, py: Python<'py>) -> PyResult<Self::Output> {
        self.value.into_pyobject(py)
    }
}

impl fmt::Debug for JsonInput<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.value.fmt(f)
    }
}

impl<'py, 'data> Input<'py> for JsonInput<'_, 'data> {
    fn as_json(&self) -> Option<JsonInput<'_, '_>> {
        Some(*self)
    }

    fn identity(&self) -> Option<usize> {
        // depth is bounded by the JSON parser's recursion limit
        None
    }

    #[inline]
    fn py_converter(&self) -> impl IntoPyObject<'py> + '_ {
        self.value
    }

    fn as_error_value(&self) -> InputValue {
        InputValue::Json(self.error_inputs.get_or_copy(self.value))
    }

    fn is_none(&self) -> bool {
        matches!(self.value, JsonValue::Null)
    }

    fn as_kwargs(&self, py: Python<'py>) -> Option<Bound<'py, PyDict>> {
        let JsonValue::Object(object) = self.value else {
            return None;
        };

        // deduplicate keys before creating objects to avoid wasted work
        // jiter doesn't deduplicate keys, so duplicate keys in JSON will appear multiple times
        // in the slice. We iterate backwards to keep only the last value for each key while preserving order
        let unique_indices_reversed = {
            let mut seen = HashSet::with_capacity(object.len());
            let mut unique = Vec::with_capacity(object.len());

            for (i, (k, _)) in object.as_slice().iter().enumerate().rev() {
                if seen.insert(k) {
                    unique.push(i);
                }
            }

            unique
        };

        let object = object.as_slice();

        let dict = PyDict::new(py);
        for &i in unique_indices_reversed.iter().rev() {
            let (k, v) = &object[i];
            dict.set_item(k, v).unwrap();
        }

        Some(dict)
    }

    type Arguments<'a>
        = JsonArgs<'a, 'data>
    where
        Self: 'a;

    fn validate_args(&self) -> ValResult<JsonArgs<'_, 'data>> {
        match self.value {
            JsonValue::Object(object) => Ok(JsonArgs::new(None, Some(object), self.error_inputs)),
            JsonValue::Array(array) => Ok(JsonArgs::new(Some(array), None, self.error_inputs)),
            _ => Err(ValError::new(ErrorTypeDefaults::ArgumentsType, self)),
        }
    }

    #[cfg_attr(has_coverage_attribute, coverage(off))]
    fn validate_args_v3(&self) -> ValResult<Self::Arguments<'_>> {
        Err(ValError::new(ErrorTypeDefaults::ArgumentsType, self))
    }

    fn validate_dataclass_args<'a>(&'a self, class_name: &str) -> ValResult<JsonArgs<'a, 'data>> {
        match self.value {
            JsonValue::Object(object) => Ok(JsonArgs::new(None, Some(object), self.error_inputs)),
            _ => {
                let class_name = class_name.to_string();
                Err(ValError::new(
                    ErrorType::DataclassType {
                        class_name,
                        context: None,
                    },
                    self,
                ))
            }
        }
    }

    fn validate_str(
        &self,
        strict: bool,
        coerce_numbers_to_str: bool,
    ) -> ValResult<ValidationMatch<EitherString<'_, 'py>>> {
        // Justification for `strict` instead of `exact` is that in JSON strings can also
        // represent other datatypes such as UUID and date more exactly, so string is a
        // converting input
        // TODO: in V3 we may want to make JSON str always win if in union, for consistency,
        // see https://github.com/pydantic/pydantic-core/pull/867#discussion_r1386582501
        match self.value {
            JsonValue::Str(s) => Ok(ValidationMatch::strict(s.as_ref().into())),
            JsonValue::Int(i) if !strict && coerce_numbers_to_str => Ok(ValidationMatch::lax(i.to_string().into())),
            JsonValue::BigInt(b) if !strict && coerce_numbers_to_str => Ok(ValidationMatch::lax(b.to_string().into())),
            JsonValue::Float(f) if !strict && coerce_numbers_to_str => Ok(ValidationMatch::lax(f.to_string().into())),
            _ => Err(ValError::new(ErrorTypeDefaults::StringType, self)),
        }
    }

    fn validate_bytes<'a>(
        &'a self,
        _strict: bool,
        mode: ValBytesMode,
    ) -> ValResult<ValidationMatch<EitherBytes<'a, 'py>>> {
        match self.value {
            JsonValue::Str(s) => match mode.deserialize_string(s) {
                Ok(b) => Ok(ValidationMatch::strict(b)),
                Err(e) => Err(ValError::new(e, self)),
            },
            _ => Err(ValError::new(ErrorTypeDefaults::BytesType, self)),
        }
    }

    fn validate_bool(&self, strict: bool) -> ValResult<ValidationMatch<bool>> {
        match self.value {
            JsonValue::Bool(b) => Ok(ValidationMatch::exact(*b)),
            JsonValue::Str(s) if !strict => str_as_bool(self, s).map(ValidationMatch::lax),
            JsonValue::Int(int) if !strict => int_as_bool(self, *int).map(ValidationMatch::lax),
            JsonValue::Float(float) if !strict => match float_as_int(self, *float) {
                Ok(int) => int
                    .as_bool()
                    .ok_or_else(|| ValError::new(ErrorTypeDefaults::BoolParsing, self))
                    .map(ValidationMatch::lax),
                _ => Err(ValError::new(ErrorTypeDefaults::BoolType, self)),
            },
            _ => Err(ValError::new(ErrorTypeDefaults::BoolType, self)),
        }
    }

    fn validate_int(&self, strict: bool) -> ValResult<ValidationMatch<EitherInt<'_>>> {
        match self.value {
            JsonValue::Int(i) => Ok(ValidationMatch::exact(EitherInt::I64(*i))),
            JsonValue::BigInt(b) => Ok(ValidationMatch::exact(EitherInt::BigInt(b.clone()))),
            JsonValue::Bool(b) if !strict => Ok(ValidationMatch::lax(EitherInt::I64((*b).into()))),
            JsonValue::Float(f) if !strict => float_as_int(self, *f).map(ValidationMatch::lax),
            JsonValue::Str(str) if !strict => str_as_int(self, str).map(ValidationMatch::lax),
            _ => Err(ValError::new(ErrorTypeDefaults::IntType, self)),
        }
    }

    fn exact_str(&self) -> ValResult<EitherString<'_, 'py>> {
        match self.value {
            JsonValue::Str(s) => Ok(s.as_ref().into()),
            _ => Err(ValError::new(ErrorTypeDefaults::StringType, self)),
        }
    }

    fn validate_float(&self, strict: bool) -> ValResult<ValidationMatch<EitherFloat<'_>>> {
        match self.value {
            JsonValue::Float(f) => Ok(ValidationMatch::exact(EitherFloat::F64(*f))),
            JsonValue::Int(i) => Ok(ValidationMatch::strict(EitherFloat::F64(*i as f64))),
            JsonValue::BigInt(b) => Ok(ValidationMatch::strict(EitherFloat::F64(
                b.to_f64().expect("BigInt should always return some value"),
            ))),
            JsonValue::Bool(b) if !strict => Ok(ValidationMatch::lax(EitherFloat::F64(if *b { 1.0 } else { 0.0 }))),
            JsonValue::Str(str) if !strict => str_as_float(self, str).map(ValidationMatch::lax),
            _ => Err(ValError::new(ErrorTypeDefaults::FloatType, self)),
        }
    }

    fn validate_decimal(&self, strict: bool, py: Python<'py>) -> ValMatch<Bound<'py, PyAny>> {
        match self.value {
            JsonValue::Float(f) => {
                create_decimal(&PyString::new(py, &f.to_string()), self).map(ValidationMatch::strict)
            }
            JsonValue::Str(..) | JsonValue::Int(..) | JsonValue::BigInt(..) => {
                create_decimal(&self.value.into_pyobject(py)?, self).map(ValidationMatch::strict)
            }
            JsonValue::Array(array) if !strict && array.len() == 3 => {
                create_decimal(&self.value.into_pyobject(py)?, self)
                    .map(ValidationMatch::lax)
                    .map_err(|_| ValError::new(ErrorTypeDefaults::DecimalType, self))
            }
            _ => Err(ValError::new(ErrorTypeDefaults::DecimalType, self)),
        }
    }

    fn validate_fraction(&self, _strict: bool, py: Python<'py>) -> ValMatch<Bound<'py, PyAny>> {
        match self.value {
            JsonValue::Float(f) => {
                create_fraction(&PyString::new(py, &f.to_string()), self).map(ValidationMatch::strict)
            }
            JsonValue::Str(..) | JsonValue::Int(..) | JsonValue::BigInt(..) => {
                create_fraction(&self.value.into_pyobject(py)?, self).map(ValidationMatch::strict)
            }
            _ => Err(ValError::new(ErrorTypeDefaults::FractionType, self)),
        }
    }

    type Dict<'a>
        = JsonObjectInput<'a, 'data>
    where
        Self: 'a;

    fn validate_dict(&self, _strict: bool) -> ValResult<Self::Dict<'_>> {
        match self.value {
            JsonValue::Object(dict) => Ok(self.object(dict)),
            _ => Err(ValError::new(ErrorTypeDefaults::DictType, self)),
        }
    }
    #[cfg_attr(has_coverage_attribute, coverage(off))]
    fn strict_dict(&self) -> ValResult<Self::Dict<'_>> {
        self.validate_dict(false)
    }

    fn strict_frozendict(&self) -> ValMatch<Self::Dict<'_>> {
        match self.value {
            JsonValue::Object(dict) => Ok(ValidationMatch::strict(self.object(dict))),
            _ => Err(ValError::new(ErrorTypeDefaults::FrozenDictType, self)),
        }
    }

    fn strict_ordered_dict(&self) -> ValMatch<Self::Dict<'_>> {
        // we allow an object here since otherwise it would be impossible to create an OrderedDict from JSON
        match self.value {
            JsonValue::Object(dict) => Ok(ValidationMatch::strict(self.object(dict))),
            _ => Err(ValError::new(ErrorTypeDefaults::OrderedDictType, self)),
        }
    }

    fn strict_counter(&self) -> ValMatch<Self::Dict<'_>> {
        // we allow an object here since otherwise it would be impossible to create a Counter from JSON
        match self.value {
            JsonValue::Object(dict) => Ok(ValidationMatch::strict(self.object(dict))),
            _ => Err(ValError::new(ErrorTypeDefaults::CounterType, self)),
        }
    }

    type List<'a>
        = JsonArrayInput<'a, 'data>
    where
        Self: 'a;

    fn validate_list(&self, _strict: bool) -> ValMatch<JsonArrayInput<'_, 'data>> {
        match self.value {
            JsonValue::Array(a) => Ok(ValidationMatch::exact(self.array(a))),
            _ => Err(ValError::new(ErrorTypeDefaults::ListType, self)),
        }
    }

    fn validate_deque(&self, _strict: bool) -> ValMatch<(JsonArrayInput<'_, 'data>, Option<usize>)> {
        // we allow a list here since otherwise it would be impossible to create a deque from JSON
        match self.value {
            JsonValue::Array(a) => Ok(ValidationMatch::strict((self.array(a), None))),
            _ => Err(ValError::new(ErrorTypeDefaults::DequeType, self)),
        }
    }

    type Tuple<'a>
        = JsonArrayInput<'a, 'data>
    where
        Self: 'a;

    fn validate_tuple(&self, _strict: bool) -> ValMatch<JsonArrayInput<'_, 'data>> {
        // just as in set's case, List has to be allowed
        match self.value {
            JsonValue::Array(a) => Ok(ValidationMatch::strict(self.array(a))),
            _ => Err(ValError::new(ErrorTypeDefaults::TupleType, self)),
        }
    }

    type Set<'a>
        = JsonArrayInput<'a, 'data>
    where
        Self: 'a;

    fn validate_set(&self, _strict: bool) -> ValMatch<JsonArrayInput<'_, 'data>> {
        // we allow a list here since otherwise it would be impossible to create a set from JSON
        match self.value {
            JsonValue::Array(a) => Ok(ValidationMatch::strict(self.array(a))),
            _ => Err(ValError::new(ErrorTypeDefaults::SetType, self)),
        }
    }

    fn validate_frozenset(&self, _strict: bool) -> ValMatch<JsonArrayInput<'_, 'data>> {
        // we allow a list here since otherwise it would be impossible to create a frozenset from JSON
        match self.value {
            JsonValue::Array(a) => Ok(ValidationMatch::strict(self.array(a))),
            _ => Err(ValError::new(ErrorTypeDefaults::FrozenSetType, self)),
        }
    }

    fn validate_iter(&self) -> ValResult<GenericIterator<'static>> {
        match self.value {
            JsonValue::Array(a) => Ok(GenericIterator::from(a.clone()).into_static()),
            JsonValue::Str(s) => Ok(string_to_vec(s).into()),
            JsonValue::Object(object) => {
                // return keys iterator to match python's behavior
                // FIXME jiter doesn't deduplicate keys, should probably do that here before iteration.
                let keys: JsonArray = JsonArray::new(
                    object
                        .as_slice()
                        .iter()
                        .map(|(k, _)| JsonValue::Str(k.clone()))
                        .collect(),
                );
                Ok(GenericIterator::from(keys).into_static())
            }
            _ => Err(ValError::new(ErrorTypeDefaults::IterableType, self)),
        }
    }

    fn validate_date(&self, _strict: bool, mode: TemporalUnitMode) -> ValResult<ValidationMatch<EitherDate<'py>>> {
        match self.value {
            JsonValue::Str(v) => bytes_as_date(self, v.as_bytes(), mode).map(ValidationMatch::strict),
            _ => Err(ValError::new(ErrorTypeDefaults::DateType, self)),
        }
    }
    fn validate_time(
        &self,
        strict: bool,
        microseconds_overflow_behavior: MicrosecondsPrecisionOverflowBehavior,
    ) -> ValResult<ValidationMatch<EitherTime<'py>>> {
        match self.value {
            JsonValue::Str(v) => {
                bytes_as_time(self, v.as_bytes(), microseconds_overflow_behavior).map(ValidationMatch::strict)
            }
            JsonValue::Int(v) if !strict => int_as_time(self, *v, 0).map(ValidationMatch::lax),
            JsonValue::Float(v) if !strict => float_as_time(self, *v).map(ValidationMatch::lax),
            JsonValue::BigInt(_) if !strict => Err(ValError::new(
                ErrorType::TimeParsing {
                    error: Cow::Borrowed(
                        speedate::ParseError::TimeTooLarge
                            .get_documentation()
                            .unwrap_or_default(),
                    ),
                    context: None,
                },
                self,
            )),
            _ => Err(ValError::new(ErrorTypeDefaults::TimeType, self)),
        }
    }

    fn validate_datetime(
        &self,
        strict: bool,
        microseconds_overflow_behavior: speedate::MicrosecondsPrecisionOverflowBehavior,
        mode: TemporalUnitMode,
    ) -> ValResult<ValidationMatch<EitherDateTime<'py>>> {
        match self.value {
            JsonValue::Str(v) => {
                bytes_as_datetime(self, v.as_bytes(), microseconds_overflow_behavior, mode).map(ValidationMatch::strict)
            }
            JsonValue::Int(v) if !strict => int_as_datetime(self, *v, 0, mode).map(ValidationMatch::lax),
            JsonValue::Float(v) if !strict => float_as_datetime(self, *v, mode).map(ValidationMatch::lax),
            _ => Err(ValError::new(ErrorTypeDefaults::DatetimeType, self)),
        }
    }

    fn validate_timedelta(
        &self,
        strict: bool,
        microseconds_overflow_behavior: speedate::MicrosecondsPrecisionOverflowBehavior,
    ) -> ValResult<ValidationMatch<EitherTimedelta<'py>>> {
        match self.value {
            JsonValue::Str(v) => {
                bytes_as_timedelta(self, v.as_bytes(), microseconds_overflow_behavior).map(ValidationMatch::strict)
            }
            JsonValue::Int(v) if !strict => {
                int_as_duration(self, *v).map(|duration| ValidationMatch::lax(duration.into()))
            }
            JsonValue::Float(v) if !strict => {
                float_as_duration(self, *v).map(|duration| ValidationMatch::lax(duration.into()))
            }
            _ => Err(ValError::new(ErrorTypeDefaults::TimeDeltaType, self)),
        }
    }

    fn validate_complex(&self, strict: bool, py: Python<'py>) -> ValResult<ValidationMatch<EitherComplex<'py>>> {
        match self.value {
            JsonValue::Str(s) => Ok(ValidationMatch::strict(EitherComplex::Py(string_to_complex(
                &PyString::new(py, s),
                self,
            )?))),
            JsonValue::Float(f) => {
                if !strict {
                    Ok(ValidationMatch::lax(EitherComplex::Complex([*f, 0.0])))
                } else {
                    Err(ValError::new(ErrorTypeDefaults::ComplexStrParsing, self))
                }
            }
            JsonValue::Int(f) => {
                if !strict {
                    Ok(ValidationMatch::lax(EitherComplex::Complex([(*f) as f64, 0.0])))
                } else {
                    Err(ValError::new(ErrorTypeDefaults::ComplexStrParsing, self))
                }
            }
            _ => Err(ValError::new(ErrorTypeDefaults::ComplexType, self)),
        }
    }
}

/// Required for JSON Object keys so the string can behave like an Input
impl<'py> Input<'py> for str {
    #[inline]
    fn py_converter(&self) -> impl IntoPyObject<'py> + '_ {
        self
    }

    fn as_error_value(&self) -> InputValue {
        // Justification for the clone: this is on the error pathway and we are generally ok
        // with errors having a performance penalty
        InputValue::Json(JsonValue::Str(self.to_owned().into()))
    }

    fn identity(&self) -> Option<usize> {
        None
    }

    fn as_kwargs(&self, _py: Python<'py>) -> Option<Bound<'py, PyDict>> {
        None
    }

    type Arguments<'a> = Never;

    #[cfg_attr(has_coverage_attribute, coverage(off))]
    fn validate_args(&self) -> ValResult<Never> {
        Err(ValError::new(ErrorTypeDefaults::ArgumentsType, self))
    }

    #[cfg_attr(has_coverage_attribute, coverage(off))]
    fn validate_args_v3(&self) -> ValResult<Never> {
        Err(ValError::new(ErrorTypeDefaults::ArgumentsType, self))
    }

    #[cfg_attr(has_coverage_attribute, coverage(off))]
    fn validate_dataclass_args(&self, class_name: &str) -> ValResult<Never> {
        let class_name = class_name.to_string();
        Err(ValError::new(
            ErrorType::DataclassType {
                class_name,
                context: None,
            },
            self,
        ))
    }

    fn validate_str(
        &self,
        _strict: bool,
        _coerce_numbers_to_str: bool,
    ) -> ValResult<ValidationMatch<EitherString<'_, 'py>>> {
        // Justification for `strict` instead of `exact` is that in JSON strings can also
        // represent other datatypes such as UUID and date more exactly, so string is a
        // converting input
        // TODO: in V3 we may want to make JSON str always win if in union, for consistency,
        // see https://github.com/pydantic/pydantic-core/pull/867#discussion_r1386582501
        Ok(ValidationMatch::strict(self.into()))
    }

    fn validate_bytes<'a>(
        &'a self,
        _strict: bool,
        mode: ValBytesMode,
    ) -> ValResult<ValidationMatch<EitherBytes<'a, 'py>>> {
        match mode.deserialize_string(self) {
            Ok(b) => Ok(ValidationMatch::strict(b)),
            Err(e) => Err(ValError::new(e, self)),
        }
    }

    fn validate_bool(&self, _strict: bool) -> ValResult<ValidationMatch<bool>> {
        str_as_bool(self, self).map(ValidationMatch::lax)
    }

    fn validate_int(&self, _strict: bool) -> ValResult<ValidationMatch<EitherInt<'_>>> {
        str_as_int(self, self).map(ValidationMatch::lax)
    }

    fn validate_float(&self, _strict: bool) -> ValResult<ValidationMatch<EitherFloat<'_>>> {
        str_as_float(self, self).map(ValidationMatch::lax)
    }

    fn validate_decimal(&self, _strict: bool, py: Python<'py>) -> ValMatch<Bound<'py, PyAny>> {
        create_decimal(self.into_pyobject(py)?.as_any(), self).map(ValidationMatch::lax)
    }

    fn validate_fraction(&self, _strict: bool, py: Python<'py>) -> ValMatch<Bound<'py, PyAny>> {
        create_fraction(self.into_pyobject(py)?.as_any(), self).map(ValidationMatch::lax)
    }

    type Dict<'a> = Never;

    #[cfg_attr(has_coverage_attribute, coverage(off))]
    fn strict_dict(&self) -> ValResult<Never> {
        Err(ValError::new(ErrorTypeDefaults::DictType, self))
    }

    #[cfg_attr(has_coverage_attribute, coverage(off))]
    fn strict_frozendict(&self) -> ValMatch<Never> {
        Err(ValError::new(ErrorTypeDefaults::FrozenDictType, self))
    }

    #[cfg_attr(has_coverage_attribute, coverage(off))]
    fn strict_ordered_dict(&self) -> ValMatch<Never> {
        Err(ValError::new(ErrorTypeDefaults::OrderedDictType, self))
    }

    #[cfg_attr(has_coverage_attribute, coverage(off))]
    fn strict_counter(&self) -> ValMatch<Never> {
        Err(ValError::new(ErrorTypeDefaults::CounterType, self))
    }

    type List<'a> = Never;

    fn validate_list(&self, _strict: bool) -> ValMatch<Never> {
        Err(ValError::new(ErrorTypeDefaults::ListType, self))
    }

    #[cfg_attr(has_coverage_attribute, coverage(off))]
    fn validate_deque(&self, _strict: bool) -> ValMatch<(Never, Option<usize>)> {
        Err(ValError::new(ErrorTypeDefaults::DequeType, self))
    }

    type Tuple<'a> = Never;

    #[cfg_attr(has_coverage_attribute, coverage(off))]
    fn validate_tuple(&self, _strict: bool) -> ValMatch<Never> {
        Err(ValError::new(ErrorTypeDefaults::TupleType, self))
    }

    type Set<'a> = Never;

    #[cfg_attr(has_coverage_attribute, coverage(off))]
    fn validate_set(&self, _strict: bool) -> ValMatch<Never> {
        Err(ValError::new(ErrorTypeDefaults::SetType, self))
    }

    #[cfg_attr(has_coverage_attribute, coverage(off))]
    fn validate_frozenset(&self, _strict: bool) -> ValMatch<Never> {
        Err(ValError::new(ErrorTypeDefaults::SetType, self))
    }

    fn validate_iter(&self) -> ValResult<GenericIterator<'static>> {
        Ok(string_to_vec(self).into())
    }

    fn validate_date(&self, _strict: bool, mode: TemporalUnitMode) -> ValResult<ValidationMatch<EitherDate<'py>>> {
        bytes_as_date(self, self.as_bytes(), mode).map(ValidationMatch::lax)
    }

    fn validate_time(
        &self,
        _strict: bool,
        microseconds_overflow_behavior: MicrosecondsPrecisionOverflowBehavior,
    ) -> ValResult<ValidationMatch<EitherTime<'py>>> {
        match bytes_as_time(self, self.as_bytes(), microseconds_overflow_behavior) {
            Ok(time) => Ok(ValidationMatch::lax(time)),
            // Keys serialized with `ser_json_temporal='seconds'` are numbers of seconds, which in a JSON
            // object can only be represented as strings (e.g. `{"3723": ...}`):
            Err(err) => match str_as_float(self, self) {
                Ok(float) => float_as_time(self, float.as_f64()).map(ValidationMatch::lax),
                Err(_) => Err(err),
            },
        }
    }

    fn validate_datetime(
        &self,
        _strict: bool,
        microseconds_overflow_behavior: MicrosecondsPrecisionOverflowBehavior,
        mode: TemporalUnitMode,
    ) -> ValResult<ValidationMatch<EitherDateTime<'py>>> {
        bytes_as_datetime(self, self.as_bytes(), microseconds_overflow_behavior, mode).map(ValidationMatch::lax)
    }

    fn validate_timedelta(
        &self,
        _strict: bool,
        microseconds_overflow_behavior: MicrosecondsPrecisionOverflowBehavior,
    ) -> ValResult<ValidationMatch<EitherTimedelta<'py>>> {
        match bytes_as_timedelta(self, self.as_bytes(), microseconds_overflow_behavior) {
            Ok(timedelta) => Ok(ValidationMatch::lax(timedelta)),
            // Keys serialized with `ser_json_timedelta='float'` (or `ser_json_temporal='seconds'`) are numbers
            // of seconds, which in a JSON object can only be represented as strings (e.g. `{"1.5": ...}`):
            Err(err) => match str_as_float(self, self) {
                Ok(float) => {
                    float_as_duration(self, float.as_f64()).map(|duration| ValidationMatch::lax(duration.into()))
                }
                Err(_) => Err(err),
            },
        }
    }

    fn validate_complex(&self, _strict: bool, py: Python<'py>) -> ValResult<ValidationMatch<EitherComplex<'py>>> {
        Ok(ValidationMatch::strict(EitherComplex::Py(string_to_complex(
            &self.into_pyobject(py)?,
            self,
        )?)))
    }
}

impl BorrowInput<'_> for &'_ String {
    type Input = str;
    fn borrow_input(&self) -> &Self::Input {
        self
    }
}

impl BorrowInput<'_> for String {
    type Input = str;
    fn borrow_input(&self) -> &Self::Input {
        self
    }
}

impl<'a, 'data> JsonInput<'a, 'data> {
    fn object(&self, object: &'a JsonObject<'data>) -> JsonObjectInput<'a, 'data> {
        JsonObjectInput {
            object,
            error_inputs: self.error_inputs,
        }
    }

    fn array(&self, array: &'a [JsonValue<'data>]) -> JsonArrayInput<'a, 'data> {
        JsonArrayInput {
            array,
            error_inputs: self.error_inputs,
        }
    }
}

impl BorrowInput<'_> for JsonInput<'_, '_> {
    type Input = Self;
    fn borrow_input(&self) -> &Self::Input {
        self
    }
}

fn string_to_vec(s: &str) -> JsonArray<'static> {
    JsonArray::new(s.chars().map(|c| JsonValue::Str(c.to_string().into())).collect())
}

/// The items of a JSON object to validate, see [`JsonInput`].
#[derive(Clone, Copy)]
pub struct JsonObjectInput<'a, 'data> {
    object: &'a JsonObject<'data>,
    error_inputs: &'a JsonErrorInputs,
}

impl<'a, 'data> JsonObjectInput<'a, 'data> {
    fn item(&self, value: &'a JsonValue<'data>) -> JsonInput<'a, 'data> {
        JsonInput::new(value, self.error_inputs)
    }
}

impl<'data> ValidatedDict<'_> for JsonObjectInput<'_, 'data> {
    type Key<'a>
        = &'a str
    where
        Self: 'a;

    type Item<'a>
        = JsonInput<'a, 'data>
    where
        Self: 'a;

    fn get_item(&self, key: &LookupPath) -> ValResult<Option<Self::Item<'_>>> {
        Ok(key.json_get(self.object)?.map(|value| self.item(value)))
    }

    fn iterate<'a, R>(
        &'a self,
        consumer: impl ConsumeIterator<ValResult<(Self::Key<'a>, Self::Item<'a>)>, Output = R>,
    ) -> ValResult<R> {
        Ok(consumer.consume_iterator(
            self.object
                .as_slice()
                .iter()
                .map(|(k, v)| Ok((k.as_ref(), self.item(v)))),
        ))
    }

    fn last_key(&self) -> Option<Self::Key<'_>> {
        self.object.last().map(|(k, _)| k.as_ref())
    }
}

/// The items of a JSON array to validate, see [`JsonInput`].
#[derive(Clone, Copy)]
pub struct JsonArrayInput<'a, 'data> {
    array: &'a [JsonValue<'data>],
    error_inputs: &'a JsonErrorInputs,
}

impl<'a, 'data> JsonArrayInput<'a, 'data> {
    fn items(self) -> impl Iterator<Item = JsonInput<'a, 'data>> {
        let error_inputs = self.error_inputs;
        self.array.iter().map(move |value| JsonInput::new(value, error_inputs))
    }
}

impl<'a, 'py, 'data> ValidatedList<'py> for JsonArrayInput<'a, 'data> {
    type Item = JsonInput<'a, 'data>;

    fn len(&self) -> Option<usize> {
        Some(self.array.len())
    }
    fn iterate<R>(self, consumer: impl ConsumeIterator<PyResult<Self::Item>, Output = R>) -> ValResult<R> {
        Ok(consumer.consume_iterator(self.items().map(Ok)))
    }
    fn as_py_list(&self) -> Option<&Bound<'py, PyList>> {
        None
    }
}

impl<'a, 'data> ValidatedTuple<'_> for JsonArrayInput<'a, 'data> {
    type Item = JsonInput<'a, 'data>;

    fn len(&self) -> Option<usize> {
        Some(self.array.len())
    }
    fn try_for_each(self, mut f: impl FnMut(PyResult<Self::Item>) -> ValResult<()>) -> ValResult<()> {
        for item in self.items() {
            f(Ok(item))?;
        }
        Ok(())
    }
    fn iterate<R>(self, consumer: impl ConsumeIterator<PyResult<Self::Item>, Output = R>) -> ValResult<R> {
        Ok(consumer.consume_iterator(self.items().map(Ok)))
    }
}

impl<'a, 'data> ValidatedSet<'_> for JsonArrayInput<'a, 'data> {
    type Item = JsonInput<'a, 'data>;

    fn iterate<R>(self, consumer: impl ConsumeIterator<PyResult<Self::Item>, Output = R>) -> ValResult<R> {
        Ok(consumer.consume_iterator(self.items().map(Ok)))
    }
}

pub struct JsonArgs<'a, 'data> {
    args: Option<JsonArrayInput<'a, 'data>>,
    kwargs: Option<JsonObjectInput<'a, 'data>>,
}

impl<'a, 'data> JsonArgs<'a, 'data> {
    fn new(
        args: Option<&'a [JsonValue<'data>]>,
        kwargs: Option<&'a JsonObject<'data>>,
        error_inputs: &'a JsonErrorInputs,
    ) -> Self {
        Self {
            args: args.map(|array| JsonArrayInput { array, error_inputs }),
            kwargs: kwargs.map(|object| JsonObjectInput { object, error_inputs }),
        }
    }
}

impl<'a, 'data> Arguments<'_> for JsonArgs<'a, 'data> {
    type Args = JsonArrayInput<'a, 'data>;
    type Kwargs = JsonObjectInput<'a, 'data>;

    fn args(&self) -> Option<&Self::Args> {
        self.args.as_ref()
    }

    fn kwargs(&self) -> Option<&Self::Kwargs> {
        self.kwargs.as_ref()
    }
}

impl<'data> PositionalArgs<'_> for JsonArrayInput<'_, 'data> {
    type Item<'a>
        = JsonInput<'a, 'data>
    where
        Self: 'a;

    fn len(&self) -> usize {
        self.array.len()
    }
    fn get_item(&self, index: usize) -> Option<Self::Item<'_>> {
        self.array
            .get(index)
            .map(|value| JsonInput::new(value, self.error_inputs))
    }
    fn iter(&self) -> impl Iterator<Item = Self::Item<'_>> {
        self.items()
    }
}

impl<'data> KeywordArgs<'_> for JsonObjectInput<'_, 'data> {
    type Key<'a>
        = &'a str
    where
        Self: 'a;
    type Item<'a>
        = JsonInput<'a, 'data>
    where
        Self: 'a;

    fn len(&self) -> usize {
        self.object.len()
    }
    fn get_item<'k>(&self, key: &LookupPath) -> ValResult<Option<Self::Item<'_>>> {
        Ok(key.json_get(self.object)?.map(|value| self.item(value)))
    }
    fn iter(&self) -> impl Iterator<Item = ValResult<(Self::Key<'_>, Self::Item<'_>)>> {
        self.object
            .as_slice()
            .iter()
            .map(|(k, v)| Ok((k.as_ref(), self.item(v))))
    }
}
