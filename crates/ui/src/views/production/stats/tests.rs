//! The Stats figures: their formats, pure, and the panel in a headless
//! window over fake media meters (ADR-0040), drawn into memory, nothing
//! on screen.

use std::sync::Mutex;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext};
use openrecord_application::ports::exposure::{
    Exposure, ExposureTracker, ManualExposureTracker, NativeWindow,
};
use openrecord_application::ports::resources::FrameDrops;

use super::*;
use crate::exposure::TestNativeWindow;
use crate::theme::ThemeSettings;

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

fn figures(p50: u64, p95: u64, p99: u64) -> LatencyFigures {
    LatencyFigures {
        count: 100,
        p50: Some(ms(p50)),
        p95: Some(ms(p95)),
        p99: Some(ms(p99)),
        max: Some(ms(p99)),
    }
}

/// A busy stream: every figure measured.
fn busy() -> MediaSnapshot {
    MediaSnapshot {
        frame_time: figures(4, 5, 12),
        capture_to_output: LatencyFigures {
            p50: Some(Duration::from_micros(18_250)),
            ..figures(18, 25, 40)
        },
        capture_to_preview: figures(30, 45, 250),
        encode: figures(6, 9, 16),
        drops: FrameDrops {
            capture: 1,
            canvas: 2,
            encoder: 3,
            network: 40,
        },
        audio_underruns: 7,
        upload_bytes_per_second: Some(775_000.0),
    }
}

#[test]
fn latencies_read_as_p50_p95_p99_in_milliseconds() {
    assert_eq!(
        quantiles(&figures(4, 5, 12), Language::English),
        "4.000 / 5.000 / 12.000 ms"
    );
    assert_eq!(
        quantiles(&figures(30, 99, 250), Language::English),
        "30.000 / 99.000 / 250.000 ms"
    );
    assert_eq!(
        quantiles(&LatencyFigures::default(), Language::English),
        DASH
    );
    // Samples counted but no quantile: still a dash, never a guess.
    let partial = LatencyFigures {
        count: 1,
        ..LatencyFigures::default()
    };
    assert_eq!(quantiles(&partial, Language::English), DASH);
}

#[test]
fn the_upload_reads_in_megabits() {
    assert_eq!(upload(Some(775_000.0), Language::English), "6.200 Mbit/s");
    assert_eq!(upload(Some(100_000.0), Language::English), "0.800 Mbit/s");
    assert_eq!(upload(Some(0.0), Language::English), "0.000 Mbit/s");
    assert_eq!(upload(None, Language::English), DASH);
    assert_eq!(upload(Some(f64::NAN), Language::English), DASH);
    assert_eq!(bitrate(2_500_000.0, Language::English), "2.500 Mbit/s");
}

#[test]
fn a_reading_fills_every_figure_and_nothing_read_is_dashes() {
    let empty = MediaReadout::from_snapshot(&MediaSnapshot::default(), Language::English);
    assert_eq!(empty.frame_time, DASH);
    assert_eq!(empty.upload, DASH);
    // Counts are measured from the start: zero, not a dash.
    assert_eq!(empty.lost_capture, "0");
    assert_eq!(MediaReadout::default().lost_capture, DASH);

    let shown = MediaReadout::from_snapshot(&busy(), Language::English);
    assert_eq!(shown.frame_time, "4.000 / 5.000 / 12.000 ms");
    assert_eq!(shown.capture_to_output, "18.250 / 25.000 / 40.000 ms");
    assert_eq!(shown.capture_to_preview, "30.000 / 45.000 / 250.000 ms");
    assert_eq!(shown.encode, "6.000 / 9.000 / 16.000 ms");
    assert_eq!(
        [
            &shown.lost_capture,
            &shown.lost_canvas,
            &shown.lost_encoder,
            &shown.lost_network,
        ],
        ["1", "2", "3", "40"]
    );
    assert_eq!(shown.audio_underruns, "7");
    assert_eq!(shown.upload, "6.200 Mbit/s");
    assert_eq!(
        shown.lost_summary,
        Some(("46 lost".into(), StatusTone::Warning))
    );
    assert_eq!(
        empty.lost_summary,
        Some(("None lost".into(), StatusTone::Neutral))
    );
    assert_eq!(MediaReadout::default().lost_summary, None);
}

#[test]
fn the_pill_counts_the_frames_lost_in_both_languages() {
    let pill = |total, language| lost_summary(total, language);
    assert_eq!(
        pill(0, Language::English),
        ("None lost".into(), StatusTone::Neutral)
    );
    assert_eq!(
        pill(1, Language::English),
        ("One lost".into(), StatusTone::Warning)
    );
    assert_eq!(
        pill(0, Language::French),
        ("Aucune perdue".into(), StatusTone::Neutral)
    );
    assert_eq!(
        pill(1, Language::French),
        ("Une perdue".into(), StatusTone::Warning)
    );
    assert_eq!(
        pill(46, Language::French),
        ("46 perdues".into(), StatusTone::Warning)
    );
    assert_eq!(upload(Some(775_000.0), Language::French), "6,200 Mbit/s");
}

// ----- the panel in a headless window ---------------------------------------

/// Media meters whose figures the test sets; counts its samples.
#[derive(Default)]
struct FakeMeters {
    now: Mutex<MediaSnapshot>,
    samples: Mutex<u64>,
}

impl MediaMeters for FakeMeters {
    fn sample(&self) -> MediaSnapshot {
        *self.samples.lock().expect("the samples lock") += 1;
        *self.now.lock().expect("the snapshot lock")
    }
}

/// Draws the panel while `shown`, as the Performance drawer does.
struct Host {
    panel: Entity<StatsPanel>,
    shown: bool,
    channels: Vec<(SharedString, u32)>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        div()
            .size_full()
            .flex()
            .flex_col()
            .when(self.shown, |host| {
                host.child(self.panel.clone()).child(uploads(
                    &self.channels,
                    Language::English,
                    &palette,
                ))
            })
    }
}

struct Rig {
    cx: VisualTestContext,
    host: Entity<Host>,
    meters: Arc<FakeMeters>,
}

impl Rig {
    fn open() -> Self {
        Self::open_tracked(&Arc::new(ManualExposureTracker::new(Exposure::Unknown)))
    }

    fn open_tracked(tracker: &Arc<ManualExposureTracker>) -> Self {
        let meters = Arc::new(FakeMeters::default());
        let mut app = TestAppContext::single();
        app.set_global(TestNativeWindow(NativeWindow::from_raw(0x2a)));
        app.set_global(UiServices {
            media_meters: Arc::clone(&meters) as Arc<dyn MediaMeters>,
            exposure: Arc::clone(tracker) as Arc<dyn ExposureTracker>,
            ..UiServices::in_memory()
        });
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let window = app.open_window(size(px(360.0), px(640.0)), |_, cx| {
            let panel = cx.new(StatsPanel::new);
            Host {
                panel,
                shown: true,
                channels: Vec::new(),
            }
        });
        let host = window
            .root(&mut app)
            .expect("the window's root is the host");
        let cx = VisualTestContext::from_window(window.into(), &app);
        let mut rig = Self { cx, host, meters };
        rig.frames(2);
        rig
    }

    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.cx.run_until_parked();
            self.cx.update(Window::simulate_next_frame);
            self.cx.run_until_parked();
        }
    }

    /// Let the panel sample once more, then draw.
    fn tick(&mut self) {
        self.cx.executor().advance_clock(SAMPLE_PERIOD);
        self.frames(2);
    }

    fn panel(&self) -> Entity<StatsPanel> {
        self.host.read_with(&self.cx, |host, _| host.panel.clone())
    }

    fn readout(&self) -> MediaReadout {
        self.panel()
            .read_with(&self.cx, |panel, _| panel.readout().clone())
    }

    fn sampled(&self) -> u64 {
        *self.meters.samples.lock().expect("the samples lock")
    }

    fn set_shown(&mut self, shown: bool) {
        self.host.update(&mut self.cx, |host, cx| {
            host.shown = shown;
            cx.notify();
        });
        self.frames(2);
    }
}

#[test]
fn the_panel_shows_what_the_meters_read() {
    let mut rig = Rig::open();
    assert!(rig
        .panel()
        .read_with(&rig.cx, |panel, _| panel.is_sampling()));
    assert_eq!(rig.readout().frame_time, DASH, "nothing measured yet");
    for id in [
        "stats-frame-time",
        "stats-capture-output",
        "stats-capture-preview",
        "stats-encode",
        "stats-lost-capture",
        "stats-lost-canvas",
        "stats-lost-encoder",
        "stats-lost-network",
        "stats-audio-underruns",
        "stats-upload",
    ] {
        assert!(rig.cx.debug_bounds(id).is_some(), "{id} is drawn");
    }

    assert!(rig.cx.debug_bounds("stats-lost-summary").is_some());
    *rig.meters.now.lock().expect("the snapshot lock") = busy();
    rig.tick();
    assert_eq!(
        rig.readout(),
        MediaReadout::from_snapshot(&busy(), Language::English)
    );
    assert!(
        rig.panel().read_with(&rig.cx, |panel, _| panel.samples()) >= 2,
        "the first sample and the one after a period"
    );
}

#[test]
fn the_panel_lists_the_upload_of_each_live_channel() {
    let mut rig = Rig::open();
    assert!(rig.cx.debug_bounds("stats-upload-0").is_none());
    rig.host.update(&mut rig.cx, |host, cx| {
        host.channels = vec![("main".into(), 6_000), ("backup".into(), 2_500)];
        cx.notify();
    });
    rig.frames(2);
    assert!(rig.cx.debug_bounds("stats-upload-0").is_some());
    assert!(rig.cx.debug_bounds("stats-upload-1").is_some());
    assert!(rig.cx.debug_bounds("stats-upload-2").is_none());
}

#[test]
fn sampling_stops_once_the_panel_is_no_longer_drawn_and_starts_again() {
    let mut rig = Rig::open();
    rig.tick();
    rig.tick();
    assert!(rig.sampled() >= 2);

    rig.set_shown(false);
    // A redraw asked for and still unanswered at the second tick after
    // it stops the loop: the ask comes with the sample of the first.
    rig.tick();
    rig.tick();
    rig.tick();
    let stopped = rig.sampled();
    assert!(!rig
        .panel()
        .read_with(&rig.cx, |panel, _| panel.is_sampling()));
    for _ in 0..5 {
        rig.tick();
    }
    assert_eq!(rig.sampled(), stopped, "a hidden panel reads nothing");

    rig.set_shown(true);
    rig.tick();
    assert!(rig
        .panel()
        .read_with(&rig.cx, |panel, _| panel.is_sampling()));
    assert!(rig.sampled() > stopped, "drawn again, it reads again");
}

#[test]
fn a_panel_under_other_windows_reads_nothing_until_it_can_be_seen() {
    let tracker = Arc::new(ManualExposureTracker::new(Exposure::Visible));
    let mut rig = Rig::open_tracked(&tracker);
    rig.tick();
    assert!(rig.sampled() >= 2);

    tracker.set(Exposure::Covered);
    rig.tick();
    let covered = rig.sampled();
    for _ in 0..5 {
        rig.tick();
    }
    assert_eq!(rig.sampled(), covered);
    assert!(!rig
        .panel()
        .read_with(&rig.cx, |panel, _| panel.is_sampling()));

    // Seen again: the newest figures at once, without waiting a period.
    *rig.meters.now.lock().expect("the snapshot lock") = busy();
    tracker.set(Exposure::Visible);
    rig.frames(2);
    assert_eq!(
        rig.readout(),
        MediaReadout::from_snapshot(&busy(), Language::English)
    );
    rig.tick();
    assert!(rig.sampled() >= covered + 2, "and goes on");
}

// ----- in the Production tab --------------------------------------------------

/// One channel live at 6 Mbit/s.
struct OneLive(Mutex<Option<openrecord_domain::ids::DestinationId>>);

impl openrecord_application::ports::streaming::StreamStatusPort for OneLive {
    fn statuses(&self) -> Vec<openrecord_application::ports::streaming::DestinationStatus> {
        use openrecord_application::ports::streaming::{
            DestinationStatus, LinkStatus, OutputCounters,
        };
        let id = *self.0.lock().expect("the id lock");
        id.into_iter()
            .map(|destination| DestinationStatus {
                destination,
                status: LinkStatus::Live {
                    bitrate_kbps: 6_000,
                    dropped_frames: 0,
                    congested: false,
                },
                counters: OutputCounters::default(),
                live_for: Some(Duration::from_secs(5)),
            })
            .collect()
    }

    fn subscribe(
        &self,
    ) -> crossbeam_channel::Receiver<openrecord_application::ports::streaming::DestinationStatus>
    {
        crossbeam_channel::never()
    }
}

#[test]
fn the_performance_drawer_shows_the_media_figures_and_each_channel_upload() {
    use openrecord_application::services::destinations::DestinationDraft;
    use openrecord_domain::platform::PlatformId;
    use openrecord_domain::stream::Protocol;

    use super::super::surfaces::Drawer;
    use super::super::ProductionView;

    let meters = Arc::new(FakeMeters::default());
    *meters.now.lock().expect("the snapshot lock") = busy();
    let live = Arc::new(OneLive(Mutex::new(None)));
    let services = UiServices {
        media_meters: Arc::clone(&meters) as Arc<dyn MediaMeters>,
        stream_status: Arc::clone(&live) as _,
        ..UiServices::in_memory()
    };
    let id = services
        .destination_service
        .add(
            &DestinationDraft {
                platform: PlatformId::custom(),
                channel: "Main".to_owned(),
                protocol: Protocol::Rtmp,
                ingest_url: Some("rtmp://127.0.0.1/live".to_owned()),
                enabled: true,
            },
            None,
        )
        .expect("the channel is added");
    *live.0.lock().expect("the id lock") = Some(id);
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    let draw = |cx: &mut VisualTestContext, count: u32| {
        for _ in 0..count {
            cx.run_until_parked();
            cx.update(Window::simulate_next_frame);
            cx.run_until_parked();
        }
    };
    draw(&mut cx, 4);
    assert!(cx.debug_bounds("stats-frame-time").is_none(), "closed");
    assert_eq!(*meters.samples.lock().expect("the samples lock"), 0);

    view.update(&mut cx, |view, cx| {
        view.toggle_drawer(Drawer::Performance, cx);
    });
    for _ in 0..2 {
        cx.executor().advance_clock(SAMPLE_PERIOD);
        draw(&mut cx, 2);
    }
    assert!(cx.debug_bounds("stats-frame-time").is_some());
    assert!(cx.debug_bounds("stats-lost-summary").is_some());
    assert!(cx.debug_bounds("stats-upload-0").is_some(), "Main's upload");
    let stats = view.read_with(&cx, |view, _| view.stats.clone());
    assert_eq!(
        stats.read_with(&cx, |panel, _| panel.readout().clone()),
        MediaReadout::from_snapshot(&busy(), Language::English)
    );
    assert_eq!(
        view.read_with(&cx, |view, _| view.channels.uploads()),
        vec![(SharedString::from("Main"), 6_000)]
    );

    // Closed, the panel stops reading the meters.
    view.update(&mut cx, ProductionView::close_drawer);
    for _ in 0..3 {
        cx.executor().advance_clock(SAMPLE_PERIOD);
        draw(&mut cx, 2);
    }
    let read = *meters.samples.lock().expect("the samples lock");
    for _ in 0..4 {
        cx.executor().advance_clock(SAMPLE_PERIOD);
        draw(&mut cx, 2);
    }
    assert_eq!(*meters.samples.lock().expect("the samples lock"), read);
    assert!(!stats.read_with(&cx, |panel, _| panel.is_sampling()));
}
