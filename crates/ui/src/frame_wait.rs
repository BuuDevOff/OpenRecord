//! What a view that shows a preview waits for between two looks at it.
//!
//! A new frame wakes the view at once; without one it looks again after a
//! pause, for what no frame tells: a status, a size, a window gone from
//! the screen. A timer of GPUI cannot be taken back, and one made for each
//! frame ended on a thread of the pool a pause later: sixty threads woken
//! a second for nothing, for each preview on screen. The pause is one
//! timer, kept until it ends, whatever frames come meanwhile.
//!
//! A picture the preview shows by itself, on a surface of the card, wakes
//! nobody while it stays what it was drawn from ([`FrameSubscription`]):
//! its view then looks less often ([`ON_SURFACE`]), and a new size of the
//! view ends the wait ([`Room`]).

use std::cell::{Cell, RefCell};
use std::future::{poll_fn, Future};
use std::pin::{pin, Pin};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use gpui::{BackgroundExecutor, Task};
use openrecord_application::ports::program::FrameSubscription;

/// The pause between two looks of a view whose picture is on a surface.
/// Under the time after which a view that left the screen stops its
/// preview, which only a look finds.
pub const ON_SURFACE: Duration = Duration::from_millis(250);

/// The room a view has for its picture, in frame pixels: written as the
/// view is laid out, read by the loop that runs its preview, whose wait a
/// new size ends.
#[derive(Debug, Default)]
pub struct Room {
    size: Cell<Option<(u32, u32)>>,
    changed: Cell<bool>,
    waiting: RefCell<Option<Waker>>,
}

impl Room {
    /// The size last written.
    #[must_use]
    pub fn get(&self) -> Option<(u32, u32)> {
        self.size.get()
    }

    /// The view was laid out with room for `size`.
    pub fn set(&self, size: Option<(u32, u32)>) {
        if self.size.replace(size) == size {
            return;
        }
        self.changed.set(true);
        if let Some(waker) = self.waiting.take() {
            waker.wake();
        }
    }

    /// Ready once per new size.
    fn poll_changed(&self, cx: &Context<'_>) -> Poll<()> {
        if self.changed.take() {
            return Poll::Ready(());
        }
        *self.waiting.borrow_mut() = Some(cx.waker().clone());
        Poll::Pending
    }
}

/// The frames of a preview, and the pause between two looks without one.
pub struct FrameWait {
    frames: FrameSubscription,
    period: Duration,
    /// The pause that runs, until it ends, and how long it is.
    pause: Option<(Duration, Task<()>)>,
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
        self.wait(executor, self.period, None).await;
    }

    /// [`next`](Self::next) for a view with `room`, which a new size ends
    /// too, and whose pause is longer while its picture is `on_surface`.
    pub async fn next_in(&mut self, executor: &BackgroundExecutor, room: &Room, on_surface: bool) {
        let period = if on_surface {
            ON_SURFACE.max(self.period)
        } else {
            self.period
        };
        self.wait(executor, period, Some(room)).await;
    }

    async fn wait(&mut self, executor: &BackgroundExecutor, period: Duration, room: Option<&Room>) {
        // A pause made longer than is wanted now would hold the look back.
        self.pause.take_if(|(length, _)| *length > period);
        let (_, pause) = self
            .pause
            .get_or_insert_with(|| (period, executor.timer(period)));
        let mut frame = pin!(self.frames.next());
        let published = poll_fn(|cx| {
            if room.is_some_and(|room| room.poll_changed(cx).is_ready()) {
                return Poll::Ready(Some(true));
            }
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

#[cfg(test)]
mod tests {
    use std::rc::Rc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use gpui::TestAppContext;

    use super::*;

    const PERIOD: Duration = Duration::from_millis(33);

    /// How often a loop that waits with `on_surface` looked.
    fn looks(room: &Rc<Room>, on_surface: bool, cx: &TestAppContext) -> Arc<AtomicUsize> {
        let looked = Arc::new(AtomicUsize::new(0));
        let (count, room) = (Arc::clone(&looked), Rc::clone(room));
        let executor = cx.executor();
        cx.foreground_executor()
            .spawn(async move {
                let mut frames = FrameWait::new(FrameSubscription::never(), PERIOD);
                loop {
                    count.fetch_add(1, Ordering::SeqCst);
                    frames.next_in(&executor, &room, on_surface).await;
                }
            })
            .detach();
        looked
    }

    #[gpui::test]
    fn a_picture_on_a_surface_is_looked_at_less_often(cx: &mut TestAppContext) {
        for (on_surface, in_a_second) in [(false, 31), (true, 5)] {
            let looked = looks(&Rc::default(), on_surface, cx);
            cx.run_until_parked();
            // One tick at a time, as each pause begins at the end of the
            // one before.
            for _ in 0..1_000 {
                cx.executor().advance_clock(Duration::from_millis(1));
                cx.run_until_parked();
            }
            assert_eq!(looked.load(Ordering::SeqCst), in_a_second, "{on_surface}");
        }
    }

    #[gpui::test]
    fn a_new_size_ends_the_wait_and_the_same_one_does_not(cx: &mut TestAppContext) {
        let room = Rc::new(Room::default());
        let looked = looks(&room, true, cx);
        cx.run_until_parked();
        assert_eq!(looked.load(Ordering::SeqCst), 1);
        for (size, looks) in [((640, 360), 2), ((640, 360), 2), ((320, 180), 3)] {
            room.set(Some(size));
            cx.run_until_parked();
            assert_eq!(looked.load(Ordering::SeqCst), looks, "{size:?}");
            assert_eq!(room.get(), Some(size));
        }
    }
}
