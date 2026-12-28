//! The sound of files, decoded here (ADR-0394): stereo at the engine's
//! rate, whatever the file holds.
//!
//! The first frame given is the one at the time asked. The frames after it
//! stay on the file's timestamps, as on Windows (ADR-0333): a gap in the
//! track is silence as long as itself, so the sound never leaves the
//! picture. All of it is counted in frames of the file's own rate; the
//! engine's frames are then taken between them at exactly their time.

pub(crate) mod asc;
pub(crate) mod decoders;
mod mix;
mod mpeg;
mod packets;
mod resample;
#[path = "../audio_file/timing.rs"]
mod timing;

use std::fs::File;
use std::path::Path;

use openrecord_application::ports::audio_engine::sounds::{DECODED_CHANNELS, DECODED_RATE};
use openrecord_application::ports::audio_engine::{AudioFileDecoder, DecodedAudio, SoundProblem};
use tracing::warn;

use super::media::{nanos, Trouble};
use super::source::Seekable;
use super::{containers, refusals};
use resample::Kernel;

const CHANNELS: usize = DECODED_CHANNELS as usize;

/// One frame: left and right.
pub(crate) type Stereo = [f32; 2];

/// Runs of a sound track, one after another.
pub(crate) trait Runs: Send {
    /// Frames a second.
    fn rate(&self) -> u32;

    /// Decode the next run into `out`, and say at which frame of the file
    /// it starts: before 0 for what an encoder added. `None` at the end.
    fn next(&mut self, out: &mut Vec<Stereo>) -> Result<Option<i64>, Trouble>;

    /// Go to a run that starts at `at` nanoseconds or before it.
    fn seek(&mut self, at: i64) -> Result<(), Trouble>;
}

/// The reason for `trouble`, for the user.
fn sentence(trouble: &Trouble) -> String {
    match trouble {
        Trouble::Unknown => return refusals::UNKNOWN_KIND.to_owned(),
        Trouble::Damaged(what) => warn!(what, "the sound of a file cannot be read"),
        Trouble::Io(error) => warn!(kind = %error.kind(), "reading the sound of a file failed"),
    }
    SoundProblem::Unreadable.reason().to_owned()
}

/// Opens the sound of files with the readers and decoders of this crate.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct OwnSoundFiles;

impl AudioFileDecoder for OwnSoundFiles {
    fn open(&self, path: &Path) -> Result<Box<dyn DecodedAudio>, String> {
        let file = open_file(path)?;
        let runs: Box<dyn Runs> = if mpeg::is_one(&file).unwrap_or(false) {
            Box::new(mpeg::Mpeg::open(file).ok_or_else(|| SoundProblem::Unreadable.reason())?)
        } else {
            let source = Seekable::new(file).map_err(|error| sentence(&error.into()))?;
            let container =
                containers::open(Box::new(source)).map_err(|trouble| sentence(&trouble))?;
            Box::new(packets::Packets::open(container)?)
        };
        Sound::start(runs).map(|sound| Box::new(sound) as Box<dyn DecodedAudio>)
    }
}

/// The file at `path`, or why it cannot be opened.
fn open_file(path: &Path) -> Result<File, String> {
    match std::fs::metadata(path) {
        Err(_) => return Err(SoundProblem::Missing.reason().to_owned()),
        Ok(meta) if meta.is_dir() => return Err("This is a folder, not an audio file.".to_owned()),
        Ok(_) => {}
    }
    File::open(path).map_err(|error| refusals::not_opened(&error, "audio"))
}

/// The sound of an open file.
pub(crate) struct Sound {
    runs: Box<dyn Runs>,
    rate: u32,
    /// Between the file's rate and the engine's, when they differ.
    kernel: Option<Kernel>,
    /// The last frames decoded, the first of them at `from`.
    held: Vec<Stereo>,
    from: u64,
    /// The next frame of the engine to give.
    next: u64,
    /// Opened or sought: the next run goes exactly where it says.
    sought: bool,
    ended: bool,
    run: Vec<Stereo>,
}

/// Frames held behind the ones to give before they are dropped.
const BEHIND: usize = 16_384;

impl Sound {
    /// Read `runs` from their start. The first is decoded, so a track that
    /// cannot be is refused.
    pub(crate) fn start(runs: Box<dyn Runs>) -> Result<Self, String> {
        let rate = runs.rate();
        let mut sound = Self {
            runs,
            rate,
            kernel: (rate != DECODED_RATE).then(|| Kernel::new(rate, DECODED_RATE)),
            held: Vec::new(),
            from: 0,
            next: 0,
            sought: true,
            ended: false,
            run: Vec::new(),
        };
        sound.decode()?;
        Ok(sound)
    }

    fn end(&self) -> u64 {
        self.from + self.held.len() as u64
    }

    /// Decode the next run into `held`. `false` at the end.
    fn decode(&mut self) -> Result<bool, String> {
        while !self.ended {
            self.run.clear();
            let starts = self.runs.next(&mut self.run);
            let Some(starts) = starts.map_err(|trouble| sentence(&trouble))? else {
                self.ended = true;
                break;
            };
            let frames = self.run.len() as u64;
            let placed = timing::place(self.end(), starts, frames, self.sought);
            if placed.skip >= frames {
                continue;
            }
            self.sought = false;
            let silence = usize::try_from(placed.silence).unwrap_or(0);
            let skip = usize::try_from(placed.skip).unwrap_or(0);
            self.held.resize(self.held.len() + silence, [0.0; 2]);
            self.held.extend_from_slice(&self.run[skip..]);
            return Ok(true);
        }
        Ok(false)
    }

    /// Drop the frames before `needed`, now and then.
    fn forget(&mut self, needed: u64) {
        let behind = usize::try_from(needed.saturating_sub(self.from)).unwrap_or(0);
        if behind > BEHIND {
            let behind = behind.min(self.held.len());
            self.held.drain(..behind);
            self.from += behind as u64;
        }
    }

    /// Where the engine's frame `frame` is in the file's: the frame before
    /// it, and the part of one after that.
    fn place(&self, frame: u64) -> (u64, f32) {
        let ticks = u128::from(frame) * u128::from(self.rate);
        let rate = u128::from(DECODED_RATE);
        let whole = u64::try_from(ticks / rate).unwrap_or(u64::MAX);
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)] // under 1
        let part = ((ticks % rate) as f64 / f64::from(DECODED_RATE)) as f32;
        (whole, part)
    }

    /// Fill `out` from the engine's next frame: how many were given.
    fn fill(&mut self, out: &mut [Stereo]) -> Result<usize, String> {
        let reach = self.kernel.as_ref().map_or(0, Kernel::reach) as u64;
        let mut given = 0;
        while given < out.len() {
            let (at, part) = self.place(self.next);
            while self.end() <= at + reach {
                if !self.decode()? {
                    break;
                }
            }
            if at >= self.end() {
                break;
            }
            // `held` starts before what the kernel reaches, or at the start
            // of the file.
            #[allow(clippy::cast_possible_truncation)] // inside `held`
            let place = (at - self.from) as usize;
            if let Some(kernel) = &self.kernel {
                out[given] = kernel.at(&self.held, place, part);
                given += 1;
                self.next += 1;
            } else {
                let ready = &self.held[place..];
                let count = ready.len().min(out.len() - given);
                out[given..given + count].copy_from_slice(&ready[..count]);
                given += count;
                self.next += count as u64;
            }
            self.forget(at.saturating_sub(reach));
        }
        Ok(given)
    }
}

impl DecodedAudio for Sound {
    fn read(&mut self, out: &mut [f32]) -> Result<usize, String> {
        const { assert!(CHANNELS == 2) };
        self.fill(out.as_chunks_mut::<2>().0)
    }

    fn seek(&mut self, frame: u64) -> Result<(), String> {
        let (at, _) = self.place(frame);
        let reach = self.kernel.as_ref().map_or(0, Kernel::reach) as u64;
        let from = at.saturating_sub(reach);
        let ns = nanos(i64::try_from(from).unwrap_or(i64::MAX), self.rate);
        self.runs.seek(ns).map_err(|trouble| sentence(&trouble))?;
        self.held.clear();
        self.from = from;
        self.next = frame;
        self.sought = true;
        self.ended = false;
        Ok(())
    }
}

#[cfg(test)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
pub(super) mod tests;
