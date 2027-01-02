use std::{
    sync::{
        Arc, Condvar, LazyLock, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use gpui::FrameRequestSource;
use gpui_util::ResultExt;
use windows::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{DWM_TIMING_INFO, DwmFlush, DwmGetCompositionTimingInfo},
    System::Performance::QueryPerformanceFrequency,
};

static QPC_TICKS_PER_SECOND: LazyLock<u64> = LazyLock::new(|| {
    let mut frequency = 0;
    // On systems that run Windows XP or later, the function will always succeed and
    // will thus never return zero.
    unsafe { QueryPerformanceFrequency(&mut frequency).unwrap() };
    frequency as u64
});

const VSYNC_INTERVAL_THRESHOLD: Duration = Duration::from_millis(1);
const DEFAULT_VSYNC_INTERVAL: Duration = Duration::from_micros(16_666); // ~60Hz

/// How often the vsync thread looks at the windows while none wants a frame:
/// for what sends no message of its own (a cloaked window, a lost device),
/// and for a frame some path would have wanted without saying so.
pub(crate) const IDLE_LOOK: Duration = Duration::from_millis(100);

/// Wakes the vsync thread from its rest.
#[derive(Default)]
pub(crate) struct VSyncWake {
    asked: Mutex<bool>,
    changed: Condvar,
}

impl VSyncWake {
    pub(crate) fn ask(&self) {
        *self.asked.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.changed.notify_one();
    }

    /// Waits until asked, `most` at the longest; at once when asked since the
    /// last time.
    pub(crate) fn rest(&self, most: Duration) {
        let asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut asked, _) = self
            .changed
            .wait_timeout_while(asked, most, |asked| !*asked)
            .unwrap_or_else(PoisonError::into_inner);
        *asked = false;
    }
}

/// Whether a window waits for a frame. Set by whatever needs one, cleared as
/// the window begins to draw: what is wanted during a draw is for the next.
pub(crate) struct FrameDemand {
    wanted: AtomicBool,
    wake: Arc<VSyncWake>,
}

impl FrameDemand {
    pub(crate) fn new(wake: Arc<VSyncWake>) -> Self {
        Self {
            wanted: AtomicBool::new(true),
            wake,
        }
    }

    pub(crate) fn want(&self) {
        if !self.wanted.swap(true, Ordering::AcqRel) {
            self.wake.ask();
        }
    }

    pub(crate) fn is_wanted(&self) -> bool {
        self.wanted.load(Ordering::Acquire)
    }

    pub(crate) fn begin_draw(&self) {
        self.wanted.store(false, Ordering::Release);
    }
}

pub(crate) struct VSyncProvider {
    interval: Duration,
    f: Box<dyn Fn() -> bool>,
}

impl VSyncProvider {
    pub(crate) fn new() -> Self {
        let interval = get_dwm_interval()
            .context("Failed to get DWM interval")
            .log_err()
            .unwrap_or(DEFAULT_VSYNC_INTERVAL);
        let f = Box::new(|| unsafe { DwmFlush().is_ok() });
        Self { interval, f }
    }

    /// `rested`: the thread did not wait for the vsync before this one, so
    /// one that comes at once is a vsync all the same.
    pub(crate) fn wait_for_vsync(&self, rested: bool) -> FrameRequestSource {
        let vsync_start = Instant::now();
        let wait_succeeded = (self.f)();
        let elapsed = vsync_start.elapsed();
        // DwmFlush and DCompositionWaitForCompositorClock returns very early
        // instead of waiting until vblank when the monitor goes to sleep or is
        // unplugged (nothing to present due to desktop occlusion). We use 1ms as
        // a threshold for the duration of the wait functions and fallback to
        // Sleep() if it returns before that. This could happen during normal
        // operation for the first call after the vsync thread becomes non-idle,
        // but it shouldn't happen often.
        if !wait_succeeded || (elapsed < VSYNC_INTERVAL_THRESHOLD && !rested) {
            log::trace!("VSyncProvider::wait_for_vsync() took less time than expected");
            std::thread::sleep(self.interval);
            FrameRequestSource::LocalSchedule
        } else {
            FrameRequestSource::NativeCallback
        }
    }
}

fn get_dwm_interval() -> Result<Duration> {
    let mut timing_info = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut timing_info) }?;
    let interval = retrieve_duration(timing_info.qpcRefreshPeriod, *QPC_TICKS_PER_SECOND);
    // Check for interval values that are impossibly low. A 29 microsecond
    // interval was seen (from a qpcRefreshPeriod of 60).
    if interval < VSYNC_INTERVAL_THRESHOLD {
        Ok(retrieve_duration(
            timing_info.rateRefresh.uiDenominator as u64,
            timing_info.rateRefresh.uiNumerator as u64,
        ))
    } else {
        Ok(interval)
    }
}

#[inline]
fn retrieve_duration(counts: u64, ticks_per_second: u64) -> Duration {
    let ticks_per_microsecond = ticks_per_second / 1_000_000;
    Duration::from_micros(counts / ticks_per_microsecond)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn successful_compositor_wait_reports_native_callback() {
        let provider = VSyncProvider {
            interval: Duration::ZERO,
            f: Box::new(|| {
                std::thread::sleep(VSYNC_INTERVAL_THRESHOLD * 2);
                true
            }),
        };

        assert_eq!(
            provider.wait_for_vsync(false),
            FrameRequestSource::NativeCallback
        );
    }

    #[test]
    fn a_vsync_that_comes_at_once_counts_only_after_a_rest() {
        let provider = VSyncProvider {
            interval: Duration::ZERO,
            f: Box::new(|| true),
        };

        assert_eq!(
            provider.wait_for_vsync(true),
            FrameRequestSource::NativeCallback
        );
        assert_eq!(
            provider.wait_for_vsync(false),
            FrameRequestSource::LocalSchedule
        );
    }

    #[test]
    fn a_frame_wanted_ends_the_rest_even_when_it_was_wanted_before_it() {
        let long = Duration::from_secs(60);
        let wake = Arc::new(VSyncWake::default());
        let demand = Arc::new(FrameDemand::new(wake.clone()));
        assert!(demand.is_wanted(), "a new window draws");
        demand.begin_draw();
        assert!(!demand.is_wanted());

        // Before the rest begins: it does not begin.
        demand.want();
        wake.rest(long);
        // During it, from another thread.
        demand.begin_draw();
        let other = demand.clone();
        let asks = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            other.want();
        });
        wake.rest(long);
        asks.join().unwrap();
        assert!(demand.is_wanted());

        // Nothing wanted: as long as it was told.
        let began = Instant::now();
        wake.rest(Duration::from_millis(20));
        assert!(began.elapsed() >= Duration::from_millis(19));
    }

    #[test]
    fn failed_compositor_wait_reports_local_schedule_even_after_threshold() {
        let provider = VSyncProvider {
            interval: Duration::ZERO,
            f: Box::new(|| {
                std::thread::sleep(VSYNC_INTERVAL_THRESHOLD * 2);
                false
            }),
        };

        assert_eq!(
            provider.wait_for_vsync(false),
            FrameRequestSource::LocalSchedule
        );
    }
}
