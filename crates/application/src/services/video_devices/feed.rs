//! What one view sees of a video device session (ADR-0271, ADR-0296): the
//! latest picture, or why there is none, and the format the device runs
//! in when it is not the one the view asked for.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use openrecord_media_core::VideoFrame;
use tracing::debug;

use crate::ports::video_devices::VideoDeviceMode;

use super::feeds::DeviceProblem;
use super::holders::{OnAir, OnAirMark};
use super::picker::{resolve_mode, ModeChoice};

/// How long the last picture stays while the device goes from one session
/// to another: closed in one format, then opened in the other.
const HANDOVER_HOLD: Duration = Duration::from_secs(3);

/// The mode a session opened its device in.
#[derive(Debug)]
pub(super) struct RunningFormat {
    pub(super) mode: VideoDeviceMode,
    /// The modes the device listed when the session read them.
    pub(super) modes: Arc<[VideoDeviceMode]>,
}

impl RunningFormat {
    /// The format the device runs in, when a source asking for `choice`
    /// would run it in another.
    pub(super) fn other_than(&self, choice: Option<ModeChoice>) -> Option<ModeChoice> {
        let running = ModeChoice::of(&self.mode);
        let wanted = resolve_mode(&self.modes, choice)
            .map(|resolved| ModeChoice::of(&resolved.mode()))
            .ok()
            .or(choice);
        (!wanted.is_some_and(|wanted| wanted.same_as(running))).then_some(running)
    }
}

/// What a session last published.
#[derive(Debug, Default)]
pub(super) struct Published {
    /// Grows with every change.
    pub(super) sequence: u64,
    pub(super) frame: Option<VideoFrame>,
    pub(super) problem: Option<DeviceProblem>,
    /// The mode the device is open in, while it is.
    pub(super) format: Option<Arc<RunningFormat>>,
    /// The session that holds the device instead of this one.
    pub(super) lender: Option<Arc<Mutex<Published>>>,
    /// The device was just taken over from another session, and neither
    /// a picture nor a problem came since.
    pub(super) handover: bool,
}

/// One running session, kept alive by its subscribers.
#[derive(Debug)]
pub(super) struct Session {
    pub(super) published: Arc<Mutex<Published>>,
    /// Set by a new subscriber: a session that stopped trying tries again.
    pub(super) retry: Arc<AtomicBool>,
    /// The views on air that show it.
    pub(super) on_air: OnAir,
    /// Wakes its thread while it waits for the device.
    pub(super) wake: Sender<()>,
    /// Dropped with the last subscriber, which stops the thread.
    pub(super) _stop: Sender<()>,
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One subscriber's view of a session: the latest frame, or why there is
/// none.
#[derive(Debug)]
pub struct DeviceFeed {
    /// Kept while the view is on air: before `session`, so that a session
    /// never outlives the count of its views.
    _on_air: Option<OnAirMark>,
    session: Arc<Session>,
    /// The mode the view asked for.
    choice: Option<ModeChoice>,
    /// The session's publication last taken.
    seen: u64,
    /// The session that holds the device instead, and its publication
    /// last taken. It is not kept alive by this view.
    lender: Option<Arc<Mutex<Published>>>,
    lent: Option<u64>,
    frame: Option<VideoFrame>,
    problem: Option<DeviceProblem>,
    /// The lender's format `other_format` was read from.
    compared: Option<Arc<RunningFormat>>,
    other_format: Option<ModeChoice>,
    /// Since when the last picture stays without a session behind it.
    held_since: Option<Instant>,
}

impl DeviceFeed {
    pub(super) fn new(session: Arc<Session>, choice: Option<ModeChoice>) -> Self {
        let mut feed = Self {
            _on_air: None,
            session,
            choice,
            seen: 0,
            lender: None,
            lent: None,
            frame: None,
            problem: None,
            compared: None,
            other_format: None,
            held_since: None,
        };
        feed.poll();
        feed
    }

    /// The same view, counted on air as long as it lives.
    pub(super) fn marked(self, on_air: Option<OnAirMark>) -> Self {
        Self {
            _on_air: on_air,
            ..self
        }
    }

    /// Take what the session published since the last call; `true` when
    /// the frame, the problem or the other format changed.
    pub fn poll(&mut self) -> bool {
        let own = Arc::clone(&self.session.published);
        let published = lock(&own);
        if published.sequence != self.seen {
            self.seen = published.sequence;
            self.lender.clone_from(&published.lender);
            self.lent = None;
            if self.lender.is_none() {
                return self.take(&published, published.handover);
            }
        }
        drop(published);
        if let Some(lender) = self.lender.clone() {
            let published = lock(&lender);
            if self.lent != Some(published.sequence) {
                self.lent = Some(published.sequence);
                // Until the session has something to say the last picture
                // stays: the device may be on its way to it.
                return self.take(&published, true);
            }
        }
        self.expire()
    }

    /// Take `published`; when it says nothing, the last picture is kept
    /// for a moment if `hold`.
    fn take(&mut self, published: &Published, hold: bool) -> bool {
        let silent = published.frame.is_none() && published.problem.is_none();
        if silent && hold && self.frame.is_some() {
            self.held_since.get_or_insert_with(Instant::now);
            return self.expire();
        }
        self.held_since = None;
        self.frame.clone_from(&published.frame);
        self.problem = published.problem;
        self.compare(published);
        true
    }

    /// Drop a picture kept for too long.
    fn expire(&mut self) -> bool {
        let over = self
            .held_since
            .is_some_and(|since| since.elapsed() >= HANDOVER_HOLD);
        if over {
            self.held_since = None;
            self.frame = None;
            self.other_format = None;
            self.compared = None;
        }
        over
    }

    /// Read again whether the picture lent is in another format.
    fn compare(&mut self, published: &Published) {
        let format = published
            .format
            .as_ref()
            .filter(|_| self.lender.is_some() && published.frame.is_some());
        let known = match (format, &self.compared) {
            (Some(now), Some(before)) => Arc::ptr_eq(now, before),
            (None, None) => true,
            _ => false,
        };
        if known {
            return;
        }
        self.compared = format.cloned();
        self.other_format = format.and_then(|format| format.other_than(self.choice));
        if let Some(running) = self.other_format {
            // Never the device: its name and identifier are the user's.
            debug!(
                width = running.width,
                height = running.height,
                rate_num = running.frame_rate.num,
                rate_den = running.frame_rate.den,
                "a video device already runs in another format; its picture is shown"
            );
        }
    }

    /// The latest frame, if the device delivers.
    #[must_use]
    pub fn frame(&self) -> Option<&VideoFrame> {
        self.frame.as_ref()
    }

    /// Why there is no frame, once the session knows.
    #[must_use]
    pub fn problem(&self) -> Option<DeviceProblem> {
        self.problem
    }

    /// The format the device runs in for another view, when that is not
    /// the one this view asked for: [`frame`](Self::frame) is then a
    /// picture in that format.
    #[must_use]
    pub fn other_format(&self) -> Option<ModeChoice> {
        self.other_format
    }
}

#[cfg(test)]
#[path = "feed_tests.rs"]
mod tests;
