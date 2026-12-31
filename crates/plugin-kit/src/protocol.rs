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
//! the whole plugin-side software kit of the messages without media.
//!
//! The enums that a later host API may add to are `#[non_exhaustive]`: a
//! `match` on one needs a `_` arm (ADR-0456).
//!
//! Since host API 0.1.1 the same pipes carry media (ADR-0306, [`media`]):
//! a message with a `bytes` field is followed by that many raw bytes. The
//! host sends those messages only to a plugin whose manifest needs host
//! API 0.1.1 and that holds the capability each one is for, so a plugin
//! built for 0.1.0 never meets one.

use std::io::{self, Read, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

pub mod media;
pub mod settings;

use self::media::{StreamAudio, StreamVideo};
use self::settings::{may_be_offered, Audience, Setting};

/// The protocol version this build speaks. A plugin answering another
/// version is stopped at the handshake.
pub const PROTOCOL_VERSION: u32 = 1;

/// Largest frame body, in bytes: 64 KiB (ADR-0064).
pub const MAX_FRAME_BYTES: usize = 64 * 1024;

/// Longest text of a notification or a log line, in characters.
pub const MAX_TEXT_CHARS: usize = 256;

/// Longest text a widget shows, in characters.
pub const MAX_WIDGET_CHARS: usize = 1024;

/// Longest storage key, in bytes.
pub const MAX_KEY_BYTES: usize = 64;

/// What the host sends to a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
#[non_exhaustive]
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
    /// Draw the picture of `time_us`: the plugin answers
    /// [`PluginMessage::VideoFrame`] or [`PluginMessage::NoFrame`] with
    /// the same `seq`. Asked again only once it answered. Needs `video-source`.
    DrawFrame {
        /// Grows with each media message.
        seq: u64,
        /// The time the picture is for, in microseconds on a clock that
        /// only goes forward while the plugin runs.
        time_us: u64,
        /// Which picture: each source with settings of its own has one,
        /// told by [`HostMessage::PictureSettings`]. Left out for the one
        /// without settings, and for a plugin built for a host API before
        /// 0.1.3 (ADR-0450).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        picture: Option<u32>,
    },
    /// The settings of `picture`, before it is first asked for: each one
    /// the plugin offered, and its value. Never answered. Needs
    /// `video-source` and host API 0.1.3.
    PictureSettings {
        /// The picture, as [`HostMessage::DrawFrame`] names it.
        picture: u32,
        /// The value of each setting, by key.
        settings: std::collections::BTreeMap<String, String>,
    },
    /// No source shows `picture` any more. Never answered.
    EndPicture {
        /// The picture.
        picture: u32,
    },
    /// How many people watch the user's streams, on each platform they
    /// stream to: once that is known, then when it changes. Never answered.
    /// Needs `read-viewers` and host API 0.1.3.
    Viewers {
        /// One per platform.
        platforms: Vec<Audience>,
    },
    /// Process a block of sound, whose samples follow the frame: 32-bit
    /// little-endian floats, the channels interleaved. The plugin answers
    /// [`PluginMessage::AudioBlock`] with the same `seq`, in order. Needs
    /// `audio-effect`.
    ProcessAudio {
        /// Grows with each media message.
        seq: u64,
        /// Samples per second.
        sample_rate: u32,
        /// Channels, 1 to 8.
        channels: u8,
        /// Which place of the mixer the block is for: a plugin used in two
        /// places keeps what it remembers of each apart, and starts a
        /// number it has not seen from silence. Left out for a plugin
        /// built for a host API before 0.1.3 (ADR-0449).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instance: Option<u32>,
        /// The bytes that follow.
        bytes: u32,
    },
    /// The place `instance` is gone: what is kept for it can go too. Never
    /// answered. Needs `audio-effect` and host API 0.1.3 (ADR-0449).
    EndAudio {
        /// The place, as [`HostMessage::ProcessAudio`] named it.
        instance: u32,
    },
    /// Filter a picture of a source, whose pixels follow the frame: 4 bytes
    /// each (red, green, blue, straight alpha), row after row from the top.
    /// The plugin answers [`PluginMessage::FilteredFrame`] with the same
    /// `seq`, a picture of the same size. The next one of the same
    /// `instance` comes once it answered. Needs `video-filter` and host API
    /// 0.1.3 (ADR-0451).
    FilterFrame {
        /// Grows with each media message.
        seq: u64,
        /// Which source it is a picture of: a plugin that filters several
        /// keeps what it remembers of each apart.
        instance: u32,
        /// When it was handed over, in microseconds on a clock that only
        /// goes forward while the plugin runs.
        time_us: u64,
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
        /// The bytes that follow: `width` x `height` x 4.
        bytes: u32,
    },
    /// The source `instance` is not filtered any more: what is kept for it
    /// can go too. Never answered. Needs `video-filter` and host API 0.1.3.
    EndFilter {
        /// The source, as [`HostMessage::FilterFrame`] named it.
        instance: u32,
    },
    /// Give the next `ms` milliseconds of the plugin's sound: it answers
    /// [`PluginMessage::SoundBlock`] with the same `seq`, in order. Asked
    /// ahead of time, only while its sound is an input of the routing.
    /// Needs `audio-source` and host API 0.1.2 (ADR-0342).
    MakeSound {
        /// Grows with each media message.
        seq: u64,
        /// Milliseconds of sound asked for.
        ms: u32,
    },
    /// A stream starts: its packets follow until
    /// [`HostMessage::StreamEnd`]. Needs `stream-output`.
    StreamStart {
        /// The video track.
        video: StreamVideo,
        /// The audio tracks.
        audio: Vec<StreamAudio>,
    },
    /// One encoded packet of the stream, whose bytes follow the frame.
    /// Never answered.
    Packet {
        /// The audio track it belongs to; the video when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        audio_track: Option<u8>,
        /// When it is shown or heard, in microseconds of the stream.
        pts_us: i64,
        /// When it is decoded, in microseconds of the stream.
        dts_us: i64,
        /// Whether decoding can start here.
        keyframe: bool,
        /// The bytes that follow.
        bytes: u32,
    },
    /// The stream ended.
    StreamEnd {},
}

impl HostMessage {
    /// The raw bytes that follow the message's frame, `None` when its
    /// fields break a limit of [`media`].
    #[must_use]
    pub fn payload_bytes(&self) -> Option<u32> {
        match self {
            Self::ProcessAudio {
                channels, bytes, ..
            } => media::is_block(*channels, *bytes).then_some(*bytes),
            Self::FilterFrame {
                width,
                height,
                bytes,
                ..
            } => media::filter_bytes(*width, *height).filter(|whole| whole == bytes),
            Self::Packet { bytes, .. } => (1..=media::MAX_PACKET_BYTES)
                .contains(bytes)
                .then_some(*bytes),
            Self::Hello { .. }
            | Self::Ping { .. }
            | Self::Reply { .. }
            | Self::Shutdown {}
            | Self::DrawFrame { .. }
            | Self::PictureSettings { .. }
            | Self::EndPicture { .. }
            | Self::Viewers { .. }
            | Self::MakeSound { .. }
            | Self::EndAudio { .. }
            | Self::EndFilter { .. }
            | Self::StreamStart { .. }
            | Self::StreamEnd {} => Some(0),
        }
    }
}

/// What a plugin sends to the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
#[non_exhaustive]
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
    /// The plugin cannot go on, and why: its last message. It is stopped
    /// and started again as one that crashed, and the user is told the
    /// reason, if it is a text a notification may show. Since host API
    /// 0.1.3 (ADR-0454).
    Failed {
        /// At most [`MAX_TEXT_CHARS`] characters, no control character:
        /// `main.js:12: x is not defined`.
        reason: String,
    },
    /// The answer to [`HostMessage::Shutdown`], just before exiting.
    Goodbye {},
    /// The answer to [`HostMessage::DrawFrame`]: a picture whose pixels
    /// follow the frame, 4 bytes each (red, green, blue, straight alpha),
    /// row after row from the top.
    VideoFrame {
        /// The request's `seq`.
        seq: u64,
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
        /// The bytes that follow: `width` x `height` x 4.
        bytes: u32,
    },
    /// Another answer to [`HostMessage::DrawFrame`]: nothing new to show,
    /// so what the plugin showed last stays.
    NoFrame {
        /// The request's `seq`.
        seq: u64,
    },
    /// The answer to [`HostMessage::FilterFrame`]: a picture of the size
    /// given, whose pixels follow the frame, laid out the same way.
    FilteredFrame {
        /// The request's `seq`.
        seq: u64,
        /// The bytes that follow: as many as were given.
        bytes: u32,
    },
    /// The answer to [`HostMessage::ProcessAudio`]: as many samples as
    /// were sent, which follow the frame.
    AudioBlock {
        /// The request's `seq`.
        seq: u64,
        /// The bytes that follow.
        bytes: u32,
    },
    /// The answer to [`HostMessage::MakeSound`]: the samples follow the
    /// frame, 32-bit little-endian floats, the channels interleaved.
    SoundBlock {
        /// The request's `seq`.
        seq: u64,
        /// Samples per second, 8,000 to 192,000.
        sample_rate: u32,
        /// Channels, 1 to 8.
        channels: u8,
        /// The bytes that follow: exactly the milliseconds asked for, or
        /// 0 when they are silent.
        bytes: u32,
    },
}

/// A request of protocol 1, each needing one capability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case", deny_unknown_fields)]
#[non_exhaustive]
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
    /// Show `text` as the plugin's picture, drawn by Open Record: how a
    /// widget changes what it shows. Needs `video-source` and host API
    /// 0.1.1.
    ShowText {
        /// At most [`MAX_WIDGET_CHARS`] characters; line feeds separate
        /// lines, no other control character. Empty shows nothing.
        text: String,
    },
    /// Let the user set `settings` on each source that shows the plugin,
    /// in place of those offered before. Needs `video-source` and host API
    /// 0.1.3.
    OfferSettings {
        /// At most 16.
        settings: Vec<Setting>,
    },
}

impl Call {
    /// Whether the call's fields keep the rules of protocol 1.
    #[must_use]
    pub fn is_well_formed(&self) -> bool {
        match self {
            Self::Notify { text } => is_text(text),
            Self::Store { key, .. } => is_key(key),
            Self::ShowText { text } => is_widget_text(text),
            Self::OfferSettings { settings } => may_be_offered(settings),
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

/// Whether a widget may show `text`: at most [`MAX_WIDGET_CHARS`]
/// characters, no control character but the line feed.
#[must_use]
pub fn is_widget_text(text: &str) -> bool {
    text.chars().count() <= MAX_WIDGET_CHARS
        && !text
            .chars()
            .any(|character| character.is_control() && character != '\n')
}

/// Whether `key` may name a value of a plugin's storage: the rule of
/// [`Call::Store`].
#[must_use]
pub fn is_key(key: &str) -> bool {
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

/// Whether Windows keeps `key`, of the characters of a key, as it is
/// written: it takes the last `.` off, and `con` or `com1.txt` is a device.
/// The host holds the paths of a package to the same rule.
fn is_portable(key: &str) -> bool {
    let stem = key.split('.').next().unwrap_or(key);
    let numbered = |port: &str| matches!(port.as_bytes(), [b'1'..=b'9']);
    let device = matches!(stem, "con" | "prn" | "aux" | "nul")
        || ["com", "lpt"]
            .iter()
            .any(|name| stem.strip_prefix(name).is_some_and(numbered));
    !key.ends_with('.') && !device
}

/// How the host answered a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Outcome {
    /// Done.
    Done,
    /// Not done, and why.
    Refused(Refusal),
}

/// Why the host refused a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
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
#[non_exhaustive]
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
    write_frame_with(writer, message, &[])
}

/// Write `message` as one frame, then the `payload` its `bytes` field
/// announces, and flush.
pub fn write_frame_with<W: Write, M: Serialize>(
    writer: &mut W,
    message: &M,
    payload: &[u8],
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
        .and_then(|()| writer.write_all(payload))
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

/// The fields of the messages that hold a list of objects.
const OBJECT_LISTS: [&str; 4] = ["audio", "platforms", "settings", "options"];

/// Whether `value` is an object whose only arrays are a `"granted"` list
/// of strings and the lists of objects of [`OBJECT_LISTS`]: no message or
/// call of protocol 1 is written as an array.
fn is_message_shape(value: &Value) -> bool {
    fn fields_have_shape(fields: &serde_json::Map<String, Value>) -> bool {
        fields.iter().all(|(key, value)| match value {
            Value::Array(items) if OBJECT_LISTS.contains(&key.as_str()) => {
                items.iter().all(is_message_shape)
            }
            Value::Array(items) => key == "granted" && items.iter().all(Value::is_string),
            Value::Object(inner) => fields_have_shape(inner),
            _ => true,
        })
    }
    matches!(value, Value::Object(fields) if fields_have_shape(fields))
}

#[cfg(test)]
mod tests;
