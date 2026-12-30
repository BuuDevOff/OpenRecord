//! The newest frames of a running capture, kept for the next ticks.
//!
//! A capture's queue drops the new frame when it is full (ADR-0006), and
//! a display or a window sends nothing while it does not change. An input
//! read once a tick would so miss the last change of a source that
//! changes faster than it is drawn, and keep an older picture until the
//! next change. A thread of its own therefore empties the queue as frames
//! arrive and keeps the newest one until the input takes it.
//!
//! A source drawn as fast as it changes does not send one frame a tick
//! all the same: 60 pictures a second on a screen composed at 100 Hz come
//! 10 or 20 ms apart. Two then come between two ticks and none before the
//! next, and the newest alone would skip one picture and repeat the other.
//! So when the last two frames came about a tick apart, the older one is
//! drawn first and the newer one at the next tick (ADR-0359): the picture
//! is then at most one frame late. The two of a faster source are closer,
//! and the newest is drawn.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use crossbeam_channel::{Receiver, Select, Sender, TryRecvError};
use tracing::warn;

use openrecord_media_core::VideoFrame;

use crate::ports::capture::{CapturedVideoFrame, VideoFrameReceiver};

/// The last frames that came, none of them taken yet.
#[derive(Default)]
struct Waiting {
    /// How far apart two frames are to be drawn one after the other: a
    /// little over half a tick, so those of a source twice as fast as the
    /// ticks are not.
    apart: Duration,
    newest: Option<CapturedVideoFrame>,
    /// The one before `newest`, when it has a tick of its own.
    before: Option<CapturedVideoFrame>,
    /// The picture already drawn, laid by until the next tick. It is drawn
    /// again only if no other came.
    drawn: Option<VideoFrame>,
}

impl Waiting {
    /// `frame` came. The one before it is kept when they are far enough
    /// apart.
    fn push(&mut self, frame: CapturedVideoFrame) {
        self.drawn = None;
        let apart = self.apart;
        self.before = self
            .newest
            .take()
            .filter(|before| since(before, &frame).is_some_and(|gap| gap >= apart));
        self.newest = Some(frame);
    }

    fn take(&mut self) -> Option<CapturedVideoFrame> {
        self.before.take().or_else(|| self.newest.take())
    }
}

/// The time from the capture of `before` to that of `frame`.
fn since(before: &CapturedVideoFrame, frame: &CapturedVideoFrame) -> Option<Duration> {
    let nanos = frame.capture_pts.as_nanos().ok()? - before.capture_pts.as_nanos().ok()?;
    u64::try_from(nanos).ok().map(Duration::from_nanos)
}

/// How far apart two frames read every `tick` have a tick each.
fn apart(tick: Duration) -> Duration {
    tick * 11 / 20
}

struct Kept {
    frames: VideoFrameReceiver,
    /// Frames are taken off the queue under this lock only, so an older
    /// one never replaces a newer one.
    waiting: Mutex<Waiting>,
    /// Told when a frame came, once its reader asked to be.
    told: OnceLock<Sender<()>>,
}

impl Kept {
    /// Empty the queue into the slot, and lock it; whether the capture
    /// may still send.
    fn drain(&self) -> (MutexGuard<'_, Waiting>, bool) {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            match self.frames.try_recv() {
                Ok(frame) => waiting.push(frame),
                Err(TryRecvError::Empty) => return (waiting, true),
                Err(TryRecvError::Disconnected) => return (waiting, false),
            }
        }
    }
}

/// Follows the frames of one capture. Dropping it ends its thread.
pub(super) struct Newest {
    kept: Arc<Kept>,
    /// Dropped with the follower, which wakes and ends the thread.
    _stop: Sender<()>,
}

impl Newest {
    /// Follow `frames`, read once every `tick`, until the capture ends or
    /// this is dropped.
    pub(super) fn follow(frames: VideoFrameReceiver, tick: Duration) -> Self {
        let kept = Arc::new(Kept {
            frames,
            waiting: Mutex::new(Waiting {
                apart: apart(tick),
                ..Waiting::default()
            }),
            told: OnceLock::new(),
        });
        let (stop, stopped) = crossbeam_channel::bounded(0);
        let followed = Arc::clone(&kept);
        let spawned = std::thread::Builder::new()
            .name("openrecord-newest-frame".to_owned())
            .spawn(move || follow(&followed, &stopped));
        if let Err(error) = spawned {
            // `take` still empties the queue itself.
            warn!(%error, "could not start a capture's follower thread");
        }
        Self { kept, _stop: stop }
    }

    /// It is read once every `tick` from now on.
    pub(super) fn read_every(&self, tick: Duration) {
        self.kept.drain().0.apart = apart(tick);
    }

    /// Tell `reader` of every frame that comes from now on, by a message its
    /// channel holds until it is read. The first reader is the one told.
    pub(super) fn tell(&self, reader: &Sender<()>) {
        self.kept.told.get_or_init(|| reader.clone());
    }

    /// Keep `drawn`, the picture of the tick that ends, until the next one
    /// or until a frame comes, which gives its texture back to the capture
    /// at once (ADR-0439).
    pub(super) fn lay_by(&self, drawn: VideoFrame) {
        let mut waiting = self.kept.drain().0;
        if waiting.newest.is_none() && waiting.before.is_none() {
            waiting.drawn = Some(drawn);
        }
    }

    /// The picture laid by, if no frame came since.
    pub(super) fn take_back(&self) -> Option<VideoFrame> {
        self.kept.drain().0.drawn.take()
    }

    /// The frame to draw at this tick, if one came: the newest, or the one
    /// before it when each has a tick of its own.
    pub(super) fn take(&self) -> Option<CapturedVideoFrame> {
        self.kept.drain().0.take()
    }
}

fn follow(kept: &Kept, stopped: &Receiver<()>) {
    let mut select = Select::new();
    let stop = select.recv(stopped);
    select.recv(&kept.frames);
    while select.ready() != stop {
        let goes_on = kept.drain().1;
        if let Some(reader) = kept.told.get() {
            // Full: a message already waits to be read.
            let _ = reader.try_send(());
        }
        if !goes_on {
            return;
        }
    }
}
