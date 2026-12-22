//! The Instant Delay shortcuts pressed while Open Record is in the
//! background (TASK.md 17.10d, ADR-0248), over the in-memory
//! [`InMemoryGlobalHotkeys`], which registers nothing with the system,
//! and a fake Instant Delay: offered, sent to the delay as from the
//! window, and a large drop never confirmed for the user.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{px, size, Action, Entity, TestAppContext, VisualTestContext, Window};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::global_hotkeys::{GlobalHotkeys, HotkeyId};
use openrecord_application::ports::instant_delay::{
    DelayCommand, DelayCommandError, DelayReadout, InstantDelayControl,
};
use openrecord_application::ports::preferences::{HotkeyOverrides, PreferencesStore};
use openrecord_application::stand_ins::InMemoryGlobalHotkeys;
use openrecord_domain::stream::delay::state::{
    DelayState, OutputState, ProtectionState, StorageHealth,
};
use openrecord_domain::stream::delay::StreamDelay;

use super::background::{offered, BackgroundShortcuts, Standing};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::actions::{
    DelayDecrease, DelayEmergency, DelayIncrease, DelayOff, DelayOn, DelayPresetNext,
    DelayReturnToLive,
};
use crate::views::production::delay_control::QuickDelay;
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// Let the clock run without drawing a frame, as for a window behind
/// others.
fn undrawn(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
    }
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

fn seconds(value: u32) -> StreamDelay {
    StreamDelay::from_seconds(value).expect("a delay")
}

/// A delay protecting at 90 s that keeps every command it takes and
/// asks for a confirmation before any lowering.
struct FakeDelay {
    readout: Mutex<DelayReadout>,
    sent: Mutex<Vec<(DelayCommand, bool)>>,
}

impl FakeDelay {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            readout: Mutex::new(DelayReadout {
                state: DelayState {
                    output: OutputState::Delayed,
                    protection: ProtectionState::Active,
                    storage: StorageHealth::Healthy,
                },
                target: seconds(90),
                current: Duration::from_secs(90),
                build_left: None,
            }),
            sent: Mutex::new(Vec::new()),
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
        if to < readout.target && !confirmed {
            return Err(DelayCommandError::NeedsConfirmation);
        }
        self.sent
            .lock()
            .expect("the lock")
            .push((command, confirmed));
        readout.target = to;
        Ok(())
    }
}

struct Opened {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    hotkeys: Arc<InMemoryGlobalHotkeys>,
    delay: Arc<FakeDelay>,
}

impl Opened {
    fn switch_on(&mut self, id: &'static str) {
        let shortcuts = self.cx.update(|_, cx| BackgroundShortcuts::get(cx));
        shortcuts.update(&mut self.cx, |shortcuts, cx| shortcuts.set(id, true, cx));
        frames(&mut self.cx, 2);
        let standing =
            shortcuts.read_with(&self.cx, |shortcuts, _| shortcuts.standing(id).cloned());
        assert_eq!(standing, Some(Standing::Active), "{id}");
    }

    fn quick(&mut self) -> Entity<QuickDelay> {
        self.view.read_with(&self.cx, |view, _| view.delay.clone())
    }
}

/// Production with the shortcuts pressed here on Ctrl+Shift: their
/// defaults, except on macOS, where those hold Command, which ADR-0248
/// does not register.
fn open() -> Opened {
    let mut overrides = HotkeyOverrides::new();
    for (id, keys) in [
        (DelayEmergency::name_for_type(), "ctrl-shift-e"),
        (DelayIncrease::name_for_type(), "ctrl-shift-i"),
        (DelayReturnToLive::name_for_type(), "ctrl-shift-g"),
    ] {
        assert!(overrides.set(id, keys), "{id}");
    }
    let preferences = InMemoryPreferencesStore::default();
    preferences
        .save_hotkey_overrides(&overrides)
        .expect("the store keeps them");
    let hotkeys = Arc::new(InMemoryGlobalHotkeys::default());
    let delay = FakeDelay::new();
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        global_hotkeys: Arc::clone(&hotkeys) as Arc<dyn GlobalHotkeys>,
        preferences: Arc::new(preferences) as Arc<dyn PreferencesStore>,
        instant_delay: Some(Arc::clone(&delay) as Arc<dyn InstantDelayControl>),
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window.root(&mut app).expect("the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 5);
    Opened {
        cx,
        view,
        hotkeys,
        delay,
    }
}

#[test]
fn every_instant_delay_shortcut_is_offered_in_the_background() {
    for id in [
        DelayOn::name_for_type(),
        DelayOff::name_for_type(),
        DelayIncrease::name_for_type(),
        DelayDecrease::name_for_type(),
        DelayPresetNext::name_for_type(),
        DelayEmergency::name_for_type(),
        DelayReturnToLive::name_for_type(),
    ] {
        assert!(offered(id), "{id}");
    }
}

#[test]
fn emergency_protection_and_a_raise_reach_the_delay_from_the_background() {
    let mut opened = open();
    opened.switch_on(DelayEmergency::name_for_type());

    // Another application has the focus: the press arrives through the
    // port, and the window draws no frame.
    assert!(opened.hotkeys.press(HotkeyId(0)));
    undrawn(&mut opened.cx, 6);
    assert_eq!(
        opened.delay.sent(),
        vec![(DelayCommand::EmergencyProtection, false)]
    );

    // The switches are one registration: the raise is the second chord.
    opened.switch_on(DelayIncrease::name_for_type());
    assert!(opened.hotkeys.press(HotkeyId(1)));
    undrawn(&mut opened.cx, 6);
    assert_eq!(
        opened.delay.sent().last(),
        Some(&(DelayCommand::Target(seconds(120)), false)),
        "the next built-in preset above 90 s"
    );
    let quick = opened.quick();
    let open = quick.read_with(&opened.cx, |control, _| control.is_open());
    assert!(!open, "a command taken opens nothing");
}

#[test]
fn a_large_drop_pressed_in_the_background_is_asked_never_confirmed() {
    let mut opened = open();
    opened.switch_on(DelayReturnToLive::name_for_type());

    assert!(opened.hotkeys.press(HotkeyId(0)));
    undrawn(&mut opened.cx, 6);
    assert!(
        opened.delay.sent().is_empty(),
        "nothing confirmed for the user"
    );
    let quick = opened.quick();
    let (open, question) = quick.read_with(&opened.cx, |control, _| {
        (control.is_open(), control.question())
    });
    assert!(open, "the question waits in the menu");
    assert_eq!(question, Some(DelayCommand::ReturnToLive));
    assert_eq!(
        opened.delay.readout().target,
        seconds(90),
        "the delay is unchanged"
    );
}
