//! The preview quality (ADR-0095, TASK.md 11.8) reaching the program
//! preview, in a headless window: the Production view at 1440 x 900 over
//! in-memory services, nothing on screen.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{px, size, TestAppContext, VisualTestContext, Window};
use openrecord_application::ports::exposure::{
    Exposure, ExposureTracker, ManualExposureTracker, NativeWindow,
};
use openrecord_application::ports::program::{PreviewFrame, PreviewStatus, ProgramPreview};

use super::super::ProductionView;
use crate::exposure::TestNativeWindow;
use crate::preview_quality::PreviewQuality;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
/// Most frames a change may take to reach the preview: two seconds.
const PATIENCE: u32 = 120;

/// A preview that runs once started and keeps the size of every start.
#[derive(Default)]
struct SizedPreview {
    sizes: Mutex<Vec<(u32, u32)>>,
}

impl SizedPreview {
    fn sizes(&self) -> Vec<(u32, u32)> {
        self.sizes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn last(&self) -> Option<(u32, u32)> {
        self.sizes().last().copied()
    }
}

impl ProgramPreview for SizedPreview {
    fn status(&self) -> PreviewStatus {
        if self.last().is_some() {
            PreviewStatus::Running {
                not_drawn: Vec::new(),
                problem: None,
            }
        } else {
            PreviewStatus::Stopped
        }
    }

    fn start(&self, width: u32, height: u32) {
        self.sizes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((width, height));
    }

    fn stop(&self) {}

    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        None
    }
}

fn frame(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(FRAME);
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// Draw frames until `done` holds, at most [`PATIENCE`] of them. Returns
/// whether it held.
fn frames_until(cx: &mut VisualTestContext, done: impl Fn() -> bool) -> bool {
    for _ in 0..PATIENCE {
        if done() {
            return true;
        }
        frame(cx);
    }
    done()
}

/// `size` scaled by `share` on each side, rounded as the stage rounds.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn share_of((width, height): (u32, u32), share: f32) -> (u32, u32) {
    #[allow(clippy::cast_precision_loss)]
    let scale = |side: u32| (side as f32 * share).round() as u32;
    (scale(width), scale(height))
}

#[test]
fn a_lower_quality_asks_the_running_preview_for_fewer_pixels_and_full_restores_them() {
    let preview = Arc::new(SizedPreview::default());
    let tracker = Arc::new(ManualExposureTracker::new(Exposure::Visible));
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preview: Arc::clone(&preview) as Arc<dyn ProgramPreview>,
        exposure: Arc::clone(&tracker) as Arc<dyn ExposureTracker>,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    app.set_global(TestNativeWindow(NativeWindow::from_raw(0x2a)));
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();

    // No quality chosen: the preview is asked for every pixel of the well.
    assert!(
        frames_until(&mut cx, || preview.last().is_some()),
        "the stage started the preview"
    );
    let full = preview.last().expect("a start");
    assert!(full.0 > 100 && full.1 > 100, "{full:?}");

    for quality in [PreviewQuality::Low, PreviewQuality::Balanced] {
        cx.update(|_, cx| PreviewQuality::choose(quality, cx));
        let wanted = share_of(full, quality.factor());
        assert!(
            frames_until(&mut cx, || preview.last() == Some(wanted)),
            "{quality:?}: asked for {wanted:?}, got {:?}",
            preview.sizes()
        );
    }

    cx.update(|_, cx| PreviewQuality::choose(PreviewQuality::Full, cx));
    assert!(
        frames_until(&mut cx, || preview.last() == Some(full)),
        "Full again: {:?}",
        preview.sizes()
    );
    // One start for each size: a choice that changes nothing asks for
    // nothing.
    cx.update(|_, cx| PreviewQuality::choose(PreviewQuality::Full, cx));
    for _ in 0..30 {
        frame(&mut cx);
    }
    assert_eq!(preview.sizes().len(), 4, "{:?}", preview.sizes());
}

#[test]
fn the_adaptive_cap_lowers_what_the_running_preview_draws_and_never_the_choice() {
    let preview = Arc::new(SizedPreview::default());
    let tracker = Arc::new(ManualExposureTracker::new(Exposure::Visible));
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preview: Arc::clone(&preview) as Arc<dyn ProgramPreview>,
        exposure: Arc::clone(&tracker) as Arc<dyn ExposureTracker>,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    app.set_global(TestNativeWindow(NativeWindow::from_raw(0x2b)));
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    assert!(
        frames_until(&mut cx, || preview.last().is_some()),
        "the stage started the preview"
    );
    let full = preview.last().expect("a start");

    cx.update(|_, cx| PreviewQuality::cap(PreviewQuality::Low, cx));
    let low = share_of(full, PreviewQuality::Low.factor());
    assert!(
        frames_until(&mut cx, || preview.last() == Some(low)),
        "capped: {:?}",
        preview.sizes()
    );
    assert_eq!(
        cx.update(|_, cx| PreviewQuality::current(cx)),
        PreviewQuality::Full,
        "the user's choice stays"
    );

    cx.update(|_, cx| PreviewQuality::cap(PreviewQuality::Full, cx));
    assert!(
        frames_until(&mut cx, || preview.last() == Some(full)),
        "the cap lifted: {:?}",
        preview.sizes()
    );
}
