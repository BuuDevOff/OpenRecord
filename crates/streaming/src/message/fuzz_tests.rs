//! Malformed and randomized input for what the RTMP client reads
//! (`docs/security/fuzzing.md`): the chunk stream from the server, its
//! messages, their AMF0 values, and the packet and configuration
//! parsers of the H.264, HEVC and AV1 paths.
//!
//! The seeds are what a server sends after a connect (window size, peer
//! bandwidth, chunk size, `_result`, `onStatus`, a ping), written with
//! this crate's own chunk writer and AMF0 writers, and packets and
//! records as the encoders give them. Each input must be parsed or
//! refused without a panic or a hang; the chunk reader's own caps (64
//! chunk streams, 1 MiB per message) bound what it holds.

#[path = "../../../../tests/fuzz/harness.rs"]
pub(crate) mod harness;

use crate::amf0::{self, Decoder};
use crate::av1;
use crate::chunk::{ChunkReader, ChunkWriter, Header};
use crate::endpoint::Endpoint;
use crate::message::{
    parse, Inbound, ABORT, COMMAND_AMF0, CSID_COMMAND, CSID_CONTROL, SET_CHUNK_SIZE,
    SET_PEER_BANDWIDTH, USER_CONTROL, WINDOW_ACK_SIZE,
};
use crate::nal::{self, NalCodec};
use openrecord_application::ports::destinations::Secret;
use openrecord_domain::stream::Protocol;

const ITERATIONS: usize = 4000;

/// AMF0 command payloads a server sends while a client connects and
/// publishes.
fn commands() -> Vec<Vec<u8>> {
    let mut result = Vec::new();
    amf0::write_string(&mut result, "_result");
    amf0::write_number(&mut result, 1.0);
    amf0::write_object_start(&mut result);
    amf0::write_property_name(&mut result, "fmsVer");
    amf0::write_string(&mut result, "FMS/3,0,1,123");
    amf0::write_property_name(&mut result, "capabilities");
    amf0::write_number(&mut result, 31.0);
    amf0::write_object_end(&mut result);
    amf0::write_object_start(&mut result);
    amf0::write_property_name(&mut result, "level");
    amf0::write_string(&mut result, "status");
    amf0::write_property_name(&mut result, "code");
    amf0::write_string(&mut result, "NetConnection.Connect.Success");
    amf0::write_property_name(&mut result, "objectEncoding");
    amf0::write_number(&mut result, 0.0);
    amf0::write_object_end(&mut result);

    let mut created = Vec::new();
    amf0::write_string(&mut created, "_result");
    amf0::write_number(&mut created, 4.0);
    amf0::write_null(&mut created);
    amf0::write_number(&mut created, 1.0);

    let mut status = Vec::new();
    amf0::write_string(&mut status, "onStatus");
    amf0::write_number(&mut status, 0.0);
    amf0::write_null(&mut status);
    amf0::write_object_start(&mut status);
    amf0::write_property_name(&mut status, "level");
    amf0::write_string(&mut status, "status");
    amf0::write_property_name(&mut status, "code");
    amf0::write_string(&mut status, "NetStream.Publish.Start");
    amf0::write_property_name(&mut status, "details");
    amf0::write_ecma_array_start(&mut status, 1);
    amf0::write_property_name(&mut status, "list");
    amf0::write_strict_array_start(&mut status, 2);
    amf0::write_bool(&mut status, true);
    amf0::write_number(&mut status, 2.5);
    amf0::write_object_end(&mut status);
    amf0::write_object_end(&mut status);
    vec![result, created, status]
}

/// Every message of [`server_stream`]: type id and payload.
fn server_messages() -> Vec<(u8, u32, Vec<u8>)> {
    let mut messages = vec![
        (
            WINDOW_ACK_SIZE,
            CSID_CONTROL,
            2_500_000_u32.to_be_bytes().to_vec(),
        ),
        (
            SET_PEER_BANDWIDTH,
            CSID_CONTROL,
            [&2_500_000_u32.to_be_bytes()[..], &[2]].concat(),
        ),
        (SET_CHUNK_SIZE, CSID_CONTROL, 60_u32.to_be_bytes().to_vec()),
        (USER_CONTROL, CSID_CONTROL, vec![0, 6, 0, 0, 0x12, 0x34]),
        (ABORT, CSID_CONTROL, 3_u32.to_be_bytes().to_vec()),
    ];
    for command in commands() {
        messages.push((COMMAND_AMF0, CSID_COMMAND, command));
    }
    messages
}

/// What a server sends after a connect, as chunks: control messages,
/// then commands longer than the chunk size it announced.
fn server_stream() -> Vec<u8> {
    let mut writer = ChunkWriter::new();
    let mut out = Vec::new();
    for (type_id, csid, payload) in server_messages() {
        let header = Header {
            csid,
            timestamp: 0,
            type_id,
            stream_id: 0,
        };
        writer.write(&mut out, header, &payload).unwrap();
        if type_id == SET_CHUNK_SIZE {
            writer.set_chunk_size(60).unwrap();
        }
    }
    out
}

/// Reads `input` as the connection does: fed in pieces, a Set Chunk Size
/// or Abort applied, every message parsed. Stops at the first error.
fn read_stream(input: &[u8]) {
    let mut reader = ChunkReader::new();
    // The piece sizes come from the input's length, so a case always
    // reads the same way.
    let piece = 1 + input.len() % 97;
    for part in input.chunks(piece) {
        reader.feed(part);
        loop {
            match reader.next_message() {
                Ok(Some(message)) => match parse(message.header.type_id, &message.payload) {
                    Ok(Inbound::SetChunkSize(size)) => {
                        if reader.set_chunk_size(size).is_err() {
                            return;
                        }
                    }
                    Ok(Inbound::Abort(csid)) => reader.abort(csid),
                    Ok(_) => {}
                    Err(_) => return,
                },
                Ok(None) => break,
                Err(_) => return,
            }
        }
    }
}

#[test]
fn fuzz_the_chunk_stream_from_the_server() {
    let seed = server_stream();
    harness::check("rtmp chunks", vec![seed], ITERATIONS, read_stream);
}

#[test]
fn fuzz_server_messages() {
    // First byte: the message type id; the rest: its payload.
    let seeds = server_messages()
        .into_iter()
        .map(|(type_id, _, payload)| [&[type_id][..], &payload].concat())
        .collect();
    harness::check("rtmp messages", seeds, ITERATIONS, |input| {
        if let Some((&type_id, payload)) = input.split_first() {
            let _ = parse(type_id, payload);
        }
    });
}

#[test]
fn fuzz_amf0_values() {
    harness::check("amf0", commands(), ITERATIONS, |input| {
        let _ = Decoder::new(input).read_all();
    });
}

/// An object nested far deeper than the decoder's depth limit is
/// refused, not followed until the stack overflows.
#[test]
fn deeply_nested_amf0_is_refused() {
    let mut input = Vec::new();
    for _ in 0..100_000 {
        amf0::write_object_start(&mut input);
        amf0::write_property_name(&mut input, "a");
    }
    assert!(Decoder::new(&input).read_all().is_err());
    let mut arrays = Vec::new();
    for _ in 0..100_000 {
        amf0::write_strict_array_start(&mut arrays, 1);
    }
    assert!(Decoder::new(&arrays).read_all().is_err());
}

/// A strict array that says it holds 2^32 - 1 values, in 5 bytes.
#[test]
fn a_lying_amf0_array_count_is_refused() {
    let mut input = Vec::new();
    amf0::write_strict_array_start(&mut input, u32::MAX);
    assert!(Decoder::new(&input).read_all().is_err());
    let mut ecma = Vec::new();
    amf0::write_ecma_array_start(&mut ecma, u32::MAX);
    assert!(Decoder::new(&ecma).read_all().is_err());
}

const SPS: [u8; 4] = [0x67, 0x64, 0x00, 0x1F];
const PPS: [u8; 3] = [0x68, 0xEE, 0x3C];

fn annex_b() -> Vec<u8> {
    let mut out = Vec::new();
    for unit in [
        &[0x09, 0xF0][..],
        &SPS,
        &PPS,
        &[0x65, 0x88, 0x84, 0x00, 0x33],
    ] {
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(unit);
    }
    out
}

fn length_prefixed() -> Vec<u8> {
    let mut out = Vec::new();
    for unit in [
        &[0x09, 0xF0][..],
        &SPS,
        &PPS,
        &[0x65, 0x88, 0x84, 0x00, 0x33],
    ] {
        out.extend_from_slice(&u32::try_from(unit.len()).unwrap().to_be_bytes());
        out.extend_from_slice(unit);
    }
    out
}

fn avcc() -> Vec<u8> {
    let mut out = vec![1, 0x64, 0x00, 0x1F, 0xFF, 0xE1, 0, 4];
    out.extend_from_slice(&SPS);
    out.extend_from_slice(&[1, 0, 3]);
    out.extend_from_slice(&PPS);
    out
}

#[test]
fn fuzz_nal_unit_packets_and_records() {
    let seeds = vec![annex_b(), length_prefixed(), avcc()];
    harness::check("nal units", seeds, ITERATIONS, |input| {
        for codec in [NalCodec::H264, NalCodec::Hevc] {
            let mut out = Vec::new();
            let _ = nal::annex_b_to_length_prefixed(codec, input, &mut out);
            let mut runs = Vec::new();
            if nal::length_prefixed_runs(codec, input, &mut runs).is_ok() {
                for run in runs {
                    assert!(run.start <= run.end && run.end <= input.len());
                }
            }
            let _ = nal::length_size(codec, input);
            let _ = nal::with_four_byte_lengths(codec, input);
        }
    });
}

#[test]
fn fuzz_av1_packets_and_records() {
    let obu = |kind: u8, payload: &[u8]| {
        let mut out = vec![(kind << 3) | 0x02, u8::try_from(payload.len()).unwrap()];
        out.extend_from_slice(payload);
        out
    };
    let keyframe = [obu(2, &[]), obu(1, &[0xAA, 0xBB, 0xCC]), obu(6, &[7; 40])].concat();
    let av1c = vec![0x81, 0x00, 0x0C, 0x00];
    // Seeds: a keyframe, and a record followed by a keyframe (the input
    // is split at its first byte's value).
    let seeds = vec![keyframe.clone(), [&[4][..], &av1c, &keyframe].concat()];
    harness::check("av1", seeds, ITERATIONS, |input| {
        let mut out = Vec::new();
        let _ = av1::strip_temporal_delimiters(input, &mut out);
        let _ = av1::check_config(input);
        if let Some((&split, rest)) = input.split_first() {
            let (record, packet) = rest.split_at(usize::from(split).min(rest.len()));
            let _ = av1::config_with_sequence_header(record, packet);
        }
    });
}

#[test]
fn fuzz_server_urls() {
    let seeds = [
        "rtmp://live.example.test/app",
        "rtmps://live.example.test:443/app/sub?x=1",
        "rtmp://[::1]:1935/live",
        "rtmp://127.0.0.1/live/",
    ]
    .iter()
    .map(|url| url.as_bytes().to_vec())
    .collect();
    let key = Secret::new("not-a-real-key".to_owned());
    harness::check("server url", seeds, ITERATIONS, move |input| {
        let url = String::from_utf8_lossy(input);
        for protocol in [Protocol::Rtmp, Protocol::Rtmps] {
            let _ = Endpoint::parse(protocol, &url, Some(&key));
            let _ = Endpoint::parse(protocol, &url, None);
        }
    });
}
