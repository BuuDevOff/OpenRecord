//! RTMP chunk stream (RTMP 1.0, section 5.3).
//!
//! **Writer.** Every message starts with a type 0 header (no header
//! compression: a few bytes per message, and no state that a lost
//! message could corrupt); the rest of the message follows in type 3
//! chunks. Basic headers use the one-, two- or three-byte form for chunk
//! stream ids 2-63, 64-319 and 320-65599; the message stream id is
//! little-endian; timestamps at or above `0xFFFFFF` go into the extended
//! timestamp field, which is repeated after every type 3 header
//! (section 5.3.1.3, and FFmpeg's `ff_rtmp_packet_write` in
//! `libavformat/rtmppkt.c` does the same).
//!
//! **Reader.** Handles the four header types, extended timestamps (also
//! in type 3 chunks), the chunk size the peer announces, Abort messages
//! and a cap on the message size, so a hostile server cannot make the
//! client allocate without bound.

use std::collections::HashMap;

/// Chunk size both sides start with (section 5.4.1).
pub(crate) const DEFAULT_CHUNK_SIZE: u32 = 128;

/// Largest chunk size Set Chunk Size can announce (bit 31 must be zero).
pub(crate) const MAX_CHUNK_SIZE: u32 = 0x7FFF_FFFF;

/// Largest message the 24-bit length field can describe.
pub(crate) const MAX_MESSAGE_LEN: usize = 0xFF_FFFF;

/// Largest message accepted from the server. Servers send commands and
/// control messages of a few hundred bytes.
pub(crate) const MAX_INBOUND_MESSAGE: usize = 1 << 20;

/// Most chunk streams the reader keeps state for.
const MAX_INBOUND_STREAMS: usize = 64;

/// Timestamp values at or above this one use the extended field.
const EXTENDED: u32 = 0xFF_FFFF;

/// The header of one message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Header {
    /// Chunk stream id, 2 to 65599.
    pub csid: u32,
    /// Timestamp in milliseconds; wraps at 2^32.
    pub timestamp: u32,
    /// Message type id.
    pub type_id: u8,
    /// Message stream id.
    pub stream_id: u32,
}

/// Why chunks could not be written or read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChunkError {
    /// A chunk stream id outside 2..=65599.
    InvalidChunkStream,
    /// A message longer than the length field or the inbound cap.
    MessageTooLarge,
    /// A chunk size of zero or with bit 31 set.
    InvalidChunkSize,
    /// A compressed header on a chunk stream with no previous header.
    UnknownChunkStream,
    /// More chunk streams than the reader tracks.
    TooManyChunkStreams,
}

/// Writes messages as chunks.
#[derive(Debug)]
pub(crate) struct ChunkWriter {
    chunk_size: usize,
}

impl ChunkWriter {
    /// A writer at the default chunk size.
    pub(crate) fn new() -> Self {
        Self {
            chunk_size: DEFAULT_CHUNK_SIZE as usize,
        }
    }

    /// Use `size` for every later message; send Set Chunk Size first.
    pub(crate) fn set_chunk_size(&mut self, size: u32) -> Result<(), ChunkError> {
        if size == 0 || size > MAX_CHUNK_SIZE {
            return Err(ChunkError::InvalidChunkSize);
        }
        self.chunk_size = usize::try_from(size).map_err(|_| ChunkError::InvalidChunkSize)?;
        Ok(())
    }

    /// Append `payload` as chunks to `out`.
    pub(crate) fn write(
        &self,
        out: &mut Vec<u8>,
        header: Header,
        payload: &[u8],
    ) -> Result<(), ChunkError> {
        self.write_parts(out, header, std::iter::once(payload))
    }

    /// Append the message made of `parts`, one after the other, as chunks
    /// to `out`: the same bytes as [`Self::write`] of their concatenation,
    /// without building it first. On an error `out` is left as it was.
    pub(crate) fn write_parts<'a, I>(
        &self,
        out: &mut Vec<u8>,
        header: Header,
        parts: I,
    ) -> Result<(), ChunkError>
    where
        I: Iterator<Item = &'a [u8]> + Clone,
    {
        if !(2..=65_599).contains(&header.csid) {
            return Err(ChunkError::InvalidChunkStream);
        }
        let total = parts
            .clone()
            .try_fold(0_usize, |sum, part| sum.checked_add(part.len()))
            .filter(|&len| len <= MAX_MESSAGE_LEN)
            .ok_or(ChunkError::MessageTooLarge)?;
        let length = u32::try_from(total).map_err(|_| ChunkError::MessageTooLarge)?;
        let extended = header.timestamp >= EXTENDED;
        let continuations = total.saturating_sub(1) / self.chunk_size;
        out.reserve(total + 18 + continuations * 7);

        write_basic_header(out, 0, header.csid);
        let ts_field = if extended { EXTENDED } else { header.timestamp };
        out.extend_from_slice(&ts_field.to_be_bytes()[1..]);
        out.extend_from_slice(&length.to_be_bytes()[1..]);
        out.push(header.type_id);
        out.extend_from_slice(&header.stream_id.to_le_bytes());
        if extended {
            out.extend_from_slice(&header.timestamp.to_be_bytes());
        }
        // Bytes left in the current chunk; a continuation header starts the
        // next one only when there is something to put in it.
        let mut room = self.chunk_size;
        for mut part in parts {
            while !part.is_empty() {
                if room == 0 {
                    write_basic_header(out, 3, header.csid);
                    if extended {
                        out.extend_from_slice(&header.timestamp.to_be_bytes());
                    }
                    room = self.chunk_size;
                }
                let (now, rest) = part.split_at(room.min(part.len()));
                out.extend_from_slice(now);
                room -= now.len();
                part = rest;
            }
        }
        Ok(())
    }
}

/// The basic header: format in the top two bits, then the chunk stream id
/// in one, two or three bytes. The three-byte form stores `csid - 64`
/// little-endian.
fn write_basic_header(out: &mut Vec<u8>, format: u8, csid: u32) {
    let format = format << 6;
    match csid {
        2..=63 => out.push(format | u8::try_from(csid).unwrap_or(0)),
        64..=319 => out.extend_from_slice(&[format, u8::try_from(csid - 64).unwrap_or(u8::MAX)]),
        _ => {
            let [low, high] = u16::try_from(csid - 64).unwrap_or(u16::MAX).to_le_bytes();
            out.extend_from_slice(&[format | 1, low, high]);
        }
    }
}

/// One complete message read from the chunk stream.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Message {
    pub header: Header,
    pub payload: Vec<u8>,
}

impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Payloads can echo the stream name: print only their size.
        f.debug_struct("Message")
            .field("header", &self.header)
            .field("payload_len", &self.payload.len())
            .finish()
    }
}

/// What the reader remembers of a chunk stream.
#[derive(Debug, Default)]
struct StreamState {
    timestamp: u32,
    /// Delta of the last type 1 or 2 header; zero after a type 0 header.
    delta: u32,
    /// Raw 24-bit timestamp field of the last header.
    ts_field: u32,
    length: usize,
    type_id: u8,
    stream_id: u32,
    /// Payload of a message whose chunks are still arriving.
    partial: Option<Vec<u8>>,
}

/// Turns received bytes back into messages.
#[derive(Debug)]
pub(crate) struct ChunkReader {
    buffer: Vec<u8>,
    pos: usize,
    chunk_size: usize,
    streams: HashMap<u32, StreamState>,
}

impl ChunkReader {
    pub(crate) fn new() -> Self {
        Self {
            buffer: Vec::new(),
            pos: 0,
            chunk_size: DEFAULT_CHUNK_SIZE as usize,
            streams: HashMap::new(),
        }
    }

    /// Append received bytes.
    pub(crate) fn feed(&mut self, data: &[u8]) {
        if self.pos > 0 && self.pos == self.buffer.len() {
            self.buffer.clear();
            self.pos = 0;
        } else if self.pos > 4096 && self.pos * 2 > self.buffer.len() {
            self.buffer.drain(..self.pos);
            self.pos = 0;
        }
        self.buffer.extend_from_slice(data);
    }

    /// Apply a Set Chunk Size message from the peer.
    pub(crate) fn set_chunk_size(&mut self, size: u32) -> Result<(), ChunkError> {
        let size = size & MAX_CHUNK_SIZE;
        if size == 0 {
            return Err(ChunkError::InvalidChunkSize);
        }
        self.chunk_size = usize::try_from(size).map_err(|_| ChunkError::InvalidChunkSize)?;
        Ok(())
    }

    /// Apply an Abort message: drop the partial message of `csid`.
    pub(crate) fn abort(&mut self, csid: u32) {
        if let Some(state) = self.streams.get_mut(&csid) {
            state.partial = None;
        }
    }

    /// The next complete message, or `None` until more bytes arrive.
    pub(crate) fn next_message(&mut self) -> Result<Option<Message>, ChunkError> {
        loop {
            match self.read_chunk()? {
                Step::NeedMore => return Ok(None),
                Step::Partial => {}
                Step::Complete(message) => return Ok(Some(message)),
            }
        }
    }

    /// Read one chunk if all of it is buffered; consume nothing otherwise.
    #[allow(clippy::too_many_lines)]
    fn read_chunk(&mut self) -> Result<Step, ChunkError> {
        let data = &self.buffer[self.pos..];
        let Some(&first) = data.first() else {
            return Ok(Step::NeedMore);
        };
        let format = first >> 6;
        let (csid, mut cursor) = match first & 0x3F {
            0 => match data.get(1) {
                Some(&b) => (64 + u32::from(b), 2),
                None => return Ok(Step::NeedMore),
            },
            1 => match data.get(1..3) {
                Some(b) => (64 + u32::from(u16::from_le_bytes([b[0], b[1]])), 3),
                None => return Ok(Step::NeedMore),
            },
            csid => (u32::from(csid), 1),
        };
        let header_len = match format {
            0 => 11,
            1 => 7,
            2 => 3,
            _ => 0,
        };
        let Some(fields) = data.get(cursor..cursor + header_len) else {
            return Ok(Step::NeedMore);
        };
        cursor += header_len;
        let known = self.streams.get(&csid);
        if format != 0 && known.is_none() {
            return Err(ChunkError::UnknownChunkStream);
        }
        if known.is_none() && self.streams.len() >= MAX_INBOUND_STREAMS {
            return Err(ChunkError::TooManyChunkStreams);
        }
        let be24 = |b: &[u8]| u32::from_be_bytes([0, b[0], b[1], b[2]]);
        let previous = known.map_or((0, 0, 0, 0, 0, 0), |s| {
            (
                s.timestamp,
                s.delta,
                s.ts_field,
                s.length,
                s.type_id,
                s.stream_id,
            )
        });
        let (prev_timestamp, prev_delta, prev_ts_field, prev_length, prev_type, prev_stream) =
            previous;
        let ts_field = if format == 3 {
            prev_ts_field
        } else {
            be24(&fields[0..3])
        };
        let (length, type_id) = if format <= 1 {
            (be24(&fields[3..6]) as usize, fields[6])
        } else {
            (prev_length, prev_type)
        };
        let stream_id = if format == 0 {
            u32::from_le_bytes([fields[7], fields[8], fields[9], fields[10]])
        } else {
            prev_stream
        };
        let extended_value = if ts_field == EXTENDED {
            let Some(b) = data.get(cursor..cursor + 4) else {
                return Ok(Step::NeedMore);
            };
            cursor += 4;
            Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        } else {
            None
        };
        let field_value = extended_value.unwrap_or(ts_field);

        let continuing = format == 3 && known.and_then(|state| state.partial.as_ref()).is_some();
        let (timestamp, delta) = if continuing {
            (prev_timestamp, prev_delta)
        } else {
            match format {
                0 => (field_value, 0),
                1 | 2 => (prev_timestamp.wrapping_add(field_value), field_value),
                _ => (prev_timestamp.wrapping_add(prev_delta), prev_delta),
            }
        };
        if length > MAX_INBOUND_MESSAGE {
            return Err(ChunkError::MessageTooLarge);
        }
        let received = if continuing {
            known
                .and_then(|state| state.partial.as_ref())
                .map_or(0, Vec::len)
        } else {
            0
        };
        let take = (length - received.min(length)).min(self.chunk_size);
        let Some(body) = data.get(cursor..cursor + take) else {
            return Ok(Step::NeedMore);
        };
        cursor += take;

        // The chunk is complete: commit.
        let body = body.to_vec();
        self.pos += cursor;
        let state = self.streams.entry(csid).or_default();
        state.ts_field = ts_field;
        state.length = length;
        state.type_id = type_id;
        state.stream_id = stream_id;
        state.timestamp = timestamp;
        state.delta = delta;
        let mut payload = if continuing {
            state.partial.take().unwrap_or_default()
        } else {
            // A new header while a message was incomplete drops that
            // message, as an Abort would.
            Vec::with_capacity(length)
        };
        payload.extend_from_slice(&body);
        if payload.len() < length {
            state.partial = Some(payload);
            return Ok(Step::Partial);
        }
        Ok(Step::Complete(Message {
            header: Header {
                csid,
                timestamp,
                type_id,
                stream_id,
            },
            payload,
        }))
    }
}

enum Step {
    NeedMore,
    Partial,
    Complete(Message),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(csid: u32, timestamp: u32) -> Header {
        Header {
            csid,
            timestamp,
            type_id: 9,
            stream_id: 1,
        }
    }

    fn written(writer: &ChunkWriter, header: Header, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        writer.write(&mut out, header, payload).unwrap();
        out
    }

    fn read_all(reader: &mut ChunkReader) -> Vec<Message> {
        let mut messages = Vec::new();
        while let Some(message) = reader.next_message().unwrap() {
            messages.push(message);
        }
        messages
    }

    #[test]
    fn basic_headers_use_one_two_or_three_bytes() {
        let writer = ChunkWriter::new();
        let cases: [(u32, &[u8]); 6] = [
            (2, &[0x02]),
            (63, &[0x3F]),
            (64, &[0x00, 0x00]),
            (319, &[0x00, 0xFF]),
            (320, &[0x01, 0x00, 0x01]),
            (65_599, &[0x01, 0xFF, 0xFF]),
        ];
        for (csid, expected) in cases {
            let out = written(&writer, header(csid, 0), &[]);
            assert_eq!(&out[..expected.len()], expected, "csid {csid}");
            assert_eq!(out.len(), expected.len() + 11, "csid {csid}");
        }
        let mut out = Vec::new();
        assert_eq!(
            writer.write(&mut out, header(1, 0), &[]),
            Err(ChunkError::InvalidChunkStream)
        );
        assert_eq!(
            writer.write(&mut out, header(65_600, 0), &[]),
            Err(ChunkError::InvalidChunkStream)
        );
    }

    #[test]
    fn a_type_0_header_has_big_endian_fields_and_a_little_endian_stream_id() {
        let writer = ChunkWriter::new();
        let out = written(
            &writer,
            Header {
                csid: 6,
                timestamp: 0x01_0203,
                type_id: 9,
                stream_id: 0x0A0B_0C0D,
            },
            &[0xAA, 0xBB],
        );
        assert_eq!(
            out,
            [
                0x06, // format 0, csid 6
                0x01, 0x02, 0x03, // timestamp
                0x00, 0x00, 0x02, // length
                0x09, // type
                0x0D, 0x0C, 0x0B, 0x0A, // stream id, little-endian
                0xAA, 0xBB
            ]
        );
    }

    #[test]
    fn payloads_split_at_the_chunk_size() {
        let mut writer = ChunkWriter::new();
        let payload: Vec<u8> = (0..300_u16)
            .map(|i| u8::try_from(i % 251).unwrap())
            .collect();
        let out = written(&writer, header(6, 40), &payload);
        // 12-byte header, 128 bytes, 1-byte type 3 header, 128, 1, 44.
        assert_eq!(out.len(), 12 + 300 + 2);
        assert_eq!(out[12 + 128], 0xC6);
        assert_eq!(out[12 + 128 + 1 + 128], 0xC6);
        assert_eq!(&out[12..12 + 128], &payload[..128]);

        writer.set_chunk_size(4096).unwrap();
        let big = vec![7_u8; 10_000];
        let out = written(&writer, header(6, 40), &big);
        assert_eq!(out.len(), 12 + 10_000 + 2);
        assert_eq!(out[12 + 4096], 0xC6);
        assert_eq!(out[12 + 4096 + 1 + 4096], 0xC6);
        // Exactly one chunk: no type 3 header.
        let exact = written(&writer, header(6, 40), &vec![1_u8; 4096]);
        assert_eq!(exact.len(), 12 + 4096);

        assert_eq!(writer.set_chunk_size(0), Err(ChunkError::InvalidChunkSize));
        assert_eq!(
            writer.set_chunk_size(0x8000_0000),
            Err(ChunkError::InvalidChunkSize)
        );
    }

    #[test]
    fn parts_give_the_chunks_of_their_concatenation() {
        let payload: Vec<u8> = (0..700_u16)
            .map(|i| u8::try_from(i % 251).unwrap())
            .collect();
        // Cut points, sorted; a repeated one makes an empty part.
        let cuts: [&[usize]; 7] = [
            &[],
            &[0],
            &[5],
            &[127, 128, 129],
            &[128, 128, 256],
            &[5, 5, 300, 699],
            &[700],
        ];
        for chunk_size in [1, 2, 127, 128, 129, 300, 700, 4096] {
            let mut writer = ChunkWriter::new();
            writer.set_chunk_size(chunk_size).unwrap();
            for timestamp in [40, 0xFF_FFFF] {
                let whole = written(&writer, header(6, timestamp), &payload);
                for points in cuts {
                    let mut parts = Vec::new();
                    let mut from = 0;
                    for &cut in points {
                        parts.push(&payload[from..cut]);
                        from = cut;
                    }
                    parts.push(&payload[from..]);
                    let mut out = vec![0xEE];
                    writer
                        .write_parts(&mut out, header(6, timestamp), parts.iter().copied())
                        .unwrap();
                    assert_eq!(out[0], 0xEE);
                    assert!(
                        out[1..] == whole[..],
                        "chunk size {chunk_size}, timestamp {timestamp}, cuts {points:?}"
                    );
                }
            }
        }

        // No parts: an empty message. Parts over the limit together: refused,
        // and nothing is written.
        let writer = ChunkWriter::new();
        let mut out = Vec::new();
        writer
            .write_parts(&mut out, header(6, 0), std::iter::empty())
            .unwrap();
        assert_eq!(out, written(&writer, header(6, 0), &[]));
        let half = vec![0_u8; MAX_MESSAGE_LEN / 2 + 1];
        let mut out = vec![1, 2];
        assert_eq!(
            writer.write_parts(&mut out, header(6, 0), [&half[..], &half[..]].into_iter()),
            Err(ChunkError::MessageTooLarge)
        );
        assert_eq!(out, [1, 2]);
    }

    #[test]
    fn extended_timestamps_repeat_in_every_type_3_chunk() {
        let writer = ChunkWriter::new();
        let payload = vec![0x55_u8; 300];
        // Below the threshold: no extended field.
        let below = written(&writer, header(4, 0xFF_FFFE), &payload);
        assert_eq!(&below[1..4], &[0xFF, 0xFF, 0xFE]);
        assert_eq!(below.len(), 12 + 300 + 2);

        for timestamp in [0xFF_FFFF_u32, u32::MAX] {
            let out = written(&writer, header(4, timestamp), &payload);
            let ext = timestamp.to_be_bytes();
            assert_eq!(&out[1..4], &[0xFF, 0xFF, 0xFF]);
            assert_eq!(&out[12..16], &ext);
            // First chunk body starts after the extended field.
            let second = 16 + 128;
            assert_eq!(out[second], 0xC4);
            assert_eq!(&out[second + 1..second + 5], &ext);
            let third = second + 5 + 128;
            assert_eq!(out[third], 0xC4);
            assert_eq!(&out[third + 1..third + 5], &ext);
            assert_eq!(out.len(), 16 + 300 + 2 * 5);

            let mut reader = ChunkReader::new();
            reader.feed(&out);
            let messages = read_all(&mut reader);
            assert_eq!(messages.len(), 1);
            assert_eq!(messages[0].header.timestamp, timestamp);
            assert_eq!(messages[0].payload, payload);
        }
    }

    #[test]
    fn written_messages_read_back_byte_by_byte() {
        let mut writer = ChunkWriter::new();
        writer.set_chunk_size(100).unwrap();
        let mut stream = Vec::new();
        let first: Vec<u8> = (0..=255).collect();
        writer.write(&mut stream, header(6, 33), &first).unwrap();
        writer
            .write(
                &mut stream,
                Header {
                    csid: 320,
                    timestamp: 66,
                    type_id: 20,
                    stream_id: 0,
                },
                b"abc",
            )
            .unwrap();
        let mut reader = ChunkReader::new();
        reader.set_chunk_size(100).unwrap();
        let mut messages = Vec::new();
        for byte in &stream {
            reader.feed(std::slice::from_ref(byte));
            while let Some(message) = reader.next_message().unwrap() {
                messages.push(message);
            }
        }
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].header, header(6, 33));
        assert_eq!(messages[0].payload, first);
        assert_eq!(messages[1].header.csid, 320);
        assert_eq!(messages[1].payload, b"abc");
    }

    /// The example of RTMP 1.0 section 5.3.2.1: a type 0 chunk, then a
    /// type 2 delta that later type 3 headers reuse.
    #[test]
    fn reader_applies_type_1_2_and_3_deltas() {
        let bytes = [
            // Type 0, csid 3, ts 1000, length 2, type 8, stream 1.
            0x03, 0x00, 0x03, 0xE8, 0x00, 0x00, 0x02, 0x08, 0x01, 0x00, 0x00, 0x00, 1, 2,
            // Type 2, delta 20.
            0x83, 0x00, 0x00, 0x14, 3, 4, //
            // Type 3: same delta.
            0xC3, 5, 6, //
            // Type 1: delta 5, length 1, type 9.
            0x43, 0x00, 0x00, 0x05, 0x00, 0x00, 0x01, 0x09, 7,
        ];
        let mut reader = ChunkReader::new();
        reader.feed(&bytes);
        let messages = read_all(&mut reader);
        let summary: Vec<(u32, u8, u32, Vec<u8>)> = messages
            .iter()
            .map(|m| {
                (
                    m.header.timestamp,
                    m.header.type_id,
                    m.header.stream_id,
                    m.payload.clone(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (1000, 8, 1, vec![1, 2]),
                (1020, 8, 1, vec![3, 4]),
                (1040, 8, 1, vec![5, 6]),
                (1045, 9, 1, vec![7]),
            ]
        );
    }

    #[test]
    fn reader_follows_the_peer_chunk_size_and_aborts() {
        let mut writer = ChunkWriter::new();
        writer.set_chunk_size(10).unwrap();
        let mut stream = Vec::new();
        writer
            .write(&mut stream, header(5, 1), &[9_u8; 25])
            .unwrap();
        let mut reader = ChunkReader::new();
        reader.set_chunk_size(10).unwrap();
        // First chunk only (12-byte header + 10 bytes), then abort.
        reader.feed(&stream[..22]);
        assert_eq!(reader.next_message().unwrap(), None);
        reader.abort(5);
        // A fresh message on the same chunk stream reads normally.
        let mut fresh = Vec::new();
        writer.write(&mut fresh, header(5, 2), &[1, 2, 3]).unwrap();
        reader.feed(&fresh);
        let messages = read_all(&mut reader);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].payload, vec![1, 2, 3]);
        assert_eq!(reader.set_chunk_size(0), Err(ChunkError::InvalidChunkSize));
    }

    #[test]
    fn reader_rejects_oversized_and_unknown_streams() {
        let mut reader = ChunkReader::new();
        // Type 0 header announcing 2 MiB.
        reader.feed(&[0x03, 0, 0, 0, 0x20, 0x00, 0x00, 0x14, 0, 0, 0, 0]);
        assert_eq!(reader.next_message(), Err(ChunkError::MessageTooLarge));

        let mut reader = ChunkReader::new();
        reader.feed(&[0xC7]);
        assert_eq!(reader.next_message(), Err(ChunkError::UnknownChunkStream));

        let mut reader = ChunkReader::new();
        let writer = ChunkWriter::new();
        for csid in 2..(2 + u32::try_from(MAX_INBOUND_STREAMS).unwrap()) {
            reader.feed(&written(&writer, header(csid, 0), &[1]));
        }
        assert_eq!(read_all(&mut reader).len(), MAX_INBOUND_STREAMS);
        reader.feed(&written(&writer, header(200, 0), &[1]));
        assert_eq!(reader.next_message(), Err(ChunkError::TooManyChunkStreams));
    }

    #[test]
    fn zero_length_messages_complete_at_once() {
        let writer = ChunkWriter::new();
        let mut reader = ChunkReader::new();
        reader.feed(&written(&writer, header(2, 7), &[]));
        let messages = read_all(&mut reader);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].payload.len(), 0);
    }
}
