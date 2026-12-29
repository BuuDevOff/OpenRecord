//! Settings search in a headless GPUI window (ADR-0040, ADR-0208):
//! Ctrl+F, typing, Up, Down, Enter and Escape from the keyboard alone,
//! and every entry of the index opened and marked on its page. Nothing
//! on screen.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    point, px, size, Bounds, Entity, FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke, Pixels,
    TestAppContext, VisualTestContext, WeakEntity, Window,
};
use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::services::audio_routing::AudioRoutingService;

use super::search::{find, Kind, Text, ENTRIES};
use super::{SettingsCategory, SettingsView};
use crate::locale::{self, Key, Language, LanguageChoice};
use crate::media::MediaServices;
use crate::services::{AudioServices, UiServices};
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::media_fakes::FakeReplay;

/// The smallest window's room for the tab (960 x 600 less the title bar).
const WIDTH: f32 = 926.0;
const HEIGHT: f32 = 540.0;

/// The Settings tab on General over the in-memory services, motion
/// reduced so pages are drawn where they land.
fn open() -> (Entity<SettingsView>, VisualTestContext) {
    open_with(UiServices::in_memory())
}

/// The in-memory services with an audio routing kept in memory and clips
/// to save, so the Audio and Recording pages draw their sections.
fn with_audio() -> UiServices {
    let routing = AudioRoutingService::open(
        Arc::new(InMemoryAudioRoutingRepository::default()),
        Arc::new(UnavailablePresetCodec),
    )
    .expect("the routing opens");
    let mut audio = AudioServices::unavailable("unused");
    audio.routing = Some(Arc::new(routing));
    UiServices {
        audio,
        media: MediaServices {
            replay: Some(FakeReplay::answering(Ok(PathBuf::from("clip.mkv")))),
            ..MediaServices::none()
        },
        upkeep: super::upkeep::tests::services(),
        other_programs: super::other_programs::tests::nothing_found(),
        ..UiServices::in_memory()
    }
}

/// The Settings tab on General over `services`.
fn open_with(services: UiServices) -> (Entity<SettingsView>, VisualTestContext) {
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(WIDTH), px(HEIGHT)), |_, cx| {
        SettingsView::new(WeakEntity::new_invalid(), cx)
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    frame(&mut cx);
    // The keyboard starts on the category rail, inside the tab.
    let rail = view.read_with(&cx, |view, _| view.rail_focus.clone());
    cx.update(|window, cx| window.focus(&rail, cx));
    frame(&mut cx);
    (view, cx)
}

/// Let what runs run, deliver the next frame's callbacks, and draw.
fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// Press and release `key`, then draw.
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

/// Type `text` into the focused field, then draw.
fn type_text(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    frame(cx);
}

/// The find key of this system.
fn find_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd-f"
    } else {
        "ctrl-f"
    }
}

fn focused(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|window, cx| window.focused(cx))
}

fn search_focus(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> FocusHandle {
    view.read_with(cx, SettingsView::search_focus)
}

fn query(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, SettingsView::search_query)
}

fn category(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> SettingsCategory {
    view.read_with(cx, |view, _| view.category())
}

/// The focus handle the page named `kind` and `index`, once drawn.
fn control(
    view: &Entity<SettingsView>,
    cx: &mut VisualTestContext,
    kind: &str,
    index: u64,
) -> FocusHandle {
    view.read_with(cx, |view, _| view.focus.existing(kind, index))
        .unwrap_or_else(|| panic!("{kind} {index} is not drawn"))
}

fn mark(cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    cx.debug_bounds("find-mark")
}

/// Whether `bounds` lies inside the page's scroller from top to bottom:
/// the window, and the room for a focus ring the scroller reaches out by.
fn in_view(bounds: Bounds<Pixels>) -> bool {
    let room = px(crate::components::RING_ROOM);
    bounds.origin.y >= -room && bounds.origin.y + bounds.size.height <= px(HEIGHT) + room
}

#[test]
fn the_find_key_moves_to_the_field_and_typing_lists_results() {
    let (view, mut cx) = open();
    assert!(cx.debug_bounds("settings-search-result-0").is_none());
    press(&mut cx, find_key());
    let field = search_focus(&view, &mut cx);
    assert_eq!(focused(&mut cx), Some(field));
    type_text(&mut cx, "opacity");
    assert_eq!(query(&view, &mut cx), "opacity");
    assert!(cx.debug_bounds("settings-search-result-0").is_some());
    // Typing alone opens nothing.
    assert_eq!(category(&view, &mut cx), SettingsCategory::General);
    assert!(mark(&mut cx).is_none());
}

#[test]
fn enter_opens_a_setting_below_the_fold_scrolled_to_and_marked_with_the_keyboard_on_it() {
    let (view, mut cx) = open();
    press(&mut cx, find_key());
    type_text(&mut cx, "layout");
    press(&mut cx, "enter");
    frame(&mut cx);
    assert_eq!(category(&view, &mut cx), SettingsCategory::Appearance);
    let layout = control(&view, &mut cx, "appearance-layout", 0);
    assert_eq!(focused(&mut cx), Some(layout));
    let bounds = mark(&mut cx).expect("the Layout row is marked");
    assert!(in_view(bounds), "the page scrolled to the mark: {bounds:?}");
    // The results stay, for the next one.
    assert_eq!(query(&view, &mut cx), "layout");
}

#[test]
fn down_and_up_pick_the_result_enter_opens() {
    let (view, mut cx) = open();
    press(&mut cx, find_key());
    // "Blur material" starts with the query, "Background blur" next, and
    // nothing else has the word.
    type_text(&mut cx, "blur");
    let active = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.search.active);
    press(&mut cx, "down");
    assert_eq!(active(&mut cx), 1);
    // Down stops at the last result, Up at the first.
    press(&mut cx, "down");
    assert_eq!(active(&mut cx), 1);
    press(&mut cx, "up");
    press(&mut cx, "up");
    assert_eq!(active(&mut cx), 0);
    press(&mut cx, "down");
    // The field kept its text and its focus.
    assert_eq!(query(&view, &mut cx), "blur");
    assert_eq!(focused(&mut cx), Some(search_focus(&view, &mut cx)));
    press(&mut cx, "enter");
    frame(&mut cx);
    let blur = control(&view, &mut cx, "appearance-slider", 1);
    assert_eq!(focused(&mut cx), Some(blur));
}

#[test]
fn escape_clears_the_search_and_the_mark() {
    let (view, mut cx) = open();
    press(&mut cx, find_key());
    type_text(&mut cx, "glass");
    press(&mut cx, "enter");
    frame(&mut cx);
    assert_eq!(category(&view, &mut cx), SettingsCategory::Appearance);
    assert!(mark(&mut cx).is_some(), "the Glass section is marked");
    // A section takes no focus: the keyboard stays in the field.
    assert_eq!(focused(&mut cx), Some(search_focus(&view, &mut cx)));
    press(&mut cx, "escape");
    assert_eq!(query(&view, &mut cx), "");
    assert!(mark(&mut cx).is_none());
    assert!(cx.debug_bounds("settings-search-result-0").is_none());
    // The page stays.
    assert_eq!(category(&view, &mut cx), SettingsCategory::Appearance);
}

#[test]
fn a_query_with_no_match_says_so() {
    let (view, mut cx) = open();
    press(&mut cx, find_key());
    type_text(&mut cx, "zzz");
    assert!(cx.debug_bounds("settings-search-none").is_some());
    assert!(cx.debug_bounds("settings-search-result-0").is_none());
    // Enter opens nothing.
    press(&mut cx, "enter");
    assert_eq!(category(&view, &mut cx), SettingsCategory::General);
}

#[test]
fn the_mark_goes_when_another_page_is_shown() {
    let (view, mut cx) = open();
    press(&mut cx, find_key());
    type_text(&mut cx, "theme");
    press(&mut cx, "enter");
    frame(&mut cx);
    assert!(mark(&mut cx).is_some());
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::Privacy, cx);
    });
    frame(&mut cx);
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::Appearance, cx);
    });
    frame(&mut cx);
    assert!(mark(&mut cx).is_none());
}

#[test]
fn a_french_query_finds_a_setting_by_its_french_name() {
    let (view, mut cx) = open();
    cx.update(|_, cx| locale::choose(LanguageChoice::Fixed(Language::French), cx));
    frame(&mut cx);
    press(&mut cx, find_key());
    type_text(&mut cx, "opacite");
    press(&mut cx, "enter");
    frame(&mut cx);
    let opacity = control(&view, &mut cx, "appearance-slider", 0);
    assert_eq!(focused(&mut cx), Some(opacity));
    // Leave the thread in English for the next test.
    cx.update(|_, cx| locale::choose(LanguageChoice::Fixed(Language::English), cx));
}

#[test]
fn every_section_and_setting_of_the_index_is_marked_on_its_page() {
    let (view, mut cx) = open_with(with_audio());
    for entry in ENTRIES {
        if entry.kind() == Kind::Page {
            continue;
        }
        view.update(&mut cx, |view, cx| view.open_result(entry, cx));
        frame(&mut cx);
        frame(&mut cx);
        let name = entry.label.said(Language::English);
        assert_eq!(category(&view, &mut cx), entry.category, "{name}");
        let bounds = mark(&mut cx).unwrap_or_else(|| panic!("{name} is not marked"));
        assert!(in_view(bounds), "{name} is out of view: {bounds:?}");
    }
}

#[test]
fn clips_and_replay_find_the_saved_clips() {
    for (language, queries) in [
        (Language::English, ["clips", "replay"]),
        (Language::French, ["clips", "replay"]),
    ] {
        for query in queries {
            let found = find(query, language);
            assert!(
                found
                    .iter()
                    .any(|entry| entry.label == Text::Key(Key::ClipsSection)),
                "{query} in {language:?}"
            );
        }
    }
}

#[test]
fn the_page_follows_the_mark_while_it_grows_until_it_is_scrolled() {
    let (view, mut cx) = open_with(with_audio());
    press(&mut cx, find_key());
    type_text(&mut cx, "clips");
    press(&mut cx, "enter");
    for _ in 0..4 {
        frame(&mut cx);
    }
    assert_eq!(category(&view, &mut cx), SettingsCategory::Recording);
    let bounds = mark(&mut cx).expect("the Saved clips are marked");
    assert!(in_view(bounds), "scrolled to: {bounds:?}");

    // What is above takes more room, as when the page reads its choices.
    cx.simulate_resize(size(px(WIDTH * 0.6), px(HEIGHT)));
    for _ in 0..4 {
        frame(&mut cx);
    }
    let after = mark(&mut cx).expect("still marked");
    assert_eq!(after.origin.y, bounds.origin.y, "the page followed");

    // Scrolled by the user, the page stays where they left it.
    let up = view.update(&mut cx, |view, cx| {
        let up = view.search.scroll.offset() + point(px(0.0), px(120.0));
        view.search.scroll.set_offset(up);
        cx.notify();
        up.y
    });
    for _ in 0..3 {
        frame(&mut cx);
        view.update(&mut cx, |_, cx| cx.notify());
    }
    assert_eq!(
        view.read_with(&cx, |view, _| view.search.scroll.offset().y),
        up
    );
}

#[test]
fn a_page_result_opens_the_page_at_its_top() {
    let (view, mut cx) = open();
    press(&mut cx, find_key());
    type_text(&mut cx, "layout");
    press(&mut cx, "enter");
    frame(&mut cx);
    let scrolled = view.read_with(&cx, |view, _| view.search.scroll.offset().y);
    assert!(scrolled < px(0.0), "the Layout row is below the fold");
    // Back to the field, clear it and ask for the page by its name.
    press(&mut cx, find_key());
    press(&mut cx, "escape");
    type_text(&mut cx, "appearance");
    press(&mut cx, "enter");
    frame(&mut cx);
    let top = view.read_with(&cx, |view, _| view.search.scroll.offset().y);
    assert_eq!(top, px(0.0));
    assert!(mark(&mut cx).is_none(), "a page is not marked");
}
