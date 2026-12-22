//! The newest frame of a running capture, kept for the next tick.
//!
//! A capture's queue drops the new frame when it is full (ADR-0006), and
//! a display or a window sends nothing while it does not change. An input
//! read once a tick would so miss the last change of a source that
//! changes faster than it is drawn, and keep an older picture until the
//! next change. A thread of its own therefore empties the queue as frames
//! arrive and keeps the newest one until the input takes it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crossbeam_channel::{Receiver, Select, Sender, TryRecvError};
use tracing::warn;

use crate::ports::capture::{CapturedVideoFrame, VideoFrameReceiver};

struct Kept {
    frames: VideoFrameReceiver,
    /// Frames are taken off the queue under this lock only, so an older
    /// one never replaces a newer one.
    newest: Mutex<Option<CapturedVideoFrame>>,
}

impl Kept {
    /// Empty the queue into the slot, and lock it; whether the capture
    /// may still send.
    fn drain(&self) -> (MutexGuard<'_, Option<CapturedVideoFrame>>, bool) {
        let mut newest = self.newest.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            match self.frames.try_recv() {
                Ok(frame) => *newest = Some(frame),
                Err(TryRecvError::Empty) => return (newest, true),
                Err(TryRecvError::Disconnected) => return (newest, false),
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
    /// Follow `frames` until the capture ends or this is dropped.
    pub(super) fn follow(frames: VideoFrameReceiver) -> Self {
        let kept = Arc::new(Kept {
            frames,
            newest: Mutex::new(None),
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

    /// The newest frame since the last call, if one came.
    pub(super) fn take(&self) -> Option<CapturedVideoFrame> {
        self.kept.drain().0.take()
    }
}

fn follow(kept: &Kept, stopped: &Receiver<()>) {
    let mut select = Select::new();
    let stop = select.recv(stopped);
    select.recv(&kept.frames);
    while select.ready() != stop {
        if !kept.drain().1 {
            return;
        }
    }
}
