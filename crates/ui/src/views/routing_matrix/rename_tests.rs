//! A track renamed from the matrix's header in a headless window
//! (ADR-0182): the view over an in-memory audio routing, drawn into
//! memory, nothing on screen, no audio device.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    px, size, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseUpEvent, TestAppContext, VisualTestContext, Window,
};
use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::{default_document, AudioRoutingState};

use super::RoutingMatrixView;
use crate::locale::{choose, fill, text, Key, Language, LanguageChoice, Locale};
use crate::services::{AudioServices, UiServices};
use crate::theme::{Appearance, ThemeSettings};

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

struct Rig {
    cx: VisualTestContext,
    view: Entity<RoutingMatrixView>,
    routing: Arc<AudioRoutingService>,
    repository: Arc<InMemoryAudioRoutingRepository>,
}

fn open_with(repository: Arc<InMemoryAudioRoutingRepository>) -> Rig {
    open_in(repository, Language::English)
}

fn open_in(repository: Arc<InMemoryAudioRoutingRepository>, language: Language) -> Rig {
    let routing = Arc::new(
        AudioRoutingService::open(repository.clone(), Arc::new(UnavailablePresetCodec))
            .expect("the routing opens"),
    );
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        audio: AudioServices {
            routing: Some(Arc::clone(&routing)),
            ..AudioServices::unavailable("")
        },
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    app.set_global(Locale::default().with_choice(LanguageChoice::Fixed(language)));
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| {
        RoutingMatrixView::new(cx)
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frames(&mut cx, 3);
    Rig {
        cx,
        view,
        routing,
        repository,
    }
}

fn repository() -> Arc<InMemoryAudioRoutingRepository> {
    Arc::new(InMemoryAudioRoutingRepository::with(AudioRoutingState {
        document: default_document(),
        presets: Vec::new(),
        effect_presets: Vec::new(),
    }))
}

fn open() -> Rig {
    open_with(repository())
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// Press and release `key`, then draw.
fn press(rig: &mut Rig, key: &'static str) {
    rig.cx.simulate_event(KeyDownEvent {
        keystroke: Keystroke::parse(key).expect("a keystroke"),
        is_held: false,
        prefer_character_input: false,
    });
    rig.cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse(key).expect("a keystroke"),
    });
    frames(&mut rig.cx, 2);
}

fn type_text(rig: &mut Rig, text: &str) {
    rig.cx.simulate_input(text);
    frames(&mut rig.cx, 1);
}

fn focus_grid(rig: &mut Rig) {
    let view = rig.view.clone();
    rig.cx.update(|window, cx| {
        let focus = view.read_with(cx, |view, _| view.focus.clone());
        window.focus(&focus, cx);
    });
    frames(&mut rig.cx, 1);
}

fn grid_focused(rig: &mut Rig) -> bool {
    let view = rig.view.clone();
    rig.cx.update(|window, cx| {
        view.read_with(cx, |view, _| view.focus.clone())
            .is_focused(window)
    })
}

fn renaming(rig: &Rig) -> bool {
    rig.view
        .read_with(&rig.cx, |view, _| view.rename.field.is_some())
}

fn header_name(rig: &Rig, column: usize) -> String {
    rig.view.read_with(&rig.cx, |view, _| {
        view.grid.columns[column].name.to_string()
    })
}

fn undo(rig: &mut Rig) {
    press(
        rig,
        if cfg!(target_os = "macos") {
            "cmd-z"
        } else {
            "ctrl-z"
        },
    );
}

#[gpui::test]
fn f2_renames_the_cursor_s_track_and_the_name_is_kept() {
    let mut rig = open();
    focus_grid(&mut rig);
    press(&mut rig, "right");
    press(&mut rig, "f2");
    assert!(renaming(&rig));
    assert!(rig.cx.debug_bounds("matrix-rename").is_some());
    // The grid's keys go to the field while it is open: Space, 0, + and -
    // are typed, and no crosspoint changes.
    let before = rig.routing.draft().connections.clone();
    type_text(&mut rig, "Voice + 0 - FR");
    press(&mut rig, "enter");
    assert!(!renaming(&rig));
    assert!(grid_focused(&mut rig), "the grid has the focus back");
    let draft = rig.routing.draft();
    assert_eq!(draft.tracks[1].name, "Voice + 0 - FR");
    assert_eq!(draft.connections, before);
    assert_eq!(header_name(&rig, 1), "Voice + 0 - FR");

    // One undo step from the grid.
    undo(&mut rig);
    frames(&mut rig.cx, 2);
    assert_eq!(rig.routing.draft().tracks[1].name, "Track 2");
    assert_eq!(header_name(&rig, 1), "Track 2");
    rig.routing.redo().expect("a redo");

    // Kept after a restart.
    let repository = rig.repository.clone();
    drop(rig);
    let rig = open_with(repository);
    assert_eq!(rig.routing.draft().tracks[1].name, "Voice + 0 - FR");
    assert_eq!(header_name(&rig, 1), "Voice + 0 - FR");
}

#[gpui::test]
fn a_double_click_on_a_header_opens_the_field_and_a_blank_name_is_refused() {
    let mut rig = open();
    let at = rig
        .cx
        .debug_bounds("matrix-column-0")
        .expect("the header is drawn")
        .center();
    for count in 1..=2 {
        rig.cx.simulate_event(MouseDownEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: count,
            first_mouse: false,
        });
        rig.cx.simulate_event(MouseUpEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: count,
        });
    }
    frames(&mut rig.cx, 2);
    assert!(renaming(&rig));
    type_text(&mut rig, "  ");
    press(&mut rig, "enter");
    assert!(renaming(&rig), "a blank name keeps the field open");
    let refused = rig.view.read_with(&rig.cx, |view, _| {
        view.rename
            .field
            .as_ref()
            .is_some_and(|field| field.refused)
    });
    assert!(refused);
    assert_eq!(rig.routing.draft().tracks[0].name, "Track 1");
    // Escape leaves the name as it was.
    press(&mut rig, "escape");
    assert!(!renaming(&rig));
    assert_eq!(rig.routing.draft().tracks[0].name, "Track 1");
    assert!(!rig.routing.can_undo(), "nothing was changed");
}

/// The panel in its own window stays open while Settings changes the
/// language.
#[gpui::test]
fn an_open_field_follows_a_change_of_language() {
    let mut rig = open_in(repository(), Language::English);
    focus_grid(&mut rig);
    press(&mut rig, "f2");
    for (language, title) in [
        (Language::French, "Renommer Track 1"),
        (Language::English, "Rename Track 1"),
    ] {
        rig.cx
            .update(|_, cx| choose(LanguageChoice::Fixed(language), cx));
        frames(&mut rig.cx, 3);
        rig.view.read_with(&rig.cx, |view, cx| {
            let field = view.rename.field.as_ref().expect("still open");
            assert_eq!(field.title(language), title);
            let label = fill(Key::MatrixRenameField, language, &[("name", "Track 1")]);
            assert_eq!(
                field.input.read(cx).labels(),
                [text(Key::MatrixTrackName, language), label.as_str()]
            );
        });
    }
}

#[gpui::test]
fn in_french_the_field_and_a_refused_name_are_said_in_french() {
    let mut rig = open_in(repository(), Language::French);
    focus_grid(&mut rig);
    press(&mut rig, "f2");
    let title = rig.view.read_with(&rig.cx, |view, _| {
        view.rename
            .field
            .as_ref()
            .map(|field| field.title(Language::French))
    });
    assert_eq!(title.as_deref(), Some("Renommer Track 1"));
    type_text(&mut rig, "  ");
    press(&mut rig, "enter");
    assert!(renaming(&rig), "a blank name keeps the field open");
    assert!(rig.cx.debug_bounds("matrix-rename").is_some());
    assert_eq!(
        crate::locale::text(super::rename::BAD_NAME, Language::French),
        "Nommez la piste avec 1 à 64\u{a0}caractères, sans caractère de contrôle."
    );
    press(&mut rig, "escape");
    assert!(!renaming(&rig));
}
