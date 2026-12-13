//! AMF0, the value encoding of RTMP commands and metadata.
//!
//! Type markers and layouts follow FFmpeg's `libavformat/flv.h` (the AMF
//! data type enum) and the AMF0 writers of `libavformat/rtmppkt.c`:
//! numbers are big-endian IEEE 754 doubles, strings carry a 16-bit
//! (long strings: 32-bit) big-endian length, object properties are a
//! 16-bit name length plus name plus value, and objects and ECMA arrays
//! end with `00 00 09`.
//!
//! Decoded strings may echo what the server received, stream names
//! included, so [`Value`]'s `Debug` output never shows them.

use std::fmt;

pub(crate) const NUMBER: u8 = 0x00;
pub(crate) const BOOLEAN: u8 = 0x01;
pub(crate) const STRING: u8 = 0x02;
pub(crate) const OBJECT: u8 = 0x03;
pub(crate) const NULL: u8 = 0x05;
pub(crate) const UNDEFINED: u8 = 0x06;
pub(crate) const ECMA_ARRAY: u8 = 0x08;
pub(crate) const OBJECT_END: u8 = 0x09;
pub(crate) const STRICT_ARRAY: u8 = 0x0A;
pub(crate) const DATE: u8 = 0x0B;
pub(crate) const LONG_STRING: u8 = 0x0C;
pub(crate) const UNSUPPORTED: u8 = 0x0D;

/// Deepest nesting of objects and arrays the decoder accepts.
const MAX_DEPTH: usize = 16;

// ---------------------------------------------------------------------------
// Encoder
// ---------------------------------------------------------------------------

pub(crate) fn write_number(out: &mut Vec<u8>, value: f64) {
    out.push(NUMBER);
    out.extend_from_slice(&value.to_be_bytes());
}

pub(crate) fn write_bool(out: &mut Vec<u8>, value: bool) {
    out.push(BOOLEAN);
    out.push(u8::from(value));
}

/// A string, as a long string when it does not fit a 16-bit length.
pub(crate) fn write_string(out: &mut Vec<u8>, value: &str) {
    if let Ok(len) = u16::try_from(value.len()) {
        out.push(STRING);
        out.extend_from_slice(&len.to_be_bytes());
    } else {
        // Command strings are bounded far below 4 GiB by the URL and key
        // limits; saturating keeps the encoder total.
        let len = u32::try_from(value.len()).unwrap_or(u32::MAX);
        out.push(LONG_STRING);
        out.extend_from_slice(&len.to_be_bytes());
    }
    out.extend_from_slice(value.as_bytes());
}

pub(crate) fn write_null(out: &mut Vec<u8>) {
    out.push(NULL);
}

pub(crate) fn write_object_start(out: &mut Vec<u8>) {
    out.push(OBJECT);
}

/// The name of an object or ECMA array property. Names are short
/// constants; a name longer than 65535 bytes is truncated.
pub(crate) fn write_property_name(out: &mut Vec<u8>, name: &str) {
    let len = u16::try_from(name.len()).unwrap_or(u16::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&name.as_bytes()[..usize::from(len)]);
}

/// The end of an object or an ECMA array: an empty name and the end
/// marker.
pub(crate) fn write_object_end(out: &mut Vec<u8>) {
    out.extend_from_slice(&[0x00, 0x00, OBJECT_END]);
}

/// Start an ECMA array of `count` properties; end it with
/// [`write_object_end`].
pub(crate) fn write_ecma_array_start(out: &mut Vec<u8>, count: u32) {
    out.push(ECMA_ARRAY);
    out.extend_from_slice(&count.to_be_bytes());
}

/// Start a strict array of `count` values, which follow without an end
/// marker.
pub(crate) fn write_strict_array_start(out: &mut Vec<u8>, count: u32) {
    out.push(STRICT_ARRAY);
    out.extend_from_slice(&count.to_be_bytes());
}

// ---------------------------------------------------------------------------
// Decoder
// ---------------------------------------------------------------------------

/// A decoded AMF0 value.
#[derive(Clone, PartialEq)]
pub(crate) enum Value {
    Number(f64),
    Boolean(bool),
    String(String),
    Object(Vec<(String, Value)>),
    Null,
    Undefined,
    EcmaArray(Vec<(String, Value)>),
    StrictArray(Vec<Value>),
    /// Milliseconds since the Unix epoch; the time zone is skipped.
    Date(f64),
}

impl Value {
    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    pub(crate) fn as_number(&self) -> Option<f64> {
        match self {
            Self::Number(value) => Some(*value),
            _ => None,
        }
    }

    /// The property `name` of an object or ECMA array.
    pub(crate) fn property(&self, name: &str) -> Option<&Value> {
        match self {
            Self::Object(properties) | Self::EcmaArray(properties) => properties
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value),
            _ => None,
        }
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(value) => write!(f, "Number({value})"),
            Self::Boolean(value) => write!(f, "Boolean({value})"),
            Self::String(value) => write!(f, "String(<{} bytes>)", value.len()),
            Self::Object(properties) => write!(f, "Object(<{} properties>)", properties.len()),
            Self::Null => f.write_str("Null"),
            Self::Undefined => f.write_str("Undefined"),
            Self::EcmaArray(properties) => {
                write!(f, "EcmaArray(<{} properties>)", properties.len())
            }
            Self::StrictArray(values) => f.debug_tuple("StrictArray").field(values).finish(),
            Self::Date(value) => write!(f, "Date({value})"),
        }
    }
}

/// Why AMF0 data could not be decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AmfError {
    /// The data ends inside a value.
    Truncated,
    /// A type marker this decoder does not handle (references,
    /// XML documents, typed objects, AMF3 switches).
    UnsupportedType(u8),
    /// Objects or arrays nested deeper than [`MAX_DEPTH`].
    TooDeep,
}

/// Reads AMF0 values one after the other.
pub(crate) struct Decoder<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Decoder<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.pos >= self.data.len()
    }

    /// Decode every remaining value.
    #[cfg(test)]
    pub(crate) fn read_all(mut self) -> Result<Vec<Value>, AmfError> {
        let mut values = Vec::new();
        while !self.is_empty() {
            values.push(self.read_value()?);
        }
        Ok(values)
    }

    pub(crate) fn read_value(&mut self) -> Result<Value, AmfError> {
        self.value(0)
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], AmfError> {
        let end = self.pos.checked_add(len).ok_or(AmfError::Truncated)?;
        let slice = self.data.get(self.pos..end).ok_or(AmfError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, AmfError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, AmfError> {
        let bytes = self.take(2)?;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self) -> Result<u32, AmfError> {
        let bytes = self.take(4)?;
        Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn f64(&mut self) -> Result<f64, AmfError> {
        let bytes = self.take(8)?;
        let mut array = [0; 8];
        array.copy_from_slice(bytes);
        Ok(f64::from_be_bytes(array))
    }

    fn utf8(&mut self, len: usize) -> Result<String, AmfError> {
        Ok(String::from_utf8_lossy(self.take(len)?).into_owned())
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn value(&mut self, depth: usize) -> Result<Value, AmfError> {
        if depth > MAX_DEPTH {
            return Err(AmfError::TooDeep);
        }
        let marker = self.u8()?;
        Ok(match marker {
            NUMBER => Value::Number(self.f64()?),
            BOOLEAN => Value::Boolean(self.u8()? != 0),
            STRING => {
                let len = usize::from(self.u16()?);
                Value::String(self.utf8(len)?)
            }
            LONG_STRING => {
                let len = usize::try_from(self.u32()?).map_err(|_| AmfError::Truncated)?;
                Value::String(self.utf8(len)?)
            }
            OBJECT => Value::Object(self.properties(depth, None)?),
            NULL => Value::Null,
            UNDEFINED | UNSUPPORTED => Value::Undefined,
            ECMA_ARRAY => {
                let count = self.u32()?;
                Value::EcmaArray(self.properties(depth, Some(count))?)
            }
            STRICT_ARRAY => {
                let count = usize::try_from(self.u32()?).map_err(|_| AmfError::Truncated)?;
                // Every value takes at least one byte: never reserve more
                // than the data can hold.
                let mut values = Vec::with_capacity(count.min(self.remaining()));
                for _ in 0..count {
                    values.push(self.value(depth + 1)?);
                }
                Value::StrictArray(values)
            }
            DATE => {
                let millis = self.f64()?;
                self.take(2)?;
                Value::Date(millis)
            }
            other => return Err(AmfError::UnsupportedType(other)),
        })
    }

    /// Properties up to the `00 00 09` end. An ECMA array that declared
    /// `count` properties may also end with the data once all of them
    /// were read.
    fn properties(
        &mut self,
        depth: usize,
        count: Option<u32>,
    ) -> Result<Vec<(String, Value)>, AmfError> {
        let mut properties = Vec::new();
        loop {
            if self.is_empty()
                && count.is_some_and(|count| {
                    u32::try_from(properties.len()).is_ok_and(|read| read >= count)
                })
            {
                return Ok(properties);
            }
            let len = usize::from(self.u16()?);
            if len == 0 {
                if self.u8()? == OBJECT_END {
                    return Ok(properties);
                }
                return Err(AmfError::Truncated);
            }
            let name = self.utf8(len)?;
            let value = self.value(depth + 1)?;
            properties.push((name, value));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_big_endian_doubles() {
        let mut out = Vec::new();
        write_number(&mut out, 1.0);
        assert_eq!(out, [0x00, 0x3F, 0xF0, 0, 0, 0, 0, 0, 0]);
        out.clear();
        write_number(&mut out, 4.0);
        assert_eq!(out, [0x00, 0x40, 0x10, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn strings_booleans_and_null_have_their_markers() {
        let mut out = Vec::new();
        write_string(&mut out, "connect");
        write_bool(&mut out, true);
        write_bool(&mut out, false);
        write_null(&mut out);
        assert_eq!(
            out,
            [
                0x02, 0x00, 0x07, b'c', b'o', b'n', b'n', b'e', b'c', b't', //
                0x01, 0x01, 0x01, 0x00, 0x05
            ]
        );
    }

    #[test]
    fn long_strings_switch_to_a_32_bit_length() {
        let text = "x".repeat(70_000);
        let mut out = Vec::new();
        write_string(&mut out, &text);
        assert_eq!(&out[..5], &[0x0C, 0x00, 0x01, 0x11, 0x70]);
        assert_eq!(out.len(), 5 + 70_000);
        let decoded = Decoder::new(&out).read_value().unwrap();
        assert_eq!(decoded.as_str().map(str::len), Some(70_000));
    }

    #[test]
    fn objects_end_with_00_00_09() {
        let mut out = Vec::new();
        write_object_start(&mut out);
        write_property_name(&mut out, "app");
        write_string(&mut out, "live");
        write_object_end(&mut out);
        assert_eq!(
            out,
            [
                0x03, 0x00, 0x03, b'a', b'p', b'p', 0x02, 0x00, 0x04, b'l', b'i', b'v', b'e', 0x00,
                0x00, 0x09
            ]
        );
    }

    #[test]
    fn arrays_carry_their_counts() {
        let mut out = Vec::new();
        write_ecma_array_start(&mut out, 2);
        write_strict_array_start(&mut out, 1);
        assert_eq!(out, [0x08, 0, 0, 0, 2, 0x0A, 0, 0, 0, 1]);
    }

    /// A `connect` command as FFmpeg's `gen_connect` lays it out, written
    /// byte by byte from the AMF0 rules above.
    #[test]
    fn a_connect_command_decodes_from_hand_written_bytes() {
        let mut bytes = vec![0x02, 0x00, 0x07];
        bytes.extend_from_slice(b"connect");
        bytes.extend_from_slice(&[0x00, 0x3F, 0xF0, 0, 0, 0, 0, 0, 0]);
        bytes.extend_from_slice(&[0x03, 0x00, 0x03]);
        bytes.extend_from_slice(b"app");
        bytes.extend_from_slice(&[0x02, 0x00, 0x04]);
        bytes.extend_from_slice(b"live");
        bytes.extend_from_slice(&[0x00, 0x04]);
        bytes.extend_from_slice(b"type");
        bytes.extend_from_slice(&[0x02, 0x00, 0x0A]);
        bytes.extend_from_slice(b"nonprivate");
        bytes.extend_from_slice(&[0x00, 0x00, 0x09]);

        let values = Decoder::new(&bytes).read_all().unwrap();
        assert_eq!(values.len(), 3);
        assert_eq!(values[0].as_str(), Some("connect"));
        assert_eq!(values[1].as_number(), Some(1.0));
        assert_eq!(
            values[2].property("app").and_then(Value::as_str),
            Some("live")
        );
        assert_eq!(
            values[2].property("type").and_then(Value::as_str),
            Some("nonprivate")
        );

        let mut encoded = Vec::new();
        write_string(&mut encoded, "connect");
        write_number(&mut encoded, 1.0);
        write_object_start(&mut encoded);
        write_property_name(&mut encoded, "app");
        write_string(&mut encoded, "live");
        write_property_name(&mut encoded, "type");
        write_string(&mut encoded, "nonprivate");
        write_object_end(&mut encoded);
        assert_eq!(encoded, bytes);
    }

    #[test]
    fn every_supported_type_decodes() {
        let mut bytes = vec![0x08, 0, 0, 0, 1, 0x00, 0x01, b'n'];
        bytes.extend_from_slice(&[0x0A, 0, 0, 0, 2, 0x05, 0x06]);
        bytes.extend_from_slice(&[0x00, 0x00, 0x09]);
        bytes.extend_from_slice(&[0x0B, 0x40, 0x10, 0, 0, 0, 0, 0, 0, 0xFF, 0xC4]);
        bytes.push(0x0D);
        let values = Decoder::new(&bytes).read_all().unwrap();
        assert_eq!(
            values,
            vec![
                Value::EcmaArray(vec![(
                    "n".into(),
                    Value::StrictArray(vec![Value::Null, Value::Undefined])
                )]),
                Value::Date(4.0),
                Value::Undefined,
            ]
        );
    }

    #[test]
    fn an_ecma_array_may_end_with_the_data() {
        let bytes = [0x08, 0, 0, 0, 1, 0x00, 0x01, b'a', 0x01, 0x01];
        let value = Decoder::new(&bytes).read_value().unwrap();
        assert_eq!(value.property("a"), Some(&Value::Boolean(true)));
    }

    #[test]
    fn malformed_data_is_rejected() {
        assert_eq!(
            Decoder::new(&[0x00, 0x3F]).read_value(),
            Err(AmfError::Truncated)
        );
        assert_eq!(
            Decoder::new(&[0x02, 0x00, 0x05, b'a']).read_value(),
            Err(AmfError::Truncated)
        );
        assert_eq!(
            Decoder::new(&[0x07, 0x00, 0x01]).read_value(),
            Err(AmfError::UnsupportedType(0x07))
        );
        assert_eq!(
            Decoder::new(&[0x03, 0x00, 0x00, 0x05]).read_value(),
            Err(AmfError::Truncated)
        );
        // A strict array claiming four billion values fails without
        // reserving memory for them.
        assert_eq!(
            Decoder::new(&[0x0A, 0xFF, 0xFF, 0xFF, 0xFF, 0x05]).read_value(),
            Err(AmfError::Truncated)
        );
        let mut deep = [0x0A, 0, 0, 0, 1].repeat(MAX_DEPTH + 2);
        deep.push(0x05);
        assert_eq!(Decoder::new(&deep).read_value(), Err(AmfError::TooDeep));
    }

    #[test]
    fn debug_never_shows_string_contents() {
        let value = Value::Object(vec![(
            "description".into(),
            Value::String("live_secret_key".into()),
        )]);
        assert!(!format!("{value:?}").contains("live_secret_key"));
        let text = Value::String("live_secret_key".into());
        assert_eq!(format!("{text:?}"), "String(<15 bytes>)");
    }
}
