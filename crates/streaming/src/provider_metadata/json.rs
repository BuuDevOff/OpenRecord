//! The little JSON the platform APIs need: writing a string, and reading
//! a reply into a tree. This crate has no JSON library and may not add
//! one; the reader is bounded in size and depth, and a reply it cannot
//! read is a failure, never a guess.

use std::fmt::Write as _;

/// Largest reply read, in bytes.
pub(super) const MAX_REPLY_BYTES: usize = 1024 * 1024;

/// Deepest nesting read.
const MAX_DEPTH: usize = 32;

/// `value` as a JSON string, quotes included.
pub(super) fn string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A JSON value. Numbers are kept as their text.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Value {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<Value>),
    Object(Vec<(String, Value)>),
}

impl Value {
    /// The member `key` of an object.
    pub(super) fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Self::Object(members) => members
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    /// The text of a string.
    pub(super) fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text),
            _ => None,
        }
    }

    /// The items of an array.
    pub(super) fn as_array(&self) -> Option<&[Value]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }
}

/// Read `bytes` as one JSON value, or `None` when it is not JSON this
/// reader takes (too large, too deep, malformed or not UTF-8).
pub(super) fn parse(bytes: &[u8]) -> Option<Value> {
    if bytes.len() > MAX_REPLY_BYTES {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let mut reader = Reader {
        bytes: text.as_bytes(),
        at: 0,
    };
    let value = reader.value(0)?;
    reader.blank();
    (reader.at == reader.bytes.len()).then_some(value)
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn blank(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> Option<()> {
        self.blank();
        (self.peek()? == byte).then(|| self.at += 1)
    }

    fn word(&mut self, word: &str, value: Value) -> Option<Value> {
        let end = self.at.checked_add(word.len())?;
        (self.bytes.get(self.at..end)? == word.as_bytes()).then(|| {
            self.at = end;
            value
        })
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.blank();
        match self.peek()? {
            b'n' => self.word("null", Value::Null),
            b't' => self.word("true", Value::Bool(true)),
            b'f' => self.word("false", Value::Bool(false)),
            b'"' => self.string().map(Value::String),
            b'[' => self.array(depth),
            b'{' => self.object(depth),
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }

    fn number(&mut self) -> Option<Value> {
        let start = self.at;
        while matches!(
            self.peek(),
            Some(b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
        ) {
            self.at += 1;
        }
        let text = std::str::from_utf8(&self.bytes[start..self.at]).ok()?;
        // The grammar is checked loosely; only a finite number is taken.
        text.parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())?;
        Some(Value::Number(text.to_owned()))
    }

    fn array(&mut self, depth: usize) -> Option<Value> {
        self.eat(b'[')?;
        let mut items = Vec::new();
        if self.eat(b']').is_some() {
            return Some(Value::Array(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            if self.eat(b']').is_some() {
                return Some(Value::Array(items));
            }
            self.eat(b',')?;
        }
    }

    fn object(&mut self, depth: usize) -> Option<Value> {
        self.eat(b'{')?;
        let mut members = Vec::new();
        if self.eat(b'}').is_some() {
            return Some(Value::Object(members));
        }
        loop {
            self.blank();
            let key = self.string()?;
            self.eat(b':')?;
            members.push((key, self.value(depth + 1)?));
            if self.eat(b'}').is_some() {
                return Some(Value::Object(members));
            }
            self.eat(b',')?;
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let end = self.at.checked_add(4)?;
        let digits = std::str::from_utf8(self.bytes.get(self.at..end)?).ok()?;
        let value = u32::from_str_radix(digits, 16).ok()?;
        self.at = end;
        Some(value)
    }

    fn string(&mut self) -> Option<String> {
        if self.peek()? != b'"' {
            return None;
        }
        self.at += 1;
        let mut out = String::new();
        loop {
            let start = self.at;
            while let Some(byte) = self.peek() {
                if byte == b'"' || byte == b'\\' || byte < 0x20 {
                    break;
                }
                self.at += 1;
            }
            // The input is UTF-8 and the stops are ASCII, so the run is
            // whole characters.
            out.push_str(std::str::from_utf8(&self.bytes[start..self.at]).ok()?);
            match self.peek()? {
                b'"' => {
                    self.at += 1;
                    return Some(out);
                }
                b'\\' => {
                    self.at += 1;
                    let escape = self.peek()?;
                    self.at += 1;
                    match escape {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{08}'),
                        b'f' => out.push('\u{0C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => out.push(self.escaped_char()?),
                        _ => return None,
                    }
                }
                // A raw control character.
                _ => return None,
            }
        }
    }

    /// The character of a `\u` escape whose `u` was read, with the low
    /// half of a surrogate pair.
    fn escaped_char(&mut self) -> Option<char> {
        let high = self.hex4()?;
        if (0xD800..0xDC00).contains(&high) {
            if self.bytes.get(self.at..self.at + 2)? != b"\\u" {
                return None;
            }
            self.at += 2;
            let low = self.hex4()?;
            if !(0xDC00..0xE000).contains(&low) {
                return None;
            }
            char::from_u32(0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00))
        } else {
            char::from_u32(high)
        }
    }
}

#[cfg(test)]
mod fuzz_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_are_escaped() {
        assert_eq!(string("plain"), "\"plain\"");
        assert_eq!(string("a \"b\" \\ c"), "\"a \\\"b\\\" \\\\ c\"");
        assert_eq!(
            string("\n\r\t\u{08}\u{0C}\u{01}\u{1F}"),
            "\"\\n\\r\\t\\b\\f\\u0001\\u001f\""
        );
        // Other characters go through as UTF-8.
        assert_eq!(string("配信 🎮 é"), "\"配信 🎮 é\"");
    }

    #[test]
    fn every_written_string_reads_back() {
        for text in [
            "",
            "a \"b\" \\ c",
            "\u{01}\u{7F}\n",
            "配信 🎮 é",
            "</script>",
        ] {
            assert_eq!(
                parse(string(text).as_bytes()),
                Some(Value::String(text.to_owned())),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_reply_reads_into_a_tree() {
        let reply = br#" {"items": [ {"id": "abc", "n": -1.5e3, "ok": true, "none": null,
            "snippet": {"tags": ["x", "y\u00e9"], "emoji": "\ud83c\udfae"}} ], "empty": {} } "#;
        let value = parse(reply).unwrap();
        let item = &value.get("items").unwrap().as_array().unwrap()[0];
        assert_eq!(item.get("id").and_then(Value::as_str), Some("abc"));
        assert_eq!(item.get("n"), Some(&Value::Number("-1.5e3".into())));
        assert_eq!(item.get("ok"), Some(&Value::Bool(true)));
        assert_eq!(item.get("none"), Some(&Value::Null));
        let snippet = item.get("snippet").unwrap();
        assert_eq!(
            snippet.get("tags"),
            Some(&Value::Array(vec![
                Value::String("x".into()),
                Value::String("yé".into())
            ]))
        );
        assert_eq!(snippet.get("emoji").and_then(Value::as_str), Some("🎮"));
        assert_eq!(value.get("empty"), Some(&Value::Object(Vec::new())));
    }

    #[test]
    fn what_is_not_json_is_refused() {
        let deep = format!("{}{}", "[".repeat(MAX_DEPTH + 2), "]".repeat(MAX_DEPTH + 2));
        let large = vec![b' '; MAX_REPLY_BYTES + 1];
        for bytes in [
            &b""[..],
            b"{",
            b"{\"a\" 1}",
            b"{\"a\":1,}",
            b"[1 2]",
            b"\"unterminated",
            b"\"raw\ncontrol\"",
            b"\"bad \\x escape\"",
            b"\"lone \\ud83c half\"",
            b"nul",
            b"1 2",
            b"NaN",
            b"\xff\xfe",
            deep.as_bytes(),
            &large,
        ] {
            assert_eq!(parse(bytes), None, "{}", String::from_utf8_lossy(bytes));
        }
    }
}
