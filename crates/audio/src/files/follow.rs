//! The reader thread of a followed sound: the sound of the file a source
//! of the scenes shows, in step with its picture (ADR-0304).
//!
//! A [`SoundTimeline`] says which file plays and at which instant of the
//! media clock its start played. The follower keeps a *cursor*, the media
//! time of the next frame it reads, [`AHEAD_MS`] before the clock at
//! most, and reads for it the frame of the file due at that instant. Each
//! chunk names the media time of its first frame, so the pacer plays it
//! exactly then, whatever came before.
//!
//! Between two files, or while nothing plays, the cursor moves on and
//! nothing is read: the pacer plays silence. When the timeline changes
//! what was already read (a seek, a pause, another file), the follower
//! bumps the stream's epoch, which drops what is in the rings, and reads
//! again from the present. A file added where nothing was read, as the
//! next loop of a video is, drops nothing.
//!
//! A file that cannot be opened or decoded is silence until another one
//! plays, and its problem is kept for the scene item that shows it
//! ([`Problems`], ADR-0333). Once nothing shows the source any more, its
//! file is let go of: other programs may write it again, and it is tried
//! afresh when it is shown. Nothing here logs, as a path is user data.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::audio_engine::sounds::{DECODED_CHANNELS, DECODED_RATE};
use openrecord_application::ports::audio_engine::{
    AudioFileDecoder, DecodedAudio, SoundCue, SoundProblem, SoundTimeline, SourceKey,
};
use openrecord_media_core::MediaClock;
use rtrb::Producer;

use crate::control::now_ns;
use crate::files::problems::Problems;
use crate::files::reader::{rings, Chunk, RingEnds, Shared, CHUNK_FRAMES};

/// How far before the clock a followed sound is read, in milliseconds.
pub const AHEAD_MS: i64 = 200;

/// A follower further behind the clock than this starts again from the
/// present instead of reading what is no longer wanted.
const MAX_BEHIND_MS: i64 = 500;

/// How long the thread sleeps when it has nothing to do.
const IDLE: Duration = Duration::from_millis(5);

const CHANNELS: usize = DECODED_CHANNELS as usize;

const fn frames_of_ms(ms: i64) -> i64 {
    ms * DECODED_RATE as i64 / 1_000
}

/// The frame of a stream at `rate` nearest to media time `ns`.
pub(crate) fn frame_at(ns: i64, rate: u32) -> i64 {
    let scaled = i128::from(ns) * i128::from(rate) + 500_000_000;
    i64::try_from(scaled.div_euclid(1_000_000_000)).unwrap_or(i64::MAX)
}

fn frame_of(ns: i64) -> i64 {
    frame_at(ns, DECODED_RATE)
}

/// The cue heard at frame `at`, and the frame the next one starts at.
fn heard(cues: &[SoundCue], at: i64) -> (Option<&SoundCue>, Option<i64>) {
    let next = cues.partition_point(|cue| frame_of(cue.from_ns) <= at);
    (
        next.checked_sub(1).map(|current| &cues[current]),
        cues.get(next).map(|cue| frame_of(cue.from_ns)),
    )
}

/// Whether both are the same sound: the same file, started at the same
/// instant, whenever it is heard from.
fn same_sound(one: Option<&SoundCue>, other: Option<&SoundCue>) -> bool {
    fn sound(cue: &SoundCue) -> (i64, &str) {
        (cue.origin_ns, &cue.path)
    }
    one.map(sound) == other.map(sound)
}

/// The file being read.
struct Open {
    /// The cue it was opened or sought for.
    cue: SoundCue,
    /// `None` when it cannot be heard.
    file: Option<Box<dyn DecodedAudio>>,
    /// The frame of the file the next read gives.
    position: u64,
    /// Its end was read.
    ended: bool,
}

/// The follower, before its thread runs.
pub struct Follower {
    timeline: Arc<SoundTimeline>,
    decoder: Option<Arc<dyn AudioFileDecoder>>,
    clock: Arc<dyn MediaClock>,
    samples: Producer<f32>,
    chunks: Producer<Chunk>,
    buffer: Vec<f32>,
    /// The frame of the media clock read next.
    cursor: i64,
    /// What the timeline said when it was last looked at.
    cues: Arc<[SoundCue]>,
    /// Where the last chunk ends, and the cue it was read for.
    pushed_to: i64,
    pushed: Option<SoundCue>,
    open: Option<Open>,
    epoch: u64,
    /// Where it says which file is not heard, and as which source.
    problems: Option<(SourceKey, Arc<Problems>)>,
}

impl std::fmt::Debug for Follower {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Follower")
            .field("cursor", &self.cursor)
            .field("epoch", &self.epoch)
            .finish_non_exhaustive()
    }
}

impl Follower {
    /// A follower of `timeline` from now on `clock`, and the reading side
    /// of its rings. Without `decoder`, it is silent.
    #[must_use]
    pub fn new(
        timeline: Arc<SoundTimeline>,
        decoder: Option<Arc<dyn AudioFileDecoder>>,
        clock: Arc<dyn MediaClock>,
    ) -> (Self, RingEnds) {
        let (samples, chunks, ends) = rings(CHANNELS, DECODED_RATE);
        let cursor = frame_of(now_ns(clock.as_ref()));
        let follower = Self {
            timeline,
            decoder,
            clock,
            samples,
            chunks,
            buffer: vec![0.0; CHUNK_FRAMES * CHANNELS],
            cursor,
            cues: Arc::from([]),
            pushed_to: cursor,
            pushed: None,
            open: None,
            epoch: 0,
            problems: None,
        };
        (follower, ends)
    }

    /// The same follower, saying in `problems` which file of source `key`
    /// is not heard.
    #[must_use]
    pub fn reporting(mut self, key: SourceKey, problems: Arc<Problems>) -> Self {
        self.problems = Some((key, problems));
        self
    }

    /// The file at `path` is heard, or not for `problem`.
    fn report(&self, path: &str, problem: Option<SoundProblem>) {
        let Some((key, problems)) = &self.problems else {
            return;
        };
        match problem {
            Some(problem) => problems.refused(*key, path, problem),
            None => problems.heard(*key),
        }
    }

    /// Follow the timeline until asked to stop. Run on the reader thread.
    pub fn run(mut self, shared: &Shared) {
        while !shared.stop.load(Ordering::Acquire) {
            if !self.step(shared) {
                std::thread::park_timeout(IDLE);
            }
        }
    }

    /// Read one chunk, or pass over a silence. `false` when there was
    /// nothing to do.
    fn step(&mut self, shared: &Shared) -> bool {
        let now = frame_of(now_ns(self.clock.as_ref()));
        let cues = self.timeline.cues();
        if now - self.cursor > frames_of_ms(MAX_BEHIND_MS) {
            self.cursor = now;
        }
        if !Arc::ptr_eq(&cues, &self.cues) {
            // Read ahead and no longer what plays: dropped. What was only
            // passed over as silent is looked at again.
            let due = heard(&cues, self.pushed_to - 1).0;
            if self.pushed_to > now && !same_sound(due, self.pushed.as_ref()) {
                shared.epoch.fetch_add(1, Ordering::AcqRel);
            }
            self.cursor = self.cursor.min(now.max(self.pushed_to));
            self.cues = Arc::clone(&cues);
        }
        if self.open.is_some() && cues.is_empty() && !self.timeline.is_shown() {
            self.open = None;
        }
        let epoch = shared.epoch.load(Ordering::Acquire);
        if epoch != self.epoch {
            self.epoch = epoch;
            self.cursor = self.cursor.min(now);
            self.pushed_to = self.cursor;
        }
        let horizon = now + frames_of_ms(AHEAD_MS);
        if self.cursor >= horizon
            || self.samples.slots() < CHUNK_FRAMES * CHANNELS
            || self.chunks.slots() < 1
        {
            return false;
        }
        let (cue, next) = heard(&cues, self.cursor);
        let until = next.unwrap_or(i64::MAX).min(horizon);
        let cue = cue.cloned();
        let read = match &cue {
            None => 0,
            Some(cue) => self.read(cue, until),
        };
        if read > 0 {
            // Room was checked above: this pushes everything.
            let _ = self
                .samples
                .push_entire_slice(&self.buffer[..read * CHANNELS]);
            let _ = self.chunks.push(Chunk {
                epoch: self.epoch,
                frames: u32::try_from(read).unwrap_or(0),
                end: false,
                at: Some(self.cursor),
            });
            self.cursor += i64::try_from(read).unwrap_or(0);
            self.pushed_to = self.cursor;
            self.pushed = cue;
        } else {
            self.cursor = until;
        }
        shared.read_to.store(self.cursor, Ordering::Release);
        true
    }

    /// Read the frames of `cue` due from the cursor on into the buffer, up
    /// to frame `until` of the clock. Returns how many there are: 0 when
    /// the cue is silent until then.
    fn read(&mut self, cue: &SoundCue, until: i64) -> usize {
        let Ok(wanted) = u64::try_from(self.cursor - frame_of(cue.origin_ns)) else {
            return 0;
        };
        match &mut self.open {
            Some(open) if open.cue == *cue => {}
            // The next loop of the same file: no need to open it again.
            Some(open) if open.cue.path == cue.path => {
                open.cue = cue.clone();
                open.ended = false;
            }
            _ => {
                let opened = match &self.decoder {
                    Some(decoder) => decoder
                        .open(Path::new(&cue.path))
                        .map_err(|reason| SoundProblem::of_reason(&reason)),
                    None => Err(SoundProblem::Format),
                };
                self.report(&cue.path, opened.as_ref().err().copied());
                self.open = Some(Open {
                    cue: cue.clone(),
                    file: opened.ok(),
                    position: 0,
                    ended: false,
                });
            }
        }
        let Some(open) = &mut self.open else {
            return 0;
        };
        let Some(file) = open.file.as_mut().filter(|_| !open.ended) else {
            return 0;
        };
        let frames = usize::try_from(until - self.cursor)
            .unwrap_or(0)
            .min(CHUNK_FRAMES);
        let sought = open.position == wanted || file.seek(wanted).is_ok();
        let got = if sought {
            file.read(&mut self.buffer[..frames * CHANNELS]).ok()
        } else {
            None
        };
        let Some(got) = got else {
            open.file = None;
            self.report(&cue.path, Some(SoundProblem::Unreadable));
            return 0;
        };
        open.position = wanted + got as u64;
        open.ended = got < frames;
        got
    }
}

#[cfg(test)]
#[path = "follow_tests.rs"]
mod tests;
