//! A media playlist's input (ADR-0274): its video files played one after
//! the other, the picture shown chosen by the clock the inputs were given,
//! as a video file's is (ADR-0193).
//!
//! One helper thread walks the play order ([`MediaPlaylist::item_at`]):
//! it opens each file through the [`VideoFileReader`], decodes ahead into a
//! queue of [`QUEUED`] pictures and then waits, and goes on with the next
//! position at the end of a file. Every picture is stamped with its
//! playing time, continuous across files: a file starts where the one
//! before it ended. The input shows the last picture whose playing time
//! has come, and says which position and file it belongs to
//! ([`NowPlaying`]).
//!
//! A file that cannot be played is skipped, and one that breaks part-way
//! ends there: the next one starts where it stopped. When no file of a whole pass
//! can be, the playlist says why. A playlist that does not loop keeps its
//! last picture. Next and Previous open the playlist again at the cued
//! position; pausing keeps the picture in place; one that does not restart
//! when shown goes on from where it was ([`PlaylistResume`]). An edited
//! list goes on with the file playing ([`edit`]).

mod edit;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, SendTimeoutError, Sender, TryRecvError};
use openrecord_domain::source::MediaPlaylist;
use openrecord_media_core::{Timestamp, VideoFrame};
use tracing::warn;

use self::edit::Relay;
use super::ending::Ending;
use super::sounds::{Passes, Playing};
use super::video_file::{Behind, LARGEST, QUEUED};
use super::Opening;
use crate::ports::program::VideoFileReader;
use crate::services::scene::playlists::NowPlaying;

/// How long the helper waits on a full queue before it looks whether it
/// should stop.
const WAIT: Duration = Duration::from_millis(20);

/// The shortest time a file takes in the playing time, so that a list of
/// empty or zero-length files cannot spin.
const SHORTEST_NS: u64 = 40_000_000;

/// Where a playlist that does not restart goes on from, kept by the
/// inputs while its scene is not shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PlaylistResume {
    /// The list it was playing, which may have been edited since.
    list: MediaPlaylist,
    /// The position it was playing.
    position: u64,
    /// How far into that position's file, in nanoseconds.
    into_ns: u64,
}

impl PlaylistResume {
    /// The position of `new`, the same source's list now, and how far into
    /// its file it goes on: as an edit made while it was shown would, or at
    /// what Next or Previous asked for meanwhile.
    fn place_in(&self, new: &MediaPlaylist) -> (u64, u64) {
        if new.cue != self.list.cue {
            let cued = new.cue.position;
            return (new.item_at(cued).map_or(0, |_| cued), 0);
        }
        let kept = self.list.place_in(self.position, new);
        let into_ns = if kept.same_file { self.into_ns } else { 0 };
        (kept.position, into_ns)
    }
}

/// What the helper thread hands back.
enum Delivery {
    /// A picture, its playing time, and what it belongs to.
    Picture {
        played_ns: u64,
        /// The playing time at which its file started.
        started_ns: u64,
        playing: NowPlaying,
        frame: VideoFrame,
    },
    /// The playlist cannot be played, and why.
    Failed(String),
}

/// A picture received before its time.
struct Pending {
    played_ns: u64,
    started_ns: u64,
    playing: NowPlaying,
    frame: VideoFrame,
}

/// A running playlist.
pub(super) struct PlaylistPlayer {
    settings: MediaPlaylist,
    /// Clock time, in nanoseconds, at which the playing time was 0.
    origin_ns: i128,
    /// The playing time while paused.
    frozen_ns: Option<u64>,
    deliveries: Receiver<Delivery>,
    pending: Option<Pending>,
    frame: Option<VideoFrame>,
    /// What the frame shown belongs to, and the playing time its file
    /// started at.
    playing: Option<(NowPlaying, u64)>,
    /// The position it was opened at.
    opened_at: u64,
    /// What it goes on with after an edit, until it shows it.
    expected: Option<NowPlaying>,
    /// The player before an edit, while this one catches up.
    relay: Option<Relay>,
    problem: Option<String>,
    /// Told the playing time, so the helper skips what it is late for.
    behind: Behind,
    ending: Ending,
    /// What the helper plays, for its sound.
    passes: Passes,
    stop: Arc<AtomicBool>,
}

impl PlaylistPlayer {
    /// Start `playlist` at clock time `now`, at `position` of its play
    /// order, `into_ns` into that position's file. Without `reader`, the
    /// playlist says it cannot be played in this build.
    pub(super) fn open(
        playlist: &MediaPlaylist,
        now: Timestamp,
        position: u64,
        into_ns: u64,
        reader: Option<&Arc<dyn VideoFileReader>>,
    ) -> Self {
        let (sender, deliveries) = crossbeam_channel::bounded(QUEUED);
        let stop = Arc::new(AtomicBool::new(false));
        let behind = Behind::default();
        let ending = Ending::new(false);
        let passes = Passes::default();
        let problem = match reader {
            _ if playlist.is_empty() => Some("Add videos to the playlist.".to_owned()),
            None => Some("Video files are not played in this build.".to_owned()),
            Some(reader) => spawn(
                Arc::clone(reader),
                playlist.clone(),
                position,
                into_ns,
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
        Self {
            settings: playlist.clone(),
            origin_ns: nanos(now) - i128::from(into_ns),
            frozen_ns: playlist.paused.then_some(into_ns),
            deliveries,
            pending: None,
            frame: None,
            playing: None,
            opened_at: position,
            expected: None,
            relay: None,
            problem,
            behind,
            ending,
            passes,
            stop,
        }
    }

    /// Start `playlist` as `opening` says: where it was when it does not
    /// restart, at its first position otherwise.
    pub(super) fn start(playlist: &MediaPlaylist, opening: &Opening<'_>) -> Self {
        let (position, into_ns) = opening
            .playlist_resume
            .filter(|_| !playlist.restart_on_activate)
            .map_or((0, 0), |place| place.place_in(playlist));
        Self::open(playlist, opening.now, position, into_ns, opening.videos)
    }

    /// The frame to draw, once a picture has come.
    pub(super) fn frame(&self) -> Option<&VideoFrame> {
        self.relayed().or(self.frame.as_ref())
    }

    /// Why nothing is drawn.
    pub(super) fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// What the frame shown belongs to.
    pub(super) fn now_playing(&self) -> Option<NowPlaying> {
        self.playing.map(|(playing, _)| playing).or(self.expected)
    }

    /// What it plays, for its sound: what the former player of an edited
    /// list does until this one opened its file.
    pub(super) fn sounding(&self) -> Playing<'_> {
        if self.passes.is_empty() {
            if let Some(former) = self.former() {
                return former.sounding();
            }
        }
        Playing {
            passes: &self.passes,
            origin_ns: self.frozen_ns.is_none().then_some(self.origin_ns),
        }
    }

    /// The playing time at clock time `now`, in nanoseconds.
    fn played_ns(&self, now: Timestamp) -> u64 {
        self.frozen_ns.unwrap_or_else(|| {
            u64::try_from((nanos(now) - self.origin_ns).max(0)).unwrap_or(u64::MAX)
        })
    }

    /// Where a playlist that does not restart goes on from when its input
    /// opens again, or `None` for one that restarts or showed nothing yet.
    pub(super) fn resume(&self, now: Timestamp) -> Option<PlaylistResume> {
        if self.settings.restart_on_activate {
            return None;
        }
        self.now_playing()?;
        let (position, into_ns) = self.position_and_time(now);
        Some(PlaylistResume {
            list: self.settings.clone(),
            position,
            into_ns,
        })
    }

    /// Pause in place, or play on from there, at clock time `now`.
    fn switch_paused(&mut self, paused: bool, now: Timestamp) {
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
        let changed = self.advance(now);
        self.poll_relay(now, changed)
    }

    /// Show the last picture whose time has come; `true` when the frame
    /// or the problem changed.
    fn advance(&mut self, now: Timestamp) -> bool {
        let played = self.played_ns(now);
        self.behind.tell(played);
        let mut changed = false;
        loop {
            if self.pending.is_none() {
                match self.deliveries.try_recv() {
                    Ok(Delivery::Picture {
                        played_ns,
                        started_ns,
                        playing,
                        frame,
                    }) => {
                        self.pending = Some(Pending {
                            played_ns,
                            started_ns,
                            playing,
                            frame,
                        });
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
                Some(pending) if pending.played_ns <= played => {
                    if let Some(pending) = self.pending.take() {
                        self.frame = Some(pending.frame);
                        self.playing = Some((pending.playing, pending.started_ns));
                        changed = true;
                    }
                }
                _ => break,
            }
        }
        changed
    }
}

impl Drop for PlaylistPlayer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn nanos(at: Timestamp) -> i128 {
    i128::from(at.as_nanos().unwrap_or(0))
}

/// Start the helper thread that plays `playlist`.
fn spawn(
    reader: Arc<dyn VideoFileReader>,
    playlist: MediaPlaylist,
    position: u64,
    into_ns: u64,
    sender: Sender<Delivery>,
    (behind, ending, passes, stop): (Behind, Ending, Passes, Arc<AtomicBool>),
) -> Result<(), String> {
    std::thread::Builder::new()
        .name("openrecord-media-playlist".to_owned())
        .spawn(move || {
            let walk = Walk {
                reader: reader.as_ref(),
                playlist: &playlist,
                sender: &sender,
                behind: &behind,
                ending: &ending,
                passes: &passes,
                stop: &stop,
            };
            if let Err(reason) = walk.run(position, into_ns) {
                passes.clear();
                let _ = deliver(&sender, &stop, Delivery::Failed(reason));
            }
        })
        .map(drop)
        .map_err(|error| {
            warn!(%error, "could not start a media playlist thread");
            "The playlist could not be opened.".to_owned()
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

/// How one file of the walk went.
enum Played {
    /// To its end; it took this much playing time.
    Ended(u64),
    /// The input went away.
    Stopped,
}

/// The helper's walk through the play order.
struct Walk<'a> {
    reader: &'a dyn VideoFileReader,
    playlist: &'a MediaPlaylist,
    sender: &'a Sender<Delivery>,
    behind: &'a Behind,
    ending: &'a Ending,
    passes: &'a Passes,
    stop: &'a AtomicBool,
}

impl Walk<'_> {
    /// Play from `position`, `into_ns` into its file, until the input goes
    /// away or a playlist that does not loop ends.
    fn run(&self, mut position: u64, mut into_ns: u64) -> Result<(), String> {
        let count = self.playlist.len();
        // The playing time at which the file of `position` starts.
        let mut started_ns = 0_u64;
        // Files in a row that could not be played, and why the last one.
        let mut failed = 0_usize;
        loop {
            if self.stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            let Some(item) = self.playlist.item_at(position) else {
                // A playlist that does not loop keeps its last picture.
                self.ending.reached(started_ns);
                self.passes.expect_nothing();
                return Ok(());
            };
            let playing = NowPlaying { position, item };
            match self.play(&self.playlist.files[item], playing, started_ns, into_ns) {
                Ok(Played::Ended(length)) => {
                    failed = 0;
                    started_ns = started_ns.saturating_add(length);
                }
                Ok(Played::Stopped) => return Ok(()),
                Err(reason) => {
                    failed += 1;
                    self.passes.expect_nothing();
                    // Nothing of it was shown, but a playlist resumed into
                    // it is already that far on the clock.
                    started_ns = started_ns.saturating_add(into_ns);
                    warn!(position, "a file of a media playlist was skipped");
                    if failed >= count {
                        return Err(if count == 1 {
                            reason
                        } else {
                            format!("None of the playlist's videos can be played. {reason}")
                        });
                    }
                }
            }
            into_ns = 0;
            position = position.saturating_add(1);
        }
    }

    /// Play the file at `path` as `playing`, from `into_ns` into it, its
    /// start at playing time `started_ns`.
    fn play(
        &self,
        path: &str,
        playing: NowPlaying,
        started_ns: u64,
        into_ns: u64,
    ) -> Result<Played, String> {
        let mut stream = self.reader.open_for_scene(Path::new(path))?;
        let info = stream.info();
        if info.width == 0 || info.height == 0 {
            return Err("This video has no picture.".to_owned());
        }
        if info.width > LARGEST.0 || info.height > LARGEST.1 {
            return Err("This video is larger than 3840 × 2160.".to_owned());
        }
        if into_ns > 0 {
            stream.seek(into_ns)?;
        }
        let mut end_ns = 0_u64;
        let mut pictures = 0_u64;
        loop {
            let picture = match stream.next_picture() {
                Ok(Some(picture)) => picture,
                Ok(None) => break,
                Err(reason) if pictures == 0 => return Err(reason),
                Err(_) => {
                    warn!(
                        position = playing.position,
                        "a file of a media playlist broke off"
                    );
                    // It ends where its last picture does.
                    return Ok(Played::Ended(end_ns.max(into_ns).max(SHORTEST_NS)));
                }
            };
            pictures += 1;
            if pictures == 1 {
                // Not before: a file without a picture is skipped, and
                // must not be heard meanwhile.
                self.passes
                    .begin(path, started_ns, started_ns.saturating_add(into_ns));
                let next = self.playlist.item_at(playing.position.saturating_add(1));
                if let (Some(length), Some(next)) = (info.duration_ns, next) {
                    let next_ns = started_ns.saturating_add(length.max(SHORTEST_NS));
                    self.passes.expect(&self.playlist.files[next], next_ns);
                }
            }
            self.behind.catch_up(stream.as_mut(), &picture, started_ns);
            end_ns = end_ns.max(picture.at_ns + picture.duration_ns.unwrap_or(0));
            let delivery = Delivery::Picture {
                played_ns: started_ns.saturating_add(picture.at_ns),
                started_ns,
                playing,
                frame: picture.frame,
            };
            if !deliver(self.sender, self.stop, delivery) {
                return Ok(Played::Stopped);
            }
        }
        if pictures == 0 && into_ns == 0 {
            return Err("This video has no picture.".to_owned());
        }
        let length = info.duration_ns.unwrap_or(0).max(end_ns).max(SHORTEST_NS);
        Ok(Played::Ended(length))
    }
}
