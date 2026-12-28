//! Ogg files (RFC 3533) that hold Opus (RFC 7845).

use std::collections::VecDeque;

use super::super::media::{nanos, Codec, Container, Packet, Track, Trouble};
use super::super::source::{peek, Source};

/// Whether a file that starts with `head` is one.
pub(super) fn is_one(head: &[u8]) -> bool {
    head.starts_with(b"OggS")
}

/// The header of a page.
struct Page {
    /// Samples of the stream up to its end; `None` when no packet ends in
    /// it.
    until: Option<i64>,
    serial: u32,
    /// Whether its first packet started in the page before.
    goes_on: bool,
    /// The bytes of its lacing.
    lacing: Vec<u8>,
    /// Where its packets start, and where the page after it does.
    from: u64,
    end: u64,
}

fn page(source: &mut dyn Source, at: u64) -> Result<Option<Page>, Trouble> {
    let header = peek(source, at, 27 + 255)?;
    if header.len() < 27 {
        return Ok(None);
    }
    if !is_one(&header) {
        return Err(Trouble::Damaged("has a damaged page"));
    }
    let mut until = [0; 8];
    until.copy_from_slice(&header[6..14]);
    let mut serial = [0; 4];
    serial.copy_from_slice(&header[14..18]);
    let until = i64::from_le_bytes(until);
    let count = usize::from(header[26]);
    let Some(lacing) = header.get(27..27 + count) else {
        return Ok(None);
    };
    let from = at + 27 + count as u64;
    let size: u64 = lacing.iter().map(|&byte| u64::from(byte)).sum();
    Ok(Some(Page {
        until: (until >= 0).then_some(until),
        serial: u32::from_le_bytes(serial),
        goes_on: header[5] & 1 != 0,
        lacing: lacing.to_vec(),
        from,
        end: from + size,
    }))
}

/// Samples of an Opus packet at 48 kHz (RFC 6716 3.1).
pub(crate) fn samples(packet: &[u8]) -> i64 {
    let Some(&first) = packet.first() else {
        return 0;
    };
    let mode = first >> 3;
    let frame = match mode {
        0..=11 => [480, 960, 1_920, 2_880][usize::from(mode & 3)],
        12..=15 => [480, 960][usize::from(mode & 1)],
        _ => [120, 240, 480, 960][usize::from(mode & 3)],
    };
    let frames = match first & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => packet.get(1).map_or(0, |count| i64::from(count & 0x3F)),
    };
    frame * frames
}

/// An open Ogg file.
pub(super) struct Ogg {
    source: Box<dyn Source>,
    track: Track,
    serial: u32,
    /// Samples the encoder added at the start.
    skip: i64,
    /// Samples of the stream, once known.
    until: Option<i64>,
    /// The sample the first packet starts at: not 0 in a file cut out of a
    /// longer one.
    first: i64,
    /// Where the pages of sound are, by the samples up to their end.
    places: Vec<(i64, u64)>,
    from: u64,
    at: u64,
    /// The start of a packet the next page goes on with.
    part: Vec<u8>,
    waiting: VecDeque<Packet>,
    /// The end of the last packet, in samples, when it is known.
    next: Option<i64>,
}

impl Ogg {
    pub(super) fn open(mut source: Box<dyn Source>) -> Result<Self, Trouble> {
        let mut at = 0;
        // Each stream starts with a page of its own.
        let (serial, head) = loop {
            let found = page(source.as_mut(), at)?.ok_or(Trouble::Unknown)?;
            #[allow(clippy::cast_possible_truncation)] // under 64 KiB
            let head = peek(
                source.as_mut(),
                found.from,
                (found.end - found.from) as usize,
            )?;
            at = found.end;
            if head.starts_with(b"OpusHead") && head.len() >= 19 {
                break (found.serial, head);
            }
            if at > 1 << 20 {
                return Err(Trouble::Unknown);
            }
        };
        let mut track = Track::new(Codec::Opus);
        track.rate = 48_000;
        track.channels = u16::from(head[9]);
        let skip = i64::from(u16::from_le_bytes([head[10], head[11]]));
        track.setup = head;
        // The page of the tags, which may go on over others.
        loop {
            let found = page(source.as_mut(), at)?.ok_or(Trouble::Damaged("has no sound"))?;
            at = found.end;
            if found.serial == serial && found.lacing.last().is_some_and(|last| *last < 255) {
                break;
            }
        }
        let mut file = Self {
            source,
            track,
            serial,
            skip,
            until: None,
            first: 0,
            places: Vec::new(),
            from: at,
            at,
            part: Vec::new(),
            waiting: VecDeque::new(),
            next: None,
        };
        if file.source.goes_back() {
            file.walk()?;
        }
        file.rewind();
        Ok(file)
    }

    /// Find every page of the sound, by the headers.
    fn walk(&mut self) -> Result<(), Trouble> {
        let mut at = self.from;
        while let Ok(Some(found)) = page(self.source.as_mut(), at) {
            if found.serial == self.serial {
                if let Some(until) = found.until {
                    self.places.push((until, at));
                }
            }
            at = found.end;
        }
        self.until = self.places.last().map(|&(until, _)| until);
        if !self.places.is_empty() {
            // The first page ends where it says: what it holds tells where
            // it starts, unless it is the last one too.
            self.rewind();
            self.next = Some(0);
            self.read_page()?;
            let held: i64 = self
                .waiting
                .iter()
                .map(|packet| samples(&packet.data))
                .sum();
            if self.places.len() > 1 {
                self.first = (self.places[0].0 - held).max(0);
            }
        }
        Ok(())
    }

    fn rewind(&mut self) {
        self.at = self.from;
        self.part.clear();
        self.waiting.clear();
        self.next = Some(self.first);
    }

    /// Take the packets of the next page. `false` at the end.
    fn read_page(&mut self) -> Result<bool, Trouble> {
        let Some(found) = page(self.source.as_mut(), self.at)? else {
            return Ok(false);
        };
        self.at = found.end;
        if found.serial != self.serial {
            return Ok(true);
        }
        #[allow(clippy::cast_possible_truncation)] // under 64 KiB
        let held = (found.end - found.from) as usize;
        let data = peek(self.source.as_mut(), found.from, held)?;
        if data.len() < held {
            return Ok(false);
        }
        if !found.goes_on {
            self.part.clear();
        }
        // Gone to in the middle of a packet: its end is of no use.
        let mut lost = found.goes_on && self.part.is_empty();
        let mut packets = Vec::new();
        let mut at = 0;
        for &size in &found.lacing {
            let size = usize::from(size);
            self.part.extend_from_slice(&data[at..at + size]);
            at += size;
            if size < 255 {
                let packet = std::mem::take(&mut self.part);
                if !std::mem::take(&mut lost) {
                    packets.push(packet);
                }
            }
        }
        if self.part.len() > 1 << 20 {
            return Err(Trouble::Damaged("has too large a packet"));
        }
        let count: i64 = packets.iter().map(|packet| samples(packet)).sum();
        let mut next = match (self.next, found.until) {
            (Some(next), _) => next,
            (None, Some(until)) => until - count,
            (None, None) => return Ok(true),
        };
        let last = packets.len().saturating_sub(1);
        for (number, data) in packets.into_iter().enumerate() {
            let lasts = samples(&data);
            let end = next + lasts;
            // The last page says how much of its last packet to give.
            let over = match (found.until, self.until) {
                (Some(until), Some(all)) if until == all && number == last => end - until,
                _ => 0,
            };
            self.waiting.push_back(Packet {
                at: nanos(next - self.first - self.skip, 48_000),
                from: None,
                lasts: u64::try_from(nanos(lasts, 48_000)).ok(),
                key: true,
                padding: u64::try_from(nanos(over.clamp(0, lasts), 48_000)).unwrap_or(0),
                data,
            });
            next = end;
        }
        self.next = Some(next);
        Ok(true)
    }
}

impl Container for Ogg {
    fn tracks(&self) -> &[Track] {
        std::slice::from_ref(&self.track)
    }

    fn length_ns(&self) -> Option<u64> {
        let samples = self.until? - self.first - self.skip;
        u64::try_from(nanos(samples, 48_000)).ok()
    }

    fn next(&mut self, _track: usize) -> Result<Option<Packet>, Trouble> {
        while self.waiting.is_empty() {
            if !self.read_page()? {
                return Ok(None);
            }
        }
        Ok(self.waiting.pop_front())
    }

    fn seek(&mut self, _track: usize, at: i64) -> Result<(), Trouble> {
        self.rewind();
        let wanted = i128::from(at) * 48_000 / 1_000_000_000;
        let wanted = i64::try_from(wanted).unwrap_or(i64::MAX);
        let wanted = wanted.saturating_add(self.first + self.skip);
        // The page after the last one that ends at or before it, less one
        // for a packet that lies across both.
        let after = self.places.partition_point(|&(until, _)| until <= wanted);
        if after >= 2 {
            let (until, _) = self.places[after - 2];
            self.at = self.places[after - 1].1;
            self.next = Some(until);
        }
        // A packet that goes on from the page before is lost, and its
        // samples with it: the page is counted from its end.
        if let Some(found) = page(self.source.as_mut(), self.at)? {
            if found.goes_on {
                self.next = None;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::samples;

    #[test]
    fn the_first_byte_says_how_long_a_packet_is() {
        assert_eq!(samples(&[0xFC]), 960, "20 ms of CELT in stereo");
        assert_eq!(samples(&[0xE1]), 240, "twice 2.5 ms");
        assert_eq!(samples(&[0x1B, 2]), 5_760, "twice 60 ms");
        assert_eq!(samples(&[]), 0);
    }
}
