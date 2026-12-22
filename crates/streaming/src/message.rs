//! RTMP messages: protocol control, user control and AMF0 commands.
//!
//! Layouts follow RTMP 1.0 sections 5.4 (protocol control), 6.2 (user
//! control) and 7.2 (commands). The publishing sequence follows FFmpeg's
//! client (`libavformat/rtmpproto.c`): `connect`, `releaseStream`,
//! `FCPublish`, `createStream`, `publish`, and `FCUnpublish` plus
//! `deleteStream` when stopping. `releaseStream`, `FCPublish` and
//! `FCUnpublish` are not in the RTMP 1.0 specification; ingest servers
//! expect them from broadcasting software, and FFmpeg ignores their
//! errors.
//!
//! Inbound commands are reduced to what the client acts on. Status codes
//! are matched against a fixed allow-list taken from `rtmpproto.c`; any
//! other code, and every description text, is discarded unread, because
//! servers may echo the stream name in them.

use openrecord_application::ports::destinations::Secret;

use crate::amf0::{self, Decoder, Value};

// Message type ids (RTMP 1.0, sections 5.4, 6.2 and 7.1).
pub(crate) const SET_CHUNK_SIZE: u8 = 1;
pub(crate) const ABORT: u8 = 2;
pub(crate) const ACKNOWLEDGEMENT: u8 = 3;
pub(crate) const USER_CONTROL: u8 = 4;
pub(crate) const WINDOW_ACK_SIZE: u8 = 5;
pub(crate) const SET_PEER_BANDWIDTH: u8 = 6;
pub(crate) const AUDIO: u8 = 8;
pub(crate) const VIDEO: u8 = 9;
pub(crate) const COMMAND_AMF3: u8 = 17;
pub(crate) const DATA_AMF0: u8 = 18;
pub(crate) const COMMAND_AMF0: u8 = 20;

// Chunk streams used by this client.
pub(crate) const CSID_CONTROL: u32 = 2;
pub(crate) const CSID_COMMAND: u32 = 3;
pub(crate) const CSID_AUDIO: u32 = 4;
pub(crate) const CSID_STREAM: u32 = 5;
pub(crate) const CSID_VIDEO: u32 = 6;

// User control events (section 6.2).
const STREAM_BEGIN: u16 = 0;
const PING_REQUEST: u16 = 6;
const PING_RESPONSE: u16 = 7;

// Transaction ids of the publishing sequence.
pub(crate) const TXN_CONNECT: f64 = 1.0;
pub(crate) const TXN_RELEASE_STREAM: f64 = 2.0;
pub(crate) const TXN_FC_PUBLISH: f64 = 3.0;
pub(crate) const TXN_CREATE_STREAM: f64 = 4.0;
pub(crate) const TXN_FC_UNPUBLISH: f64 = 6.0;
pub(crate) const TXN_DELETE_STREAM: f64 = 7.0;

/// `FourCcInfoMask` bit "CanEncode" of Enhanced RTMP v2.
const CAN_ENCODE: f64 = 2.0;

/// `CapsExMask` bit "Multitrack" of Enhanced RTMP v2 (ADR-0181).
const CAPS_EX_MULTITRACK: f64 = 2.0;

// ---------------------------------------------------------------------------
// Protocol and user control payloads
// ---------------------------------------------------------------------------

/// Set Chunk Size: 31 bits, the top bit zero.
pub(crate) fn set_chunk_size(size: u32) -> [u8; 4] {
    (size & 0x7FFF_FFFF).to_be_bytes()
}

/// Window Acknowledgement Size.
pub(crate) fn window_ack_size(size: u32) -> [u8; 4] {
    size.to_be_bytes()
}

/// Acknowledgement: the number of bytes received so far, modulo 2^32.
pub(crate) fn acknowledgement(sequence: u32) -> [u8; 4] {
    sequence.to_be_bytes()
}

/// User control PingResponse echoing the PingRequest timestamp.
pub(crate) fn ping_response(timestamp: [u8; 4]) -> [u8; 6] {
    let [high, low] = PING_RESPONSE.to_be_bytes();
    [
        high,
        low,
        timestamp[0],
        timestamp[1],
        timestamp[2],
        timestamp[3],
    ]
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

/// What goes into the `connect` command object.
pub(crate) struct ConnectParams<'a> {
    pub app: &'a str,
    pub tc_url: &'a str,
    pub flash_ver: &'a str,
    /// The Enhanced RTMP FourCC of the video codec, for HEVC and AV1.
    pub video_fourcc: Option<&'a str>,
    /// Whether audio tracks after the first are sent as Enhanced RTMP
    /// multitrack audio (ADR-0181).
    pub multitrack_audio: bool,
}

/// `connect(1, {app, type, flashVer, tcUrl[, fourCcList,
/// videoFourCcInfoMap][, audioFourCcInfoMap, capsEx]})`.
pub(crate) fn connect(out: &mut Vec<u8>, params: &ConnectParams<'_>) {
    amf0::write_string(out, "connect");
    amf0::write_number(out, TXN_CONNECT);
    amf0::write_object_start(out);
    amf0::write_property_name(out, "app");
    amf0::write_string(out, params.app);
    amf0::write_property_name(out, "type");
    amf0::write_string(out, "nonprivate");
    amf0::write_property_name(out, "flashVer");
    amf0::write_string(out, params.flash_ver);
    amf0::write_property_name(out, "tcUrl");
    amf0::write_string(out, params.tc_url);
    if let Some(fourcc) = params.video_fourcc {
        amf0::write_property_name(out, "fourCcList");
        amf0::write_strict_array_start(out, 1);
        amf0::write_string(out, fourcc);
        amf0::write_property_name(out, "videoFourCcInfoMap");
        amf0::write_object_start(out);
        amf0::write_property_name(out, fourcc);
        amf0::write_number(out, CAN_ENCODE);
        amf0::write_object_end(out);
    }
    if params.multitrack_audio {
        amf0::write_property_name(out, "audioFourCcInfoMap");
        amf0::write_object_start(out);
        amf0::write_property_name(out, "mp4a");
        amf0::write_number(out, CAN_ENCODE);
        amf0::write_object_end(out);
        amf0::write_property_name(out, "capsEx");
        amf0::write_number(out, CAPS_EX_MULTITRACK);
    }
    amf0::write_object_end(out);
}

/// A command with a transaction id, a null command object and the stream
/// name: `releaseStream`, `FCPublish` and `FCUnpublish`.
fn named_stream_command(out: &mut Vec<u8>, name: &str, transaction: f64, stream: &Secret) {
    amf0::write_string(out, name);
    amf0::write_number(out, transaction);
    amf0::write_null(out);
    amf0::write_string(out, stream.expose());
}

pub(crate) fn release_stream(out: &mut Vec<u8>, stream: &Secret) {
    named_stream_command(out, "releaseStream", TXN_RELEASE_STREAM, stream);
}

pub(crate) fn fc_publish(out: &mut Vec<u8>, stream: &Secret) {
    named_stream_command(out, "FCPublish", TXN_FC_PUBLISH, stream);
}

pub(crate) fn fc_unpublish(out: &mut Vec<u8>, stream: &Secret) {
    named_stream_command(out, "FCUnpublish", TXN_FC_UNPUBLISH, stream);
}

/// `createStream(4, null)`.
pub(crate) fn create_stream(out: &mut Vec<u8>) {
    amf0::write_string(out, "createStream");
    amf0::write_number(out, TXN_CREATE_STREAM);
    amf0::write_null(out);
}

/// `publish(0, null, name, "live")` (section 7.2.2.6: transaction id 0).
pub(crate) fn publish(out: &mut Vec<u8>, stream: &Secret) {
    amf0::write_string(out, "publish");
    amf0::write_number(out, 0.0);
    amf0::write_null(out);
    amf0::write_string(out, stream.expose());
    amf0::write_string(out, "live");
}

/// `deleteStream(7, null, stream id)`.
pub(crate) fn delete_stream(out: &mut Vec<u8>, stream_id: u32) {
    amf0::write_string(out, "deleteStream");
    amf0::write_number(out, TXN_DELETE_STREAM);
    amf0::write_null(out);
    amf0::write_number(out, f64::from(stream_id));
}

// ---------------------------------------------------------------------------
// Inbound
// ---------------------------------------------------------------------------

/// A message from the server, reduced to what the client acts on.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Inbound {
    SetChunkSize(u32),
    Abort(u32),
    Acknowledgement,
    WindowAckSize(u32),
    SetPeerBandwidth(u32),
    StreamBegin,
    PingRequest([u8; 4]),
    Command(Command),
    /// Media, data and every other message the client does not use.
    Ignored,
}

/// Commands the client tells apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommandName {
    Result,
    Error,
    OnStatus,
    Close,
    Other,
}

/// Status levels of an information object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StatusLevel {
    Status,
    Warning,
    Error,
    Other,
}

/// Status codes the client recognises. Every other code becomes
/// [`StatusCode::Other`] and is not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StatusCode {
    ConnectSuccess,
    ConnectRejected,
    ConnectClosed,
    PublishStart,
    PublishBadName,
    UnpublishSuccess,
    Other,
}

impl StatusCode {
    fn from_code(code: &str) -> Self {
        match code {
            "NetConnection.Connect.Success" => Self::ConnectSuccess,
            "NetConnection.Connect.Rejected" => Self::ConnectRejected,
            "NetConnection.Connect.Closed" => Self::ConnectClosed,
            "NetStream.Publish.Start" => Self::PublishStart,
            "NetStream.Publish.BadName" => Self::PublishBadName,
            "NetStream.Unpublish.Success" => Self::UnpublishSuccess,
            _ => Self::Other,
        }
    }
}

/// The level and code of an information object; its description is
/// never read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Status {
    pub level: StatusLevel,
    pub code: StatusCode,
}

/// A command from the server.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Command {
    pub name: CommandName,
    pub transaction: f64,
    /// The first information object carrying a level or a code.
    pub status: Option<Status>,
    /// The first number after the transaction id (the stream id of a
    /// `createStream` result).
    pub number: Option<f64>,
}

/// Why a server message could not be parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MalformedMessage;

/// Parse a message from the server.
pub(crate) fn parse(type_id: u8, payload: &[u8]) -> Result<Inbound, MalformedMessage> {
    let be32 = |p: &[u8]| -> Result<u32, MalformedMessage> {
        p.get(..4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or(MalformedMessage)
    };
    Ok(match type_id {
        SET_CHUNK_SIZE => Inbound::SetChunkSize(be32(payload)?),
        ABORT => Inbound::Abort(be32(payload)?),
        ACKNOWLEDGEMENT => Inbound::Acknowledgement,
        WINDOW_ACK_SIZE => Inbound::WindowAckSize(be32(payload)?),
        SET_PEER_BANDWIDTH => {
            if payload.len() < 5 {
                return Err(MalformedMessage);
            }
            Inbound::SetPeerBandwidth(be32(payload)?)
        }
        USER_CONTROL => {
            let event = payload
                .get(..2)
                .map(|b| u16::from_be_bytes([b[0], b[1]]))
                .ok_or(MalformedMessage)?;
            match event {
                STREAM_BEGIN => Inbound::StreamBegin,
                PING_REQUEST => {
                    let b = payload.get(2..6).ok_or(MalformedMessage)?;
                    Inbound::PingRequest([b[0], b[1], b[2], b[3]])
                }
                _ => Inbound::Ignored,
            }
        }
        COMMAND_AMF0 => Inbound::Command(parse_command(payload)?),
        // An AMF3 command message starts with one format byte, then the
        // command in AMF0.
        COMMAND_AMF3 => Inbound::Command(parse_command(payload.get(1..).unwrap_or_default())?),
        _ => Inbound::Ignored,
    })
}

fn parse_command(payload: &[u8]) -> Result<Command, MalformedMessage> {
    // Values after one this decoder does not support (AMF3 values,
    // typed objects) are dropped: the name, the transaction id and the
    // information object come first.
    let mut decoder = Decoder::new(payload);
    let mut values = Vec::new();
    while !decoder.is_empty() {
        match decoder.read_value() {
            Ok(value) => values.push(value),
            Err(_) => break,
        }
    }
    let mut values = values.into_iter();
    let name = match values.next() {
        Some(Value::String(name)) => match name.as_str() {
            "_result" => CommandName::Result,
            "_error" => CommandName::Error,
            "onStatus" => CommandName::OnStatus,
            "close" => CommandName::Close,
            _ => CommandName::Other,
        },
        _ => return Err(MalformedMessage),
    };
    let transaction = values
        .next()
        .and_then(|value| value.as_number())
        .unwrap_or(0.0);
    let mut status = None;
    let mut number = None;
    for value in values {
        match &value {
            Value::Number(n) if number.is_none() => number = Some(*n),
            Value::Object(_) | Value::EcmaArray(_) if status.is_none() => {
                let level = value.property("level").and_then(Value::as_str);
                let code = value.property("code").and_then(Value::as_str);
                if level.is_some() || code.is_some() {
                    status = Some(Status {
                        level: match level {
                            Some("status") => StatusLevel::Status,
                            Some("warning") => StatusLevel::Warning,
                            Some("error") => StatusLevel::Error,
                            _ => StatusLevel::Other,
                        },
                        code: code.map_or(StatusCode::Other, StatusCode::from_code),
                    });
                }
            }
            _ => {}
        }
    }
    Ok(Command {
        name,
        transaction,
        status,
        number,
    })
}

// The harness it loads is also used by `provider_metadata/json`: a file
// may be loaded as one module only.
#[cfg(test)]
pub(crate) mod fuzz_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// Hand-written AMF0 helpers for the expected bytes.
    fn s(text: &str) -> Vec<u8> {
        let mut out = vec![0x02];
        out.extend_from_slice(&u16::try_from(text.len()).unwrap().to_be_bytes());
        out.extend_from_slice(text.as_bytes());
        out
    }

    fn n(value: f64) -> Vec<u8> {
        let mut out = vec![0x00];
        out.extend_from_slice(&value.to_be_bytes());
        out
    }

    fn name(text: &str) -> Vec<u8> {
        let mut out = u16::try_from(text.len()).unwrap().to_be_bytes().to_vec();
        out.extend_from_slice(text.as_bytes());
        out
    }

    const END: [u8; 3] = [0, 0, 9];

    #[test]
    fn protocol_control_payloads() {
        assert_eq!(set_chunk_size(4096), [0x00, 0x00, 0x10, 0x00]);
        assert_eq!(set_chunk_size(0xFFFF_FFFF), [0x7F, 0xFF, 0xFF, 0xFF]);
        assert_eq!(window_ack_size(2_500_000), [0x00, 0x26, 0x25, 0xA0]);
        assert_eq!(acknowledgement(0x0102_0304), [1, 2, 3, 4]);
        assert_eq!(ping_response([9, 8, 7, 6]), [0x00, 0x07, 9, 8, 7, 6]);
    }

    #[test]
    fn connect_without_enhanced_fields() {
        let mut out = Vec::new();
        connect(
            &mut out,
            &ConnectParams {
                app: "live",
                tc_url: "rtmp://h/live",
                flash_ver: "FMLE/3.0 (compatible; OpenRecord/0.0.0)",
                video_fourcc: None,
                multitrack_audio: false,
            },
        );
        let mut expected = s("connect");
        expected.extend(n(1.0));
        expected.push(0x03);
        expected.extend(name("app"));
        expected.extend(s("live"));
        expected.extend(name("type"));
        expected.extend(s("nonprivate"));
        expected.extend(name("flashVer"));
        expected.extend(s("FMLE/3.0 (compatible; OpenRecord/0.0.0)"));
        expected.extend(name("tcUrl"));
        expected.extend(s("rtmp://h/live"));
        expected.extend(END);
        assert_eq!(out, expected);
    }

    #[test]
    fn connect_with_a_fourcc_list_and_info_map() {
        let mut out = Vec::new();
        connect(
            &mut out,
            &ConnectParams {
                app: "a",
                tc_url: "rtmp://h/a",
                flash_ver: "F",
                video_fourcc: Some("hvc1"),
                multitrack_audio: false,
            },
        );
        let mut expected = s("connect");
        expected.extend(n(1.0));
        expected.push(0x03);
        expected.extend(name("app"));
        expected.extend(s("a"));
        expected.extend(name("type"));
        expected.extend(s("nonprivate"));
        expected.extend(name("flashVer"));
        expected.extend(s("F"));
        expected.extend(name("tcUrl"));
        expected.extend(s("rtmp://h/a"));
        expected.extend(name("fourCcList"));
        expected.extend([0x0A, 0, 0, 0, 1]);
        expected.extend(s("hvc1"));
        expected.extend(name("videoFourCcInfoMap"));
        expected.push(0x03);
        expected.extend(name("hvc1"));
        expected.extend(n(2.0));
        expected.extend(END);
        expected.extend(END);
        assert_eq!(out, expected);
    }

    #[test]
    fn connect_announcing_multitrack_audio() {
        let mut out = Vec::new();
        connect(
            &mut out,
            &ConnectParams {
                app: "a",
                tc_url: "rtmp://h/a",
                flash_ver: "F",
                video_fourcc: None,
                multitrack_audio: true,
            },
        );
        let mut expected = s("connect");
        expected.extend(n(1.0));
        expected.push(0x03);
        expected.extend(name("app"));
        expected.extend(s("a"));
        expected.extend(name("type"));
        expected.extend(s("nonprivate"));
        expected.extend(name("flashVer"));
        expected.extend(s("F"));
        expected.extend(name("tcUrl"));
        expected.extend(s("rtmp://h/a"));
        expected.extend(name("audioFourCcInfoMap"));
        expected.push(0x03);
        expected.extend(name("mp4a"));
        expected.extend(n(2.0));
        expected.extend(END);
        expected.extend(name("capsEx"));
        expected.extend(n(2.0));
        expected.extend(END);
        assert_eq!(out, expected);
    }

    #[test]
    fn stream_commands_carry_their_transaction_ids() {
        let key = Secret::new("sk_live");
        let mut out = Vec::new();
        release_stream(&mut out, &key);
        let mut expected = s("releaseStream");
        expected.extend(n(2.0));
        expected.push(0x05);
        expected.extend(s("sk_live"));
        assert_eq!(out, expected);

        out.clear();
        fc_publish(&mut out, &key);
        let mut expected = s("FCPublish");
        expected.extend(n(3.0));
        expected.push(0x05);
        expected.extend(s("sk_live"));
        assert_eq!(out, expected);

        out.clear();
        create_stream(&mut out);
        let mut expected = s("createStream");
        expected.extend(n(4.0));
        expected.push(0x05);
        assert_eq!(out, expected);

        out.clear();
        publish(&mut out, &key);
        let mut expected = s("publish");
        expected.extend(n(0.0));
        expected.push(0x05);
        expected.extend(s("sk_live"));
        expected.extend(s("live"));
        assert_eq!(out, expected);

        out.clear();
        fc_unpublish(&mut out, &key);
        let mut expected = s("FCUnpublish");
        expected.extend(n(6.0));
        expected.push(0x05);
        expected.extend(s("sk_live"));
        assert_eq!(out, expected);

        out.clear();
        delete_stream(&mut out, 7);
        let mut expected = s("deleteStream");
        expected.extend(n(7.0));
        expected.push(0x05);
        expected.extend(n(7.0));
        assert_eq!(out, expected);
    }

    fn info(level: &str, code: &str, description: &str) -> Vec<u8> {
        let mut out = vec![0x03];
        out.extend(name("level"));
        out.extend(s(level));
        out.extend(name("code"));
        out.extend(s(code));
        out.extend(name("description"));
        out.extend(s(description));
        out.extend(END);
        out
    }

    #[test]
    fn results_errors_and_statuses_are_parsed() {
        // _result of connect: properties object, then the information.
        let mut payload = s("_result");
        payload.extend(n(1.0));
        payload.push(0x03);
        payload.extend(name("fmsVer"));
        payload.extend(s("FMS/3,0,1,123"));
        payload.extend(END);
        payload.extend(info("status", "NetConnection.Connect.Success", "ok"));
        let Inbound::Command(command) = parse(COMMAND_AMF0, &payload).unwrap() else {
            panic!("not a command");
        };
        assert_eq!(command.name, CommandName::Result);
        assert_eq!(command.transaction, 1.0);
        assert_eq!(
            command.status,
            Some(Status {
                level: StatusLevel::Status,
                code: StatusCode::ConnectSuccess
            })
        );

        // _result of createStream: null, then the stream id.
        let mut payload = s("_result");
        payload.extend(n(4.0));
        payload.push(0x05);
        payload.extend(n(7.0));
        let Inbound::Command(command) = parse(COMMAND_AMF0, &payload).unwrap() else {
            panic!("not a command");
        };
        assert_eq!(command.number, Some(7.0));
        assert_eq!(command.status, None);

        // onStatus error with a code outside the allow-list.
        let mut payload = s("onStatus");
        payload.extend(n(0.0));
        payload.push(0x05);
        payload.extend(info("error", "NetStream.Publish.Unknown", "sk_live is bad"));
        let Inbound::Command(command) = parse(COMMAND_AMF0, &payload).unwrap() else {
            panic!("not a command");
        };
        assert_eq!(command.name, CommandName::OnStatus);
        assert_eq!(
            command.status,
            Some(Status {
                level: StatusLevel::Error,
                code: StatusCode::Other
            })
        );
        // Nothing of the server's text survives, not even in Debug.
        let debug = format!("{command:?}");
        assert!(!debug.contains("sk_live"));
        assert!(!debug.contains("Unknown"));

        let mut payload = s("_error");
        payload.extend(n(4.0));
        payload.push(0x05);
        payload.extend(info("error", "NetStream.Publish.BadName", "x"));
        let Inbound::Command(command) = parse(COMMAND_AMF0, &payload).unwrap() else {
            panic!("not a command");
        };
        assert_eq!(command.name, CommandName::Error);
        assert_eq!(command.status.unwrap().code, StatusCode::PublishBadName);

        let mut amf3 = vec![0x00];
        amf3.extend(s("close"));
        amf3.extend(n(0.0));
        let Inbound::Command(command) = parse(COMMAND_AMF3, &amf3).unwrap() else {
            panic!("not a command");
        };
        assert_eq!(command.name, CommandName::Close);

        let mut other = s("onBWDone");
        other.extend(n(0.0));
        let Inbound::Command(command) = parse(COMMAND_AMF0, &other).unwrap() else {
            panic!("not a command");
        };
        assert_eq!(command.name, CommandName::Other);
    }

    #[test]
    fn allow_listed_codes_are_recognised() {
        for (code, expected) in [
            ("NetConnection.Connect.Success", StatusCode::ConnectSuccess),
            (
                "NetConnection.Connect.Rejected",
                StatusCode::ConnectRejected,
            ),
            ("NetConnection.Connect.Closed", StatusCode::ConnectClosed),
            ("NetStream.Publish.Start", StatusCode::PublishStart),
            ("NetStream.Publish.BadName", StatusCode::PublishBadName),
            ("NetStream.Unpublish.Success", StatusCode::UnpublishSuccess),
            ("netstream.publish.start", StatusCode::Other),
        ] {
            assert_eq!(StatusCode::from_code(code), expected, "{code}");
        }
    }

    #[test]
    fn control_messages_are_parsed() {
        assert_eq!(
            parse(SET_CHUNK_SIZE, &[0, 0, 0x10, 0]),
            Ok(Inbound::SetChunkSize(4096))
        );
        assert_eq!(parse(ABORT, &[0, 0, 0, 6]), Ok(Inbound::Abort(6)));
        assert_eq!(
            parse(ACKNOWLEDGEMENT, &[0, 0, 0, 1]),
            Ok(Inbound::Acknowledgement)
        );
        assert_eq!(
            parse(WINDOW_ACK_SIZE, &[0, 0x26, 0x25, 0xA0]),
            Ok(Inbound::WindowAckSize(2_500_000))
        );
        assert_eq!(
            parse(SET_PEER_BANDWIDTH, &[0, 0x26, 0x25, 0xA0, 2]),
            Ok(Inbound::SetPeerBandwidth(2_500_000))
        );
        assert_eq!(
            parse(USER_CONTROL, &[0, 0, 0, 0, 0, 1]),
            Ok(Inbound::StreamBegin)
        );
        assert_eq!(
            parse(USER_CONTROL, &[0, 6, 1, 2, 3, 4]),
            Ok(Inbound::PingRequest([1, 2, 3, 4]))
        );
        assert_eq!(parse(USER_CONTROL, &[0, 31, 0, 0]), Ok(Inbound::Ignored));
        assert_eq!(parse(VIDEO, &[0x17]), Ok(Inbound::Ignored));
        assert_eq!(parse(DATA_AMF0, &[0x02]), Ok(Inbound::Ignored));
        assert_eq!(parse(SET_CHUNK_SIZE, &[0, 0]), Err(MalformedMessage));
        assert_eq!(
            parse(SET_PEER_BANDWIDTH, &[0, 0, 0, 1]),
            Err(MalformedMessage)
        );
        assert_eq!(parse(USER_CONTROL, &[0, 6, 1]), Err(MalformedMessage));
        assert_eq!(parse(COMMAND_AMF0, &[0x00, 0x3F]), Err(MalformedMessage));
        assert_eq!(parse(COMMAND_AMF0, &n(1.0)), Err(MalformedMessage));
    }

    #[test]
    fn values_after_an_unsupported_type_are_dropped() {
        // `_result(4, null, 7)` followed by an AMF3 switch marker.
        let mut payload = [s("_result"), n(4.0), vec![0x05], n(7.0)].concat();
        payload.extend_from_slice(&[0x11, 0x04, 0x01]);
        let Ok(Inbound::Command(command)) = parse(COMMAND_AMF0, &payload) else {
            panic!("not a command");
        };
        assert_eq!(command.name, CommandName::Result);
        assert_eq!(command.number, Some(7.0));
    }
}
