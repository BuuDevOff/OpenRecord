//! The shell from the keyboard alone, with no pointer at all: Tab walks
//! every stop of a tab, the tab bar included, and comes back to where it
//! started; Shift+Tab walks the same stops the other way; the tab bar
//! switches tabs. The shell is at 1440 x 900 over in-memory services in
//! GPUI's test window (nothing on screen).

use gpui::{
    px, size, Entity, FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext,
    VisualTestContext, Window,
};

use openrecord_application::ports::instant_delay::{
    DelayCommand, DelayCommandError, DelayReadout, InstantDelayControl,
};
use openrecord_domain::stream::delay::StreamDelay;

use super::{Shell, Tab};
use crate::services::UiServices;
use crate::theme::ThemeSettings;
use crate::views::update::UpdateView;

/// More presses than any tab has stops.
const MOST_STOPS: usize = 300;

fn open() -> (VisualTestContext, Entity<Shell>) {
    open_with(UiServices::in_memory())
}

fn open_with(services: UiServices) -> (VisualTestContext, Entity<Shell>) {
    let mut app = TestAppContext::single();
    app.set_global(services);
    let window = app.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let shell = window
        .root(&mut app)
        .expect("the window's root is the shell");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    for _ in 0..10 {
        frame(&mut cx);
    }
    (cx, shell)
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// Press and release `key`, then draw a frame.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a key name");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    frame(cx);
}

fn focused(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|window, cx| window.focused(cx))
}

fn tab_bar(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> FocusHandle {
    shell.read_with(cx, |shell, _| shell.tabs_focus.clone())
}

/// The stops Tab visits from the focus it starts at, in order, the start
/// first. Fails if Tab ever leaves the window, stays put, or comes back to
/// a stop other than the start.
fn tab_cycle(cx: &mut VisualTestContext) -> Vec<FocusHandle> {
    let start = focused(cx).expect("a stop has the focus");
    let mut stops = vec![start.clone()];
    for _ in 0..MOST_STOPS {
        press(cx, "tab");
        let now = focused(cx).expect("Tab keeps the focus in the window");
        if now == start {
            return stops;
        }
        let seen = stops.iter().position(|stop| *stop == now);
        assert_eq!(
            seen,
            None,
            "Tab came back to stop {seen:?} of {}",
            stops.len()
        );
        stops.push(now);
    }
    panic!("Tab did not come back to its start in {MOST_STOPS} presses");
}

/// Shift+Tab from the start of `stops` visits them in reverse order and
/// ends at the start.
fn assert_shift_tab_walks_back(cx: &mut VisualTestContext, stops: &[FocusHandle]) {
    let expected = stops[1..].iter().rev().chain(std::iter::once(&stops[0]));
    for (step, stop) in expected.enumerate() {
        press(cx, "shift-tab");
        let now = focused(cx);
        let at = now
            .as_ref()
            .and_then(|now| stops.iter().position(|s| s == now));
        let want = stops.iter().position(|s| s == stop);
        assert!(
            now.as_ref() == Some(stop),
            "Shift+Tab press {} of {}: at stop {at:?}, expected stop {want:?}",
            step + 1,
            stops.len()
        );
    }
}

/// An Instant Delay that is on and counts the commands it is sent.
struct CountingDelay(std::sync::Mutex<Vec<DelayCommand>>);

impl InstantDelayControl for CountingDelay {
    fn readout(&self) -> DelayReadout {
        let mut readout = DelayReadout::OFF;
        readout.target = StreamDelay::from_seconds(30).expect("a delay");
        readout
    }

    fn command(&self, command: DelayCommand, _: bool) -> Result<(), DelayCommandError> {
        self.0.lock().unwrap().push(command);
        Ok(())
    }
}

#[test]
fn the_notifications_open_in_production_without_lowering_the_delay() {
    let delay = std::sync::Arc::new(CountingDelay(std::sync::Mutex::default()));
    let (mut cx, shell) = open_with(UiServices {
        instant_delay: Some(std::sync::Arc::clone(&delay) as _),
        ..UiServices::in_memory()
    });
    let open = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, cx| shell.notifications.read(cx).is_open())
    };
    // The shell opens on Production, which has the focus.
    assert_eq!(shell.read_with(&cx, |shell, _| shell.tab), Tab::Production);
    press(&mut cx, crate::native::notifications::SHORTCUT);
    assert!(open(&mut cx), "the notifications opened");
    assert_eq!(*delay.0.lock().unwrap(), [], "and the delay stayed");
    press(&mut cx, "escape");
    assert!(!open(&mut cx));

    // The keys that lower the delay now do only that.
    press(
        &mut cx,
        if cfg!(target_os = "macos") {
            "cmd-shift-j"
        } else {
            "ctrl-shift-j"
        },
    );
    assert!(!open(&mut cx));
    assert_eq!(
        *delay.0.lock().unwrap(),
        [DelayCommand::Target(
            StreamDelay::from_seconds(15).expect("a delay")
        )]
    );
}

#[test]
fn tab_reaches_the_tab_bar_from_production_and_shift_tab_walks_back() {
    let (mut cx, shell) = open();
    // From the focus the Production view takes when it is first shown.
    cx.update(Window::focus_next);
    frame(&mut cx);
    let stops = tab_cycle(&mut cx);
    let bar = tab_bar(&shell, &mut cx);
    assert!(stops.contains(&bar), "Tab never reaches the tab bar");
    // The tab bar, the scenes rail, the three splitters, the seven
    // controls of the transport bar and the four layout buttons.
    assert!(stops.len() >= 16, "only {} stops", stops.len());
    assert_shift_tab_walks_back(&mut cx, &stops);
}

#[test]
fn the_tab_bar_opens_settings_whose_stops_tab_walks_both_ways() {
    let (mut cx, shell) = open();
    let bar = tab_bar(&shell, &mut cx);
    cx.update(|window, cx| window.focus(&bar, cx));
    frame(&mut cx);
    // Right past Library, then Enter opens Settings; the focus stays on
    // the tab bar.
    press(&mut cx, "right");
    press(&mut cx, "right");
    press(&mut cx, "enter");
    assert_eq!(shell.read_with(&cx, |shell, _| shell.tab), Tab::Settings);
    assert_eq!(focused(&mut cx).as_ref(), Some(&bar));
    // General, the first category, offers the language choice, the first
    // steps and the system notifications switch in a test build, which never looks for
    // updates: the tab bar, the search field, the category rail, the
    // language choice, the first steps and the switch are its stops.
    assert_eq!(tab_cycle(&mut cx).len(), 6);
    // Tab past the search field to the rail, Down to Appearance.
    press(&mut cx, "tab");
    press(&mut cx, "tab");
    press(&mut cx, "down");
    let stops = tab_cycle(&mut cx);
    println!("Settings > Appearance: {} stops", stops.len());
    // The rail, the tab bar, the theme cards, the sliders, the material,
    // the switches, Motion and the three layouts.
    assert!(stops.len() >= 12, "only {} stops", stops.len());
    assert_shift_tab_walks_back(&mut cx, &stops);
    // Left past Library, then Enter goes back to Production.
    cx.update(|window, cx| window.focus(&bar, cx));
    frame(&mut cx);
    press(&mut cx, "left");
    press(&mut cx, "left");
    press(&mut cx, "enter");
    assert_eq!(shell.read_with(&cx, |shell, _| shell.tab), Tab::Production);
}

/// Press Tab from the tab bar until `reached` holds; fails if it never
/// does.
fn tab_until(
    cx: &mut VisualTestContext,
    shell: &Entity<Shell>,
    what: &str,
    reached: impl Fn(&Shell, &Window, &gpui::App) -> bool,
) {
    let bar = tab_bar(shell, cx);
    cx.update(|window, cx| window.focus(&bar, cx));
    frame(cx);
    for _ in 0..MOST_STOPS {
        press(cx, "tab");
        if cx.update(|window, cx| reached(shell.read(cx), window, cx)) {
            return;
        }
    }
    panic!("Tab never reaches {what}");
}

/// The Production view holds the focus, so its shortcuts work.
fn production_has_the_focus(cx: &mut VisualTestContext, shell: &Entity<Shell>) -> bool {
    let holds = |shell: &Shell, window: &Window, cx: &gpui::App| {
        shell.recovery.read(cx).holds_focus(window) || shell.update.read(cx).holds_focus(window)
    };
    cx.update(|window, cx| window.focused(cx).is_some() && !holds(shell.read(cx), window, cx))
}

#[test]
fn the_recovery_notice_above_production_works_from_the_keyboard() {
    use std::sync::Arc;

    use openrecord_application::ports::startup_recovery::{
        RecordingKey, RecoveryStep, RepairedCopy,
    };

    use crate::views::recovery::tests::FakeRecovery;

    let recovery = Arc::new(FakeRecovery::new());
    recovery.set_step(
        RecordingKey { scan: 1, index: 0 },
        RecoveryStep::Repaired(RepairedCopy {
            name: "cut.recovered.mp4".into(),
            kept: std::time::Duration::from_secs(4),
            missing: None,
            place: openrecord_application::ports::startup_recovery::CopyPlace::BesideRecording,
        }),
    );
    let (mut cx, shell) = open_with(UiServices {
        recovery,
        ..UiServices::in_memory()
    });
    assert_eq!(shell.read_with(&cx, |shell, _| shell.tab), Tab::Production);

    // Review, the first stop of the notice, opens the report.
    tab_until(&mut cx, &shell, "the notice", |shell, window, cx| {
        shell.recovery.read(cx).holds_focus(window)
    });
    press(&mut cx, "enter");
    let report = |cx: &VisualTestContext| {
        shell.read_with(cx, |shell, cx| format!("{:?}", shell.recovery.read(cx)))
    };
    assert!(report(&cx).contains("open: true"), "{}", report(&cx));

    // The row's button asks first: the question holds the focus on Keep.
    for _ in 0..3 {
        press(&mut cx, "tab");
    }
    press(&mut cx, "enter");
    let on_keep = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| shell.read(cx).recovery.read(cx).keep_has_focus(window))
    };
    assert!(on_keep(&mut cx), "Keep holds the focus");
    frame(&mut cx);
    assert!(on_keep(&mut cx), "and keeps it");

    // Hide takes the notice away: Production has its shortcuts back.
    press(&mut cx, "escape");
    press(&mut cx, "shift-tab");
    press(&mut cx, "enter");
    frame(&mut cx);
    assert!(report(&cx).contains("hidden: true"), "{}", report(&cx));
    assert!(production_has_the_focus(&mut cx, &shell));
}

#[test]
fn the_update_question_and_notice_work_from_the_keyboard() {
    use std::sync::Arc;

    use openrecord_application::errors::ApplicationError;
    use openrecord_application::ports::updates::{PublishedRelease, ReleaseFeed};
    use openrecord_application::services::updates::{UpdateCheck, UpdatePlatform};
    use openrecord_domain::version::Version;

    struct Newer;
    impl ReleaseFeed for Newer {
        fn published(&self) -> Result<Vec<PublishedRelease>, ApplicationError> {
            Ok(vec![PublishedRelease {
                version: Version::new(1, 1, 0),
                page: "https://example.test/v1.1.0".to_owned(),
                assets: Vec::new(),
            }])
        }
    }
    let mut services = UiServices::in_memory();
    services.updates.check = Some(Arc::new(UpdateCheck::new(
        Arc::new(Newer),
        Version::new(1, 0, 0),
        UpdatePlatform::DownloadPage,
    )));
    let (mut cx, shell) = open_with(services);

    // The question at startup takes the focus, keeps Tab, and Escape says
    // No, which gives the focus back.
    frame(&mut cx);
    assert!(cx.debug_bounds("update-question").is_some());
    let in_question = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let question = shell.read(cx).update_question.clone();
            question.read(cx).holds_focus(window, cx)
        })
    };
    assert!(in_question(&mut cx), "it opens with the focus");
    for _ in 0..5 {
        press(&mut cx, "tab");
        frame(&mut cx);
        assert!(in_question(&mut cx), "Tab stays in it");
    }
    press(&mut cx, "escape");
    frame(&mut cx);
    assert!(cx.debug_bounds("update-question").is_none(), "answered");
    assert!(cx.debug_bounds("update-notice").is_none(), "No is enough");
    assert!(production_has_the_focus(&mut cx, &shell));

    // A check asked for later shows the notice.
    shell.update(&mut cx, |shell, cx| {
        shell.update.update(cx, UpdateView::check_now);
    });
    cx.run_until_parked();
    frame(&mut cx);
    assert!(cx.debug_bounds("update-question").is_none());
    assert!(cx.debug_bounds("update-notice").is_some());

    // What's new, Update, then Hide.
    tab_until(&mut cx, &shell, "the notice", |shell, window, cx| {
        shell.update.read(cx).holds_focus(window)
    });
    press(&mut cx, "tab");
    press(&mut cx, "tab");
    press(&mut cx, "enter");
    frame(&mut cx);
    assert!(cx.debug_bounds("update-notice").is_none(), "hidden");
    assert!(production_has_the_focus(&mut cx, &shell));
}

#[test]
fn a_quick_trip_to_settings_reads_the_channels_again() {
    use openrecord_application::services::destinations::DestinationDraft;
    use openrecord_domain::platform::PlatformId;
    use openrecord_domain::stream::Protocol;

    let services = UiServices::in_memory();
    let draft = DestinationDraft {
        platform: PlatformId::custom(),
        channel: "Mine".to_owned(),
        protocol: Protocol::Rtmps,
        ingest_url: Some("rtmps://live.example.invalid/app".to_owned()),
        enabled: false,
    };
    let id = services.destination_service.add(&draft, None).unwrap();
    let (mut cx, shell) = open_with(services.clone());
    let on = |cx: &VisualTestContext| {
        shell.read_with(cx, |shell, cx| shell.production.read(cx).channels_on())
    };
    assert_eq!(on(&cx), 0);

    // There and back with no time on the clock.
    shell.update(&mut cx, |shell, cx| shell.select_tab(Tab::Settings, cx));
    frame(&mut cx);
    services.destination_service.set_enabled(id, true).unwrap();
    shell.update(&mut cx, |shell, cx| shell.select_tab(Tab::Production, cx));
    frame(&mut cx);
    frame(&mut cx);
    assert_eq!(on(&cx), 1);
}
