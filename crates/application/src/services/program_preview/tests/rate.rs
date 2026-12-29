//! How often a preview draws (ADR-0372): as often as the canvas it shows,
//! at whatever rate that is, following it while it runs, and not at all
//! once stopped.

use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::ids::CanvasId;
use openrecord_domain::studio::StudioCanvas;

use super::*;
use crate::services::program_preview::rate::{rates_on, PreviewRates, PreviewedCanvas};

const PC: CanvasId = CanvasId::from_raw(1);
const MOBILE: CanvasId = CanvasId::from_raw(2);

fn fps(num: u32) -> FrameRate {
    FrameRate { num, den: 1 }
}

/// Draws nothing, counts the frames, and keeps the intervals it was told.
#[derive(Default)]
struct Paced {
    drawn: AtomicUsize,
    intervals: Mutex<Vec<Duration>>,
}

impl PreviewRenderer for Paced {
    fn paced_at(&self, interval: Duration) {
        self.intervals.lock().unwrap().push(interval);
    }

    fn render(
        &self,
        _scene: &Scene,
        _sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        self.drawn.fetch_add(1, Ordering::SeqCst);
        Ok(vec![0; (width * height * 4) as usize])
    }
}

/// A preview of a display, and the rates it reads.
struct Rated {
    rates: Arc<Mutex<Option<PreviewRates>>>,
    renderer: Arc<Paced>,
    capture: Arc<Capture>,
    preview: ProgramPreviewService,
}

impl Rated {
    fn new(rates: Option<PreviewRates>) -> Self {
        let scenes = Arc::new(SceneService::in_memory());
        let scene = scenes.add_scene(Some("Main")).unwrap();
        scenes.set_active(scene).unwrap();
        let display = SourceKind::Display {
            target: Some(CaptureTarget {
                key: DISPLAY_KEY.into(),
                label: "Display one".into(),
            }),
            cursor: false,
        };
        scenes.add_source(scene, display, None).unwrap();
        let rates = Arc::new(Mutex::new(rates));
        let renderer = Arc::new(Paced::default());
        let capture = Arc::new(Capture::default());
        let read = Arc::clone(&rates);
        let preview = ProgramPreviewService::new(
            scenes,
            PreviewPorts {
                capture: Some(Arc::clone(&capture) as Arc<dyn VideoCapturePort>),
                capture_unavailable: String::new(),
                images: Arc::new(Images::default()),
                renderer: Arc::clone(&renderer) as Arc<dyn PreviewRenderer>,
            },
            PreviewConfig::DEFAULT,
        )
        .with_rates(Arc::new(move || *read.lock().unwrap()));
        Self {
            rates,
            renderer,
            capture,
            preview,
        }
    }

    fn set(&self, rates: Option<PreviewRates>) {
        *self.rates.lock().unwrap() = rates;
    }

    fn drawn(&self) -> usize {
        self.renderer.drawn.load(Ordering::SeqCst)
    }

    fn intervals(&self) -> Vec<Duration> {
        self.renderer.intervals.lock().unwrap().clone()
    }

    /// The rate each capture was opened at.
    fn captured(&self) -> Vec<FrameRate> {
        let opened = self.capture.opened.lock().unwrap();
        opened
            .iter()
            .map(|(config, ..)| config.frame_rate)
            .collect()
    }

    /// Frames drawn in `window` while the display always has a new
    /// picture, and how long that took.
    fn drawn_in(&self, window: Duration) -> (u32, Duration) {
        let sender = self
            .capture
            .opened
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .1
            .clone();
        let picture = CapturedVideoFrame {
            frame: frame(4, 2),
            source: CaptureSourceId::new(DISPLAY_KEY),
            capture_pts: Timestamp::from_nanos(0),
            dropped_since_last: 0,
        };
        let (from, before) = (Instant::now(), self.drawn());
        while from.elapsed() < window {
            let _ = sender.try_send(picture.clone());
            std::thread::sleep(Duration::from_millis(1));
        }
        let drawn = u32::try_from(self.drawn() - before).unwrap();
        (drawn, from.elapsed())
    }
}

#[test]
fn a_preview_draws_as_often_as_its_canvas_at_any_rate() {
    for rate in [30, 60, 144, 240] {
        let rated = Rated::new(Some(PreviewRates::both(fps(rate))));
        rated.preview.start(16, 8);
        wait_for("the capture", || rated.capture.opened() == 1);
        assert_eq!(rated.captured(), [fps(rate)]);
        assert_eq!(rated.intervals(), [frame_interval(fps(rate))]);
        let (drawn, took) = rated.drawn_in(Duration::from_millis(500));
        // Never faster than the canvas, whatever the machine does. How
        // close it comes is measured by `the_rate_reached`, alone.
        let most = took.as_secs_f64() * f64::from(rate) + 2.0;
        assert!(f64::from(drawn) <= most, "{drawn} at {rate} in {took:?}");
        assert!(drawn > 0);
        rated.preview.stop();
    }
}

#[test]
#[ignore = "a measure of time, to run alone"]
fn the_rate_reached() {
    for rate in [30, 60, 120, 144, 240] {
        let rated = Rated::new(Some(PreviewRates::both(fps(rate))));
        rated.preview.start(16, 8);
        wait_for("the capture", || rated.capture.opened() == 1);
        rated.drawn_in(Duration::from_millis(200));
        let (drawn, took) = rated.drawn_in(Duration::from_secs(3));
        let reached = f64::from(drawn) / took.as_secs_f64();
        println!("canvas {rate}: {reached:.1} frames drawn a second");
        assert!(reached > f64::from(rate) * 0.95, "{reached} at {rate}");
        rated.preview.stop();
    }
}

#[test]
fn a_running_preview_follows_its_canvas_and_keeps_its_picture() {
    let rated = Rated::new(Some(PreviewRates::both(fps(30))));
    rated.preview.start(16, 8);
    wait_for("the capture", || rated.capture.opened() == 1);
    rated.capture.push(4, 2);
    wait_for("the display drawn", || {
        rated.preview.source_sizes().len() == 1
    });

    rated.set(Some(PreviewRates::both(fps(240))));
    wait_for("a capture at the new rate", || rated.capture.opened() == 2);
    assert_eq!(rated.captured(), [fps(30), fps(240)]);
    assert!(rated.capture.opened.lock().unwrap()[0]
        .2
        .load(Ordering::SeqCst));
    // The new capture has given nothing yet: the last picture is shown.
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(rated.preview.source_sizes().len(), 1);
    assert_eq!(not_drawn(&rated.preview), Vec::<String>::new());

    // Not read: nothing changes.
    rated.set(None);
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(rated.capture.opened(), 2);
    wait_for("the renderer told", || rated.intervals().len() == 2);
    assert_eq!(rated.intervals()[1], frame_interval(fps(240)));
    rated.preview.stop();
}

#[test]
fn a_preview_slower_than_its_captures_opens_them_once() {
    let drawn_at = |drawn| PreviewRates {
        drawn: fps(drawn),
        captured: fps(144),
    };
    let rated = Rated::new(Some(drawn_at(30)));
    rated.preview.start(16, 8);
    wait_for("the capture", || rated.capture.opened() == 1);
    assert_eq!(rated.captured(), [fps(144)]);
    rated.set(Some(drawn_at(60)));
    wait_for("the new rate", || rated.intervals().len() == 2);
    assert_eq!(rated.capture.opened(), 1);
    rated.preview.stop();
}

#[test]
fn a_stopped_preview_draws_and_captures_nothing_whatever_the_rate() {
    let rated = Rated::new(Some(PreviewRates::both(fps(240))));
    rated.preview.start(16, 8);
    wait_for("the capture", || rated.capture.opened() == 1);
    rated.preview.stop();
    assert!(rated.capture.stopped());
    let (drawn, opened, told) = (rated.drawn(), rated.capture.opened(), rated.intervals());
    rated.set(Some(PreviewRates::both(fps(60))));
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(rated.drawn(), drawn);
    assert_eq!(rated.capture.opened(), opened);
    assert_eq!(rated.intervals(), told);
    // It starts again at the rate of now.
    rated.preview.start(16, 8);
    wait_for("the capture again", || rated.capture.opened() == 2);
    assert_eq!(rated.captured(), [fps(240), fps(60)]);
    rated.preview.stop();
}

#[test]
fn a_preview_has_the_rate_of_its_canvas_and_the_captures_the_fastest() {
    let mut set = CanvasSet::standard();
    set.set_enabled(MOBILE, true).unwrap();
    set.set_frame_rate(PC, fps(144)).unwrap();
    set.set_frame_rate(MOBILE, fps(30)).unwrap();
    let mobile = PreviewedCanvas::Studio(StudioCanvas::Mobile);
    let rates = |set: &CanvasSet, canvas| rates_on(set, canvas, |rate| rate).unwrap();
    assert_eq!(
        rates(&set, mobile),
        PreviewRates {
            drawn: fps(30),
            captured: fps(144),
        }
    );
    assert_eq!(
        rates(&set, PreviewedCanvas::Canvas(MOBILE)),
        rates(&set, mobile)
    );
    let pc = PreviewedCanvas::Studio(StudioCanvas::Pc);
    assert_eq!(rates(&set, pc), PreviewRates::both(fps(144)));
    // Encoded slower than it is composed.
    let halved = |rate: FrameRate| fps(rate.num / 2);
    assert_eq!(
        rates_on(&set, pc, halved),
        Some(PreviewRates::both(fps(72)))
    );
    // Off: nothing encodes it, and the program's rate is used.
    set.set_enabled(MOBILE, false).unwrap();
    assert_eq!(rates(&set, mobile), PreviewRates::both(fps(144)));
}

/// The rates a canvas of `canvas` has on a display of `refresh`.
fn on_display(canvas: u32, refresh: Option<FrameRate>) -> FrameRate {
    let rates = PreviewRates::both(fps(canvas)).shown_at(refresh);
    assert_eq!(rates.drawn, rates.captured);
    rates.drawn
}

#[test]
fn a_display_limits_the_preview_to_what_it_shows() {
    assert_eq!(on_display(144, Some(fps(60))), fps(60));
    assert_eq!(on_display(144, Some(fps(144))), fps(144));
    // The canvas is slower than the display: its rate counts.
    assert_eq!(on_display(30, Some(fps(144))), fps(30));
    // Not known: the canvas alone, and never a number of the preview's.
    assert_eq!(on_display(240, None), fps(240));
    assert_eq!(
        on_display(240, Some(FrameRate { num: 0, den: 0 })),
        fps(240)
    );
}

#[test]
fn nearly_equal_rates_are_equal() {
    let ntsc = |num| FrameRate { num, den: 1_001 };
    assert_eq!(on_display(60, Some(ntsc(60_000))), fps(60));
    // As GDI rounds 59.94.
    assert_eq!(on_display(60, Some(fps(59))), fps(60));
    assert_eq!(on_display(120, Some(ntsc(120_000))), fps(120));
    let canvas = PreviewRates::both(ntsc(60_000));
    assert_eq!(canvas.shown_at(Some(fps(60))), canvas);
    // Really faster: the display's exact rate, not a half of the canvas's.
    assert_eq!(on_display(144, Some(ntsc(60_000))), ntsc(60_000));
    assert_eq!(on_display(60, Some(fps(50))), fps(50));
}

#[test]
fn a_running_preview_follows_its_window_to_another_display() {
    let rated = Rated::new(Some(PreviewRates::both(fps(144))));
    rated.preview.shown_at(Some(fps(60)));
    rated.preview.start(16, 8);
    wait_for("the capture", || rated.capture.opened() == 1);
    assert_eq!(rated.captured(), [fps(60)]);
    assert_eq!(rated.intervals(), [frame_interval(fps(60))]);

    rated.preview.shown_at(Some(fps(144)));
    wait_for("the faster display", || rated.capture.opened() == 2);
    // Unplugged, and the window put back on the first one.
    rated.preview.shown_at(Some(fps(60)));
    wait_for("the slower display", || rated.capture.opened() == 3);
    // On a display nobody knows.
    rated.preview.shown_at(None);
    wait_for("the canvas's rate", || rated.capture.opened() == 4);
    assert_eq!(rated.captured(), [fps(60), fps(144), fps(60), fps(144)]);
    // A canvas slower than the display.
    rated.preview.shown_at(Some(fps(144)));
    rated.set(Some(PreviewRates::both(fps(30))));
    wait_for("the slower canvas", || rated.capture.opened() == 5);
    assert_eq!(rated.captured()[4], fps(30));
    rated.preview.stop();
}

#[test]
fn a_window_that_presents_less_draws_less_and_opens_no_capture_again() {
    let rated = Rated::new(Some(PreviewRates::both(fps(60))));
    rated.preview.start(16, 8);
    wait_for("the capture", || rated.capture.opened() == 1);
    let drawn = |rate| rated.intervals().last() == Some(&frame_interval(fps(rate)));
    rated.preview.presented_at(Some(fps(30)));
    wait_for("the slower window", || drawn(30));
    rated.preview.presented_at(None);
    wait_for("the display's rate", || drawn(60));
    assert_eq!(rated.captured(), [fps(60)]);
    rated.preview.stop();
    // A canvas slower than the window keeps its rate.
    let slow = PreviewRates::both(fps(24));
    assert_eq!(slow.presented_at(Some(fps(30))), slow);
}

#[test]
fn two_previews_on_two_displays_have_a_limit_each() {
    let canvas = PreviewRates::both(fps(144));
    let (slow, fast) = (Rated::new(Some(canvas)), Rated::new(Some(canvas)));
    slow.preview.shown_at(Some(fps(60)));
    fast.preview.shown_at(Some(fps(144)));
    for rated in [&slow, &fast] {
        rated.preview.start(16, 8);
        wait_for("the capture", || rated.capture.opened() == 1);
    }
    assert_eq!(slow.captured(), [fps(60)]);
    assert_eq!(fast.captured(), [fps(144)]);
    slow.preview.stop();
    fast.preview.stop();
}
