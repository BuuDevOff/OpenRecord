//! What a view that shows a preview waits for between two looks at it.
//!
//! A new frame wakes the view at once; without one it looks again after a
//! pause, for what no frame tells: a status, a size, a window gone from
//! the screen. A timer of GPUI cannot be taken back, and one made for each
//! frame ended on a thread of the pool a pause later: sixty threads woken
//! a second for nothing, for each preview on screen. The pause is one
//! timer, kept until it ends, whatever frames come meanwhile.

use std::future::{poll_fn, Future};
use std::pin::{pin, Pin};
use std::task::Poll;
use std::time::Duration;

use gpui::{BackgroundExecutor, Task};
use openrecord_application::ports::program::FrameSubscription;

/// The frames of a preview, and the pause between two looks without one.
pub struct FrameWait {
    frames: FrameSubscription,
    period: Duration,
    /// The pause that runs, until it ends.
    pause: Option<Task<()>>,
}

impl FrameWait {
    /// The wait of a view on `frames`, which looks at least every
    /// `period`.
    #[must_use]
    pub fn new(frames: FrameSubscription, period: Duration) -> Self {
        Self {
            frames,
            period,
            pause: None,
        }
    }

    /// Wait for the next frame or the end of the pause, whichever comes
    /// first. Once the preview is gone, each call is a pause.
    pub async fn next(&mut self, executor: &BackgroundExecutor) {
        let period = self.period;
        let pause = self.pause.get_or_insert_with(|| executor.timer(period));
        let mut frame = pin!(self.frames.next());
        let published = poll_fn(|cx| {
            if let Poll::Ready(published) = frame.as_mut().poll(cx) {
                return Poll::Ready(Some(published));
            }
            Pin::new(&mut *pause).poll(cx).map(|()| None)
        })
        .await;
        match published {
            // The pause goes on: the next wait has what is left of it.
            Some(true) => {}
            // No frame will wake the view any more.
            Some(false) => {
                pause.await;
                self.pause = None;
            }
            None => self.pause = None,
        }
    }
}
