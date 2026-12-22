//! The File splitting section of the Recording page (ADR-0176): the
//! typed values checked as plain values, then the section in GPUI's test
//! window (ADR-0040) over in-memory ports, nothing on screen, used from
//! the keyboard alone: Tab to each control, typing and Enter.

use std::sync::Arc;

use gpui::{
    px, size, Entity, FocusHandle, Focusable, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext,
    VisualTestContext, WeakEntity, Window,
};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::{FileSplitting, PreferencesStore};

use super::split::{
    parse_splitting, SplitField, SplitNotice, SplitProblem, SplitSection, SPLIT_OFF, SPLIT_SAVE,
};
use crate::locale::{text, Key, Language, Locale};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::{SettingsCategory, SettingsView};

/// More Tab presses than the page has stops.
const MOST_STOPS: usize = 80;

fn problem(field: SplitField, message: Key) -> Result<Option<FileSplitting>, SplitProblem> {
    Err(SplitProblem { field, message })
}

fn split(minutes: Option<u32>, max_mib: Option<u32>) -> FileSplitting {
    FileSplitting { minutes, max_mib }
}

#[test]
fn typed_values_give_the_splitting_to_save() {
    assert_eq!(parse_splitting("", ""), Ok(None), "both empty: off");
    assert_eq!(parse_splitting(" 60 ", ""), Ok(Some(split(Some(60), None))));
    assert_eq!(
        parse_splitting("", "4096"),
        Ok(Some(split(None, Some(4096))))
    );
    assert_eq!(
        parse_splitting("1440", "1048576"),
        Ok(Some(split(Some(1440), Some(1_048_576))))
    );
    assert_eq!(
        parse_splitting("1", "100"),
        Ok(Some(split(Some(1), Some(100))))
    );
}

#[test]
fn values_that_cannot_be_used_say_why_in_their_field() {
    use SplitField::{Minutes, Size};
    assert_eq!(
        parse_splitting("1.5", ""),
        problem(Minutes, Key::SplitNotANumber)
    );
    assert_eq!(
        parse_splitting("-1", ""),
        problem(Minutes, Key::SplitNotANumber)
    );
    assert_eq!(
        parse_splitting("0", ""),
        problem(Minutes, Key::SplitMinutesOutOfRange)
    );
    assert_eq!(
        parse_splitting("1441", ""),
        problem(Minutes, Key::SplitMinutesOutOfRange)
    );
    assert_eq!(
        parse_splitting("99999999999", ""),
        problem(Minutes, Key::SplitMinutesOutOfRange)
    );
    assert_eq!(
        parse_splitting("", "4 GB"),
        problem(Size, Key::SplitNotANumber)
    );
    assert_eq!(
        parse_splitting("", "99"),
        problem(Size, Key::SplitSizeOutOfRange)
    );
    assert_eq!(
        parse_splitting("", "1048577"),
        problem(Size, Key::SplitSizeOutOfRange)
    );
    // The minutes first.
    assert_eq!(
        parse_splitting("0", "0"),
        problem(Minutes, Key::SplitMinutesOutOfRange)
    );
    for typed in [("30", ""), ("", "100"), ("1440", "1048576")] {
        let kept = parse_splitting(typed.0, typed.1).unwrap().unwrap();
        assert!(kept.is_valid(), "{typed:?}");
    }
}

#[test]
fn save_and_turn_off_are_offered_only_when_they_change_something() {
    let mut section = SplitSection::default();
    // Nothing read yet: nothing to press.
    assert_eq!(section.can(Ok(None)), (false, false));
    assert!(section.needs_read());

    assert!(section.begin_save());
    assert!(!section.begin_save(), "one save at a time");
    assert!(section.finish_save(None, Ok(())));
    assert_eq!(section.saved(), None);
    assert!(!section.needs_read());
    // Off and nothing typed: nothing to do.
    assert_eq!(section.can(Ok(None)), (false, false));
    let hour = Some(split(Some(60), None));
    assert_eq!(section.can(Ok(hour)), (true, true));
    assert_eq!(
        section.can(problem(SplitField::Minutes, Key::SplitNotANumber)),
        (false, true)
    );

    assert!(section.begin_save());
    assert_eq!(section.can(Ok(hour)), (false, false), "busy");
    assert!(section.finish_save(hour, Ok(())));
    assert_eq!(section.can(Ok(hour)), (false, true));
    assert_eq!(section.notice(), Some(&SplitNotice::Saved));

    assert!(section.begin_save());
    assert!(!section.finish_save(None, Err("the disk is full".into())));
    assert_eq!(section.saved(), hour, "the old setting stays");
    assert_eq!(
        section
            .notice()
            .map(|notice| notice.text(Language::English)),
        Some("Could not save the file splitting: the disk is full.".into())
    );
    assert_eq!(
        section.notice().map(|notice| notice.text(Language::French)),
        Some(
            "Impossible d’enregistrer le découpage en fichiers\u{a0}: le disque est plein.".into()
        )
    );
}

#[test]
fn the_section_says_true_short_sentences_with_the_ports_bounds() {
    for language in Language::ALL {
        for key in [
            Key::SplitHelp,
            Key::SplitMinutesHelp,
            Key::SplitSizeHelp,
            Key::SplitReading,
            Key::SplitNotANumber,
            Key::SplitMinutesOutOfRange,
            Key::SplitSizeOutOfRange,
            Key::SplitSaved,
        ] {
            let line = text(key, language);
            assert!(line.starts_with(char::is_uppercase), "{line}");
            assert!(line.ends_with('.') || line.ends_with('…'), "{line}");
        }
        let minutes = text(Key::SplitMinutesOutOfRange, language);
        assert!(minutes.contains(&FileSplitting::MAX_MINUTES.to_string()));
        let size = text(Key::SplitSizeOutOfRange, language);
        assert!(size.contains(&FileSplitting::MIN_MIB.to_string()));
        assert!(size.contains(&FileSplitting::MAX_MIB.to_string()));
    }
}

/// Let the background executor run, draw a frame, and let what the frame
/// started run too.
fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// The Settings tab on its Recording page, in English, over
/// `preferences`.
fn open(preferences: Arc<dyn PreferencesStore>) -> (VisualTestContext, Entity<SettingsView>) {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preferences,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    app.set_global(Locale::from_system_tags(["en-US"]));
    let window = app.open_window(size(px(1280.0), px(900.0)), |_, cx| {
        SettingsView::new(WeakEntity::new_invalid(), cx)
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::Recording, cx);
    });
    frame(&mut cx);
    let rail = view.read_with(&cx, |view, _| view.rail_focus.clone());
    cx.update(|window, cx| window.focus(&rail, cx));
    frame(&mut cx);
    (cx, view)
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

/// The handle of the page control `kind`, once drawn.
fn control(view: &Entity<SettingsView>, cx: &VisualTestContext, kind: &str) -> FocusHandle {
    view.read_with(cx, |view, _| view.focus.existing(kind, 0))
        .unwrap_or_else(|| panic!("{kind} is not drawn"))
}

/// The fields' handles and text: the minutes, then the size.
fn fields(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> [(FocusHandle, String); 2] {
    cx.update(|_, cx| {
        let inputs = view
            .read(cx)
            .recording
            .split
            .inputs()
            .expect("the fields are made")
            .map(Entity::clone);
        inputs.map(|input| {
            let input = input.read(cx);
            (input.focus_handle(cx), input.text().to_owned())
        })
    })
}

fn texts(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> [String; 2] {
    fields(view, cx).map(|(_, text)| text)
}

/// Empty the focused field and type `typed` into it.
fn retype(cx: &mut VisualTestContext, typed: &str) {
    press(cx, "end");
    for _ in 0..20 {
        press(cx, "backspace");
    }
    cx.simulate_input(typed);
    frame(cx);
}

#[test]
fn the_section_opens_with_the_saved_splitting() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences
        .save_file_splitting(Some(split(Some(45), Some(2_048))))
        .unwrap();
    let (mut cx, view) = open(preferences);
    assert_eq!(texts(&view, &mut cx), ["45", "2048"]);
}

#[test]
fn splitting_is_set_and_turned_off_from_the_keyboard() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(Arc::clone(&preferences) as Arc<dyn PreferencesStore>);
    assert_eq!(texts(&view, &mut cx), ["", ""], "off: both empty");

    // A value out of range is refused; a good one is saved with Enter.
    let [(minutes, _), (size, _)] = fields(&view, &mut cx);
    tab_to(&mut cx, &minutes, "the minutes");
    retype(&mut cx, "0");
    press(&mut cx, "enter");
    assert_eq!(preferences.file_splitting().unwrap(), None);
    retype(&mut cx, "60");
    press(&mut cx, "enter");
    assert_eq!(
        preferences.file_splitting().unwrap(),
        Some(split(Some(60), None))
    );

    // The size, then Save, reached with Tab.
    tab_to(&mut cx, &size, "the size");
    retype(&mut cx, "4096");
    let save = control(&view, &cx, SPLIT_SAVE);
    tab_to(&mut cx, &save, "Save");
    press(&mut cx, "enter");
    assert_eq!(
        preferences.file_splitting().unwrap(),
        Some(split(Some(60), Some(4_096)))
    );
    // Save is gone: the keyboard is back on the minutes field.
    assert_eq!(focused(&mut cx), Some(fields(&view, &mut cx)[0].0.clone()));

    // Turn off empties both fields and keeps no splitting.
    let off = control(&view, &cx, SPLIT_OFF);
    tab_to(&mut cx, &off, "Turn off");
    press(&mut cx, "enter");
    assert_eq!(preferences.file_splitting().unwrap(), None);
    assert_eq!(texts(&view, &mut cx), ["", ""]);
    assert_eq!(focused(&mut cx), Some(fields(&view, &mut cx)[0].0.clone()));
}
