//! Projector windows on GPUI's test platform: drawn into memory, never on
//! screen. The frame feed is a fake that counts its calls.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use gpui::{TestAppContext, VisualTestContext};
use openrecord_application::ports::program::{FrameSubscription, PreviewStatus};
use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::ids::CanvasId;

use super::*;

pub(super) const PC: CanvasId = CanvasId::from_raw(1);
const MOBILE: CanvasId = CanvasId::from_raw(2);
const MOBILE_SIZE: CanvasSize = CanvasSize::new(1080, 1920);

/// A feed that counts its calls and always has one frame once started.
#[derive(Default)]
pub(super) struct Feed {
    starts: Mutex<Vec<(u32, u32)>>,
    stops: AtomicUsize,
    /// Frames published after the first.
    published: AtomicUsize,
    subscribers: Mutex<Vec<Box<dyn Fn() + Send + Sync>>>,
    /// The refresh rate it was last told.
    refresh: Mutex<Option<FrameRate>>,
}

impl Feed {
    pub(super) fn starts(&self) -> Vec<(u32, u32)> {
        self.starts.lock().unwrap().clone()
    }

    pub(super) fn stops(&self) -> usize {
        self.stops.load(Ordering::SeqCst)
    }

    pub(super) fn refresh(&self) -> Option<FrameRate> {
        *self.refresh.lock().unwrap()
    }

    /// Publish another frame and wake who subscribed.
    fn publish(&self) {
        self.published.fetch_add(1, Ordering::SeqCst);
        for wake in self.subscribers.lock().unwrap().iter() {
            wake();
        }
    }
}

impl ProgramPreview for Feed {
    fn shown_at(&self, refresh: Option<FrameRate>) {
        *self.refresh.lock().unwrap() = refresh;
    }

    fn subscribe(&self) -> FrameSubscription {
        let (wake, subscription) = FrameSubscription::with_waker();
        self.subscribers.lock().unwrap().push(wake);
        subscription
    }

    fn status(&self) -> PreviewStatus {
        PreviewStatus::Stopped
    }

    fn start(&self, width: u32, height: u32) {
        self.starts.lock().unwrap().push((width, height));
    }

    fn stop(&self) {
        self.stops.fetch_add(1, Ordering::SeqCst);
    }

    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        let (width, height) = *self.starts.lock().unwrap().last()?;
        let bytes = usize::try_from(width * height * 4).unwrap();
        Some(Arc::new(PreviewFrame {
            width,
            height,
            bgra: Arc::from(vec![255_u8; bytes]),
            sequence: 1 + self.published.load(Ordering::SeqCst) as u64,
        }))
    }
}

/// An app with a host whose feeds are recorded, in the order opened.
pub(super) fn app() -> (TestAppContext, Arc<Mutex<Vec<Arc<Feed>>>>) {
    let app = TestAppContext::single();
    let feeds: Arc<Mutex<Vec<Arc<Feed>>>> = Arc::default();
    let made = Arc::clone(&feeds);
    let factory: FeedFactory = Arc::new(move |_: &ProjectorWindow| {
        let feed = Arc::new(Feed::default());
        made.lock().unwrap().push(Arc::clone(&feed));
        feed as Arc<dyn ProgramPreview>
    });
    app.update(|cx| cx.set_global(ProjectorHost::new(factory)));
    (app, feeds)
}

fn scenes() -> SceneCollection {
    SceneCollection::empty("Test").unwrap()
}

pub(super) fn open(app: &mut TestAppContext, source: ProjectorSource) -> ProjectorId {
    let screen = app.update(|cx| ProjectorHost::screens(cx)[0].key.clone());
    let id = app
        .update(|cx| ProjectorHost::open(cx, source, &screen, &CanvasSet::standard(), &scenes()))
        .expect("the projector opens");
    // GPUI opens the window on the next turn of the executor.
    app.run_until_parked();
    id
}

pub(super) fn handle(
    app: &mut TestAppContext,
    id: ProjectorId,
) -> Option<WindowHandle<ProjectorView>> {
    app.update(|cx| match cx.global::<ProjectorHost>().windows.get(&id) {
        Some(Slot::Open(handle)) => Some(*handle),
        _ => None,
    })
}

/// Let `polls` poll periods go by.
pub(super) fn run(app: &mut TestAppContext, polls: u32) {
    for _ in 0..polls {
        app.executor().advance_clock(POLL_PERIOD);
        app.run_until_parked();
    }
}

#[test]
fn the_picture_keeps_the_canvas_shape_inside_the_display() {
    let pc = CanvasSize::new(1920, 1080);
    let mobile = CanvasSize::new(1080, 1920);
    assert_eq!(fit(pc, (1920, 1080)), (1920, 1080));
    assert_eq!(fit(pc, (3840, 2160)), (3840, 2160));
    // A 16:10 display: bars above and below.
    assert_eq!(fit(pc, (1920, 1200)), (1920, 1080));
    // An ultrawide display: bars on the sides.
    assert_eq!(fit(pc, (3440, 1440)), (2560, 1440));
    // A vertical canvas on a landscape display.
    assert_eq!(fit(mobile, (1920, 1080)), (607, 1080));
    assert_eq!(fit(pc, (0, 1080)), (0, 0));
    assert_eq!(fit(CanvasSize::new(0, 0), (1920, 1080)), (0, 0));
}

#[test]
fn screens_come_from_the_displays() {
    let (app, _) = app();
    let screens = app.update(|cx| ProjectorHost::screens(cx));
    assert_eq!(screens.len(), 1);
    assert!(screens[0].primary);
    assert_eq!(screens[0].bounds.width, 1920);
    assert_eq!(screens[0].bounds.height, 1080);
}

#[test]
fn a_projector_opens_a_fullscreen_window_and_draws_its_feed_at_the_picture_size() {
    let (mut app, feeds) = app();
    let windows_before = app.update(|cx| cx.windows().len());
    let id = open(&mut app, ProjectorSource::Canvas(MOBILE));
    assert_eq!(app.update(|cx| cx.windows().len()), windows_before + 1);
    assert!(handle(&mut app, id).is_some());
    assert_eq!(
        app.update(|cx| ProjectorHost::projected_canvases(cx)),
        vec![MOBILE]
    );

    run(&mut app, 3);
    let feed = Arc::clone(&feeds.lock().unwrap()[0]);
    let window = handle(&mut app, id).unwrap();
    // The window covers the 1920 × 1080 test display, at the test
    // platform's scale factor.
    let scale = app
        .update(|cx| window.update(cx, |_, window, _| window.scale_factor()))
        .unwrap();
    assert!((scale - 2.0).abs() < f32::EPSILON, "scale {scale}");
    // The vertical canvas, letterboxed, in physical pixels: started once,
    // not at every poll.
    assert_eq!(feed.starts(), vec![fit(MOBILE_SIZE, (3840, 2160))]);
    assert_eq!(feed.starts(), vec![(1215, 2160)]);
    let shown = app
        .update(|cx| window.read_with(cx, |view, _| view.shown.as_ref().map(|(seq, _)| *seq)))
        .unwrap();
    assert_eq!(shown, Some(1));
}

#[test]
fn every_frame_is_shown_at_once_however_many_a_second() {
    let (mut app, feeds) = app();
    let id = open(&mut app, ProjectorSource::Canvas(PC));
    run(&mut app, 2);
    let feed = Arc::clone(&feeds.lock().unwrap()[0]);
    let window = handle(&mut app, id).unwrap();
    // A quarter of a second of a 240 canvas: no poll period goes by
    // between two frames.
    for frame in 2..=61 {
        feed.publish();
        app.run_until_parked();
        let shown = app
            .update(|cx| window.read_with(cx, |view, _| view.shown.as_ref().map(|(seq, _)| *seq)))
            .unwrap();
        assert_eq!(shown, Some(frame));
        app.executor().advance_clock(Duration::from_secs(1) / 240);
    }
}

#[test]
fn escape_closes_the_window_and_stops_the_feed_once() {
    let (mut app, feeds) = app();
    let id = open(&mut app, ProjectorSource::Canvas(PC));
    run(&mut app, 2);
    let window = handle(&mut app, id).unwrap();
    let windows_open = app.update(|cx| cx.windows().len());

    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    run(&mut app, 2);

    let feed = Arc::clone(&feeds.lock().unwrap()[0]);
    assert_eq!(feed.stops(), 1);
    assert_eq!(feed.starts().len(), 1);
    assert_eq!(app.update(|cx| ProjectorHost::projectors(cx)).len(), 0);
    assert!(handle(&mut app, id).is_none());
    assert_eq!(app.update(|cx| cx.windows().len()), windows_open - 1);
}

#[test]
fn escape_with_a_modifier_does_not_close() {
    let (mut app, _) = app();
    let id = open(&mut app, ProjectorSource::Canvas(PC));
    let window = handle(&mut app, id).unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.simulate_keystrokes("shift-escape");
    cx.run_until_parked();
    assert_eq!(app.update(|cx| ProjectorHost::projectors(cx)).len(), 1);
}

#[test]
fn a_second_projector_on_the_display_replaces_the_first_window() {
    let (mut app, feeds) = app();
    let first = open(&mut app, ProjectorSource::Canvas(PC));
    run(&mut app, 1);
    let windows_open = app.update(|cx| cx.windows().len());
    let second = open(&mut app, ProjectorSource::Canvas(MOBILE));
    run(&mut app, 1);
    assert!(handle(&mut app, first).is_none());
    assert!(handle(&mut app, second).is_some());
    assert_eq!(app.update(|cx| cx.windows().len()), windows_open);
    // The replaced window's feed stopped when its window went.
    assert_eq!(feeds.lock().unwrap()[0].stops(), 1);
}

#[test]
fn a_refused_projector_opens_no_window() {
    let (app, feeds) = app();
    let before = app.update(|cx| cx.windows().len());
    let refused = app.update(|cx| {
        ProjectorHost::open(
            cx,
            ProjectorSource::Canvas(PC),
            &ScreenKey::new("not-connected"),
            &CanvasSet::standard(),
            &scenes(),
        )
    });
    assert!(refused.is_err());
    assert_eq!(app.update(|cx| cx.windows().len()), before);
    assert_eq!(feeds.lock().unwrap().len(), 0);
}

#[test]
fn reconcile_and_close_all_close_the_windows() {
    let (mut app, feeds) = app();
    let id = open(&mut app, ProjectorSource::Canvas(MOBILE));
    run(&mut app, 1);
    let mut set = CanvasSet::standard();
    set.set_enabled(MOBILE, false).unwrap();
    let closed = app.update(|cx| ProjectorHost::reconcile(cx, &set, &scenes()));
    assert_eq!(closed.len(), 1);
    assert_eq!(closed[0].0.id, id);
    assert_eq!(closed[0].1, CloseReason::CanvasDisabled);
    run(&mut app, 1);
    assert!(handle(&mut app, id).is_none());
    assert_eq!(feeds.lock().unwrap()[0].stops(), 1);

    let again = open(&mut app, ProjectorSource::Canvas(PC));
    app.update(ProjectorHost::close_all);
    run(&mut app, 1);
    assert!(handle(&mut app, again).is_none());
    assert_eq!(app.update(|cx| ProjectorHost::projectors(cx)).len(), 0);
}

#[test]
fn without_a_host_nothing_opens() {
    let app = TestAppContext::single();
    let refused = app.update(|cx| {
        let screen = ProjectorHost::screens(cx)[0].key.clone();
        ProjectorHost::open(
            cx,
            ProjectorSource::Canvas(PC),
            &screen,
            &CanvasSet::standard(),
            &scenes(),
        )
    });
    assert!(refused.is_err());
    assert!(!app.update(|cx| ProjectorHost::close(cx, ProjectorId::from_raw(1))));
}

#[test]
fn a_projector_closed_while_its_window_opens_leaves_no_window() {
    let (mut app, _) = app();
    let before = app.update(|cx| cx.windows().len());
    let screen = app.update(|cx| ProjectorHost::screens(cx)[0].key.clone());
    let id = app
        .update(|cx| {
            ProjectorHost::open(
                cx,
                ProjectorSource::Canvas(PC),
                &screen,
                &CanvasSet::standard(),
                &scenes(),
            )
        })
        .unwrap();
    // GPUI has not opened the window yet.
    let opening = app.update(|cx| cx.global::<ProjectorHost>().windows.get(&id).copied());
    assert_eq!(opening, Some(Slot::Opening));
    assert!(app.update(|cx| ProjectorHost::close(cx, id)));
    app.run_until_parked();
    run(&mut app, 1);
    assert_eq!(app.update(|cx| cx.windows().len()), before);
    assert!(handle(&mut app, id).is_none());
    assert_eq!(app.update(|cx| ProjectorHost::projectors(cx)).len(), 0);
}
