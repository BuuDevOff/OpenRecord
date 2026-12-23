//! A projector nobody can see draws nothing (ADR-0034, ADR-0334), on
//! GPUI's test platform with a manual tracker: no real window.

use std::sync::Arc;

use gpui::{TestAppContext, VisualTestContext, Window};
use openrecord_application::ports::exposure::{Exposure, ManualExposureTracker, NativeWindow};
use openrecord_domain::projector::{ProjectorId, ProjectorSource};

use super::tests::{app, handle, open, run, Feed, PC};
use super::ProjectorHost;
use crate::exposure::TestNativeWindow;
use crate::services::UiServices;

struct Rig {
    app: TestAppContext,
    tracker: Arc<ManualExposureTracker>,
    feed: Arc<Feed>,
    id: ProjectorId,
}

/// A projector open and drawing, its window watched by the tracker the
/// services hold.
fn rig() -> Rig {
    let (mut app, feeds) = app();
    let tracker = Arc::new(ManualExposureTracker::new(Exposure::Visible));
    app.set_global(TestNativeWindow(NativeWindow::from_raw(0x51)));
    app.set_global(UiServices {
        exposure: Arc::clone(&tracker) as _,
        ..UiServices::in_memory()
    });
    let id = open(&mut app, ProjectorSource::Canvas(PC));
    run(&mut app, 2);
    let window = handle(&mut app, id).expect("open");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
    let feed = Arc::clone(&feeds.lock().unwrap()[0]);
    Rig {
        app,
        tracker,
        feed,
        id,
    }
}

impl Rig {
    fn counts(&self) -> (usize, usize) {
        (self.feed.starts().len(), self.feed.stops())
    }

    /// Whether a picture is on the window.
    fn has_picture(&mut self) -> bool {
        let window = handle(&mut self.app, self.id).expect("open");
        self.app
            .update(|cx| window.read_with(cx, |view, _| view.shown.is_some()))
            .unwrap()
    }
}

#[test]
fn a_projector_stops_while_the_display_is_off_or_the_session_locked() {
    let mut rig = rig();
    assert_eq!(rig.tracker.watched().len(), 1, "the whole window");
    assert_eq!(rig.counts(), (1, 0));
    for (round, gone) in [
        Exposure::DisplayOff,
        Exposure::SessionLocked,
        Exposure::Covered,
    ]
    .into_iter()
    .enumerate()
    {
        rig.tracker.set(gone);
        run(&mut rig.app, 120);
        assert_eq!(
            rig.counts(),
            (round + 1, round + 1),
            "{gone:?}: stopped once, and not started again"
        );
        assert!(rig.has_picture(), "the last picture stays");

        // No poll period goes by: the change itself brings it back.
        rig.tracker.set(Exposure::Visible);
        rig.app.run_until_parked();
        assert_eq!(rig.counts(), (round + 2, round + 1), "back at once");
        run(&mut rig.app, 3);
        assert_eq!(rig.counts(), (round + 2, round + 1), "started once");
    }
}

#[test]
fn a_projector_closed_while_the_session_is_locked_leaves_nothing_running() {
    let mut rig = rig();
    rig.tracker.set(Exposure::SessionLocked);
    run(&mut rig.app, 3);
    let id = rig.id;
    assert!(rig.app.update(|cx| ProjectorHost::close(cx, id)));
    rig.tracker.set(Exposure::Visible);
    run(&mut rig.app, 40);
    assert_eq!(rig.counts(), (1, 1));
    assert!(handle(&mut rig.app, id).is_none());
    assert_eq!(rig.tracker.watched().len(), 0, "the watch ended");
}
