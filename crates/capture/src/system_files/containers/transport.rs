//! MPEG transport streams (ISO/IEC 13818-1): `.ts` files and what
//! encoders send over the network.
//!
//! The program map says which stream is what; the packets of one of them
//! are then put together again. A place in a file is found by halving it,
//! as the stream carries its clock but no index.

use std::collections::VecDeque;

use openrecord_media_core::bitstream::{h264_nal, h264_nal_type, hevc_nal_type, split_annex_b};

use super::super::media::{nanos, Codec, Container, Layout, Packet, Track, Trouble};
use super::super::source::{peek, Source};
use super::elementary::AdtsHeader;

/// Bytes of a packet, and the byte each starts with.
const PACKET: usize = 188;
const SYNC: u8 = 0x47;

/// Units of the stream's clock in one second.
const CLOCK: u32 = 90_000;

/// Bytes gone through for the streams and their first times.
const HEADER: u64 = 768 << 10;

/// Largest picture taken.
const MOST: usize = 64 << 20;

/// Whether a file that starts with `head` is one.
pub(super) fn is_one(head: &[u8]) -> bool {
    first_packet(head).is_some()
}

/// Where the first of three packets in a row starts in `bytes`.
fn first_packet(bytes: &[u8]) -> Option<usize> {
    (0..PACKET.min(bytes.len())).find(|&at| {
        [0, 1, 2]
            .iter()
            .all(|number| bytes.get(at + number * PACKET) == Some(&SYNC))
    })
}

/// A stream of the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stream {
    pid: u16,
    codec: Codec,
}

/// One packet of the transport.
struct Piece {
    pid: u16,
    starts: bool,
    /// The packets of the stream before it were lost or cut.
    counter: u8,
    data: Vec<u8>,
}

/// The times of a packet of the stream, in its clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Times {
    shown: u64,
    decoded: u64,
}

/// An open transport stream.
pub(super) struct Transport {
    source: Box<dyn Source>,
    tracks: Vec<Track>,
    streams: Vec<Stream>,
    /// Where the first packet is.
    first: u64,
    /// The clock at the start of the file.
    base: u64,
    length_ns: Option<u64>,
    at: u64,
    /// What is put together of the track read: where its first packet is,
    /// its times and its bytes.
    part: Option<(u64, Option<Times>, Vec<u8>)>,
    counter: Option<u8>,
    waiting: VecDeque<Packet>,
    /// Where what waits starts in the file.
    from: u64,
    /// The start of a sound frame the next packet goes on with.
    rest: Vec<u8>,
    /// The time after the last sound frame.
    next: i64,
}

impl Transport {
    pub(super) fn open(mut source: Box<dyn Source>) -> Result<Self, Trouble> {
        let head = peek(source.as_mut(), 0, 4 * PACKET)?;
        let first = first_packet(&head).ok_or(Trouble::Unknown)? as u64;
        let mut stream = Self {
            source,
            tracks: Vec::new(),
            streams: Vec::new(),
            first,
            base: 0,
            length_ns: None,
            at: first,
            part: None,
            counter: None,
            waiting: VecDeque::new(),
            from: first,
            rest: Vec::new(),
            next: 0,
        };
        stream.header()?;
        if stream.source.goes_back() {
            stream.length_ns = stream.measured()?;
        }
        stream.at = first;
        Ok(stream)
    }

    /// The packet at `self.at`, which moves after it; `None` at the end.
    fn piece(&mut self) -> Result<Option<Piece>, Trouble> {
        let mut bytes = peek(self.source.as_mut(), self.at, PACKET)?;
        if bytes.len() < PACKET {
            return Ok(None);
        }
        if bytes[0] != SYNC {
            // Lost in the middle: take it up again where three follow.
            let more = peek(self.source.as_mut(), self.at, 64 << 10)?;
            let Some(skipped) = (0..more.len().saturating_sub(3 * PACKET))
                .step_by(PACKET)
                .find_map(|from| first_packet(&more[from..]).map(|at| from + at))
            else {
                return Ok(None);
            };
            self.at += skipped as u64;
            bytes = more[skipped..skipped + PACKET].to_vec();
        }
        self.at += PACKET as u64;
        let has = bytes[3] >> 4 & 3;
        let from = match has {
            1 => 4,
            3 => 5 + usize::from(bytes[4]),
            _ => PACKET,
        };
        let pid = u16::from(bytes[1] & 0x1F) << 8 | u16::from(bytes[2]);
        Ok(Some(Piece {
            // A damaged packet is as good as lost.
            pid: if bytes[1] & 0x80 == 0 { pid } else { 0x1FFF },
            starts: bytes[1] & 0x40 != 0,
            counter: bytes[3] & 15,
            data: bytes.split_off(from.min(PACKET)),
        }))
    }

    /// Find the streams of the first program and the start of its clock.
    fn header(&mut self) -> Result<(), Trouble> {
        let mut map = None;
        let mut section = Vec::new();
        let mut firsts: Vec<Option<u64>> = Vec::new();
        while self.at - self.first < HEADER {
            let Some(piece) = self.piece()? else {
                break;
            };
            if self.streams.is_empty() {
                if piece.pid != map.unwrap_or(0) {
                    continue;
                }
                if piece.starts {
                    let skip = piece.data.first().map_or(0, |&skip| usize::from(skip));
                    section = piece.data.get(1 + skip..).unwrap_or(&[]).to_vec();
                } else if !section.is_empty() {
                    section.extend_from_slice(&piece.data);
                }
                let Some(table) = whole_section(&section) else {
                    continue;
                };
                if map.is_none() {
                    map = programs(table);
                } else {
                    self.streams = streams(table);
                    if self.streams.is_empty() {
                        return Ok(());
                    }
                    firsts = vec![None; self.streams.len()];
                }
                section.clear();
                continue;
            }
            let number = self
                .streams
                .iter()
                .position(|stream| stream.pid == piece.pid);
            if let Some(number) = number.filter(|_| piece.starts) {
                if let Some((Some(times), _)) = pes(&piece.data) {
                    firsts[number] =
                        Some(firsts[number].map_or(times.shown, |shown| shown.min(times.shown)));
                }
            }
            if firsts.iter().all(Option::is_some) {
                break;
            }
        }
        if map.is_none() {
            return Err(Trouble::Damaged("says nothing of its streams"));
        }
        self.base = firsts.into_iter().flatten().min().unwrap_or(0);
        for stream in &self.streams {
            let mut track = Track::new(stream.codec);
            if matches!(stream.codec, Codec::H264 | Codec::Hevc) {
                track.layout = Layout::StartCodes;
            }
            self.tracks.push(track);
        }
        Ok(())
    }

    /// The time `clock` of the stream, from the start of the file. The
    /// clock starts again from 0 every 26 hours.
    fn nanos(&self, clock: u64) -> i64 {
        const AGAIN: i64 = 1 << 33;
        #[allow(clippy::cast_possible_wrap)] // 33 bits
        let from = (clock.wrapping_sub(self.base) & ((1 << 33) - 1)) as i64;
        // Just before the start rather than hours after it.
        let from = if from > AGAIN - 60 * i64::from(CLOCK) {
            from - AGAIN
        } else {
            from
        };
        nanos(from, CLOCK)
    }

    /// The time of the first packet of `track` that starts at `at` or
    /// after it, before `end`.
    fn time_after(&mut self, track: usize, at: u64, end: u64) -> Result<Option<i64>, Trouble> {
        self.at = self.first + (at - self.first).next_multiple_of(PACKET as u64);
        while self.at < end {
            let Some(piece) = self.piece()? else {
                break;
            };
            if piece.starts && piece.pid == self.streams[track].pid {
                if let Some((Some(times), _)) = pes(&piece.data) {
                    return Ok(Some(self.nanos(times.shown)));
                }
            }
        }
        Ok(None)
    }

    /// How long the file is: up to the last time in its last bytes.
    fn measured(&mut self) -> Result<Option<u64>, Trouble> {
        let end = self.source.length().unwrap_or(0);
        let mut last = 0;
        for track in 0..self.streams.len() {
            let mut at = end.saturating_sub(4 << 20).max(self.first);
            while let Some(time) = self.time_after(track, at, end)? {
                last = last.max(time);
                at = self.at;
            }
        }
        Ok(u64::try_from(last).ok().filter(|last| *last > 0))
    }

    /// What `track` put together so far, once whole, as packets.
    fn finish(&mut self, track: usize) {
        let Some((from, times, data)) = self.part.take() else {
            return;
        };
        self.from = from;
        let codec = self.streams[track].codec;
        let at = times.map(|times| self.nanos(times.shown));
        if codec == Codec::Aac {
            self.adts(at, data);
            return;
        }
        let Some(times) = times else {
            return;
        };
        self.waiting.push_back(Packet {
            at: self.nanos(times.shown),
            from: Some(self.nanos(times.decoded)),
            lasts: None,
            key: !codec.is_video() || is_key(codec, &data),
            padding: 0,
            data,
        });
    }

    /// Cut `data` into its ADTS frames: one may go on in the next packet.
    fn adts(&mut self, at: Option<i64>, data: Vec<u8>) {
        // A frame begun before is of the time before.
        let mut at = at;
        let mut left = std::mem::take(&mut self.rest);
        let begun = left.len();
        left.extend(data);
        // What goes on from before a place gone to is not a frame.
        let mut from = if begun == 0 { first_frame(&left) } else { 0 };
        while let Some(header) = AdtsHeader::read(&left[from..]) {
            let Some(frame) = left.get(from..from + header.frame) else {
                break;
            };
            if from >= begun {
                if let Some(at) = at.take() {
                    self.next = at;
                }
            }
            let samples = i64::try_from(header.samples()).unwrap_or(0);
            let lasts = nanos(samples, header.rate());
            self.waiting.push_back(Packet {
                at: self.next,
                from: None,
                lasts: u64::try_from(lasts).ok(),
                key: true,
                padding: 0,
                data: frame.to_vec(),
            });
            self.next += lasts;
            from += header.frame;
        }
        // Not a frame: it is taken up again at the next packet.
        let whole = left.len() - from < 7 || AdtsHeader::read(&left[from..]).is_some();
        self.rest = if whole {
            left.split_off(from)
        } else {
            Vec::new()
        };
    }

    fn forget(&mut self) {
        self.part = None;
        self.counter = None;
        self.waiting.clear();
        self.rest.clear();
    }
}

/// Where the first whole ADTS frame of `data` starts: one the next follows.
fn first_frame(data: &[u8]) -> usize {
    (0..data.len())
        .find(|&at| {
            AdtsHeader::read(&data[at..]).is_some_and(|header| {
                let next = data.get(at + header.frame..).unwrap_or(&[]);
                next.len() < 7 || AdtsHeader::read(next).is_some()
            })
        })
        .unwrap_or(0)
}

/// The section at the start of `bytes` when it is all there, without its
/// checksum.
fn whole_section(bytes: &[u8]) -> Option<&[u8]> {
    let size = usize::from(*bytes.get(1)? & 0x0F) << 8 | usize::from(*bytes.get(2)?);
    bytes.get(..3 + size)?.get(..(size + 3).checked_sub(4)?)
}

/// The packets that map the first program, from the table of programs.
fn programs(table: &[u8]) -> Option<u16> {
    if table.first() != Some(&0) {
        return None;
    }
    table
        .get(8..)?
        .as_chunks::<4>()
        .0
        .iter()
        .find_map(|program| {
            let number = u16::from_be_bytes([program[0], program[1]]);
            let pid = u16::from_be_bytes([program[2], program[3]]) & 0x1FFF;
            (number != 0).then_some(pid)
        })
}

/// The streams of a program map.
fn streams(table: &[u8]) -> Vec<Stream> {
    let two = |bytes: &[u8]| usize::from(bytes[0] & 0x0F) << 8 | usize::from(bytes[1]);
    let Some(skip) = table.get(10..12).map(two) else {
        return Vec::new();
    };
    let mut rest = table.get(12 + skip..).unwrap_or(&[]);
    let mut streams = Vec::new();
    while let Some((&[kind, pid @ .., _, _], _)) = rest.split_first_chunk::<5>() {
        let size = two(&rest[3..5]);
        let about = rest.get(5..5 + size).unwrap_or(&[]);
        rest = rest.get(5 + size..).unwrap_or(&[]);
        let registered = |name: &[u8; 4]| {
            about
                .windows(6)
                .any(|part| part[0] == 5 && part[2..] == name[..])
        };
        let codec = match kind {
            0x1B => Codec::H264,
            0x24 => Codec::Hevc,
            0x01 => Codec::OtherVideo(Some("MPEG-1")),
            0x02 => Codec::OtherVideo(Some("MPEG-2")),
            0x10 => Codec::OtherVideo(Some("MPEG-4 Part 2")),
            0x0F => Codec::Aac,
            0x03 | 0x04 => Codec::Mp3,
            0x06 if registered(b"HEVC") => Codec::Hevc,
            0x06 if registered(b"AV01") => Codec::OtherVideo(Some("AV1")),
            0x06 if registered(b"Opus") => Codec::OtherSound,
            0x11 | 0x81 | 0x87 => Codec::OtherSound,
            _ => continue,
        };
        streams.push(Stream {
            pid: u16::from_be_bytes(pid) & 0x1FFF,
            codec,
        });
    }
    streams
}

/// The times of the packet of a stream that starts with `bytes`, and where
/// what it holds starts.
fn pes(bytes: &[u8]) -> Option<(Option<Times>, usize)> {
    if !bytes.starts_with(&[0, 0, 1]) {
        return None;
    }
    let (&flags, &header) = (bytes.get(7)?, bytes.get(8)?);
    let time = |at: usize| {
        let field = bytes.get(at..at + 5)?;
        Some(
            u64::from(field[0] >> 1 & 7) << 30
                | u64::from(field[1]) << 22
                | u64::from(field[2] >> 1) << 15
                | u64::from(field[3]) << 7
                | u64::from(field[4] >> 1),
        )
    };
    let shown = if flags & 0x80 == 0 { None } else { time(9) };
    let decoded = if flags & 0x40 == 0 { None } else { time(14) };
    let times = shown.map(|shown| Times {
        shown,
        decoded: decoded.unwrap_or(shown),
    });
    Some((times, 9 + usize::from(header)))
}

/// Whether the picture `data` can be decoded without the ones before it.
fn is_key(codec: Codec, data: &[u8]) -> bool {
    let Ok(units) = split_annex_b(data) else {
        return false;
    };
    units.iter().any(|unit| match codec {
        Codec::H264 => matches!(h264_nal_type(unit), h264_nal::IDR | h264_nal::SPS),
        _ => (16..=21).contains(&hevc_nal_type(unit)),
    })
}

impl Container for Transport {
    fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    fn length_ns(&self) -> Option<u64> {
        self.length_ns
    }

    fn next(&mut self, track: usize) -> Result<Option<Packet>, Trouble> {
        let pid = self.streams[track].pid;
        while self.waiting.is_empty() {
            let place = self.at;
            let Some(piece) = self.piece()? else {
                self.finish(track);
                break;
            };
            if piece.pid != pid || piece.data.is_empty() {
                continue;
            }
            let follows = self.counter.map(|counter| (counter + 1) & 15);
            if self.counter == Some(piece.counter) {
                // Sent twice.
                continue;
            }
            self.counter = Some(piece.counter);
            if follows.is_some_and(|follows| follows != piece.counter) {
                // One was lost, and with it the picture.
                self.part = None;
                self.rest.clear();
            }
            if piece.starts {
                self.finish(track);
                let (times, from) = pes(&piece.data).unwrap_or((None, 0));
                let data = piece.data.get(from..).unwrap_or(&[]).to_vec();
                self.part = Some((place, times, data));
            } else if let Some((_, _, data)) = &mut self.part {
                data.extend_from_slice(&piece.data);
                if data.len() > MOST {
                    return Err(Trouble::Damaged("has too large a picture"));
                }
            }
        }
        Ok(self.waiting.pop_front())
    }

    fn seek(&mut self, track: usize, at: i64) -> Result<(), Trouble> {
        self.forget();
        let end = self.source.length().unwrap_or(0);
        let mut low = self.first;
        let mut high = end;
        while high.saturating_sub(low) > 256 << 10 {
            let middle = low + (high - low) / 2;
            match self.time_after(track, middle, end)? {
                Some(time) if time <= at => low = middle,
                _ => high = middle,
            }
        }
        // Then back until a key picture shown at or before it is found.
        let mut back = 0;
        loop {
            let from = low.saturating_sub(back).max(self.first);
            let mut found = None;
            self.forget();
            self.at = self.first + (from - self.first).next_multiple_of(PACKET as u64);
            while let Some(packet) = self.next(track)? {
                if packet.key && packet.at <= at {
                    found = Some(self.from);
                }
                if packet.at > at.saturating_add(500_000_000) {
                    break;
                }
            }
            if found.is_some() || from == self.first {
                self.forget();
                self.at = found.unwrap_or(self.first);
                return Ok(());
            }
            back = (back * 2).max(2 << 20);
        }
    }
}

#[cfg(test)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
mod tests {
    use super::*;

    #[test]
    fn the_times_of_a_packet_are_read() {
        // 0x21 marks a time alone; 900 000 units is ten seconds.
        let shown = 900_000_u64;
        let field = [
            0x21 | ((shown >> 30) as u8) << 1,
            (shown >> 22) as u8,
            ((shown >> 15) as u8) << 1 | 1,
            (shown >> 7) as u8,
            (shown as u8) << 1 | 1,
        ];
        let packet = [&[0, 0, 1, 0xE0, 0, 0, 0x80, 0x80, 5][..], &field].concat();
        let times = Times {
            shown,
            decoded: shown,
        };
        assert_eq!(pes(&packet), Some((Some(times), 14)));
        assert_eq!(pes(&packet[..12]), Some((None, 14)), "cut short");
        assert_eq!(pes(&[0, 0, 2]), None);
    }

    #[test]
    fn a_program_map_names_its_streams() {
        let mut table = vec![2, 0xB0, 0, 0, 1, 0xC1, 0, 0, 0xE1, 0, 0xF0, 0];
        table.extend([0x1B, 0xE1, 0x00, 0xF0, 0]);
        table.extend([0x0F, 0xE1, 0x01, 0xF0, 0]);
        table.extend([0x06, 0xE1, 0x02, 0xF0, 6, 5, 4]);
        table.extend(b"HEVC");
        let found: Vec<_> = streams(&table).iter().map(|s| (s.pid, s.codec)).collect();
        let expected = [(256, Codec::H264), (257, Codec::Aac), (258, Codec::Hevc)];
        assert_eq!(found, expected);
    }
}
