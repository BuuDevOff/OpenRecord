//! A video file source's input (ADR-0193): the picture shown is chosen by
//! the clock the inputs were given, so the program canvas shows the
//! picture of its media time, and the preview and the program agree for
//! the same clock.
//!
//! The file is opened and decoded on a helper thread of its own, through
//! the [`VideoFileReader`], which reads ahead into a queue of
//! [`QUEUED`] pictures and then waits: a long file costs what a few
//! pictures do. Each picture is stamped with its *playing time*, the time
//! the video has played when it is due: its time in the file plus the
//! length of every loop before it. The input shows the last picture whose
//! playing time has come, and keeps it until the next one is due. A helper
//! that falls behind the clock skips pictures already overdue
//! ([`Behind`]), so a video its computer cannot decode and convert at its
//! full rate drops pictures instead of playing in slow motion.
//!
//! A looping video starts again at its end, a video that does not loop
//! keeps its last picture. A paused video keeps the picture it showed and
//! goes on from there when played again, without opening the file anew.
//! A video starts from its beginning when its input opens, which is when
//! its scene becomes active; one that does not restart goes on from the
//! playing time it had when its input closed ([`Resume`]).
//!
//! Its switches are followed while it plays ([`VideoPlayer::follow`],
//! ADR-0295): only another file starts it again. Looping switched off lets
//! the pass under way end, and drops what was read of the next one
//! (ADR-0350); switched on after the end, the video starts again.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, SendTimeoutError, Sender, TryRecvError};
use openrecord_domain::source::VideoFile;
use openrecord_media_core::{Timestamp, VideoFrame};
use tracing::warn;

use super::ending::Ending;
use super::sounds::{Passes, Playing};
use super::Opening;
use crate::ports::program::{VideoFilePicture, VideoFileReader, VideoFileStream};

/// Pictures decoded ahead of the one shown.
pub(super) const QUEUED: usize = 3;

/// Largest picture played, in pixels: a larger video is refused, since
/// every picture is a CPU frame of four bytes per pixel.
pub(super) const LARGEST: (u32, u32) = (3840, 2160);

/// The most a helper that is behind skips at once: however slow the
/// decoder, a picture is shown for each of these.
const LARGEST_SKIP_NS: u64 = 250_000_000;

/// The playing time the clock has reached, told to the helper thread by
/// the input, so that it skips the pictures it is late for.
#[derive(Debug, Clone, Default)]
pub(super) struct Behind(Arc<AtomicU64>);

impl Behind {
    /// The clock is at playing time `played_ns`.
    pub(super) fn tell(&self, played_ns: u64) {
        self.0.store(played_ns, Ordering::Relaxed);
    }

    /// After `stream` gave `picture` of a file that starts at playing time
    /// `base_ns`: skip to the picture due now when the next one is already
    /// overdue, though never far at once.
    pub(super) fn catch_up(
        &self,
        stream: &mut dyn VideoFileStream,
        picture: &VideoFilePicture,
        base_ns: u64,
    ) {
        let due = self.0.load(Ordering::Relaxed).saturating_sub(base_ns);
        let next = picture.at_ns + picture.duration_ns.unwrap_or(0);
        if due > next {
            stream.skip_to(due.min(picture.at_ns.saturating_add(LARGEST_SKIP_NS)));
        }
    }
}

/// How long the helper waits on a full queue before it looks whether it
/// should stop.
const WAIT: Duration = Duration::from_millis(20);

/// The playing time a video that does not restart goes on from, kept by
/// the inputs while its scene is not shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Resume {
    /// The file it was playing: another file starts from its beginning.
    pub file: String,
    /// The playing time it had, in nanoseconds.
    pub played_ns: u64,
}

/// What the helper thread hands back.
enum Delivery {
    /// A picture and its playing time.
    Picture {
        played_ns: u64,
        /// The playing time at which its pass of the file started.
        started_ns: u64,
        frame: VideoFrame,
    },
    /// The file cannot be played, and why.
    Failed(String),
}

/// A running video.
pub(super) struct VideoPlayer {
    settings: VideoFile,
    /// Clock time, in nanoseconds, at which the playing time was 0.
    origin_ns: i128,
    /// The playing time while paused.
    frozen_ns: Option<u64>,
    deliveries: Receiver<Delivery>,
    /// A picture received before its time: its playing time, and that of
    /// the start of its pass.
    pending: Option<(u64, u64, VideoFrame)>,
    frame: Option<VideoFrame>,
    /// The playing time at which the pass of the picture shown started.
    started_ns: u64,
    problem: Option<String>,
    behind: Behind,
    ending: Ending,
    /// What the helper plays, for its sound.
    passes: Passes,
    stop: Arc<AtomicBool>,
}

impl VideoPlayer {
    /// Start `video` as `opening` says: where it was when it does not
    /// restart and still plays the same file, from its beginning
    /// otherwise.
    pub(super) fn start(video: &VideoFile, opening: &Opening<'_>) -> Self {
        let from_ns = opening
            .resume
            .filter(|place| !video.restart_on_activate && video.file.as_ref() == Some(&place.file))
            .map_or(0, |place| place.played_ns);
        Self::open(video, opening.now, from_ns, opening.videos)
    }

    /// Start `video` at clock time `now`, from playing time `from_ns`.
    /// Without `reader`, the video says it cannot be played in this build.
    pub(super) fn open(
        video: &VideoFile,
        now: Timestamp,
        from_ns: u64,
        reader: Option<&Arc<dyn VideoFileReader>>,
    ) -> Self {
        let (sender, deliveries) = crossbeam_channel::bounded(QUEUED);
        let stop = Arc::new(AtomicBool::new(false));
        let behind = Behind::default();
        let ending = Ending::new(video.looping);
        let passes = Passes::default();
        let problem = match (&video.file, reader) {
            (None, _) => Some("Choose a video file.".to_owned()),
            (Some(_), None) => Some("Video files are not played in this build.".to_owned()),
            (Some(file), Some(reader)) => spawn(
                Arc::clone(reader),
                PathBuf::from(file),
                video.clone(),
                from_ns,
                sender,
                (
                    behind.clone(),
                    ending.clone(),
                    passes.clone(),
                    Arc::clone(&stop),
                ),
            )
            .err(),
        };
        let mut player = Self {
            settings: video.clone(),
            origin_ns: nanos(now) - i128::from(from_ns),
            frozen_ns: None,
            deliveries,
            pending: None,
            frame: None,
            started_ns: 0,
            problem,
            behind,
            ending,
            passes,
            stop,
        };
        if video.paused {
            player.frozen_ns = Some(from_ns);
        }
        player
    }

    /// The frame to draw, once a picture has come.
    pub(super) fn frame(&self) -> Option<&VideoFrame> {
        self.frame.as_ref()
    }

    /// Why nothing is drawn.
    pub(super) fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// What it plays, for its sound.
    pub(super) fn sounding(&self) -> Playing<'_> {
        Playing {
            passes: &self.passes,
            origin_ns: self.frozen_ns.is_none().then_some(self.origin_ns),
        }
    }

    /// The playing time at clock time `now`, in nanoseconds.
    pub(super) fn played_ns(&self, now: Timestamp) -> u64 {
        self.frozen_ns.unwrap_or_else(|| {
            u64::try_from((nanos(now) - self.origin_ns).max(0)).unwrap_or(u64::MAX)
        })
    }

    /// Where a video that does not restart goes on from when its input
    /// opens again, or `None` for one that restarts.
    pub(super) fn resume(&self, now: Timestamp) -> Option<Resume> {
        if self.settings.restart_on_activate {
            return None;
        }
        Some(Resume {
            file: self.settings.file.clone()?,
            played_ns: self.place_ns(now),
        })
    }

    /// Whether the helper read to the end and left.
    #[cfg(test)]
    pub(super) fn ended(&self) -> bool {
        self.ending.ended_ns().is_some()
    }

    /// How far into its file the video is at clock time `now`, at most to
    /// its end. The loops before this pass do not count: a video that
    /// stopped looping would otherwise be past its end.
    fn place_ns(&self, now: Timestamp) -> u64 {
        let played = self.played_ns(now);
        let end = self.ending.ended_ns().unwrap_or(u64::MAX);
        played.min(end).saturating_sub(self.started_ns)
    }

    /// Follow `new` settings in place, at clock time `now`: the video goes
    /// on from the picture it shows, but one that had ended and now loops
    /// starts again. `false` when they name another file, or when this one
    /// could not be played: the input must open again.
    pub(super) fn follow(
        &mut self,
        new: &VideoFile,
        now: Timestamp,
        reader: Option<&Arc<dyn VideoFileReader>>,
    ) -> bool {
        if new.file != self.settings.file || self.problem.is_some() {
            return false;
        }
        self.set_paused(new.paused, now);
        self.settings = new.clone();
        let played = self.played_ns(now);
        let left = self.ending.set_looping(new.looping, played);
        if let Some(end) = left.filter(|_| !new.looping) {
            self.passes.end_at(end);
        }
        if let Some(end) = left.filter(|_| new.looping) {
            // Its last pictures may still be to come.
            let from_ns = if played < end { self.place_ns(now) } else { 0 };
            *self = Self::open(new, now, from_ns, reader);
        }
        true
    }

    /// Pause in place, or play on from there, at clock time `now`.
    fn set_paused(&mut self, paused: bool, now: Timestamp) {
        match (paused, self.frozen_ns) {
            (true, None) => self.frozen_ns = Some(self.played_ns(now)),
            (false, Some(frozen)) => {
                self.origin_ns = nanos(now) - i128::from(frozen);
                self.frozen_ns = None;
            }
            _ => {}
        }
    }

    /// Move to `now`; `true` when the frame or the problem changed.
    pub(super) fn poll(&mut self, now: Timestamp) -> bool {
        let played = self.played_ns(now);
        self.behind.tell(played);
        let mut changed = false;
        loop {
            // Read ahead before looping was switched off.
            self.pending
                .take_if(|(_, started_ns, _)| self.ending.is_past(*started_ns));
            if self.pending.is_none() {
                match self.deliveries.try_recv() {
                    Ok(Delivery::Picture {
                        played_ns,
                        started_ns,
                        frame,
                    }) => {
                        self.pending = Some((played_ns, started_ns, frame));
                        continue;
                    }
                    Ok(Delivery::Failed(reason)) => {
                        changed |= self.problem.as_deref() != Some(reason.as_str());
                        self.problem = Some(reason);
                        break;
                    }
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                }
            }
            match &self.pending {
                Some((due, ..)) if *due <= played => {
                    if let Some((_, started_ns, frame)) = self.pending.take() {
                        self.frame = Some(frame);
                        self.started_ns = started_ns;
                        changed = true;
                    }
                }
                _ => break,
            }
        }
        changed
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn nanos(at: Timestamp) -> i128 {
    i128::from(at.as_nanos().unwrap_or(0))
}

/// Start the helper thread that reads `file`.
fn spawn(
    reader: Arc<dyn VideoFileReader>,
    file: PathBuf,
    video: VideoFile,
    from_ns: u64,
    sender: Sender<Delivery>,
    (behind, ending, passes, stop): (Behind, Ending, Passes, Arc<AtomicBool>),
) -> Result<(), String> {
    std::thread::Builder::new()
        .name("openrecord-video-file".to_owned())
        .spawn(move || {
            let reason = match play(
                reader.as_ref(),
                &file,
                &video,
                from_ns,
                &sender,
                (&behind, &ending, &passes, &stop),
            ) {
                Ok(()) => return,
                Err(reason) => reason,
            };
            passes.clear();
            let _ = deliver(&sender, &stop, Delivery::Failed(reason));
        })
        .map(drop)
        .map_err(|error| {
            warn!(%error, "could not start a video file thread");
            "The video could not be opened.".to_owned()
        })
}

/// Hand `delivery` over, waiting while the queue is full; `false` when
/// the input went away meanwhile.
fn deliver(sender: &Sender<Delivery>, stop: &AtomicBool, mut delivery: Delivery) -> bool {
    loop {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        match sender.send_timeout(delivery, WAIT) {
            Ok(()) => return true,
            Err(SendTimeoutError::Timeout(back)) => delivery = back,
            Err(SendTimeoutError::Disconnected(_)) => return false,
        }
    }
}

/// Read the file and hand its pictures over until the input goes away.
fn play(
    reader: &dyn VideoFileReader,
    file: &std::path::Path,
    video: &VideoFile,
    from_ns: u64,
    sender: &Sender<Delivery>,
    (behind, ending, passes, stop): (&Behind, &Ending, &Passes, &AtomicBool),
) -> Result<(), String> {
    let mut stream = reader.open_for_scene(file)?;
    let info = stream.info();
    if info.width == 0 || info.height == 0 {
        return Err("This video has no picture.".to_owned());
    }
    if info.width > LARGEST.0 || info.height > LARGEST.1 {
        return Err("This video is larger than 3840 × 2160.".to_owned());
    }
    // Where the playing time starts in the file, and the playing time of
    // the file's start in this loop.
    let start = video.playhead(from_ns, info.duration_ns);
    let mut loop_base = from_ns - start.at_ns;
    // Whether this pass reads the file from its start.
    let mut from_start = start.at_ns == 0;
    if !from_start {
        stream.seek(start.at_ns)?;
    }
    let path = video.file.as_deref().unwrap_or_default();
    let mut heard_from = from_ns;
    loop {
        passes.begin(path, loop_base, heard_from);
        if let Some(length) = info.duration_ns.filter(|_| video.looping) {
            passes.expect(path, loop_base + length);
        }
        if ending.is_past(loop_base) {
            // After what is told above, so that whoever comes last of the
            // input and this thread takes it back.
            passes.end_at(loop_base);
            return Ok(());
        }
        let mut end_ns = 0_u64;
        let mut pictures = 0_u64;
        while let Some(picture) = stream.next_picture()? {
            if ending.is_past(loop_base) {
                return Ok(());
            }
            pictures += 1;
            behind.catch_up(stream.as_mut(), &picture, loop_base);
            end_ns = end_ns.max(picture.at_ns + picture.duration_ns.unwrap_or(0));
            let delivery = Delivery::Picture {
                played_ns: loop_base + picture.at_ns,
                started_ns: loop_base,
                frame: picture.frame,
            };
            if !deliver(sender, stop, delivery) {
                return Ok(());
            }
        }
        if pictures == 0 && from_start {
            return Err("This video has no picture.".to_owned());
        }
        // The next loop starts where the longer of the container's length
        // and the last picture's end puts it.
        let length = info.duration_ns.unwrap_or(0).max(end_ns);
        loop_base += length;
        heard_from = loop_base;
        if !ending.reached(loop_base) || length == 0 {
            passes.expect_nothing();
            return Ok(());
        }
        from_start = true;
        stream.seek(0)?;
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
    }
}
