//! The packets of a container's sound track, decoded.

use openrecord_application::ports::audio_engine::SoundProblem;
use tracing::debug;

use super::super::media::{Codec, Container, Packet, Trouble};
use super::decoders::{self, PacketDecoder};
use super::{mix, sentence, Runs, Stereo};

/// Decoded before the place sought, for the decoder to hold what the sound
/// there builds on: more than the 80 ms Opus asks for.
const BEFORE: i64 = 100_000_000;

/// Packets in a row that may be damaged before the file is given up.
const MOST_DAMAGED: u32 = 50;

/// The first sound track of a container.
pub(super) struct Packets {
    container: Box<dyn Container>,
    track: usize,
    decoder: Box<dyn PacketDecoder>,
    rate: u32,
    /// The first run, decoded to learn the rate.
    first: Option<(i64, Vec<Stereo>)>,
    samples: Vec<f32>,
    ahead: Option<Packet>,
}

impl Packets {
    pub(super) fn open(container: Box<dyn Container>) -> Result<Self, String> {
        let mut tracks = container.tracks().iter();
        let track = tracks
            .position(|track| !track.codec.is_video())
            .ok_or_else(|| SoundProblem::NoSound.reason())?;
        let about = &container.tracks()[track];
        let rate = about.rate;
        let decoder =
            decoders::open(about).ok_or_else(|| SoundProblem::Format.reason().to_owned())?;
        let mut packets = Self {
            container,
            track,
            decoder,
            rate,
            first: None,
            samples: Vec::new(),
            ahead: None,
        };
        // What the track is only shows once decoded: AAC may play at twice
        // the rate its container says.
        let mut run = Vec::new();
        packets.rate = 0;
        let first = packets.decode(&mut run);
        if let Some(starts) = first.map_err(|trouble| match trouble {
            Trouble::Damaged(_) => SoundProblem::Format.reason().to_owned(),
            other => sentence(&other),
        })? {
            packets.first = Some((starts, run));
        }
        if packets.rate == 0 {
            // An empty track.
            packets.rate = rate.max(8_000);
        }
        Ok(packets)
    }

    /// The packet after the last one taken, which stays the next.
    fn peek(&mut self) -> Result<Option<&Packet>, Trouble> {
        if self.ahead.is_none() {
            self.ahead = self.container.next(self.track)?;
        }
        Ok(self.ahead.as_ref())
    }

    fn take(&mut self) -> Result<Option<Packet>, Trouble> {
        match self.ahead.take() {
            Some(packet) => Ok(Some(packet)),
            None => self.container.next(self.track),
        }
    }

    /// The next run, and the frame it starts at.
    fn decode(&mut self, out: &mut Vec<Stereo>) -> Result<Option<i64>, Trouble> {
        let mut damaged = 0;
        while let Some(packet) = self.take()? {
            self.samples.clear();
            let format = match self.decoder.decode(&packet.data, &mut self.samples) {
                Ok(Some(format)) => format,
                Ok(None) => continue,
                Err(what) => {
                    debug!(what, "a packet of sound could not be decoded");
                    damaged += 1;
                    if damaged > MOST_DAMAGED {
                        return Err(Trouble::Damaged("has sound that cannot be decoded"));
                    }
                    continue;
                }
            };
            if self.rate == 0 {
                self.rate = format.rate;
            } else if self.rate != format.rate {
                return Err(Trouble::Damaged("changes its rate"));
            }
            mix::to_stereo(&self.samples, format.channels, out);
            let rate = i128::from(self.rate);
            let frames = |ns: i128| {
                let ticks = ns * rate + 500_000_000;
                i64::try_from(ticks.div_euclid(1_000_000_000)).unwrap_or(i64::MAX)
            };
            let mut over = usize::try_from(frames(packet.padding.into())).unwrap_or(0);
            if let (Some(lasts), None) = (packet.lasts, self.peek()?) {
                // The end of the sound can be inside the last packet, which
                // an MP4 file says by how long that one lasts.
                let lasts = usize::try_from(frames(lasts.into())).unwrap_or(0);
                over = over.max(out.len().saturating_sub(lasts.max(1)));
            }
            out.truncate(out.len().saturating_sub(over));
            if out.is_empty() {
                continue;
            }
            return Ok(Some(frames(packet.at.into())));
        }
        Ok(None)
    }
}

impl Runs for Packets {
    fn rate(&self) -> u32 {
        self.rate
    }

    fn next(&mut self, out: &mut Vec<Stereo>) -> Result<Option<i64>, Trouble> {
        if let Some((starts, run)) = self.first.take() {
            *out = run;
            return Ok(Some(starts));
        }
        self.decode(out)
    }

    fn seek(&mut self, at: i64) -> Result<(), Trouble> {
        self.first = None;
        self.ahead = None;
        self.decoder.reset();
        let codec = self.container.tracks()[self.track].codec;
        let before = match codec {
            Codec::Pcm(_) | Codec::Flac => 0,
            _ => BEFORE,
        };
        self.container.seek(self.track, at.saturating_sub(before))
    }
}
