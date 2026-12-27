//! A projector nobody can see draws nothing (ADR-0034, ADR-0334), on
//! GPUI's test platform with a manual tracker: no real window.

use std::sync::Arc;

use gpui::{div, prelude::*, Context, Entity, TestAppContext, VisualTestContext, Window};
use openrecord_application::ports::exposure::{Exposure, ManualExposureTracker, NativeWindow};
use openrecord_domain::canvas::FrameRate;
use openrecord_domain::projector::{ProjectorId, ProjectorSource};

use super::tests::{app, handle, open, run, Feed, PC};
use super::ProjectorHost;
use crate::exposure::{Exposed, TestNativeWindow};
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

fn fps(num: u32) -> FrameRate {
    FrameRate { num, den: 1 }
}

#[test]
fn a_projector_is_limited_by_the_display_its_own_window_is_on() {
    let mut rig = rig();
    let window = NativeWindow::from_raw(0x51);
    let elsewhere = NativeWindow::from_raw(0x52);
    assert_eq!(rig.feed.refresh(), None, "not known: no limit");
    // Another window's display, the main one's for example, plays no part.
    rig.tracker.set_refresh_rate(elsewhere, Some(fps(240)));
    run(&mut rig.app, 3);
    assert_eq!(rig.feed.refresh(), None);

    for rate in [Some(fps(60)), Some(fps(144)), None] {
        rig.tracker.set_refresh_rate(window, rate);
        run(&mut rig.app, 3);
        assert_eq!(rig.feed.refresh(), rate);
    }
    // Followed without a restart.
    assert_eq!(rig.counts(), (1, 0));
}

#[test]
fn neither_the_pointer_nor_the_focus_changes_the_limit() {
    let mut rig = rig();
    rig.tracker
        .set_refresh_rate(NativeWindow::from_raw(0x51), Some(fps(60)));
    run(&mut rig.app, 3);
    assert_eq!(rig.feed.refresh(), Some(fps(60)));

    // A window on a display of 144 takes the focus and the pointer.
    let other = NativeWindow::from_raw(0x52);
    rig.tracker.set_refresh_rate(other, Some(fps(144)));
    rig.app.set_global(TestNativeWindow(other));
    let second = rig
        .app
        .open_window(gpui::size(gpui::px(300.0), gpui::px(200.0)), |_, cx| Seen {
            exposed: cx.new(Exposed::new),
        });
    let mut cx = VisualTestContext::from_window(second.into(), &rig.app);
    cx.update(|window, _| window.activate_window());
    cx.simulate_mouse_move(
        gpui::point(gpui::px(20.0), gpui::px(20.0)),
        None,
        gpui::Modifiers::default(),
    );
    cx.run_until_parked();
    let its_own = second
        .read_with(&cx, |view, cx| view.exposed.read(cx).refresh_rate())
        .unwrap();
    assert_eq!(its_own, Some(fps(144)), "each window has its display's");
    run(&mut rig.app, 5);
    assert_eq!(rig.feed.refresh(), Some(fps(60)));
    assert_eq!(rig.counts(), (1, 0));
}

/// A window that holds one probe.
struct Seen {
    exposed: Entity<Exposed>,
}

impl Render for Seen {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div().size_full().child(Exposed::probe(&self.exposed))
    }
}
