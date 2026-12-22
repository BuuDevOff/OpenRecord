//! The Instant Delay page in GPUI's test window (ADR-0040) over an
//! in-memory preferences store, nothing on screen, used from the
//! keyboard alone: the two fields kept in sync, the domain's messages,
//! the slider and the steps, the unit, the confirmation before a large
//! drop, and the presets.

use std::sync::Arc;

use gpui::{
    point, px, size, Entity, FocusHandle, Focusable, KeyDownEvent, KeyUpEvent, Keystroke,
    Modifiers, MouseButton, TestAppContext, VisualTestContext, WeakEntity, Window,
};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::{DelayPreferences, PreferencesStore, PresetError};
use openrecord_domain::stream::delay::{DelayError, DelayUnit, StreamDelay};

use super::draft::EntryField;
use super::preset_keys::{CAPTURE, REMOVE, SHORTCUT};
use super::presets::{DELETE, RENAME, USE};
use super::{DelayNotice, ASK, LESS, LOWER, MORE, SLIDER, UNIT};
use crate::components::TextInput;
use crate::locale::Locale;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::{SettingsCategory, SettingsView};

/// More Tab presses than the page has stops.
const MOST_STOPS: usize = 120;

fn delay(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).unwrap()
}

/// Let the background executor run, draw a frame, and let what the frame
/// started run too.
fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// The Settings tab on its Instant Delay page over `preferences`, the
/// interface in `tag`'s language.
fn open_in(
    preferences: &Arc<InMemoryPreferencesStore>,
    tag: &str,
) -> (VisualTestContext, Entity<SettingsView>) {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preferences: Arc::clone(preferences) as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    app.set_global(Locale::from_system_tags([tag]));
    let window = app.open_window(size(px(1280.0), px(900.0)), |_, cx| {
        SettingsView::new(WeakEntity::new_invalid(), cx)
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::InstantDelay, cx);
    });
    frame(&mut cx);
    frame(&mut cx);
    let rail = view.read_with(&cx, |view, _| view.rail_focus.clone());
    cx.update(|window, cx| window.focus(&rail, cx));
    frame(&mut cx);
    (cx, view)
}

fn open(preferences: &Arc<InMemoryPreferencesStore>) -> (VisualTestContext, Entity<SettingsView>) {
    open_in(preferences, "en-US")
}

/// A store holding `settings`.
fn store_with(settings: &DelayPreferences) -> Arc<InMemoryPreferencesStore> {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences.save_delay_preferences(settings).unwrap();
    preferences
}

/// Press and release `key`, as a keyboard does, then draw.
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

/// Press Tab until `target` has the focus; fails if it never does.
fn tab_to(cx: &mut VisualTestContext, target: &FocusHandle, what: &str) {
    for _ in 0..=MOST_STOPS {
        if focused(cx).as_ref() == Some(target) {
            return;
        }
        press(cx, "tab");
    }
    panic!("Tab never reached {what} in {MOST_STOPS} presses");
}

/// The handle of the page control `kind` number `index`, once drawn.
fn control(
    view: &Entity<SettingsView>,
    cx: &VisualTestContext,
    kind: &str,
    index: u64,
) -> FocusHandle {
    view.read_with(cx, |view, _| view.focus.existing(kind, index))
        .unwrap_or_else(|| panic!("{kind} {index} is not drawn"))
}

/// The seconds field, the `MM:SS` field and the preset name field.
fn inputs(view: &Entity<SettingsView>, cx: &VisualTestContext) -> [Entity<TextInput>; 3] {
    view.read_with(cx, |view, _| view.delay.inputs())
        .expect("the fields are made")
}

/// The focus handle of `input`.
fn focus_of(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> FocusHandle {
    cx.update(|_, cx| input.read(cx).focus_handle(cx))
}

/// Move to `input` with Tab, empty it and type `typed` into it.
fn retype(cx: &mut VisualTestContext, input: &Entity<TextInput>, typed: &str) {
    let focus = focus_of(input, cx);
    tab_to(cx, &focus, "a field");
    press(cx, "end");
    for _ in 0..24 {
        press(cx, "backspace");
    }
    cx.simulate_input(typed);
    frame(cx);
}

/// What the seconds and the `MM:SS` fields hold.
fn texts(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> [String; 2] {
    cx.update(|_, cx| view.read(cx).delay.texts(cx))
        .expect("the fields are made")
}

/// Whether each delay field is marked invalid.
fn invalid(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> [bool; 2] {
    let [seconds, minutes, _] = inputs(view, cx);
    cx.update(|_, cx| {
        [seconds, minutes].map(|input| format!("{:?}", input.read(cx)).contains("state: Invalid"))
    })
}

fn draft_value(view: &Entity<SettingsView>, cx: &VisualTestContext) -> StreamDelay {
    view.read_with(cx, |view, _| view.delay.draft().value())
}

fn saved(preferences: &InMemoryPreferencesStore) -> DelayPreferences {
    preferences
        .delay_preferences()
        .unwrap()
        .expect("settings saved")
}

#[test]
fn the_page_opens_with_the_saved_settings_in_both_fields() {
    let mut settings = DelayPreferences {
        target: delay(90),
        unit: DelayUnit::MinutesSeconds,
        ..DelayPreferences::DEFAULT
    };
    settings.add_preset("Ranked", delay(120)).unwrap();
    let preferences = store_with(&settings);
    let (mut cx, view) = open(&preferences);
    assert_eq!(texts(&view, &mut cx), ["90", "01:30"]);
    assert_eq!(draft_value(&view, &cx), delay(90));
    assert_eq!(
        view.read_with(&cx, |view, _| view.delay.saved().cloned()),
        Some(settings)
    );
    // The row of the preset is drawn with its buttons.
    let _ = control(&view, &cx, USE, 0);
    let _ = control(&view, &cx, RENAME, 0);
    let _ = control(&view, &cx, DELETE, 0);
}

#[test]
fn typing_in_one_field_fills_the_other_and_enter_saves() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(&preferences);
    assert_eq!(texts(&view, &mut cx), ["0", "00:00"]);
    let [seconds, minutes, _] = inputs(&view, &cx);

    retype(&mut cx, &seconds, "90");
    assert_eq!(texts(&view, &mut cx), ["90", "01:30"]);
    assert_eq!(preferences.delay_preferences().unwrap(), None, "not yet");
    press(&mut cx, "enter");
    assert_eq!(saved(&preferences).target, delay(90));
    assert_eq!(
        view.read_with(&cx, |view, _| view.delay.notice().cloned()),
        Some(DelayNotice::Saved)
    );

    // MM:SS the other way, a partial entry kept as typed until it reads.
    retype(&mut cx, &minutes, "2:3");
    assert_eq!(texts(&view, &mut cx), ["90", "2:3"]);
    assert_eq!(invalid(&view, &mut cx), [false, true]);
    cx.simulate_input("0");
    frame(&mut cx);
    assert_eq!(texts(&view, &mut cx), ["150", "2:30"]);
    assert_eq!(invalid(&view, &mut cx), [false, false]);
    press(&mut cx, "enter");
    assert_eq!(saved(&preferences).target, delay(150));
}

#[test]
fn an_entry_that_is_not_a_delay_says_why_and_saves_nothing() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(&preferences);
    let [seconds, minutes, _] = inputs(&view, &cx);
    let cases = [
        (
            &seconds,
            EntryField::Seconds,
            "1201",
            DelayError::AboveMaximum,
        ),
        (&seconds, EntryField::Seconds, "-5", DelayError::Negative),
        (&seconds, EntryField::Seconds, "1.5", DelayError::Fraction),
        (&seconds, EntryField::Seconds, "", DelayError::Empty),
        (
            &minutes,
            EntryField::MinutesSeconds,
            "20:01",
            DelayError::AboveMaximum,
        ),
        (
            &minutes,
            EntryField::MinutesSeconds,
            "1:60",
            DelayError::SecondsField,
        ),
        (
            &minutes,
            EntryField::MinutesSeconds,
            "abc",
            DelayError::Invalid,
        ),
    ];
    for (input, field, typed, error) in cases {
        retype(&mut cx, input, typed);
        let draft = view.read_with(&cx, |view, _| view.delay.draft());
        assert_eq!(draft.problem(), Some((field, error)), "{typed}");
        // The other field shows the last delay the typed one read.
        let other = field.other();
        let index = usize::from(other == EntryField::MinutesSeconds);
        assert_eq!(
            texts(&view, &mut cx)[index],
            other.unit().format(draft.value()),
            "{typed}"
        );
        let marked = invalid(&view, &mut cx);
        assert_eq!(marked[0], field == EntryField::Seconds, "{typed}");
        assert_eq!(marked[1], field == EntryField::MinutesSeconds, "{typed}");
        press(&mut cx, "enter");
        assert_eq!(preferences.delay_preferences().unwrap(), None, "{typed}");
    }
}

#[test]
fn the_slider_and_the_steps_move_by_the_second_within_the_limit() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(&preferences);
    let slider = control(&view, &cx, SLIDER, 0);
    tab_to(&mut cx, &slider, "the slider");
    press(&mut cx, "right");
    assert_eq!(draft_value(&view, &cx), delay(1));
    press(&mut cx, "pageup");
    assert_eq!(draft_value(&view, &cx), delay(61));
    assert_eq!(texts(&view, &mut cx), ["61", "01:01"]);
    press(&mut cx, "end");
    assert_eq!(draft_value(&view, &cx), StreamDelay::MAX);
    press(&mut cx, "right");
    assert_eq!(draft_value(&view, &cx), StreamDelay::MAX);
    assert_eq!(texts(&view, &mut cx), ["1200", "20:00"]);
    press(&mut cx, "left");
    assert_eq!(draft_value(&view, &cx), delay(1199));
    // One second more from the step button, up to the maximum.
    let more = control(&view, &cx, MORE, 0);
    tab_to(&mut cx, &more, "One second more");
    press(&mut cx, "enter");
    assert_eq!(draft_value(&view, &cx), StreamDelay::MAX);
    assert_eq!(texts(&view, &mut cx), ["1200", "20:00"]);
    // Nothing is saved before Save.
    assert_eq!(preferences.delay_preferences().unwrap(), None);
    tab_to(&mut cx, &slider, "the slider");
    press(&mut cx, "home");
    assert_eq!(draft_value(&view, &cx), StreamDelay::OFF);
    press(&mut cx, "left");
    assert_eq!(draft_value(&view, &cx), StreamDelay::OFF);
}

#[test]
fn one_second_less_steps_down_and_gives_the_focus_to_the_slider_at_off() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(&preferences);
    let [seconds, _, _] = inputs(&view, &cx);
    retype(&mut cx, &seconds, "2");
    let less = control(&view, &cx, LESS, 0);
    tab_to(&mut cx, &less, "One second less");
    press(&mut cx, "enter");
    assert_eq!(draft_value(&view, &cx), delay(1));
    assert_eq!(texts(&view, &mut cx), ["1", "00:01"]);
    press(&mut cx, "enter");
    assert_eq!(draft_value(&view, &cx), StreamDelay::OFF);
    // The step is dimmed at off: the slider has the focus.
    let slider = control(&view, &cx, SLIDER, 0);
    assert_eq!(focused(&mut cx).as_ref(), Some(&slider));
}

#[test]
fn a_press_on_the_slider_takes_the_second_under_the_pointer() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(&preferences);
    let band = cx.debug_bounds(SLIDER).expect("the slider's band is drawn");
    // The rail is inset by half a thumb at each end.
    let rail = f32::from(band.size.width) - 18.0;
    let at = |share: f32| {
        point(
            band.origin.x + px(9.0 + rail * share),
            band.origin.y + band.size.height / 2.0,
        )
    };
    let left = MouseButton::Left;
    cx.simulate_mouse_down(at(1.0), left, Modifiers::none());
    cx.simulate_mouse_up(at(1.0), left, Modifiers::none());
    frame(&mut cx);
    assert_eq!(draft_value(&view, &cx), StreamDelay::MAX);
    cx.simulate_mouse_down(at(0.5), left, Modifiers::none());
    cx.simulate_mouse_up(at(0.5), left, Modifiers::none());
    frame(&mut cx);
    assert_eq!(draft_value(&view, &cx), delay(600));
    assert_eq!(texts(&view, &mut cx), ["600", "10:00"]);
    cx.simulate_mouse_down(at(0.0), left, Modifiers::none());
    cx.simulate_mouse_up(at(0.0), left, Modifiers::none());
    frame(&mut cx);
    assert_eq!(draft_value(&view, &cx), StreamDelay::OFF);
    // Nothing is saved before Save.
    assert_eq!(preferences.delay_preferences().unwrap(), None);
}

#[test]
fn the_unit_is_saved_at_once_and_keeps_the_value() {
    let preferences = store_with(&DelayPreferences {
        target: delay(90),
        ..DelayPreferences::DEFAULT
    });
    let (mut cx, view) = open(&preferences);
    let unit = control(&view, &cx, UNIT, 0);
    tab_to(&mut cx, &unit, "the unit");
    press(&mut cx, "end");
    let kept = saved(&preferences);
    assert_eq!(kept.unit, DelayUnit::MinutesSeconds);
    assert_eq!(kept.target, delay(90));
    assert_eq!(texts(&view, &mut cx), ["90", "01:30"]);
    press(&mut cx, "home");
    assert_eq!(saved(&preferences).unit, DelayUnit::Seconds);
}

#[test]
fn a_large_drop_asks_first_and_escape_keeps_the_delay() {
    let preferences = store_with(&DelayPreferences {
        target: delay(120),
        ..DelayPreferences::DEFAULT
    });
    let (mut cx, view) = open(&preferences);
    let [seconds, _, _] = inputs(&view, &cx);

    retype(&mut cx, &seconds, "30");
    press(&mut cx, "enter");
    assert_eq!(
        view.read_with(&cx, |view, _| view.delay.confirming()),
        Some(delay(30))
    );
    assert_eq!(saved(&preferences).target, delay(120), "asked, not saved");
    // The safe choice has the focus; Escape keeps the saved delay.
    let keep = control(&view, &cx, super::KEEP, 0);
    assert_eq!(focused(&mut cx).as_ref(), Some(&keep));
    press(&mut cx, "escape");
    assert_eq!(view.read_with(&cx, |view, _| view.delay.confirming()), None);
    assert_eq!(texts(&view, &mut cx), ["120", "02:00"]);
    assert_eq!(saved(&preferences).target, delay(120));

    // Asked again, and lowered.
    retype(&mut cx, &seconds, "30");
    press(&mut cx, "enter");
    let lower = control(&view, &cx, LOWER, 0);
    tab_to(&mut cx, &lower, "Lower");
    press(&mut cx, "enter");
    assert_eq!(saved(&preferences).target, delay(30));
    assert_eq!(view.read_with(&cx, |view, _| view.delay.confirming()), None);

    // A small drop does not ask; raising never does.
    retype(&mut cx, &seconds, "25");
    press(&mut cx, "enter");
    assert_eq!(saved(&preferences).target, delay(25));
    retype(&mut cx, &seconds, "1200");
    press(&mut cx, "enter");
    assert_eq!(saved(&preferences).target, StreamDelay::MAX);
}

#[test]
fn with_the_question_off_a_drop_saves_at_once_and_the_switch_is_saved() {
    let preferences = store_with(&DelayPreferences {
        target: delay(600),
        confirm_large_drop: false,
        ..DelayPreferences::DEFAULT
    });
    let (mut cx, view) = open(&preferences);
    let [seconds, _, _] = inputs(&view, &cx);
    retype(&mut cx, &seconds, "0");
    press(&mut cx, "enter");
    assert_eq!(saved(&preferences).target, StreamDelay::OFF);
    assert_eq!(view.read_with(&cx, |view, _| view.delay.confirming()), None);

    let ask = control(&view, &cx, ASK, 0);
    tab_to(&mut cx, &ask, "the switch");
    press(&mut cx, "space");
    assert!(saved(&preferences).confirm_large_drop);
}

#[test]
fn presets_are_added_renamed_used_and_deleted_from_the_keyboard() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(&preferences);
    let [seconds, _, name] = inputs(&view, &cx);

    // The delay being edited, kept under a name.
    retype(&mut cx, &seconds, "90");
    retype(&mut cx, &name, "Ranked");
    press(&mut cx, "enter");
    let kept = saved(&preferences);
    assert_eq!(kept.presets.len(), 1);
    assert_eq!(kept.presets[0].name, "Ranked");
    assert_eq!(kept.presets[0].delay, delay(90));
    assert_eq!(kept.target, StreamDelay::OFF, "the target is not saved");
    assert_eq!(cx.update(|_, cx| name.read(cx).text().to_owned()), "");

    // The same name in another case is refused.
    retype(&mut cx, &name, "ranked");
    press(&mut cx, "enter");
    assert_eq!(
        view.read_with(&cx, |view, _| view.delay.add_problem()),
        Some(PresetError::NameTaken)
    );
    assert_eq!(saved(&preferences).presets.len(), 1);

    // A delay that does not read is never kept.
    retype(&mut cx, &seconds, "1201");
    retype(&mut cx, &name, "Too long");
    press(&mut cx, "enter");
    assert_eq!(saved(&preferences).presets.len(), 1);

    // Renamed: the field opens with the focus, Enter saves.
    let rename = control(&view, &cx, RENAME, 0);
    tab_to(&mut cx, &rename, "Rename");
    press(&mut cx, "enter");
    let field = view
        .read_with(&cx, |view, _| view.delay.rename_input())
        .expect("the rename field is open");
    assert_eq!(focused(&mut cx), Some(focus_of(&field, &mut cx)));
    cx.simulate_input("Tournament");
    frame(&mut cx);
    press(&mut cx, "enter");
    assert_eq!(saved(&preferences).presets[0].name, "Tournament");
    assert!(view.read_with(&cx, |view, _| view.delay.rename_input().is_none()));

    // Used: its delay fills both fields.
    retype(&mut cx, &seconds, "5");
    let use_it = control(&view, &cx, USE, 0);
    tab_to(&mut cx, &use_it, "Use");
    press(&mut cx, "enter");
    assert_eq!(texts(&view, &mut cx), ["90", "01:30"]);

    // Deleted.
    let delete = control(&view, &cx, DELETE, 0);
    tab_to(&mut cx, &delete, "Delete");
    press(&mut cx, "enter");
    assert_eq!(saved(&preferences).presets, Vec::new());
}

#[test]
fn the_fields_are_named_in_the_interface_language() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open_in(&preferences, "fr-FR");
    let [seconds, minutes, name] = inputs(&view, &cx);
    let said =
        cx.update(|_, cx| [seconds, minutes, name].map(|input| format!("{:?}", input.read(cx))));
    assert!(said[0].contains("Délai en secondes"), "{}", said[0]);
    assert!(said[1].contains("Délai en MM:SS"), "{}", said[1]);
    assert!(said[2].contains("Nom du préréglage"), "{}", said[2]);
}

/// An Instant Delay that is off, for the page's line.
struct Off;

impl openrecord_application::ports::instant_delay::InstantDelayControl for Off {
    fn readout(&self) -> openrecord_application::ports::instant_delay::DelayReadout {
        openrecord_application::ports::instant_delay::DelayReadout::OFF
    }

    fn command(
        &self,
        _command: openrecord_application::ports::instant_delay::DelayCommand,
        _confirmed: bool,
    ) -> Result<(), openrecord_application::ports::instant_delay::DelayCommandError> {
        Ok(())
    }
}

#[test]
fn the_page_says_when_the_delay_applies_once_the_app_runs_an_instant_delay() {
    let mut app = TestAppContext::single();
    app.set_global(UiServices::in_memory());
    let without = app.update(|cx| super::note_key(cx));
    assert_eq!(without, crate::locale::Key::DelayNotRunning);
    app.set_global(UiServices {
        instant_delay: Some(Arc::new(Off)),
        ..UiServices::in_memory()
    });
    let with = app.update(|cx| super::note_key(cx));
    assert_eq!(with, crate::locale::Key::DelayAppliesAtGoLive);
    for language in [
        crate::locale::Language::English,
        crate::locale::Language::French,
    ] {
        assert_ne!(crate::locale::text(with, language), "");
    }
}

/// The quick control saves `seconds` as the delay, as the Production tab
/// does behind the page.
fn quick_control_saves(preferences: &InMemoryPreferencesStore, seconds: u32) {
    let kept = preferences.delay_preferences().unwrap().unwrap_or_default();
    preferences
        .save_delay_preferences(&DelayPreferences {
            target: delay(seconds),
            ..kept
        })
        .unwrap();
}

#[test]
fn an_edit_of_the_page_keeps_the_delay_the_quick_control_saved_meanwhile() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(&preferences);
    quick_control_saves(&preferences, 60);

    let ask = control(&view, &cx, ASK, 0);
    tab_to(&mut cx, &ask, "the switch");
    press(&mut cx, "space");
    assert!(!saved(&preferences).confirm_large_drop);
    assert_eq!(saved(&preferences).target, delay(60), "after the switch");

    quick_control_saves(&preferences, 90);
    let [_, _, name] = inputs(&view, &cx);
    retype(&mut cx, &name, "Ranked");
    press(&mut cx, "enter");
    assert_eq!(saved(&preferences).presets.len(), 1);
    assert_eq!(saved(&preferences).target, delay(90), "after the preset");
}

#[test]
fn the_page_shows_the_delay_saved_since_it_was_left_and_keeps_one_being_edited() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(&preferences);
    let come_back = |cx: &mut VisualTestContext| {
        view.update(cx, SettingsView::leave);
        quick_control_saves(&preferences, 60);
        frame(cx);
        frame(cx);
    };
    come_back(&mut cx);
    assert_eq!(texts(&view, &mut cx), ["60", "01:00"]);

    // A delay typed and not saved stays, over the one saved now.
    let [seconds, _, _] = inputs(&view, &cx);
    retype(&mut cx, &seconds, "45");
    come_back(&mut cx);
    assert_eq!(texts(&view, &mut cx), ["45", "00:45"]);
    assert_eq!(
        view.read_with(&cx, |view, _| view.delay.saved().map(|saved| saved.target)),
        Some(delay(60))
    );
}

#[test]
fn a_large_drop_from_a_delay_saved_meanwhile_asks_first() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(&preferences);
    quick_control_saves(&preferences, 600);
    let [seconds, _, _] = inputs(&view, &cx);
    retype(&mut cx, &seconds, "10");
    press(&mut cx, "enter");
    assert_eq!(saved(&preferences).target, delay(600), "not lowered yet");
    assert_eq!(
        view.read_with(&cx, |view, _| view.delay.confirming()),
        Some(delay(10))
    );
}

#[test]
fn a_shortcut_is_recorded_for_a_preset_and_removed_from_the_keyboard() {
    let mut settings = DelayPreferences::default();
    settings.add_preset("Ranked", delay(120)).unwrap();
    settings.add_preset("Casual", delay(30)).unwrap();
    settings.set_preset_keys(1, Some("f9")).unwrap();
    let preferences = store_with(&settings);
    let (mut cx, view) = open(&preferences);
    let keys = |index: usize| {
        let saved = preferences.delay_preferences().unwrap().unwrap();
        saved.presets[index].keys.clone()
    };
    let refused = |cx: &VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.delay
                .keys
                .as_ref()
                .and_then(|recording| recording.refused.clone())
        })
    };

    let set = control(&view, &cx, SHORTCUT, 0);
    tab_to(&mut cx, &set, "Set shortcut");
    press(&mut cx, "enter");
    frame(&mut cx);
    let capture = control(&view, &cx, CAPTURE, 0);
    assert_eq!(focused(&mut cx), Some(capture));
    // Keys that would catch typing, then those of the other preset.
    press(&mut cx, "g");
    assert!(refused(&cx).is_some_and(|said| said.contains("cannot be a shortcut")));
    press(&mut cx, "f9");
    assert_eq!(
        refused(&cx).as_deref(),
        Some("F9 already applies your preset Casual.")
    );
    assert_eq!(keys(0), None, "nothing saved yet");
    press(&mut cx, "ctrl-alt-1");
    frame(&mut cx);
    assert_eq!(keys(0).as_deref(), Some("ctrl-alt-1"));
    assert_eq!(keys(1).as_deref(), Some("f9"));
    assert_eq!(focused(&mut cx), Some(set.clone()), "back on its button");
    let bound = cx.update(|_, cx| {
        crate::views::production::hotkeys::shortcut_table(cx)
            .preset_keys(0)
            .map(str::to_owned)
    });
    assert_eq!(bound.as_deref(), Some("ctrl-alt-1"));

    // Escape records nothing.
    press(&mut cx, "enter");
    frame(&mut cx);
    press(&mut cx, "escape");
    frame(&mut cx);
    assert_eq!(keys(0).as_deref(), Some("ctrl-alt-1"));
    assert!(!view.read_with(&cx, |view, _| view.delay.is_recording_keys()));

    let remove = control(&view, &cx, REMOVE, 0);
    tab_to(&mut cx, &remove, "Remove shortcut");
    press(&mut cx, "enter");
    frame(&mut cx);
    assert_eq!(keys(0), None);
    assert_eq!(focused(&mut cx), Some(set));
}
