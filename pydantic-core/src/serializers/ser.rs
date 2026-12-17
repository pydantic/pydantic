use std::fmt::Write as _;
use std::str::from_utf8;

use jiter::{CompactFormat, JsonFormat, JsonWriter, PrettyFormat};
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
/// - `capacity`: the size to allocate for the JSON up front
pub fn to_json_vec<T: Serialize + ?Sized>(
    value: &T,
    indent: Option<usize>,
    ensure_ascii: bool,
    capacity: usize,
) -> Result<Vec<u8>> {
    // `JsonWriter` makes the buffer at least this long before it writes, a smaller allocation
    // would be made again
    let mut json = Vec::new();
    json.try_reserve(capacity.max(MIN_CAPACITY))?;
    match indent {
        Some(indent) => {
            let mut ser = PythonSerializer::pretty(&mut json, indent);
            let result = value.serialize(&mut ser);
            ser.finish();
            result?;
        }
        None => {
            let mut ser = PythonSerializer::new(&mut json);
            let result = value.serialize(&mut ser);
            ser.finish();
            result?;
        }
    }
    if ensure_ascii { escape_non_ascii(json) } else { Ok(json) }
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

const MIN_CAPACITY: usize = 1024;

/// A `serde` serializer which writes JSON with a [`JsonWriter`].
///
/// It differs from the serializer `jiter` has for a `JsonWriter` in that `NaN` and the infinities
/// are written as `NaN`, `Infinity` and `-Infinity`, a [`RawNumber`] is written as it is, and the
/// error is a [`PythonSerializerError`].
pub struct PythonSerializer<'a, F = CompactFormat> {
    writer: JsonWriter<'a, F>,
}

impl<'a> PythonSerializer<'a> {
    /// Create a serializer which appends compact JSON to `buf`.
    pub fn new(buf: &'a mut Vec<u8>) -> Self {
        Self {
            writer: JsonWriter::new(buf),
        }
    }
}

impl<'a> PythonSerializer<'a, PrettyFormat> {
    /// Create a serializer which appends JSON indented by `indent` spaces to `buf`.
    pub fn pretty(buf: &'a mut Vec<u8>, indent: usize) -> Self {
        Self {
            writer: JsonWriter::pretty(buf, indent),
        }
    }
}

impl<F: JsonFormat> PythonSerializer<'_, F> {
    /// Leave the buffer holding the JSON written, this has to be called once the value is serialized.
    pub fn finish(self) {
        self.writer.finish();
    }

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
}

impl<'a, 'b, F: JsonFormat> Serializer for &'a mut PythonSerializer<'b, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    type SerializeSeq = Compound<'a, 'b, F>;
    type SerializeTuple = Compound<'a, 'b, F>;
    type SerializeTupleStruct = Compound<'a, 'b, F>;
    type SerializeTupleVariant = Compound<'a, 'b, F>;
    type SerializeMap = Compound<'a, 'b, F>;
    type SerializeStruct = Compound<'a, 'b, F>;
    type SerializeStructVariant = Compound<'a, 'b, F>;

    #[inline]
    fn serialize_bool(self, value: bool) -> Result<()> {
        self.writer.write_bool(value)?;
        Ok(())
    }

    #[inline]
    fn serialize_i8(self, value: i8) -> Result<()> {
        self.writer.write_i64(value.into())?;
        Ok(())
    }

    #[inline]
    fn serialize_i16(self, value: i16) -> Result<()> {
        self.writer.write_i64(value.into())?;
        Ok(())
    }

    #[inline]
    fn serialize_i32(self, value: i32) -> Result<()> {
        self.writer.write_i64(value.into())?;
        Ok(())
    }

    #[inline]
    fn serialize_i64(self, value: i64) -> Result<()> {
        self.writer.write_i64(value)?;
        Ok(())
    }

    #[inline]
    fn serialize_u8(self, value: u8) -> Result<()> {
        self.writer.write_u64(value.into())?;
        Ok(())
    }

    #[inline]
    fn serialize_u16(self, value: u16) -> Result<()> {
        self.writer.write_u64(value.into())?;
        Ok(())
    }

    #[inline]
    fn serialize_u32(self, value: u32) -> Result<()> {
        self.writer.write_u64(value.into())?;
        Ok(())
    }

    #[inline]
    fn serialize_u64(self, value: u64) -> Result<()> {
        self.writer.write_u64(value)?;
        Ok(())
    }

    fn serialize_u128(self, value: u128) -> Result<()> {
        self.writer.write_u128(value)?;
        Ok(())
    }

    #[inline]
    fn serialize_f32(self, value: f32) -> Result<()> {
        if value.is_finite() {
            self.writer.write_f32(value)?;
        } else {
            self.write_non_finite(value.is_nan(), value.is_sign_negative())?;
        }
        Ok(())
    }

    #[inline]
    fn serialize_f64(self, value: f64) -> Result<()> {
        if value.is_finite() {
            self.writer.write_f64(value)?;
        } else {
            self.write_non_finite(value.is_nan(), value.is_sign_negative())?;
        }
        Ok(())
    }

    #[inline]
    fn serialize_char(self, value: char) -> Result<()> {
        self.writer.write_str(value.encode_utf8(&mut [0; 4]))?;
        Ok(())
    }

    #[inline]
    fn serialize_str(self, value: &str) -> Result<()> {
        self.writer.write_str(value)?;
        Ok(())
    }

    fn serialize_bytes(self, value: &[u8]) -> Result<()> {
        self.writer.start_array()?;
        for byte in value {
            self.writer.write_u64((*byte).into())?;
        }
        self.writer.end_array()?;
        Ok(())
    }

    #[inline]
    fn serialize_none(self) -> Result<()> {
        self.writer.write_null()?;
        Ok(())
    }

    #[inline]
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<()> {
        value.serialize(self)
    }

    #[inline]
    fn serialize_unit(self) -> Result<()> {
        self.writer.write_null()?;
        Ok(())
    }

    #[inline]
    fn serialize_unit_struct(self, _name: &'static str) -> Result<()> {
        self.writer.write_null()?;
        Ok(())
    }

    #[inline]
    fn serialize_unit_variant(self, _name: &'static str, _variant_index: u32, variant: &'static str) -> Result<()> {
        self.writer.write_str(variant)?;
        Ok(())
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
        self.writer.end_object_of(false)?;
        Ok(())
    }

    #[inline]
    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq> {
        self.writer.start_array()?;
        Ok(Compound::Container { ser: self, empty: true })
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
        len: usize,
    ) -> Result<Self::SerializeTupleVariant> {
        self.writer.start_object()?;
        self.writer.write_key(variant)?;
        self.serialize_seq(Some(len))
    }

    #[inline]
    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap> {
        self.writer.start_object()?;
        Ok(Compound::Container { ser: self, empty: true })
    }

    #[inline]
    fn serialize_struct(self, name: &'static str, len: usize) -> Result<Self::SerializeStruct> {
        match name {
            NUMBER_TOKEN => Ok(Compound::Number { ser: self }),
            _ => self.serialize_map(Some(len)),
        }
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStructVariant> {
        self.writer.start_object()?;
        self.writer.write_key(variant)?;
        self.serialize_map(Some(len))
    }
}

pub enum Compound<'a, 'b, F> {
    /// An array or object being written.
    Container {
        ser: &'a mut PythonSerializer<'b, F>,
        /// Whether nothing has been written in it yet.
        empty: bool,
    },
    /// A [`RawNumber`].
    Number { ser: &'a mut PythonSerializer<'b, F> },
}

impl<F: JsonFormat> Compound<'_, '_, F> {
    #[inline]
    fn element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        match self {
            Compound::Container { ser, empty } => {
                *empty = false;
                value.serialize(&mut **ser)
            }
            Compound::Number { .. } => unreachable!(),
        }
    }
}

impl<F: JsonFormat> serde::ser::SerializeSeq for Compound<'_, '_, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        self.element(value)
    }

    #[inline]
    fn end(self) -> Result<()> {
        match self {
            Compound::Container { ser, empty } => {
                ser.writer.end_array_of(empty)?;
                Ok(())
            }
            Compound::Number { .. } => unreachable!(),
        }
    }
}

impl<F: JsonFormat> serde::ser::SerializeTuple for Compound<'_, '_, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        self.element(value)
    }

    #[inline]
    fn end(self) -> Result<()> {
        serde::ser::SerializeSeq::end(self)
    }
}

impl<F: JsonFormat> serde::ser::SerializeTupleStruct for Compound<'_, '_, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        self.element(value)
    }

    #[inline]
    fn end(self) -> Result<()> {
        serde::ser::SerializeSeq::end(self)
    }
}

impl<F: JsonFormat> serde::ser::SerializeTupleVariant for Compound<'_, '_, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        self.element(value)
    }

    #[inline]
    fn end(self) -> Result<()> {
        match self {
            Compound::Container { ser, empty } => {
                ser.writer.end_array_of(empty)?;
                ser.writer.end_object_of(false)?;
                Ok(())
            }
            Compound::Number { .. } => unreachable!(),
        }
    }
}

impl<F: JsonFormat> serde::ser::SerializeMap for Compound<'_, '_, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<()> {
        match self {
            Compound::Container { ser, empty } => {
                *empty = false;
                key.serialize(MapKeySerializer { ser })
            }
            Compound::Number { .. } => unreachable!(),
        }
    }

    #[inline]
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        match self {
            Compound::Container { ser, .. } => value.serialize(&mut **ser),
            Compound::Number { .. } => unreachable!(),
        }
    }

    #[inline]
    fn end(self) -> Result<()> {
        match self {
            Compound::Container { ser, empty } => {
                ser.writer.end_object_of(empty)?;
                Ok(())
            }
            Compound::Number { .. } => unreachable!(),
        }
    }
}

impl<F: JsonFormat> serde::ser::SerializeStruct for Compound<'_, '_, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_field<T: Serialize + ?Sized>(&mut self, key: &'static str, value: &T) -> Result<()> {
        match self {
            Compound::Container { ser, empty } => {
                *empty = false;
                ser.writer.write_key(key)?;
                value.serialize(&mut **ser)
            }
            Compound::Number { ser } => {
                if key == NUMBER_TOKEN {
                    value.serialize(NumberStrEmitter(ser))
                } else {
                    Err(invalid_number())
                }
            }
        }
    }

    #[inline]
    fn end(self) -> Result<()> {
        match self {
            Compound::Container { .. } => serde::ser::SerializeMap::end(self),
            Compound::Number { .. } => Ok(()),
        }
    }
}

impl<F: JsonFormat> serde::ser::SerializeStructVariant for Compound<'_, '_, F> {
    type Ok = ();
    type Error = PythonSerializerError;

    #[inline]
    fn serialize_field<T: Serialize + ?Sized>(&mut self, key: &'static str, value: &T) -> Result<()> {
        match self {
            Compound::Container { .. } => serde::ser::SerializeStruct::serialize_field(self, key, value),
            Compound::Number { .. } => unreachable!(),
        }
    }

    #[inline]
    fn end(self) -> Result<()> {
        match self {
            Compound::Container { ser, empty } => {
                ser.writer.end_object_of(empty)?;
                ser.writer.end_object_of(false)?;
                Ok(())
            }
            Compound::Number { .. } => unreachable!(),
        }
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
