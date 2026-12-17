use std::fmt::Write as _;
use std::str::from_utf8;

use jiter::{CompactFormat, JsonBuffer, JsonFormat, JsonWriter};
use serde::ser::{Impossible, SerializeStruct as _};
use serde::{Serialize, Serializer};

use super::errors::PythonSerializerError;

type Result<T> = std::result::Result<T, PythonSerializerError>;

/// Serialize `value` to JSON.
///
/// # Arguments
///
/// - `value`: the value to serialize
/// - `indent`: the number of spaces each level of nesting is indented by, `None` for compact JSON
/// - `ensure_ascii`: whether non-ASCII characters are written as `\uXXXX` escapes
/// - `capacity`: the size the JSON is expected to be
pub fn to_json_vec<T: Serialize + ?Sized>(
    value: &T,
    indent: Option<usize>,
    ensure_ascii: bool,
    capacity: usize,
) -> Result<Vec<u8>> {
    let mut json = Vec::new();
    // a `JsonWriter` keeps this many bytes ahead of the JSON it has written
    json.try_reserve(capacity.saturating_add(<Vec<u8> as JsonBuffer>::ROOM))?;
    match indent {
        None => serialize(value, JsonWriter::new(&mut json))?,
        Some(indent) => serialize(value, JsonWriter::pretty(&mut json, indent))?,
    }
    if ensure_ascii { escape_non_ascii(json) } else { Ok(json) }
}

fn serialize<T: Serialize + ?Sized, F: JsonFormat>(value: &T, writer: JsonWriter<'_, F>) -> Result<()> {
    let mut ser = PythonSerializer { writer };
    let result = value.serialize(&mut ser);
    ser.writer.finish();
    result
}

/// A JSON number written as it is given, for numbers which no primitive type holds.
///
/// It is passed through `serde` as `serde_json` passes its `Number` under the `arbitrary_precision`
/// feature: as a struct with one field, both named [`NUMBER_TOKEN`].
pub struct RawNumber<'a>(pub &'a str);

impl Serialize for RawNumber<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut number = serializer.serialize_struct(NUMBER_TOKEN, 1)?;
        number.serialize_field(NUMBER_TOKEN, self.0)?;
        number.end()
    }
}

const NUMBER_TOKEN: &str = "$serde_json::private::Number";

/// A `serde` serializer which writes JSON with a [`JsonWriter`].
///
/// It differs from the serializer `jiter` has for a `JsonWriter` in that `NaN` and the infinities
/// are written as `NaN`, `Infinity` and `-Infinity`, a [`RawNumber`] is written as it is, and the
/// error is a [`PythonSerializerError`].
pub struct PythonSerializer<'a, F = CompactFormat> {
    writer: JsonWriter<'a, F>,
}

impl<F: JsonFormat> PythonSerializer<'_, F> {
    fn write_non_finite(&mut self, nan: bool, negative: bool) -> Result<()> {
        self.writer.write_raw(if nan {
            "NaN"
        } else if negative {
            "-Infinity"
        } else {
            "Infinity"
        })?;
        Ok(())
    }

    /// Start an array or object, which gets a writer of its own, see [`JsonWriter::nested`].
    #[inline]
    fn compound(&mut self, state: State) -> Compound<'_, F> {
        let (writer, parent) = self.writer.split();
        Compound {
            parent,
            ser: PythonSerializer { writer },
            state,
        }
    }
}

impl<'a, F: JsonFormat> Serializer for &'a mut PythonSerializer<'_, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    type SerializeSeq = Compound<'a, F>;
    type SerializeTuple = Compound<'a, F>;
    type SerializeTupleStruct = Compound<'a, F>;
    type SerializeTupleVariant = Compound<'a, F>;
    type SerializeMap = Compound<'a, F>;
    type SerializeStruct = Compound<'a, F>;
    type SerializeStructVariant = Compound<'a, F>;

    #[inline]
    fn serialize_bool(self, value: bool) -> Result<()> {
        Ok(self.writer.write_bool(value)?)
    }

    #[inline]
    fn serialize_i8(self, value: i8) -> Result<()> {
        Ok(self.writer.write_i64(value.into())?)
    }

    #[inline]
    fn serialize_i16(self, value: i16) -> Result<()> {
        Ok(self.writer.write_i64(value.into())?)
    }

    #[inline]
    fn serialize_i32(self, value: i32) -> Result<()> {
        Ok(self.writer.write_i64(value.into())?)
    }

    #[inline]
    fn serialize_i64(self, value: i64) -> Result<()> {
        Ok(self.writer.write_i64(value)?)
    }

    #[inline]
    fn serialize_u8(self, value: u8) -> Result<()> {
        Ok(self.writer.write_u64(value.into())?)
    }

    #[inline]
    fn serialize_u16(self, value: u16) -> Result<()> {
        Ok(self.writer.write_u64(value.into())?)
    }

    #[inline]
    fn serialize_u32(self, value: u32) -> Result<()> {
        Ok(self.writer.write_u64(value.into())?)
    }

    #[inline]
    fn serialize_u64(self, value: u64) -> Result<()> {
        Ok(self.writer.write_u64(value)?)
    }

    fn serialize_u128(self, value: u128) -> Result<()> {
        Ok(self.writer.write_u128(value)?)
    }

    #[inline]
    fn serialize_f32(self, value: f32) -> Result<()> {
        if value.is_finite() {
            Ok(self.writer.write_f32(value)?)
        } else {
            self.write_non_finite(value.is_nan(), value.is_sign_negative())
        }
    }

    #[inline]
    fn serialize_f64(self, value: f64) -> Result<()> {
        if value.is_finite() {
            Ok(self.writer.write_f64(value)?)
        } else {
            self.write_non_finite(value.is_nan(), value.is_sign_negative())
        }
    }

    #[inline]
    fn serialize_char(self, value: char) -> Result<()> {
        Ok(self.writer.write_str(value.encode_utf8(&mut [0; 4]))?)
    }

    #[inline]
    fn serialize_str(self, value: &str) -> Result<()> {
        Ok(self.writer.write_str(value)?)
    }

    fn serialize_bytes(self, value: &[u8]) -> Result<()> {
        self.writer.start_array()?;
        for byte in value {
            self.writer.write_u64((*byte).into())?;
        }
        Ok(self.writer.end_array()?)
    }

    #[inline]
    fn serialize_none(self) -> Result<()> {
        Ok(self.writer.write_null()?)
    }

    #[inline]
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<()> {
        value.serialize(self)
    }

    #[inline]
    fn serialize_unit(self) -> Result<()> {
        Ok(self.writer.write_null()?)
    }

    #[inline]
    fn serialize_unit_struct(self, _name: &'static str) -> Result<()> {
        Ok(self.writer.write_null()?)
    }

    #[inline]
    fn serialize_unit_variant(self, _name: &'static str, _variant_index: u32, variant: &'static str) -> Result<()> {
        Ok(self.writer.write_str(variant)?)
    }

    #[inline]
    fn serialize_newtype_struct<T: Serialize + ?Sized>(self, _name: &'static str, value: &T) -> Result<()> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<()> {
        self.writer.start_object()?;
        self.writer.write_key(variant)?;
        value.serialize(&mut *self)?;
        Ok(self.writer.end_object_of(false)?)
    }

    #[inline]
    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq> {
        let mut compound = self.compound(State::Empty);
        compound.ser.writer.start_array()?;
        Ok(compound)
    }

    #[inline]
    fn serialize_tuple(self, len: usize) -> Result<Self::SerializeTuple> {
        self.serialize_seq(Some(len))
    }

    #[inline]
    fn serialize_tuple_struct(self, _name: &'static str, len: usize) -> Result<Self::SerializeTupleStruct> {
        self.serialize_seq(Some(len))
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant> {
        let mut compound = self.compound(State::Empty);
        compound.ser.writer.start_object()?;
        compound.ser.writer.write_key(variant)?;
        compound.ser.writer.start_array()?;
        Ok(compound)
    }

    #[inline]
    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap> {
        let mut compound = self.compound(State::Empty);
        compound.ser.writer.start_object()?;
        Ok(compound)
    }

    #[inline]
    fn serialize_struct(self, name: &'static str, len: usize) -> Result<Self::SerializeStruct> {
        match name {
            NUMBER_TOKEN => Ok(self.compound(State::Number)),
            _ => self.serialize_map(Some(len)),
        }
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant> {
        let mut compound = self.compound(State::Empty);
        compound.ser.writer.start_object()?;
        compound.ser.writer.write_key(variant)?;
        compound.ser.writer.start_object()?;
        Ok(compound)
    }
}

/// An array or object being written, or a [`RawNumber`].
pub struct Compound<'a, F> {
    /// Where the position of `ser` is put when it is done, for the serializer this came from.
    parent: &'a mut usize,
    ser: PythonSerializer<'a, F>,
    state: State,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    /// An array or object in which nothing has been written.
    Empty,
    /// An array or object in which something has been written.
    Rest,
    /// A [`RawNumber`].
    Number,
}

impl<F: JsonFormat> Compound<'_, F> {
    #[inline]
    fn element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        self.state = State::Rest;
        value.serialize(&mut self.ser)
    }

    #[inline]
    fn end_array(mut self) -> Result<()> {
        self.ser.writer.end_array_of(self.state == State::Empty)?;
        self.finish();
        Ok(())
    }

    #[inline]
    fn end_object(mut self) -> Result<()> {
        self.ser.writer.end_object_of(self.state == State::Empty)?;
        self.finish();
        Ok(())
    }

    #[inline]
    fn finish(self) {
        *self.parent = self.ser.writer.position();
    }
}

impl<F: JsonFormat> serde::ser::SerializeSeq for Compound<'_, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        self.element(value)
    }

    #[inline]
    fn end(self) -> Result<()> {
        self.end_array()
    }
}

impl<F: JsonFormat> serde::ser::SerializeTuple for Compound<'_, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        self.element(value)
    }

    #[inline]
    fn end(self) -> Result<()> {
        self.end_array()
    }
}

impl<F: JsonFormat> serde::ser::SerializeTupleStruct for Compound<'_, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        self.element(value)
    }

    #[inline]
    fn end(self) -> Result<()> {
        self.end_array()
    }
}

impl<F: JsonFormat> serde::ser::SerializeTupleVariant for Compound<'_, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        self.element(value)
    }

    #[inline]
    fn end(mut self) -> Result<()> {
        self.ser.writer.end_array_of(self.state == State::Empty)?;
        self.ser.writer.end_object_of(false)?;
        self.finish();
        Ok(())
    }
}

impl<F: JsonFormat> serde::ser::SerializeMap for Compound<'_, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<()> {
        self.state = State::Rest;
        key.serialize(MapKeySerializer { ser: &mut self.ser })
    }

    #[inline]
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        value.serialize(&mut self.ser)
    }

    #[inline]
    fn end(self) -> Result<()> {
        self.end_object()
    }
}

impl<F: JsonFormat> serde::ser::SerializeStruct for Compound<'_, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_field<T: Serialize + ?Sized>(&mut self, key: &'static str, value: &T) -> Result<()> {
        if self.state == State::Number {
            if key == NUMBER_TOKEN {
                value.serialize(NumberStrEmitter(&mut self.ser))
            } else {
                Err(invalid_number())
            }
        } else {
            self.state = State::Rest;
            self.ser.writer.write_key(key)?;
            value.serialize(&mut self.ser)
        }
    }

    #[inline]
    fn end(self) -> Result<()> {
        if self.state == State::Number {
            self.finish();
            Ok(())
        } else {
            self.end_object()
        }
    }
}

impl<F: JsonFormat> serde::ser::SerializeStructVariant for Compound<'_, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_field<T: Serialize + ?Sized>(&mut self, key: &'static str, value: &T) -> Result<()> {
        self.state = State::Rest;
        self.ser.writer.write_key(key)?;
        value.serialize(&mut self.ser)
    }

    #[inline]
    fn end(mut self) -> Result<()> {
        self.ser.writer.end_object_of(self.state == State::Empty)?;
        self.ser.writer.end_object_of(false)?;
        self.finish();
        Ok(())
    }
}

/// Write every non-ASCII character of `json` as `\uXXXX` escapes, a pair of them for a character
/// outside the basic multilingual plane.
///
/// The only place JSON has such characters is inside its strings, so this is the same as escaping
/// them as each string is written.
fn escape_non_ascii(json: Vec<u8>) -> Result<Vec<u8>> {
    if json.is_ascii() {
        return Ok(json);
    }
    let mut rest = from_utf8(&json).map_err(|e| PythonSerializerError { message: e.to_string() })?;
    let mut escaped = String::with_capacity(json.len() + json.len() / 2);
    while let Some(index) = rest.bytes().position(|byte| !byte.is_ascii()) {
        let (ascii, tail) = rest.split_at(index);
        escaped.push_str(ascii);
        let mut chars = tail.chars();
        if let Some(c) = chars.next() {
            for unit in c.encode_utf16(&mut [0; 2]) {
                // writing to a `String` does not fail
                let _ = write!(escaped, "\\u{unit:04x}");
            }
        }
        rest = chars.as_str();
    }
    escaped.push_str(rest);
    Ok(escaped.into_bytes())
}

fn key_must_be_a_string() -> PythonSerializerError {
    PythonSerializerError {
        message: "Key must be a string".to_string(),
    }
}

fn invalid_number() -> PythonSerializerError {
    PythonSerializerError {
        message: "Invalid Number".to_string(),
    }
}

/// Writes the key of a map: a string, or an integer in quotes.
struct MapKeySerializer<'a, 'b, F> {
    ser: &'a mut PythonSerializer<'b, F>,
}

impl<F: JsonFormat> Serializer for MapKeySerializer<'_, '_, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    type SerializeSeq = Impossible<(), PythonSerializerError>;
    type SerializeTuple = Impossible<(), PythonSerializerError>;
    type SerializeTupleStruct = Impossible<(), PythonSerializerError>;
    type SerializeTupleVariant = Impossible<(), PythonSerializerError>;
    type SerializeMap = Impossible<(), PythonSerializerError>;
    type SerializeStruct = Impossible<(), PythonSerializerError>;
    type SerializeStructVariant = Impossible<(), PythonSerializerError>;

    #[inline]
    fn serialize_str(self, value: &str) -> Result<()> {
        self.ser.writer.write_key(value)?;
        Ok(())
    }

    #[inline]
    fn serialize_unit_variant(self, _name: &'static str, _variant_index: u32, variant: &'static str) -> Result<()> {
        self.ser.writer.write_key(variant)?;
        Ok(())
    }

    #[inline]
    fn serialize_newtype_struct<T: Serialize + ?Sized>(self, _name: &'static str, value: &T) -> Result<()> {
        value.serialize(self)
    }

    fn serialize_bool(self, _value: bool) -> Result<()> {
        Err(key_must_be_a_string())
    }

    fn serialize_i8(self, value: i8) -> Result<()> {
        self.ser.writer.write_key_i64(value.into())?;
        Ok(())
    }

    fn serialize_i16(self, value: i16) -> Result<()> {
        self.ser.writer.write_key_i64(value.into())?;
        Ok(())
    }

    fn serialize_i32(self, value: i32) -> Result<()> {
        self.ser.writer.write_key_i64(value.into())?;
        Ok(())
    }

    fn serialize_i64(self, value: i64) -> Result<()> {
        self.ser.writer.write_key_i64(value)?;
        Ok(())
    }

    fn serialize_i128(self, value: i128) -> Result<()> {
        self.ser.writer.write_key(&value.to_string())?;
        Ok(())
    }

    fn serialize_u8(self, value: u8) -> Result<()> {
        self.ser.writer.write_key_u64(value.into())?;
        Ok(())
    }

    fn serialize_u16(self, value: u16) -> Result<()> {
        self.ser.writer.write_key_u64(value.into())?;
        Ok(())
    }

    fn serialize_u32(self, value: u32) -> Result<()> {
        self.ser.writer.write_key_u64(value.into())?;
        Ok(())
    }

    fn serialize_u64(self, value: u64) -> Result<()> {
        self.ser.writer.write_key_u64(value)?;
        Ok(())
    }

    fn serialize_u128(self, value: u128) -> Result<()> {
        self.ser.writer.write_key(&value.to_string())?;
        Ok(())
    }

    fn serialize_f32(self, _value: f32) -> Result<()> {
        Err(key_must_be_a_string())
    }

    fn serialize_f64(self, _value: f64) -> Result<()> {
        Err(key_must_be_a_string())
    }

    fn serialize_char(self, value: char) -> Result<()> {
        self.ser.writer.write_key(value.encode_utf8(&mut [0; 4]))?;
        Ok(())
    }

    fn serialize_bytes(self, _value: &[u8]) -> Result<()> {
        Err(key_must_be_a_string())
    }

    fn serialize_unit(self) -> Result<()> {
        Err(key_must_be_a_string())
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<()> {
        Err(key_must_be_a_string())
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _value: &T,
    ) -> Result<()> {
        Err(key_must_be_a_string())
    }

    fn serialize_none(self) -> Result<()> {
        Err(key_must_be_a_string())
    }

    fn serialize_some<T: Serialize + ?Sized>(self, _value: &T) -> Result<()> {
        Err(key_must_be_a_string())
    }

    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq> {
        Err(key_must_be_a_string())
    }

    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple> {
        Err(key_must_be_a_string())
    }

    fn serialize_tuple_struct(self, _name: &'static str, _len: usize) -> Result<Self::SerializeTupleStruct> {
        Err(key_must_be_a_string())
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant> {
        Err(key_must_be_a_string())
    }

    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap> {
        Err(key_must_be_a_string())
    }

    fn serialize_struct(self, _name: &'static str, _len: usize) -> Result<Self::SerializeStruct> {
        Err(key_must_be_a_string())
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant> {
        Err(key_must_be_a_string())
    }
}

/// Writes the string a [`RawNumber`] holds as a number.
struct NumberStrEmitter<'a, 'b, F>(&'a mut PythonSerializer<'b, F>);

impl<F: JsonFormat> Serializer for NumberStrEmitter<'_, '_, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    type SerializeSeq = Impossible<(), PythonSerializerError>;
    type SerializeTuple = Impossible<(), PythonSerializerError>;
    type SerializeTupleStruct = Impossible<(), PythonSerializerError>;
    type SerializeTupleVariant = Impossible<(), PythonSerializerError>;
    type SerializeMap = Impossible<(), PythonSerializerError>;
    type SerializeStruct = Impossible<(), PythonSerializerError>;
    type SerializeStructVariant = Impossible<(), PythonSerializerError>;

    fn serialize_str(self, value: &str) -> Result<()> {
        self.0.writer.write_raw(value)?;
        Ok(())
    }

    fn serialize_bool(self, _v: bool) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_i8(self, _v: i8) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_i16(self, _v: i16) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_i32(self, _v: i32) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_i64(self, _v: i64) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_i128(self, _v: i128) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_u8(self, _v: u8) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_u16(self, _v: u16) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_u32(self, _v: u32) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_u64(self, _v: u64) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_u128(self, _v: u128) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_f32(self, _v: f32) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_f64(self, _v: f64) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_char(self, _v: char) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_bytes(self, _value: &[u8]) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_none(self) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_some<T>(self, _value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        Err(invalid_number())
    }

    fn serialize_unit(self) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_unit_variant(self, _name: &'static str, _variant_index: u32, _variant: &'static str) -> Result<()> {
        Err(invalid_number())
    }

    fn serialize_newtype_struct<T>(self, _name: &'static str, _value: &T) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        Err(invalid_number())
    }

    fn serialize_newtype_variant<T>(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _value: &T,
    ) -> Result<()>
    where
        T: ?Sized + Serialize,
    {
        Err(invalid_number())
    }

    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq> {
        Err(invalid_number())
    }

    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple> {
        Err(invalid_number())
    }

    fn serialize_tuple_struct(self, _name: &'static str, _len: usize) -> Result<Self::SerializeTupleStruct> {
        Err(invalid_number())
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant> {
        Err(invalid_number())
    }

    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap> {
        Err(invalid_number())
    }

    fn serialize_struct(self, _name: &'static str, _len: usize) -> Result<Self::SerializeStruct> {
        Err(invalid_number())
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant> {
        Err(invalid_number())
    }
}
