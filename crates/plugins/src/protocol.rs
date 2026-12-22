//! The message protocol between Open Record and a plugin process
//! (ADR-0215).
//!
//! A plugin process talks to the host on its standard input and output.
//! Nothing crosses that boundary but bytes in this format, so no Rust or C
//! ABI ties a plugin to the compiler that built Open Record:
//!
//! - a **frame** is a 4-byte little-endian length `n`, from 1 to
//!   [`MAX_FRAME_BYTES`], then `n` bytes of one UTF-8 JSON object;
//! - the object's `"type"` names the message; a message this version does
//!   not define, a field it does not define, a field given twice, a field
//!   of the wrong type, or a message or call written as an array instead
//!   of an object is refused ([`ProtocolError::Malformed`]);
//! - the host speaks first with [`HostMessage::Hello`]; the plugin answers
//!   [`PluginMessage::Welcome`] with the same [`PROTOCOL_VERSION`], its
//!   identifier and its version, or is stopped.
//!
//! Errors never repeat what a frame holds: serde's messages quote the
//! input, so only the category is kept.
//!
//! Both sides use the same types: [`write_frame`] and [`read_frame`] are
//! the whole plugin-side software kit of protocol 1.

use std::io::{self, Read, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::manifest::path::is_portable;

/// The protocol version this build speaks. A plugin answering another
/// version is stopped at the handshake.
pub const PROTOCOL_VERSION: u32 = 1;

/// Largest frame body, in bytes: 64 KiB (ADR-0064).
pub const MAX_FRAME_BYTES: usize = 64 * 1024;

/// Longest text of a notification or a log line, in characters.
pub const MAX_TEXT_CHARS: usize = 256;

/// Longest storage key, in bytes.
pub const MAX_KEY_BYTES: usize = 64;

/// What the host sends to a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum HostMessage {
    /// The first message: the protocol, the host API and what the plugin
    /// was granted.
    Hello {
        /// [`PROTOCOL_VERSION`].
        protocol: u32,
        /// The host API this build offers, `MAJOR.MINOR.PATCH`.
        host_api: String,
        /// The identifier the host expects the plugin to answer with.
        plugin_id: String,
        /// The capabilities the plugin holds, by their manifest names;
        /// storage is `"storage"`.
        granted: Vec<String>,
    },
    /// A heartbeat the plugin must answer with [`PluginMessage::Pong`]
    /// and the same `seq` before the answer deadline.
    Ping {
        /// Grows by one with each ping.
        seq: u64,
    },
    /// The answer to the plugin's request `id`.
    Reply {
        /// The request's identifier.
        id: u64,
        /// What happened.
        outcome: Outcome,
    },
    /// Stop: the plugin answers [`PluginMessage::Goodbye`] and exits.
    Shutdown {},
}

/// What a plugin sends to the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PluginMessage {
    /// The answer to [`HostMessage::Hello`].
    Welcome {
        /// The protocol the plugin speaks; must be [`PROTOCOL_VERSION`].
        protocol: u32,
        /// The plugin's identifier; must be its manifest's.
        plugin_id: String,
        /// The plugin's version; must be its manifest's.
        plugin_version: String,
    },
    /// The answer to [`HostMessage::Ping`].
    Pong {
        /// The ping's `seq`.
        seq: u64,
    },
    /// Ask the host to do something; answered by [`HostMessage::Reply`].
    Request {
        /// Chosen by the plugin, echoed in the reply.
        id: u64,
        /// What to do.
        call: Call,
    },
    /// A log line: kept only in developer mode, rate-limited, otherwise
    /// counted and dropped. Never answered.
    Log {
        /// At most [`MAX_TEXT_CHARS`] characters.
        text: String,
    },
    /// The answer to [`HostMessage::Shutdown`], just before exiting.
    Goodbye {},
}

/// A request of protocol 1, each needing one capability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Call {
    /// Show a notification. Needs `notify`.
    Notify {
        /// At most [`MAX_TEXT_CHARS`] characters, no control character.
        text: String,
    },
    /// Keep `value` under `key` in the plugin's own storage, replacing
    /// what the key held. Needs `storage`, within its quota.
    Store {
        /// 1 to [`MAX_KEY_BYTES`] bytes of ASCII lower-case letters,
        /// digits, `-`, `_` and `.`, starting with a letter or a digit
        /// (so never `.` or `..`), and a name Windows keeps as written
        /// (no trailing `.`, no device name such as `nul` or `com1`).
        key: String,
        /// Counted in bytes against the quota.
        value: String,
    },
}

impl Call {
    /// Whether the call's fields keep the rules of protocol 1.
    #[must_use]
    pub fn is_well_formed(&self) -> bool {
        match self {
            Self::Notify { text } => is_text(text),
            Self::Store { key, .. } => is_key(key),
        }
    }
}

/// Whether `text` fits a notification or a log line: 1 to
/// [`MAX_TEXT_CHARS`] characters and no control character.
#[must_use]
pub fn is_text(text: &str) -> bool {
    !text.is_empty()
        && text.chars().count() <= MAX_TEXT_CHARS
        && !text.chars().any(char::is_control)
}

/// Whether `key` may name a value of a plugin's storage.
pub(crate) fn is_key(key: &str) -> bool {
    key.len() <= MAX_KEY_BYTES
        && key
            .bytes()
            .next()
            .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && key
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.'))
        && is_portable(key)
}

/// How the host answered a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    /// Done.
    Done,
    /// Not done, and why.
    Refused(Refusal),
}

/// Why the host refused a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Refusal {
    /// The plugin does not hold the capability the call needs.
    NotGranted,
    /// The call would go beyond a quota.
    OverQuota,
    /// The call's fields break a rule of the protocol.
    Invalid,
    /// The host could not do it.
    Failed,
}

/// Why a frame could not be read or written. Never holds the frame's
/// content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ProtocolError {
    /// Reading or writing the pipe failed.
    #[error("the plugin pipe failed: {0}")]
    Io(io::ErrorKind),
    /// The stream ended inside a frame.
    #[error("the plugin pipe ended inside a frame")]
    Truncated,
    /// A frame announced zero bytes.
    #[error("a frame is empty")]
    Empty,
    /// A frame announced more than [`MAX_FRAME_BYTES`].
    #[error("a frame announces {0} bytes, more than the protocol allows")]
    TooLarge(u32),
    /// The body is not one message of this protocol version.
    #[error("a frame is not a message of this protocol version")]
    Malformed,
}

/// Write `message` as one frame and flush.
pub fn write_frame<W: Write, M: Serialize>(
    writer: &mut W,
    message: &M,
) -> Result<(), ProtocolError> {
    let body = serde_json::to_vec(message).map_err(|_| ProtocolError::Malformed)?;
    if body.is_empty() {
        return Err(ProtocolError::Empty);
    }
    if body.len() > MAX_FRAME_BYTES {
        return Err(ProtocolError::TooLarge(
            u32::try_from(body.len()).unwrap_or(u32::MAX),
        ));
    }
    let length = u32::try_from(body.len()).map_err(|_| ProtocolError::TooLarge(u32::MAX))?;
    writer
        .write_all(&length.to_le_bytes())
        .and_then(|()| writer.write_all(&body))
        .and_then(|()| writer.flush())
        .map_err(|error| ProtocolError::Io(error.kind()))
}

/// Read one frame and decode it. `Ok(None)` when the stream ends cleanly
/// between frames. The length is checked before the body is read, so a
/// frame never makes the reader hold more than [`MAX_FRAME_BYTES`].
pub fn read_frame<R: Read, M: DeserializeOwned>(
    reader: &mut R,
) -> Result<Option<M>, ProtocolError> {
    let mut header = [0_u8; 4];
    let mut filled = 0;
    while filled < header.len() {
        match reader.read(&mut header[filled..]) {
            Ok(0) if filled == 0 => return Ok(None),
            Ok(0) => return Err(ProtocolError::Truncated),
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(ProtocolError::Io(error.kind())),
        }
    }
    let length = u32::from_le_bytes(header);
    if length == 0 {
        return Err(ProtocolError::Empty);
    }
    if length as usize > MAX_FRAME_BYTES {
        return Err(ProtocolError::TooLarge(length));
    }
    let mut body = vec![0_u8; length as usize];
    reader.read_exact(&mut body).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            ProtocolError::Truncated
        } else {
            ProtocolError::Io(error.kind())
        }
    })?;
    // serde accepts an internally tagged enum written as an array whose
    // first item is the tag; protocol 1 does not, so the shape is checked
    // first. The typed decode then refuses repeated fields, which a
    // `Value` would silently keep the last of.
    let value: Value = serde_json::from_slice(&body).map_err(|_| ProtocolError::Malformed)?;
    if !is_message_shape(&value) {
        return Err(ProtocolError::Malformed);
    }
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|_| ProtocolError::Malformed)
}

/// Whether `value` is an object whose only array is a `"granted"` list of
/// strings: no message or call of protocol 1 is written as an array.
fn is_message_shape(value: &Value) -> bool {
    fn fields_have_shape(fields: &serde_json::Map<String, Value>) -> bool {
        fields.iter().all(|(key, value)| match value {
            Value::Array(items) => key == "granted" && items.iter().all(Value::is_string),
            Value::Object(inner) => fields_have_shape(inner),
            _ => true,
        })
    }
    matches!(value, Value::Object(fields) if fields_have_shape(fields))
}

#[cfg(test)]
mod tests;
