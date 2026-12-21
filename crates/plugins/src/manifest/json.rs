//! A JSON tree that refuses a key given twice in one object.
//!
//! `serde_json::Value` keeps the last of two equal keys, so two readers of
//! one signed manifest could disagree on what it says. This tree is built
//! by its own visitor, which refuses the second key instead. It keeps the
//! kind of each number (unsigned, negative or fractional), so a field that
//! needs a whole number can refuse `1.0` and `-1`.

use std::collections::BTreeSet;
use std::fmt;

use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};

/// One JSON value. The manifest reader looks only at the kind of some
/// values, so their contents are read by the tests alone.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(super) enum Json {
    Null,
    Bool(bool),
    /// A whole number from 0 to `u64::MAX`.
    Unsigned(u64),
    /// A negative whole number.
    Negative(i64),
    /// A number with a fraction or an exponent, or one too large for 64
    /// bits.
    Float(f64),
    String(String),
    Array(Vec<Json>),
    /// Keys in the order they were written, each once.
    Object(Vec<(String, Json)>),
}

/// Why bytes are not one JSON value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum JsonError {
    /// Not UTF-8, not JSON, nested too deep, or followed by more than
    /// white space.
    Syntax { line: usize, column: usize },
    /// An object holds the same key twice.
    DuplicateKey { line: usize, column: usize },
}

/// Read one JSON value from `bytes`. A byte order mark is refused, as
/// JSON forbids it.
pub(super) fn parse(bytes: &[u8]) -> Result<Json, JsonError> {
    serde_json::from_slice(bytes).map_err(|error| {
        let (line, column) = (error.line(), error.column());
        // `Json` accepts any value, so the only data error its visitor
        // raises is the duplicate key.
        if error.classify() == serde_json::error::Category::Data {
            JsonError::DuplicateKey { line, column }
        } else {
            JsonError::Syntax { line, column }
        }
    })
}

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(JsonVisitor)
    }
}

struct JsonVisitor;

impl<'de> Visitor<'de> for JsonVisitor {
    type Value = Json;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Json, E> {
        Ok(Json::Null)
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Json, E> {
        Ok(Json::Bool(value))
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Json, E> {
        Ok(Json::Unsigned(value))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Json, E> {
        Ok(u64::try_from(value).map_or(Json::Negative(value), Json::Unsigned))
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Json, E> {
        Ok(Json::Float(value))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Json, E> {
        Ok(Json::String(value.to_owned()))
    }

    fn visit_string<E: de::Error>(self, value: String) -> Result<Json, E> {
        Ok(Json::String(value))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Json, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element()? {
            items.push(item);
        }
        Ok(Json::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Json, A::Error> {
        let mut seen = BTreeSet::new();
        let mut fields = Vec::new();
        while let Some(key) = map.next_key::<String>()? {
            if !seen.insert(key.clone()) {
                // The message is never shown: `parse` keeps only the
                // category and the position, so the key is not repeated.
                return Err(de::Error::custom("duplicate key"));
            }
            let value = map.next_value()?;
            fields.push((key, value));
        }
        Ok(Json::Object(fields))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_keep_their_kind() {
        let value = parse(br#"{"a": [null, true, 0, 18446744073709551615, -1, 1.0, 1e2, 18446744073709551616, "x"]}"#)
            .unwrap();
        assert_eq!(
            value,
            Json::Object(vec![(
                "a".into(),
                Json::Array(vec![
                    Json::Null,
                    Json::Bool(true),
                    Json::Unsigned(0),
                    Json::Unsigned(u64::MAX),
                    Json::Negative(-1),
                    Json::Float(1.0),
                    Json::Float(100.0),
                    Json::Float(18_446_744_073_709_551_616.0),
                    Json::String("x".into()),
                ])
            )])
        );
    }

    #[test]
    fn a_key_given_twice_is_refused_at_any_depth() {
        assert_eq!(
            parse(br#"{"a": 1, "a": 2}"#),
            Err(JsonError::DuplicateKey {
                line: 1,
                column: 12
            })
        );
        assert!(matches!(
            parse(b"{\"a\": [{\"b\": 1,\n \"b\": 1}]}"),
            Err(JsonError::DuplicateKey { line: 2, .. })
        ));
        // Equal after unescaping is equal.
        assert!(matches!(
            parse(br#"{"a": 1, "\u0061": 2}"#),
            Err(JsonError::DuplicateKey { .. })
        ));
        // Keys differing only in case are different keys.
        assert!(parse(br#"{"a": 1, "A": 2}"#).is_ok());
    }

    #[test]
    fn text_that_is_not_one_json_value_is_refused() {
        let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
        for bytes in [
            &b""[..],
            b"{",
            b"{\"a\": 1",
            b"{} {}",
            b"{}x",
            b"\xef\xbb\xbf{}",
            b"{\"a\": \"\xff\"}",
            b"{\"a\": \"\\ud800\"}",
            b"{'a': 1}",
            b"{\"a\": 1,}",
            b"[1, 2,]",
            b"{\"a\": NaN}",
            deep.as_bytes(),
        ] {
            assert!(
                matches!(parse(bytes), Err(JsonError::Syntax { .. })),
                "{:?}",
                String::from_utf8_lossy(bytes)
            );
        }
        // White space around the value is allowed.
        assert_eq!(parse(b"\n {} \r\n"), Ok(Json::Object(vec![])));
    }
}
