//! AAC in ADTS frames (ISO/IEC 14496-3 1.A.3), as `.aac` files hold it.

use super::super::super::media::{nanos, Codec, Container, Packet, Track, Trouble};
use super::super::super::source::{peek, Source};

/// The header of an ADTS frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_field_names)]
pub(crate) struct Header {
    /// `audioObjectType`: 2 for AAC-LC.
    pub(crate) object: u8,
    pub(crate) rate_index: u8,
    pub(crate) channels: u8,
    /// Bytes of the header, and of the whole frame.
    pub(crate) header: usize,
    pub(crate) frame: usize,
    /// Blocks of 1024 samples in it.
    pub(crate) blocks: u8,
}

impl Header {
    /// The rates by their index in a header.
    pub(crate) const RATES: [u32; 13] = [
        96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025,
        8_000, 7_350,
    ];

    pub(crate) fn read(bytes: &[u8]) -> Option<Self> {
        let &[a, b, c, d, e, f, g] = bytes.first_chunk()?;
        if a != 0xFF || b & 0xF6 != 0xF0 {
            return None;
        }
        let header = if b & 1 == 0 { 9 } else { 7 };
        let frame = usize::from(d & 3) << 11 | usize::from(e) << 3 | usize::from(f >> 5);
        let rate_index = c >> 2 & 15;
        (frame > header && usize::from(rate_index) < Self::RATES.len()).then_some(Self {
            object: (c >> 6) + 1,
            rate_index,
            channels: (c & 1) << 2 | d >> 6,
            header,
            frame,
            blocks: (g & 3) + 1,
        })
    }

    pub(crate) fn rate(&self) -> u32 {
        Self::RATES[usize::from(self.rate_index)]
    }

    /// Samples of the frame, in the rate of the header.
    pub(crate) fn samples(&self) -> u64 {
        u64::from(self.blocks) * 1_024
    }
}

/// Whether `bytes` starts with a frame, followed by another or by the end.
pub(super) fn is_one(bytes: &[u8]) -> bool {
    Header::read(bytes).is_some_and(|first| match bytes.get(first.frame..) {
        Some(next) if next.len() >= 7 => {
            Header::read(next).is_some_and(|next| next.rate_index == first.rate_index)
        }
        _ => true,
    })
}

/// A place is kept every this many frames.
const STEP: usize = 64;

/// An open ADTS file.
pub(super) struct Adts {
    source: Box<dyn Source>,
    track: Track,
    /// Every [`STEP`]th frame: its place and its first sample.
    places: Vec<(u64, u64)>,
    samples: Option<u64>,
    at: u64,
    next: u64,
}

impl Adts {
    pub(super) fn open(mut source: Box<dyn Source>, from: u64) -> Result<Self, Trouble> {
        let head = peek(source.as_mut(), from, 16)?;
        let header = Header::read(&head).ok_or(Trouble::Unknown)?;
        let mut track = Track::new(Codec::Aac);
        track.rate = header.rate();
        track.channels = u16::from(header.channels);
        let mut file = Self {
            source,
            track,
            places: vec![(from, 0)],
            samples: None,
            at: from,
            next: 0,
        };
        if file.source.goes_back() {
            file.walk()?;
        }
        Ok(file)
    }

    /// Find every frame, by the headers.
    fn walk(&mut self) -> Result<(), Trouble> {
        let (mut at, mut sample) = self.places[0];
        for number in 0_usize.. {
            let Some(header) = Header::read(&peek(self.source.as_mut(), at, 16)?) else {
                break;
            };
            if number > 0 && number % STEP == 0 {
                self.places.push((at, sample));
            }
            at += header.frame as u64;
            sample += header.samples();
        }
        self.samples = Some(sample);
        Ok(())
    }
}

impl Container for Adts {
    fn tracks(&self) -> &[Track] {
        std::slice::from_ref(&self.track)
    }

    fn length_ns(&self) -> Option<u64> {
        let samples = i64::try_from(self.samples?).ok()?;
        u64::try_from(nanos(samples, self.track.rate)).ok()
    }

    fn next(&mut self, _track: usize) -> Result<Option<Packet>, Trouble> {
        let head = peek(self.source.as_mut(), self.at, 16)?;
        let Some(header) = Header::read(&head) else {
            return Ok(None);
        };
        let data = peek(self.source.as_mut(), self.at, header.frame)?;
        if data.len() < header.frame {
            return Ok(None);
        }
        let first = i64::try_from(self.next).unwrap_or(i64::MAX);
        self.at += header.frame as u64;
        self.next += header.samples();
        Ok(Some(Packet {
            at: nanos(first, self.track.rate),
            from: None,
            lasts: None,
            key: true,
            padding: 0,
            data,
        }))
    }

    fn seek(&mut self, _track: usize, at: i64) -> Result<(), Trouble> {
        let at = u128::try_from(at).unwrap_or(0);
        let wanted = at * u128::from(self.track.rate) / 1_000_000_000;
        let wanted = u64::try_from(wanted).unwrap_or(u64::MAX);
        let place = self.places.partition_point(|&(_, sample)| sample <= wanted);
        (self.at, self.next) = self.places[place.saturating_sub(1)];
        while let Some(header) = Header::read(&peek(self.source.as_mut(), self.at, 16)?) {
            if self.next + header.samples() > wanted {
                break;
            }
            self.at += header.frame as u64;
            self.next += header.samples();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_is_read() {
        // AAC-LC, 48 kHz, stereo, 371 bytes, no checksum.
        let header = Header::read(&[0xFF, 0xF1, 0x4C, 0x80, 0x2E, 0x7F, 0xFC]).unwrap();
        assert_eq!(
            (header.object, header.rate(), header.channels),
            (2, 48_000, 2)
        );
        assert_eq!((header.header, header.frame, header.blocks), (7, 371, 1));
        assert_eq!(Header::read(&[0xFF, 0xFB, 0x90, 0, 0, 0, 0]), None, "MP3");
    }
}
