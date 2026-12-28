//! WAV files, and their 64-bit form (EBU Tech 3306).

use super::super::super::media::{nanos, Codec, Container, Packet, Pcm, Track, Trouble};
use super::super::super::source::{fill, peek, Source};

/// Frames given as one packet.
const RUN: u64 = 4_096;

/// An open WAV file.
pub(super) struct Wav {
    source: Box<dyn Source>,
    track: Track,
    /// Where the samples start, the bytes of a frame, and how many frames
    /// there are.
    from: u64,
    frame: u64,
    frames: u64,
    next: u64,
}

impl Wav {
    pub(super) fn open(mut source: Box<dyn Source>) -> Result<Self, Trouble> {
        let mut at = 12;
        let mut track = None;
        let mut long = None;
        loop {
            let mut header = [0; 8];
            fill(source.as_mut(), at, &mut header)?;
            let [a, b, c, d, size @ ..] = header;
            let size = u64::from(u32::from_le_bytes(size));
            at += 8;
            match &[a, b, c, d] {
                b"ds64" => {
                    let sizes = peek(source.as_mut(), at + 8, 8)?;
                    long = sizes.first_chunk().map(|size| u64::from_le_bytes(*size));
                }
                b"fmt " => track = format(&peek(source.as_mut(), at, 40)?),
                b"data" => {
                    let (track, frame) = track.ok_or(Trouble::Damaged("has no format"))?;
                    let there = source
                        .length()
                        .map_or(u64::MAX, |all| all.saturating_sub(at));
                    // A file still being written says 0 or the most there is.
                    let size = match size {
                        0 => there,
                        0xFFFF_FFFF => long.unwrap_or(there),
                        size => size,
                    };
                    return Ok(Self {
                        source,
                        track,
                        from: at,
                        frame,
                        frames: size.min(there) / frame,
                        next: 0,
                    });
                }
                _ => {}
            }
            at += size.next_multiple_of(2);
        }
    }
}

/// The track of a `fmt ` chunk, and the bytes of one of its frames.
fn format(chunk: &[u8]) -> Option<(Track, u64)> {
    let two = |at: usize| Some(u16::from_le_bytes([*chunk.get(at)?, *chunk.get(at + 1)?]));
    let channels = two(2)?;
    let rate = u32::from_le_bytes(*chunk.get(4..)?.first_chunk()?);
    let frame = two(12)?;
    let bits = two(14)?;
    let kind = match two(0)? {
        // Extensible: the kind is the start of the format's identifier.
        0xFFFE => two(24)?,
        kind => kind,
    };
    let bytes = u8::try_from(bits.div_ceil(8)).ok()?;
    let codec = match (kind, bytes) {
        (1, 1..=4) => Codec::Pcm(Pcm::Whole(bytes, true)),
        (3, 4 | 8) => Codec::Pcm(Pcm::Float(bytes, true)),
        _ => Codec::OtherSound,
    };
    let mut track = Track::new(codec);
    track.rate = rate;
    track.channels = channels;
    let right = channels > 0 && rate > 0 && frame > 0;
    (right && (codec == Codec::OtherSound || frame == channels * u16::from(bytes)))
        .then_some((track, u64::from(frame)))
}

impl Container for Wav {
    fn tracks(&self) -> &[Track] {
        std::slice::from_ref(&self.track)
    }

    fn length_ns(&self) -> Option<u64> {
        let frames = i64::try_from(self.frames).ok()?;
        u64::try_from(nanos(frames, self.track.rate)).ok()
    }

    fn next(&mut self, _track: usize) -> Result<Option<Packet>, Trouble> {
        let run = RUN.min(self.frames - self.next);
        if run == 0 {
            return Ok(None);
        }
        let at = self.from + self.next * self.frame;
        #[allow(clippy::cast_possible_truncation)] // RUN frames at most
        let data = peek(self.source.as_mut(), at, (run * self.frame) as usize)?;
        let first = i64::try_from(self.next).unwrap_or(i64::MAX);
        self.next += run;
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
        let frame = at * u128::from(self.track.rate) / 1_000_000_000;
        self.next = u64::try_from(frame).unwrap_or(u64::MAX).min(self.frames);
        Ok(())
    }
}
