//! Where the displays sit on the virtual desktop, and a watch that notices
//! a captured display being detached (ADR-0107).
//!
//! WGC raises `GraphicsCaptureItem::Closed` for a display that goes away,
//! but it did not raise it for every closed window (see `window_watch`),
//! so a display session does not rely on it alone: a thread checks a few
//! times a second whether the display's GDI device name is still attached,
//! and reports `SourceClosed` once it has been missing for a grace period,
//! as the duplication fallback does. A display that comes back within the
//! grace period (a topology change, a driver reset) is not reported. An
//! enumeration that finds no display at all says nothing either way: the
//! next check decides.

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{bounded, RecvTimeoutError, Sender};
use openrecord_application::ports::capture::{CaptureSourceId, DisplayLayout};

use super::monitors::{self, Monitor};
use super::session::Shared;
use super::DISPLAY_ID_PREFIX;

/// How often a captured display is checked.
const CHECK_EVERY: Duration = Duration::from_millis(250);
/// Consecutive checks a display may be missing before it counts as gone:
/// two seconds, the grace period of the duplication fallback.
const GRACE_CHECKS: u32 = 8;

/// The source identifier of the display named `device_name`.
pub(super) fn display_id(device_name: &str) -> CaptureSourceId {
    CaptureSourceId::new(format!("{DISPLAY_ID_PREFIX}{device_name}"))
}

/// Where each of `monitors` sits, in the same order.
pub(super) fn layout(monitors: &[Monitor]) -> Vec<DisplayLayout> {
    monitors
        .iter()
        .map(|monitor| DisplayLayout {
            source: display_id(&monitor.device_name),
            bounds: monitor.bounds,
            pixel_size: (monitor.width, monitor.height),
            primary: monitor.primary,
        })
        .collect()
}

/// What one check saw of the captured display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Presence {
    Attached,
    Missing,
    /// No display was enumerated at all: no conclusion.
    Unknown,
}

/// Whether the display named `device_name` is among `monitors`.
fn presence(device_name: &str, monitors: &[Monitor]) -> Presence {
    if monitors.is_empty() {
        Presence::Unknown
    } else if monitors
        .iter()
        .any(|monitor| monitor.device_name == device_name)
    {
        Presence::Attached
    } else {
        Presence::Missing
    }
}

/// Counts consecutive checks that found the display missing.
#[derive(Debug)]
struct LossDetector {
    grace_checks: u32,
    missing: u32,
}

impl LossDetector {
    fn new(grace_checks: u32) -> Self {
        Self {
            grace_checks,
            missing: 0,
        }
    }

    /// Record one check; `true` once the display has been missing for
    /// `grace_checks` checks in a row.
    fn observe(&mut self, presence: Presence) -> bool {
        match presence {
            Presence::Attached => self.missing = 0,
            Presence::Missing => self.missing += 1,
            Presence::Unknown => {}
        }
        self.missing >= self.grace_checks
    }
}

/// A thread watching one captured display. Stopped by
/// [`DisplayWatch::stop`].
#[derive(Debug)]
pub(super) struct DisplayWatch {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl DisplayWatch {
    /// Watch the display named `device_name`, and report through `shared`
    /// when it is gone.
    pub(super) fn start(device_name: String, shared: Arc<Shared>) -> std::io::Result<Self> {
        Self::spawn(
            CHECK_EVERY,
            GRACE_CHECKS,
            move || presence(&device_name, &monitors::enumerate()),
            move || shared.report_source_closed(),
        )
    }

    /// Run `check` every `every` until it has seen the display missing
    /// `grace_checks` times in a row, then call `gone` once.
    fn spawn(
        every: Duration,
        grace_checks: u32,
        mut check: impl FnMut() -> Presence + Send + 'static,
        gone: impl FnOnce() + Send + 'static,
    ) -> std::io::Result<Self> {
        let (stop, stopped) = bounded::<()>(0);
        let thread = std::thread::Builder::new()
            .name("openrecord-wgc-display-watch".into())
            .spawn(move || {
                let mut detector = LossDetector::new(grace_checks);
                loop {
                    match stopped.recv_timeout(every) {
                        Err(RecvTimeoutError::Timeout) => {}
                        // Stopped: the sender was dropped.
                        Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
                    }
                    if detector.observe(check()) {
                        gone();
                        return;
                    }
                }
            })?;
        Ok(Self {
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    /// Stop watching and wait for the thread to end; harmless twice.
    pub(super) fn stop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for DisplayWatch {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use openrecord_application::ports::capture::DesktopRect;
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::HMONITOR;

    use super::*;

    fn monitor(name: &str, primary: bool, bounds: DesktopRect, size: (u32, u32)) -> Monitor {
        Monitor {
            handle: HMONITOR::default(),
            device_name: name.into(),
            primary,
            width: size.0,
            height: size.1,
            refresh_hz: 60,
            bounds,
        }
    }

    fn two_monitors() -> Vec<Monitor> {
        vec![
            monitor(
                r"\\.\DISPLAY2",
                true,
                DesktopRect::new(0, 0, 2560, 1440),
                (2560, 1440),
            ),
            monitor(
                r"\\.\DISPLAY1",
                false,
                DesktopRect::new(-1280, 0, 1280, 720),
                (1920, 1080),
            ),
        ]
    }

    #[test]
    fn each_display_is_listed_with_its_bounds_and_pixel_size() {
        let layout = layout(&two_monitors());
        assert_eq!(layout.len(), 2);
        assert_eq!(layout[0].source.as_str(), r"windows.display:\\.\DISPLAY2");
        assert!(layout[0].primary);
        assert_eq!(layout[0].bounds, DesktopRect::new(0, 0, 2560, 1440));
        assert_eq!(layout[1].source.as_str(), r"windows.display:\\.\DISPLAY1");
        assert!(!layout[1].primary);
        assert_eq!(layout[1].bounds, DesktopRect::new(-1280, 0, 1280, 720));
        // Scaled desktop units; frames come at the physical size.
        assert_eq!(layout[1].pixel_size, (1920, 1080));
    }

    #[test]
    fn gdi_rectangles_become_desktop_rectangles() {
        let rect = RECT {
            left: -1920,
            top: -200,
            right: 0,
            bottom: 880,
        };
        assert_eq!(
            monitors::desktop_rect(rect),
            DesktopRect::new(-1920, -200, 1920, 1080)
        );
        let inverted = RECT {
            left: 10,
            top: 10,
            right: 0,
            bottom: 0,
        };
        assert_eq!(monitors::desktop_rect(inverted).area(), 0);
    }

    #[test]
    fn a_display_is_present_while_its_device_name_is_enumerated() {
        let monitors = two_monitors();
        assert_eq!(presence(r"\\.\DISPLAY1", &monitors), Presence::Attached);
        assert_eq!(presence(r"\\.\DISPLAY3", &monitors), Presence::Missing);
        assert_eq!(presence(r"\\.\DISPLAY1", &[]), Presence::Unknown);
    }

    #[test]
    fn a_display_counts_as_gone_after_the_grace_checks_in_a_row() {
        let mut detector = LossDetector::new(3);
        assert!(!detector.observe(Presence::Missing));
        assert!(!detector.observe(Presence::Missing));
        // Back in time: the count starts again.
        assert!(!detector.observe(Presence::Attached));
        assert!(!detector.observe(Presence::Missing));
        assert!(!detector.observe(Presence::Missing));
        // An empty enumeration neither resets nor counts.
        assert!(!detector.observe(Presence::Unknown));
        assert!(detector.observe(Presence::Missing));
    }

    /// Plays `checks` in order, then reports the display attached.
    fn scripted(checks: Vec<Presence>) -> impl FnMut() -> Presence + Send + 'static {
        let checks = Arc::new(Mutex::new(VecDeque::from(checks)));
        move || {
            checks
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Presence::Attached)
        }
    }

    #[test]
    fn the_watch_reports_a_detached_display_once() {
        let (gone_tx, gone_rx) = bounded(4);
        let mut watch = DisplayWatch::spawn(
            Duration::from_millis(1),
            2,
            scripted(vec![
                Presence::Attached,
                Presence::Missing,
                Presence::Missing,
                Presence::Missing,
            ]),
            move || gone_tx.send(()).unwrap(),
        )
        .unwrap();
        gone_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        watch.stop();
        assert!(gone_rx.try_recv().is_err(), "reported once");
    }

    #[test]
    fn a_display_that_stays_attached_is_never_reported() {
        let (gone_tx, gone_rx) = bounded(1);
        let mut watch = DisplayWatch::spawn(
            Duration::from_millis(1),
            2,
            scripted(vec![
                Presence::Missing,
                Presence::Attached,
                Presence::Missing,
                Presence::Unknown,
                Presence::Attached,
            ]),
            move || gone_tx.send(()).unwrap(),
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(50));
        watch.stop();
        watch.stop();
        assert!(gone_rx.try_recv().is_err());
    }
}
