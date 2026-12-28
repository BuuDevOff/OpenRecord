//! FLAC files (RFC 9639): their frames found one after another.
//!
//! A frame does not say how long it is. The next one is where its header
//! starts: the sync code, a right checksum, and the number that follows.

use openrecord_media_core::flac::{crc8, read_stream_info, StreamInfo};

use super::super::super::media::{nanos, Codec, Container, Packet, Track, Trouble};
use super::super::super::source::{peek, take, Source};

/// Largest frame looked for when the file does not say.
const MOST: usize = 4 << 20;

/// Largest metadata taken: covers are kept there.
const MOST_METADATA: u64 = 64 << 20;

/// Bytes looked at at once.
const STEP: usize = 16 << 10;

/// The header of a frame: its first sample and how many it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Header {
    first: u64,
    samples: u32,
    length: usize,
}

impl Header {
    fn read(bytes: &[u8], info: &StreamInfo) -> Option<Self> {
        let &[a, b, c, d] = bytes.first_chunk()?;
        if a != 0xFF || b & 0xFE != 0xF8 || d & 1 != 0 || d >> 4 > 10 || d >> 1 & 7 == 3 {
            return None;
        }
        let first = *bytes.get(4)?;
        let more = match first.leading_ones() {
            0 => 0,
            1 | 8 => return None,
            ones => ones as usize - 1,
        };
        let mut number =
            u64::from(first) & (0x7F_u64 >> more.saturating_add(usize::from(more > 0)));
        for &byte in bytes.get(5..5 + more)? {
            if byte & 0xC0 != 0x80 {
                return None;
            }
            number = number << 6 | u64::from(byte & 0x3F);
        }
        let mut at = 5 + more;
        let samples = match c >> 4 {
            0 => return None,
            1 => 192,
            code @ 2..=5 => 576 << (code - 2),
            6 => {
                at += 1;
                u32::from(*bytes.get(at - 1)?) + 1
            }
            7 => {
                at += 2;
                u32::from(u16::from_be_bytes([
                    *bytes.get(at - 2)?,
                    *bytes.get(at - 1)?,
                ])) + 1
            }
            code => 256 << (code - 8),
        };
        at += match c & 15 {
            12 => 1,
            13 | 14 => 2,
            15 => return None,
            _ => 0,
        };
        if crc8(bytes.get(..at)?) != *bytes.get(at)? {
            return None;
        }
        let first = if b & 1 == 1 {
            number
        } else {
            number * u64::from(info.max_block_size)
        };
        Some(Self {
            first,
            samples,
            length: at + 1,
        })
    }
}

/// An open FLAC file.
pub(super) struct Flac {
    source: Box<dyn Source>,
    track: Track,
    info: StreamInfo,
    /// Where the first frame is.
    from: u64,
    at: u64,
}

impl Flac {
    pub(super) fn open(mut source: Box<dyn Source>, from: u64) -> Result<Self, Trouble> {
        let mut at = from + 4;
        loop {
            let header = take(source.as_mut(), at, 4)?;
            let size = u32::from_be_bytes([0, header[1], header[2], header[3]]);
            at += 4 + u64::from(size);
            if header[0] & 0x80 != 0 {
                break;
            }
            if at - from > MOST_METADATA {
                return Err(Trouble::Damaged("has too much metadata"));
            }
        }
        #[allow(clippy::cast_possible_truncation)] // under MOST_METADATA
        let head = take(source.as_mut(), from, (at - from) as usize)?;
        let (info, _) =
            read_stream_info(&head).map_err(|_| Trouble::Damaged("has a damaged header"))?;
        let mut track = Track::new(Codec::Flac);
        track.rate = info.sample_rate;
        track.channels = u16::from(info.channels);
        track.setup = info.to_flac_header();
        Ok(Self {
            source,
            track,
            info,
            from: at,
            at,
        })
    }

    /// The first frame at `at` or after it that `right` takes, looked for
    /// in `most` bytes.
    fn find(
        &mut self,
        at: u64,
        most: usize,
        right: impl Fn(&Header) -> bool,
    ) -> Result<Option<(u64, Header)>, Trouble> {
        let mut looked = 0;
        while looked < most {
            let bytes = peek(self.source.as_mut(), at + looked as u64, STEP)?;
            for from in 0..bytes.len().saturating_sub(1) {
                if bytes[from] == 0xFF && bytes[from + 1] & 0xFE == 0xF8 {
                    if let Some(header) = Header::read(&bytes[from..], &self.info) {
                        if right(&header) {
                            return Ok(Some((at + (looked + from) as u64, header)));
                        }
                    }
                }
            }
            if bytes.len() < STEP {
                break;
            }
            // A header is 16 bytes at most: it may lie across both.
            looked += STEP - 16;
        }
        Ok(None)
    }
}

impl Container for Flac {
    fn tracks(&self) -> &[Track] {
        std::slice::from_ref(&self.track)
    }

    fn length_ns(&self) -> Option<u64> {
        let samples = i64::try_from(self.info.total_samples).ok()?;
        (samples > 0)
            .then(|| u64::try_from(nanos(samples, self.info.sample_rate)).ok())
            .flatten()
    }

    fn next(&mut self, _track: usize) -> Result<Option<Packet>, Trouble> {
        let Some((at, header)) = self.find(self.at, MOST, |_| true)? else {
            return Ok(None);
        };
        let most = match self.info.max_frame_size as usize {
            0 => MOST,
            most => most.saturating_add(16),
        };
        let follows = header.first + u64::from(header.samples);
        let after = self.find(at + header.length as u64, most, |next| {
            next.first == follows
        })?;
        let length = after.map_or(most, |(next, _)| usize::try_from(next - at).unwrap_or(most));
        let data = peek(self.source.as_mut(), at, length)?;
        self.at = at + data.len() as u64;
        if after.is_none() && self.info.max_frame_size > 0 {
            // The last one, or one before damage: go on after its header.
            self.at = at + header.length as u64;
            let rest = self.find(self.at, MOST, |next| next.first > header.first)?;
            self.at = rest.map_or(u64::MAX / 2, |(next, _)| next);
        }
        Ok(Some(Packet {
            at: nanos(
                i64::try_from(header.first).unwrap_or(i64::MAX),
                self.info.sample_rate,
            ),
            from: None,
            lasts: None,
            key: true,
            padding: 0,
            data,
        }))
    }

    fn seek(&mut self, _track: usize, at: i64) -> Result<(), Trouble> {
        let at = u128::try_from(at).unwrap_or(0);
        let wanted = at * u128::from(self.info.sample_rate) / 1_000_000_000;
        let wanted = u64::try_from(wanted).unwrap_or(u64::MAX);
        let mut low = self.from;
        let mut high = self.source.length().unwrap_or(low);
        while high - low > STEP as u64 {
            let middle = low + (high - low) / 2;
            match self.find(middle, MOST, |_| true)? {
                Some((_, header)) if header.first <= wanted => low = middle,
                _ => high = middle,
            }
        }
        self.at = low;
        while let Some((place, header)) = self.find(self.at, MOST, |_| true)? {
            if header.first + u64::from(header.samples) > wanted {
                self.at = place;
                break;
            }
            self.at = place + header.length as u64;
        }
        Ok(())
    }
}
