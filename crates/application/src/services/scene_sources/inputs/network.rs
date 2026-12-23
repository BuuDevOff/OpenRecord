//! A network source's input (ADR-0304): the newest picture an address of
//! the network sends, paced by the pictures' own times.
//!
//! The address is opened and read on a helper thread, through the
//! [`NetworkVideoReader`]. The first picture shows as it comes, and each
//! one after it as much later as its time says: a server that sends a
//! burst does not play fast. A picture that comes later than it should by
//! more than [`LATE_NS`] moves the pace, so a stream that stalled goes on
//! live instead of catching up, and so does one whose times jump.
//!
//! When the stream ends or breaks, the source says why, keeps no picture,
//! and opens the address again after a pause that grows from
//! [`FIRST_RETRY`] to [`LAST_RETRY`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, SendTimeoutError, Sender, TryRecvError};
use openrecord_media_core::{Timestamp, VideoFrame};
use tracing::{debug, warn};

use super::video_file::{LARGEST, QUEUED};
use crate::ports::network_video::NetworkVideoReader;

/// Shown until the first picture, or the first refusal.
const CONNECTING: &str = "Connecting to the address.";

/// Shown when the helper thread cannot start.
const NOT_OPENED: &str = "The address could not be opened.";

/// Shown once the server sent the last picture.
const ENDED: &str = "The stream ended.";

/// Shown while no address is typed.
pub(super) const NO_ADDRESS: &str = "Type the address of the stream.";

/// Shown in a build that reads no network.
pub(super) const NOT_PLAYED: &str = "Network streams are not played in this build.";

/// How late a picture may be before the pace moves.
const LATE_NS: i128 = 300_000_000;

/// The furthest two pictures in a row may be apart: more is a jump of the
/// stream's times.
const LARGEST_STEP_NS: u64 = 5_000_000_000;

/// The pause before the first try to open the address again.
const FIRST_RETRY: Duration = Duration::from_secs(1);

/// The longest pause.
const LAST_RETRY: Duration = Duration::from_secs(15);

/// How long the helper waits before it looks whether it should stop.
const WAIT: Duration = Duration::from_millis(20);

enum Delivery {
    /// A picture, its time in the stream, and which opening of the
    /// address sent it.
    Picture {
        at_ns: u64,
        opening: u64,
        frame: VideoFrame,
    },
    /// Nothing comes for now, and why.
    Silent(String),
}

/// What is played, on the clock.
#[derive(Clone, Copy)]
struct Pace {
    /// Clock time of the stream's time 0.
    origin_ns: i128,
    /// The time of the last picture shown.
    last_ns: u64,
    opening: u64,
}

/// A running network source.
pub(super) struct NetworkFeed {
    deliveries: Receiver<Delivery>,
    pending: Option<(u64, u64, VideoFrame)>,
    pace: Option<Pace>,
    frame: Option<VideoFrame>,
    problem: Option<String>,
    stop: Arc<AtomicBool>,
}

impl NetworkFeed {
    /// Open `address` with `reader`, on a helper thread.
    pub(super) fn open(address: &str, reader: &Arc<dyn NetworkVideoReader>) -> Self {
        let (sender, deliveries) = crossbeam_channel::bounded(QUEUED);
        let stop = Arc::new(AtomicBool::new(false));
        let helper = Helper {
            reader: Arc::clone(reader),
            address: address.to_owned(),
            sender,
            stop: Arc::clone(&stop),
        };
        let spawned = std::thread::Builder::new()
            .name("openrecord-network-source".to_owned())
            .spawn(move || helper.run());
        let problem = match spawned {
            Ok(_) => CONNECTING,
            Err(error) => {
                warn!(%error, "could not start a network source thread");
                NOT_OPENED
            }
        };
        Self {
            deliveries,
            pending: None,
            pace: None,
            frame: None,
            problem: Some(problem.to_owned()),
            stop,
        }
    }

    pub(super) fn frame(&self) -> Option<&VideoFrame> {
        self.frame.as_ref()
    }

    pub(super) fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Move to `now`; `true` when the frame or the problem changed.
    pub(super) fn poll(&mut self, now: Timestamp) -> bool {
        let now = i128::from(now.as_nanos().unwrap_or(0));
        let mut changed = false;
        loop {
            if self.pending.is_none() {
                match self.deliveries.try_recv() {
                    Ok(Delivery::Picture {
                        at_ns,
                        opening,
                        frame,
                    }) => self.pending = Some((at_ns, opening, frame)),
                    Ok(Delivery::Silent(reason)) => {
                        changed |= self.problem.as_deref() != Some(&reason);
                        self.problem = Some(reason);
                        self.frame = None;
                        self.pace = None;
                        continue;
                    }
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                }
            }
            let Some((at_ns, opening, _)) = &self.pending else {
                break;
            };
            let (at_ns, opening) = (*at_ns, *opening);
            let due = self.due(at_ns, opening);
            if due.is_some_and(|due| due > now) {
                break;
            }
            let origin_ns = match (self.pace, due) {
                (Some(pace), Some(due)) if now - due <= LATE_NS => pace.origin_ns,
                _ => now - i128::from(at_ns),
            };
            self.pace = Some(Pace {
                origin_ns,
                last_ns: at_ns,
                opening,
            });
            self.frame = self.pending.take().map(|(_, _, frame)| frame);
            self.problem = None;
            changed = true;
        }
        changed
    }

    /// The clock time the picture at `at_ns` of `opening` is due, `None`
    /// when it starts a pace of its own.
    fn due(&self, at_ns: u64, opening: u64) -> Option<i128> {
        let pace = self.pace.filter(|pace| pace.opening == opening)?;
        let step = at_ns.checked_sub(pace.last_ns)?;
        (step <= LARGEST_STEP_NS).then(|| pace.origin_ns + i128::from(at_ns))
    }
}

impl Drop for NetworkFeed {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Helper {
    reader: Arc<dyn NetworkVideoReader>,
    address: String,
    sender: Sender<Delivery>,
    stop: Arc<AtomicBool>,
}

impl Helper {
    fn run(self) {
        let mut retry = FIRST_RETRY;
        for opening in 0.. {
            let mut pictures = 0_u64;
            let reason = match self.read(opening, &mut pictures) {
                Ok(()) => ENDED.to_owned(),
                Err(reason) => reason,
            };
            if self.stop.load(Ordering::Relaxed) || !self.deliver(Delivery::Silent(reason)) {
                return;
            }
            // A stream that played is not one that never answers.
            if pictures > 0 {
                retry = FIRST_RETRY;
            }
            debug!(
                seconds = retry.as_secs(),
                "a network source is opened again"
            );
            if !self.pause(retry) {
                return;
            }
            retry = (retry * 2).min(LAST_RETRY);
        }
    }

    /// Open the address and hand its pictures over until it ends or the
    /// input goes away.
    fn read(&self, opening: u64, pictures: &mut u64) -> Result<(), String> {
        let mut stream = self.reader.open(&self.address)?;
        let info = stream.info();
        if info.width == 0 || info.height == 0 {
            return Err("This video has no picture.".to_owned());
        }
        if info.width > LARGEST.0 || info.height > LARGEST.1 {
            return Err("This video is larger than 3840 × 2160.".to_owned());
        }
        while let Some(picture) = stream.next_picture()? {
            *pictures += 1;
            let delivery = Delivery::Picture {
                at_ns: picture.at_ns,
                opening,
                frame: picture.frame,
            };
            if !self.deliver(delivery) {
                return Ok(());
            }
        }
        Ok(())
    }

    /// Hand `delivery` over, waiting while the queue is full; `false`
    /// when the input went away meanwhile.
    fn deliver(&self, mut delivery: Delivery) -> bool {
        loop {
            if self.stop.load(Ordering::Relaxed) {
                return false;
            }
            match self.sender.send_timeout(delivery, WAIT) {
                Ok(()) => return true,
                Err(SendTimeoutError::Timeout(back)) => delivery = back,
                Err(SendTimeoutError::Disconnected(_)) => return false,
            }
        }
    }

    /// Wait `pause`; `false` when the input went away meanwhile.
    fn pause(&self, pause: Duration) -> bool {
        let mut left = pause;
        while !left.is_zero() {
            if self.stop.load(Ordering::Relaxed) {
                return false;
            }
            let step = left.min(WAIT);
            std::thread::sleep(step);
            left -= step;
        }
        !self.stop.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
#[path = "network_tests.rs"]
mod tests;
