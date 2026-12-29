//! The quick control: its words for every state in English and French,
//! what each shortcut sends, and the control in the transport bar of a
//! headless Production view over a fake Instant Delay (ADR-0040): the
//! words drawn, the shortcuts, the question before a large drop, and the
//! bar's fit at the smallest window. The panel's own tests are in
//! `panel_tests.rs`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{px, size, Action, Entity, TestAppContext, VisualTestContext, Window};
use openrecord_application::ports::instant_delay::{
    DelayCommand, DelayCommandError, DelayReadout, InstantDelayControl,
};
use openrecord_application::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus,
};
use openrecord_domain::stream::delay::state::{
    DelayState, OutputState, ProtectionState, StorageHealth,
};
use openrecord_domain::stream::delay::{DelayUnit, StreamDelay};

use super::super::actions::{DelayEmergency, DelayReturnToLive};
use super::more::{Entry, MARKS};
use super::words::{destination_notes, shown as shown_with};
use super::*;
use crate::components::headless::press;
use crate::components::{IconName, StatusTone};
use crate::views::production::ProductionView;

#[path = "marks_tests.rs"]
mod marks;
#[path = "panel_tests.rs"]
mod panel;
#[path = "running_tests.rs"]
mod running;

/// What the control shows with no channel live beside the delayed ones.
fn shown(readout: &DelayReadout, unit: DelayUnit, language: Language) -> Shown {
    shown_with(readout, 0, false, unit, language)
}

fn seconds(value: u32) -> StreamDelay {
    StreamDelay::from_seconds(value).expect("a delay")
}

fn readout(output: OutputState, protection: ProtectionState) -> DelayReadout {
    DelayReadout {
        state: DelayState {
            output,
            protection,
            storage: StorageHealth::Healthy,
        },
        target: seconds(90),
        current: Duration::from_millis(90_400),
        build_left: None,
        ..DelayReadout::OFF
    }
}

// ----- the words ---------------------------------------------------------

#[test]
fn every_state_reads_in_words_in_english() {
    let en = |readout: &DelayReadout| shown(readout, DelayUnit::Seconds, Language::English).words;
    assert_eq!(en(&DelayReadout::OFF), "Delay off");
    assert_eq!(
        en(&readout(OutputState::Armed, ProtectionState::Requested)),
        "Delay, 1 min 30 s"
    );
    let mut building = readout(OutputState::Priming, ProtectionState::Requested);
    building.build_left = Some(Duration::from_millis(44_100));
    assert_eq!(en(&building), "Building, 45 s left", "rounded up");
    building.build_left = None;
    assert_eq!(en(&building), "Building");
    assert_eq!(
        en(&readout(OutputState::Delayed, ProtectionState::Active)),
        "Protected, 1 min 30 s"
    );
    let mut lower = readout(OutputState::Delayed, ProtectionState::Active);
    lower.current = Duration::from_secs(120);
    assert_eq!(en(&lower), "Protected, 2 min → 1 min 30 s");
    assert_eq!(
        en(&readout(OutputState::CatchingUp, ProtectionState::Active)),
        "Lowering to 1 min 30 s"
    );
    assert_eq!(
        en(&readout(OutputState::ReturningToLive, ProtectionState::Off)),
        "Returning to live"
    );
    assert_eq!(
        en(&readout(
            OutputState::ProtectedFallback,
            ProtectionState::Active
        )),
        "Degraded"
    );
    assert_eq!(
        en(&readout(OutputState::Failed, ProtectionState::Active)),
        "Suspended: no fallback left"
    );
    assert_eq!(
        en(&readout(OutputState::Delayed, ProtectionState::Violated)),
        "Not protected"
    );
    let mut storage = readout(OutputState::Delayed, ProtectionState::Active);
    storage.state.storage = StorageHealth::Degraded;
    assert_eq!(en(&storage), "Degraded");
    storage.state.storage = StorageHealth::Failed;
    assert_eq!(en(&storage), "Degraded: no storage");
}

#[test]
fn every_state_reads_in_words_in_french() {
    let fr =
        |readout: &DelayReadout| shown(readout, DelayUnit::MinutesSeconds, Language::French).words;
    assert_eq!(fr(&DelayReadout::OFF), "Délai désactivé");
    assert_eq!(
        fr(&readout(OutputState::Delayed, ProtectionState::Active)),
        "Protégé, 01:30"
    );
    let mut building = readout(OutputState::IncreasingDelay, ProtectionState::Active);
    building.build_left = Some(Duration::from_secs(45));
    assert_eq!(fr(&building), "Mise en place, encore 00:45");
    assert_eq!(
        fr(&readout(OutputState::Delayed, ProtectionState::Violated)),
        "Non protégé"
    );
    let sentence = shown(
        &readout(OutputState::Delayed, ProtectionState::Active),
        DelayUnit::Seconds,
        Language::French,
    )
    .sentence;
    assert_eq!(
        sentence,
        "Délai instantané\u{a0}: Protégé, 1\u{a0}min 30\u{a0}s. Délai actuel 1\u{a0}min 30\u{a0}s, cible 1\u{a0}min 30\u{a0}s. \
         Protection en vigueur."
    );
}

#[test]
fn a_delay_only_asked_for_never_reads_as_protected() {
    for output in OutputState::ALL {
        for language in Language::ALL {
            let shown = shown(
                &readout(output, ProtectionState::Requested),
                DelayUnit::Seconds,
                language,
            );
            let protected = text(Key::DelayQuickProtectionActive, language);
            assert!(!shown.sentence.contains(protected), "{output:?}");
            assert!(!shown.words.starts_with("Protected"), "{output:?}");
            assert!(!shown.words.starts_with("Protégé"), "{output:?}");
            assert_ne!(shown.glyph, IconName::Lock, "{output:?}");
        }
    }
}

#[test]
fn the_sentence_names_the_state_both_delays_and_the_protection() {
    let mut building = readout(OutputState::Priming, ProtectionState::Requested);
    building.current = Duration::from_secs(12);
    building.build_left = Some(Duration::from_secs(78));
    let shown = shown(&building, DelayUnit::Seconds, Language::English);
    assert_eq!(
        shown.sentence,
        "Instant Delay: Building, 1 min 18 s left. Current delay 12 s, target 1 min 30 s. \
         Protection not active yet."
    );
    assert_eq!(shown.detail, "Current delay 12 s, target 1 min 30 s");
}

#[test]
fn states_that_differ_never_differ_by_colour_alone() {
    let mut seen: Vec<(String, StatusTone)> = Vec::new();
    for output in OutputState::ALL {
        for protection in [
            ProtectionState::Off,
            ProtectionState::Requested,
            ProtectionState::Active,
            ProtectionState::Violated,
        ] {
            let shown = shown(
                &readout(output, protection),
                DelayUnit::Seconds,
                Language::English,
            );
            assert_ne!(shown.words, "");
            for (words, tone) in &seen {
                if *words == shown.words {
                    assert_eq!(*tone, shown.tone, "{words}: one text, two colours");
                }
            }
            seen.push((shown.words, shown.tone));
        }
    }
}

// ----- the shortcuts -----------------------------------------------------

#[test]
fn each_shortcut_sends_its_command() {
    let at = |shortcut, target, last, presets: &[StreamDelay]| {
        command_for(shortcut, target, last, presets)
    };
    let off = StreamDelay::OFF;
    assert_eq!(
        at(DelayShortcut::On, off, seconds(45), &[]),
        Some(DelayCommand::Target(seconds(45)))
    );
    assert_eq!(
        at(DelayShortcut::On, off, off, &[]),
        None,
        "nothing used yet"
    );
    assert_eq!(
        at(DelayShortcut::Off, seconds(45), off, &[]),
        Some(DelayCommand::Target(off))
    );
    assert_eq!(
        at(DelayShortcut::Increase, seconds(45), off, &[]),
        Some(DelayCommand::Target(seconds(60)))
    );
    assert_eq!(
        at(DelayShortcut::Increase, seconds(50), off, &[]),
        Some(DelayCommand::Target(seconds(60)))
    );
    assert_eq!(
        at(DelayShortcut::Increase, StreamDelay::MAX, off, &[]),
        Some(DelayCommand::Target(StreamDelay::MAX)),
        "stays at the limit"
    );
    assert_eq!(
        at(DelayShortcut::Decrease, seconds(50), off, &[]),
        Some(DelayCommand::Target(seconds(45)))
    );
    assert_eq!(
        at(DelayShortcut::Decrease, seconds(15), off, &[]),
        Some(DelayCommand::Target(off))
    );
    assert_eq!(
        at(DelayShortcut::Decrease, off, off, &[]),
        Some(DelayCommand::Target(off))
    );
    let mine = [seconds(20), seconds(200)];
    assert_eq!(
        at(DelayShortcut::Preset, off, off, &mine),
        Some(DelayCommand::Target(seconds(20)))
    );
    assert_eq!(
        at(DelayShortcut::Preset, seconds(20), off, &mine),
        Some(DelayCommand::Target(seconds(200)))
    );
    assert_eq!(
        at(DelayShortcut::Preset, seconds(200), off, &mine),
        Some(DelayCommand::Target(seconds(20))),
        "cycles"
    );
    assert_eq!(
        at(DelayShortcut::Preset, off, off, &[]),
        Some(DelayCommand::Target(seconds(15))),
        "the built-in presets without one of the user's"
    );
    assert_eq!(
        at(DelayShortcut::Emergency, seconds(30), off, &[]),
        Some(DelayCommand::EmergencyProtection)
    );
    assert_eq!(
        at(DelayShortcut::ReturnToLive, seconds(30), off, &[]),
        Some(DelayCommand::ReturnToLive)
    );
}

// ----- in the transport bar ----------------------------------------------

/// An Instant Delay that takes every command, and asks for a
/// confirmation before any lowering while `confirm` is set.
struct FakeDelay {
    readout: Mutex<DelayReadout>,
    sent: Mutex<Vec<(DelayCommand, bool)>>,
    confirm: bool,
    holding: Mutex<bool>,
}

impl FakeDelay {
    fn new(readout: DelayReadout, confirm: bool) -> Arc<Self> {
        Arc::new(Self {
            readout: Mutex::new(readout),
            sent: Mutex::new(Vec::new()),
            confirm,
            holding: Mutex::new(false),
        })
    }

    fn sent(&self) -> Vec<(DelayCommand, bool)> {
        self.sent.lock().expect("the lock").clone()
    }
}

impl InstantDelayControl for FakeDelay {
    fn readout(&self) -> DelayReadout {
        *self.readout.lock().expect("the lock")
    }

    fn command(&self, command: DelayCommand, confirmed: bool) -> Result<(), DelayCommandError> {
        let mut readout = self.readout.lock().expect("the lock");
        let to = match command {
            DelayCommand::Target(delay) => delay,
            DelayCommand::ReturnToLive => StreamDelay::OFF,
            DelayCommand::EmergencyProtection => readout.target,
        };
        if self.confirm && to < readout.target && !confirmed {
            return Err(DelayCommandError::NeedsConfirmation);
        }
        self.sent
            .lock()
            .expect("the lock")
            .push((command, confirmed));
        readout.target = to;
        *self.holding.lock().expect("the lock") = command == DelayCommand::EmergencyProtection;
        Ok(())
    }

    fn holds_back(&self) -> bool {
        *self.holding.lock().expect("the lock")
    }
}

/// A recorder that has been recording for the longest time the timer
/// shows, and does nothing else.
struct LongRecording;

impl Recorder for LongRecording {
    fn status(&self) -> RecorderStatus {
        RecorderStatus::Recording {
            path: PathBuf::from("Clip.mp4"),
            recorded: Duration::from_secs(99 * 3_600 + 59 * 60 + 59),
            note: None,
            paused: false,
        }
    }
    fn start(&self) -> Result<PathBuf, RecorderError> {
        Err(RecorderError::NotRecording)
    }
    fn pause(&self) -> Result<(), RecorderError> {
        Err(RecorderError::NotRecording)
    }
    fn resume(&self) -> Result<(), RecorderError> {
        Err(RecorderError::NotRecording)
    }
    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        Err(RecorderError::NotRecording)
    }
}

const FRAME: Duration = Duration::from_micros(16_667);

struct Opened {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
}

fn open(delay: Option<&Arc<FakeDelay>>, width: f32) -> Opened {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        recorder: Arc::new(LongRecording),
        instant_delay: delay.map(|delay| Arc::clone(delay) as Arc<dyn InstantDelayControl>),
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: crate::theme::ThemeSettings::default(),
    });
    let window = app.open_window(size(px(width), px(800.0)), |_, cx| ProductionView::new(cx));
    let view = window.root(&mut app).expect("the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 20);
    Opened { cx, view }
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// The keys of `shortcut` on this system.
fn keys(shortcut: crate::views::production::actions::Shortcut) -> &'static str {
    shortcut.keys
}

fn control(view: &Entity<ProductionView>, cx: &mut VisualTestContext) -> Entity<QuickDelay> {
    view.read_with(cx, |view, _| view.delay.clone())
}

#[test]
fn without_an_instant_delay_the_bar_has_no_control_and_the_keys_do_nothing() {
    let Opened { mut cx, view } = open(None, 1440.0);
    assert!(cx.debug_bounds("delay-control").is_none());
    cx.simulate_keystrokes(keys(crate::views::production::actions::DELAY_ON));
    frames(&mut cx, 2);
    let open = control(&view, &mut cx).read_with(&cx, |control, _| control.is_open());
    assert!(!open);
}

#[test]
fn the_control_says_the_delay_in_words_beside_go_live() {
    let delay = FakeDelay::new(
        readout(OutputState::Delayed, ProtectionState::Active),
        false,
    );
    let Opened { mut cx, view } = open(Some(&delay), 1440.0);
    let button = cx.debug_bounds("delay-control").expect("drawn");
    let go_live = cx.debug_bounds("go-live").expect("Go Live is drawn");
    assert!(go_live.right() <= button.left(), "{go_live:?} {button:?}");
    let words =
        control(&view, &mut cx).read_with(&cx, |control, _| control.shown(Language::English).words);
    assert_eq!(words, "Protected, 1 min 30 s");

    // A change of the readout shows within a poll.
    *delay.readout.lock().unwrap() =
        readout(OutputState::ProtectedFallback, ProtectionState::Active);
    cx.executor().advance_clock(POLL * 2);
    frames(&mut cx, 2);
    let words =
        control(&view, &mut cx).read_with(&cx, |control, _| control.shown(Language::English).words);
    assert_eq!(words, "Degraded");
}

#[test]
fn the_shortcuts_send_their_commands() {
    use crate::views::production::actions::{
        DELAY_DECREASE, DELAY_EMERGENCY, DELAY_INCREASE, DELAY_OFF, DELAY_ON, DELAY_PRESET,
        DELAY_RETURN,
    };
    let delay = FakeDelay::new(DelayReadout::OFF, false);
    let Opened { mut cx, .. } = open(Some(&delay), 1440.0);
    for shortcut in [
        DELAY_INCREASE,
        DELAY_INCREASE,
        DELAY_DECREASE,
        DELAY_OFF,
        DELAY_ON,
        DELAY_PRESET,
        DELAY_EMERGENCY,
        DELAY_RETURN,
    ] {
        cx.simulate_keystrokes(keys(shortcut));
        frames(&mut cx, 1);
    }
    let sent: Vec<DelayCommand> = delay
        .sent()
        .into_iter()
        .map(|(command, _)| command)
        .collect();
    assert_eq!(
        sent,
        [
            DelayCommand::Target(seconds(15)),
            DelayCommand::Target(seconds(30)),
            DelayCommand::Target(seconds(15)),
            DelayCommand::Target(StreamDelay::OFF),
            DelayCommand::Target(seconds(15)),
            DelayCommand::Target(seconds(30)),
            DelayCommand::EmergencyProtection,
            DelayCommand::ReturnToLive,
        ]
    );
    assert!(delay.sent().iter().all(|(_, confirmed)| !confirmed));
}

/// The delay may wait for a disk that slept: the window does not wait with
/// it, and commands asked meanwhile go after it, each from the delay the
/// one before leads to.
#[test]
fn commands_leave_the_window_s_thread_and_go_in_the_order_they_were_asked() {
    let delay = FakeDelay::new(DelayReadout::OFF, false);
    let Opened { mut cx, view } = open(Some(&delay), 1440.0);
    let quick = control(&view, &mut cx);
    cx.update(|window, cx| {
        quick.update(cx, |control, cx| {
            control.toggle_panel(window, cx);
            control.apply(seconds(15), cx);
            assert!(control.is_open(), "the panel stays to say what happens");
            control.shortcut(DelayShortcut::Increase, cx);
            control.shortcut(DelayShortcut::Increase, cx);
        });
        assert_eq!(delay.sent(), [], "sent on the window's thread");
    });
    frames(&mut cx, 2);
    let sent: Vec<DelayCommand> = delay.sent().into_iter().map(|(sent, _)| sent).collect();
    assert_eq!(
        sent,
        [15, 30, 45].map(|delay| DelayCommand::Target(seconds(delay)))
    );
}

#[test]
fn a_large_drop_asks_first_and_keep_sends_nothing() {
    use crate::views::production::actions::{DELAY_OFF, DELAY_RETURN};
    let mut start = readout(OutputState::Delayed, ProtectionState::Active);
    start.target = seconds(300);
    let delay = FakeDelay::new(start, true);
    let Opened { mut cx, view } = open(Some(&delay), 1440.0);
    let quick = control(&view, &mut cx);

    cx.simulate_keystrokes(keys(DELAY_RETURN));
    frames(&mut cx, 2);
    assert!(delay.sent().is_empty(), "never confirmed for the user");
    let (open, question) =
        quick.read_with(&cx, |control, _| (control.is_open(), control.question()));
    assert!(open, "the panel opens on the question");
    assert_eq!(question, Some(DelayCommand::ReturnToLive));
    // Keep comes first and has the keyboard.
    press(&mut cx, "enter");
    frames(&mut cx, 2);
    assert_eq!(delay.sent(), []);
    assert!(!quick.read_with(&cx, |control, _| control.is_open()));

    // Lower, the second answer, sends it confirmed.
    cx.simulate_keystrokes(keys(DELAY_OFF));
    frames(&mut cx, 2);
    press(&mut cx, "tab");
    press(&mut cx, "enter");
    frames(&mut cx, 2);
    assert_eq!(
        delay.sent(),
        [(DelayCommand::Target(StreamDelay::OFF), true)]
    );
}

#[test]
fn a_click_opens_the_panel_and_one_on_a_common_delay_applies_it() {
    let delay = FakeDelay::new(DelayReadout::OFF, false);
    let Opened { mut cx, view } = open(Some(&delay), 1440.0);
    let button = cx.debug_bounds("delay-control").expect("drawn");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    frames(&mut cx, 2);
    assert!(control(&view, &mut cx).read_with(&cx, |control, _| control.is_open()));
    // The last of the common delays is at the end of its row.
    let row = cx
        .debug_bounds("segmented-well")
        .expect("the common delays");
    let last = gpui::point(row.right() - px(20.0), row.center().y);
    cx.simulate_click(last, gpui::Modifiers::none());
    frames(&mut cx, 2);
    assert_eq!(delay.sent(), [(DelayCommand::Target(seconds(300)), false)]);
    assert!(control(&view, &mut cx).read_with(&cx, |control, _| control.is_open()));
}

#[test]
fn escape_closes_the_panel_and_gives_the_keys_back_to_the_button() {
    let delay = FakeDelay::new(DelayReadout::OFF, false);
    let Opened { mut cx, view } = open(Some(&delay), 1440.0);
    let quick = control(&view, &mut cx);
    cx.update(|window, cx| quick.update(cx, |control, cx| control.toggle_panel(window, cx)));
    frames(&mut cx, 2);
    cx.simulate_keystrokes("escape");
    frames(&mut cx, 2);
    let (open, focused) = cx.update(|window, cx| {
        quick.read_with(cx, |control, _| {
            (control.is_open(), control.button.is_focused(window))
        })
    });
    assert!(!open);
    assert!(focused, "the button has the keys again");
    assert_eq!(delay.sent(), []);
}

/// The buttons the pointer rests on stay where they are: one that moved
/// away from under it would come back, and move again, for ever.
#[test]
fn nothing_moves_under_the_pointer_after_a_clip_was_saved() {
    use super::super::controls::Capture;
    use super::super::controls::Hint;

    for width in [960.0, 1_000.0, 1_100.0, 1_199.0, 1_200.0, 1_280.0, 1_440.0] {
        let delay = FakeDelay::new(
            readout(OutputState::Delayed, ProtectionState::Active),
            false,
        );
        let mut opened = open(Some(&delay), width);
        opened.view.update(&mut opened.cx, |view, cx| {
            view.capture
                .finish(Capture::Replay, Ok("Clip 2026-12-27 10-00-00.mp4".into()));
            cx.notify();
        });
        frames(&mut opened.cx, 2);
        assert!(opened.cx.debug_bounds("show-saved").is_some(), "{width}");
        let mut places = |hint| {
            opened.view.update(&mut opened.cx, |view, cx| {
                view.hint = hint;
                cx.notify();
            });
            frames(&mut opened.cx, 2);
            [
                "go-live",
                "record",
                "replay",
                "screenshot",
                "layout-menu-button",
                "delay-control",
            ]
            .map(|control| opened.cx.debug_bounds(control))
        };
        let still = places(None);
        let menu = still[4].expect("the layout menu button is drawn");
        assert!(f32::from(menu.right()) <= width, "{width}: {menu:?}");
        for hint in [
            Hint::GoLive,
            Hint::Record,
            Hint::VirtualCamera,
            Hint::Replay,
            Hint::Screenshot,
            Hint::Readout,
            Hint::Chat,
        ] {
            assert_eq!(places(Some(hint)), still, "{width}: {hint:?}");
        }
    }
}

#[test]
fn the_bar_fits_the_control_from_960_px_and_leaves_it_out_below() {
    // The widest words: the longest delays, current and target.
    let mut widest = readout(OutputState::Delayed, ProtectionState::Active);
    widest.current = Duration::from_mins(20);
    widest.target = seconds(1_195);
    let delay = FakeDelay::new(widest, false);
    for width in [
        926.0, 959.0, 960.0, 1_100.0, 1_199.0, 1_200.0, 1_280.0, 1_440.0,
    ] {
        let Opened { mut cx, .. } = open(Some(&delay), width);
        let control = cx.debug_bounds("delay-control");
        assert_eq!(control.is_some(), width >= 960.0, "{width}");
        let menu = cx
            .debug_bounds("layout-menu-button")
            .expect("the layout menu button is drawn");
        assert!(f32::from(menu.right()) <= width, "{width}: {menu:?}");
        if let Some(control) = control {
            // The icon at least: never narrower than a square button.
            assert!(
                f32::from(control.size.width) >= 34.0,
                "{width}: {control:?}"
            );
        }
    }
}

#[test]
fn a_command_refused_says_why_in_the_panel() {
    struct Refusing;
    impl InstantDelayControl for Refusing {
        fn readout(&self) -> DelayReadout {
            DelayReadout::OFF
        }
        fn command(&self, _: DelayCommand, _: bool) -> Result<(), DelayCommandError> {
            Err(DelayCommandError::Refused("the stream is not live".into()))
        }
    }
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        instant_delay: Some(Arc::new(Refusing)),
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: crate::theme::ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(800.0)), |_, cx| ProductionView::new(cx));
    let view = window.root(&mut app).expect("the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frames(&mut cx, 5);
    cx.simulate_keystrokes(keys(crate::views::production::actions::DELAY_EMERGENCY));
    frames(&mut cx, 2);
    let quick = control(&view, &mut cx);
    let notice = quick.read_with(&cx, |control, _| control.notice().map(str::to_owned));
    assert_eq!(
        notice.as_deref(),
        Some("Not applied: the stream is not live")
    );
    assert!(quick.read_with(&cx, |control, _| control.is_open()));
    assert!(cx.debug_bounds("delay-control").is_some());
}

#[test]
fn a_broken_protection_never_shares_its_glyph_with_a_degraded_one() {
    let glyph =
        |readout: &DelayReadout| shown(readout, DelayUnit::Seconds, Language::English).glyph;
    let degraded = glyph(&readout(
        OutputState::ProtectedFallback,
        ProtectionState::Active,
    ));
    for broken in [
        readout(OutputState::Delayed, ProtectionState::Violated),
        readout(OutputState::Failed, ProtectionState::Active),
    ] {
        assert_ne!(glyph(&broken), degraded);
    }
}

#[test]
fn a_screen_reader_reads_the_control_and_every_part_of_its_panel() {
    use crate::views::a11y_audit::tree;
    let delay = FakeDelay::new(
        readout(OutputState::Delayed, ProtectionState::Active),
        false,
    );
    let Opened { mut cx, view } = open(Some(&delay), 1440.0);
    cx.simulate_accessibility_activation();
    frames(&mut cx, 3);
    let quick = control(&view, &mut cx);
    cx.update(|window, cx| quick.update(cx, |control, cx| control.button.focus(window, cx)));
    frames(&mut cx, 2);
    let read = tree(&mut cx);
    let focused = read.focused().expect("the control has a node");
    assert_eq!(
        focused.name(),
        Some(
            "Instant Delay: Protected, 1 min 30 s. Current delay 1 min 30 s, target 1 min 30 s. \
             Protection active."
        )
    );
    assert_eq!(read.unnamed_controls(), Vec::<String>::new());

    cx.update(|window, cx| {
        quick.update(cx, |control, cx| {
            control.toggle_panel(window, cx);
            control.toggle_more(cx);
        });
    });
    frames(&mut cx, 3);
    let read = tree(&mut cx);
    assert_eq!(read.unnamed_controls(), Vec::<String>::new());
    let count = |role| read.nodes.iter().filter(|node| node.role == role).count();
    assert_eq!(count("MenuItem"), 2, "the two stops");
    assert_eq!(
        count("MenuItemCheckBox"),
        5 + 2,
        "the marks and the way down"
    );
    let named: Vec<&str> = read.nodes.iter().filter_map(|node| node.name()).collect();
    for name in [
        "Close Instant Delay",
        "Delay in seconds",
        "Delay",
        "Common delays",
        "Return to live",
        "Emergency protection",
        "More",
    ] {
        assert!(named.contains(&name), "{name}: {named:?}");
    }
}

#[test]
fn the_sentence_shows_in_a_tooltip_on_keyboard_focus() {
    let delay = FakeDelay::new(
        readout(OutputState::Delayed, ProtectionState::Active),
        false,
    );
    let Opened { mut cx, view } = open(Some(&delay), 1_000.0);
    let quick = control(&view, &mut cx);
    // The keyboard moves the focus there: a key, then the focus.
    cx.simulate_keystrokes("tab");
    cx.update(|window, cx| quick.update(cx, |control, cx| control.button.focus(window, cx)));
    frames(&mut cx, 3);
    let button = cx.debug_bounds("delay-control").expect("drawn");
    let tip = cx.debug_bounds("tooltip").expect("the tooltip shows");
    assert!(tip.bottom() <= button.top(), "{tip:?} covers {button:?}");
}

#[test]
fn the_panel_fits_above_the_bar_of_the_smallest_window() {
    let delay = FakeDelay::new(DelayReadout::OFF, false);
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        instant_delay: Some(Arc::clone(&delay) as Arc<dyn InstantDelayControl>),
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: crate::theme::ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1_000.0), px(540.0)), |_, cx| {
        ProductionView::new(cx)
    });
    let view = window.root(&mut app).expect("the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frames(&mut cx, 10);
    let quick = control(&view, &mut cx);
    cx.update(|window, cx| quick.update(cx, |control, cx| control.toggle_panel(window, cx)));
    frames(&mut cx, 3);
    let panel = cx.debug_bounds("delay-panel").expect("the panel is drawn");
    let button = cx
        .debug_bounds("delay-control")
        .expect("the button is drawn");
    assert!(f32::from(panel.top()) >= 0.0, "{panel:?}");
    assert!(panel.bottom() <= button.top(), "{panel:?} {button:?}");
}

#[test]
fn return_to_live_and_emergency_name_the_keys_bound_now() {
    use crate::views::a11y_audit::tree;
    use crate::views::production::actions::{DELAY_EMERGENCY, DELAY_RETURN};
    use crate::views::production::hotkeys::{set_shortcuts, shown_shortcut};
    use openrecord_application::ports::preferences::HotkeyOverrides;

    /// The keys each command names to screen readers.
    fn named(cx: &mut VisualTestContext) -> Vec<String> {
        tree(cx)
            .nodes
            .into_iter()
            .filter(|node| matches!(node.name(), Some("Return to live" | "Emergency protection")))
            .filter_map(|node| node.shortcut)
            .collect()
    }

    let delay = FakeDelay::new(
        readout(OutputState::Delayed, ProtectionState::Active),
        false,
    );
    let Opened { mut cx, view } = open(Some(&delay), 1440.0);
    cx.simulate_accessibility_activation();
    let quick = control(&view, &mut cx);
    cx.update(|window, cx| quick.update(cx, |control, cx| control.toggle_panel(window, cx)));
    frames(&mut cx, 3);
    assert_eq!(named(&mut cx), [DELAY_RETURN.aria, DELAY_EMERGENCY.aria]);

    let mut overrides = HotkeyOverrides::new();
    assert!(overrides.set(DelayReturnToLive::name_for_type(), "ctrl-alt-l"));
    assert!(overrides.set(DelayEmergency::name_for_type(), "ctrl-alt-e"));
    cx.update(|_, cx| set_shortcuts(cx, &overrides));
    frames(&mut cx, 3);
    assert_eq!(named(&mut cx), ["Control+Alt+L", "Control+Alt+E"]);
    let labels = cx.update(|_, cx| {
        [DELAY_RETURN, DELAY_EMERGENCY].map(|shortcut| shown_shortcut(cx, shortcut).label)
    });
    // macOS calls the Alt key Option.
    let named = if cfg!(target_os = "macos") {
        ["Ctrl+Option+L", "Ctrl+Option+E"]
    } else {
        ["Ctrl+Alt+L", "Ctrl+Alt+E"]
    };
    assert_eq!(labels.map(|label| label.to_string()), named);
}

#[test]
fn a_preset_saved_in_settings_is_applied_without_opening_the_panel() {
    let delay = FakeDelay::new(DelayReadout::OFF, false);
    let Opened { mut cx, view } = open(Some(&delay), 1440.0);
    cx.update(|_, cx| {
        let mut settings = DelayPreferences {
            unit: DelayUnit::MinutesSeconds,
            ..DelayPreferences::default()
        };
        settings.add_preset("Ranked", seconds(100)).unwrap();
        let preferences = Arc::clone(&cx.global::<UiServices>().preferences);
        preferences.save_delay_preferences(&settings).unwrap();
        // What the Instant Delay page does after a save.
        cx.set_global(DelaySettingsSaved::default());
    });
    frames(&mut cx, 2);
    cx.simulate_keystrokes(keys(crate::views::production::actions::DELAY_PRESET));
    assert_eq!(delay.sent(), [(DelayCommand::Target(seconds(100)), false)]);
    let unit = control(&view, &mut cx).read_with(&cx, |control, _| control.settings.unit);
    assert_eq!(unit, DelayUnit::MinutesSeconds);
}

#[test]
fn the_panel_counts_public_channels_below_the_minimum_and_suspended_ones_in_words() {
    use openrecord_application::ports::instant_delay::DestinationDelayReadout;
    use openrecord_domain::ids::DestinationId;

    let one = |id, output, below_minimum| DestinationDelayReadout {
        destination: DestinationId::from_raw(id),
        target: seconds(30),
        current: Duration::ZERO,
        output,
        below_minimum,
    };
    assert_eq!(
        destination_notes(&[one(1, OutputState::Delayed, None)], 0, Language::English),
        Vec::<String>::new()
    );
    let destinations = [
        one(1, OutputState::Delayed, Some(seconds(120))),
        one(2, OutputState::Failed, Some(seconds(120))),
        one(3, OutputState::Disabled, None),
    ];
    assert_eq!(
        destination_notes(&destinations, 1, Language::English),
        [
            "Channels that stream live, without a delay: 1.",
            "Public channels below the Competitive Protection minimum: 2.",
            "Channels suspended rather than sent anything early: 1. End Live, then go live again to \
             bring them back.",
        ]
    );
    assert_eq!(
        destination_notes(&destinations, 0, Language::French)[1],
        "Chaînes suspendues plutôt que de rien envoyer trop tôt\u{a0}: 1. Arrêtez le direct, puis \
         relancez-le pour les rétablir."
    );
}

#[test]
fn the_shortcut_of_a_preset_applies_its_delay_until_it_is_taken_away() {
    use crate::views::a11y_audit::tree;
    use crate::views::production::hotkeys::set_preset_shortcuts;

    let delay = FakeDelay::new(DelayReadout::OFF, false);
    let Opened { mut cx, view } = open(Some(&delay), 1440.0);
    let mut settings = DelayPreferences::default();
    settings.add_preset("Ranked", seconds(100)).unwrap();
    settings.add_preset("Casual", seconds(20)).unwrap();
    settings.set_preset_keys(0, Some("ctrl-alt-1")).unwrap();
    settings.set_preset_keys(1, Some("f9")).unwrap();
    // What the Instant Delay page does after a save.
    let save = |settings: &DelayPreferences, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let preferences = Arc::clone(&cx.global::<UiServices>().preferences);
            preferences.save_delay_preferences(settings).unwrap();
            set_preset_shortcuts(cx, &settings.presets);
            cx.set_global(DelaySettingsSaved::default());
        });
        frames(cx, 2);
    };
    save(&settings, &mut cx);
    cx.simulate_keystrokes("ctrl-alt-1");
    cx.simulate_keystrokes("f9");
    assert_eq!(
        delay.sent(),
        [
            (DelayCommand::Target(seconds(100)), false),
            (DelayCommand::Target(seconds(20)), false),
        ]
    );

    // The panel names the keys beside each preset.
    cx.simulate_accessibility_activation();
    let quick = control(&view, &mut cx);
    cx.update(|window, cx| {
        quick.update(cx, |control, cx| {
            control.toggle_panel(window, cx);
            control.toggle_more(cx);
        });
    });
    frames(&mut cx, 3);
    let named: Vec<String> = tree(&mut cx)
        .nodes
        .into_iter()
        .filter(|node| node.role == "MenuItemRadio")
        .filter_map(|node| node.shortcut)
        .collect();
    assert_eq!(named, ["Control+Alt+1", "F9"]);
    cx.update(|window, cx| quick.update(cx, |control, cx| control.close_panel(window, cx)));
    frames(&mut cx, 3);

    // The first preset deleted, the second given its keys: they apply the
    // second's delay, and the keys it had do nothing.
    settings.remove_preset(0).unwrap();
    settings.set_preset_keys(0, Some("ctrl-alt-1")).unwrap();
    save(&settings, &mut cx);
    let before = delay.sent().len();
    cx.simulate_keystrokes("f9");
    assert_eq!(delay.sent().len(), before);
    cx.simulate_keystrokes("ctrl-alt-1");
    assert_eq!(
        delay.sent()[before..],
        [(DelayCommand::Target(seconds(20)), false)]
    );
    settings.set_preset_keys(0, None).unwrap();
    save(&settings, &mut cx);
    let before = delay.sent().len();
    cx.simulate_keystrokes("ctrl-alt-1");
    assert_eq!(delay.sent().len(), before);
}

#[test]
fn emergency_protection_says_that_everything_is_held_back_until_the_next_delay() {
    use crate::views::production::actions::DELAY_EMERGENCY;

    let delay = FakeDelay::new(
        readout(OutputState::Delayed, ProtectionState::Active),
        false,
    );
    let Opened { mut cx, view } = open(Some(&delay), 1440.0);
    let words = |cx: &mut VisualTestContext| {
        control(&view, cx).read_with(cx, |control, _| {
            let shown = control.shown(Language::English);
            assert!(shown.sentence.contains(&shown.words), "{}", shown.sentence);
            shown.words
        })
    };
    let before = words(&mut cx);
    cx.simulate_keystrokes(keys(DELAY_EMERGENCY));
    frames(&mut cx, 2);
    assert_eq!(delay.sent(), [(DelayCommand::EmergencyProtection, false)]);
    assert_eq!(words(&mut cx), "Emergency: held back");
    let quick = control(&view, &mut cx);
    // The delay in force can be chosen again: it ends the emergency.
    quick.update(&mut cx, |control, cx| control.apply(seconds(90), cx));
    frames(&mut cx, 2);
    assert_eq!(words(&mut cx), before);
}
