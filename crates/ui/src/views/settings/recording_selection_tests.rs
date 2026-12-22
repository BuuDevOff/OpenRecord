//! The Canvases and tracks section of the Recording page (ADR-0191): the
//! choice changed as plain values, then the section in GPUI's test window
//! (ADR-0040) over in-memory ports, nothing on screen, used from the
//! keyboard alone.

use std::sync::Arc;

use gpui::{
    px, size, Entity, FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext,
    VisualTestContext, WeakEntity, Window,
};
use openrecord_application::in_memory::{
    InMemoryAudioRoutingRepository, InMemoryPreferencesStore, UnavailablePresetCodec,
};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::recorder::{
    RecordedCanvases, RecordedTracks, RecordingContainer, RecordingSelection,
};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::{default_document, AudioCodecChoice, ChannelLayout};
use openrecord_domain::canvas::{CanvasSet, CanvasSetup};
use openrecord_domain::ids::AudioTrackId;

use super::selection::{
    problems as problems_in, routed_tracks, with_every_track, with_track, SelectionNotice,
    SelectionRead, CANVAS_FOCUS, EVERY_TRACK, TRACK_SWITCH,
};
use crate::locale::{Language, Locale};
use crate::services::{AudioServices, UiServices};
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::audio_codecs::opus_note;
use crate::views::settings::{SettingsCategory, SettingsView};

/// More Tab presses than the page has stops.
const MOST_STOPS: usize = 120;

fn read_of(saved: Option<RecordingSelection>, canvases: CanvasSet) -> SelectionRead {
    SelectionRead {
        saved,
        canvases,
        routing: Some(default_document()),
    }
}

/// What the section says in English of a choice it cannot record.
fn problems(
    selection: &RecordingSelection,
    read: &SelectionRead,
    container: RecordingContainer,
) -> Vec<String> {
    problems_in(selection, read, container, Language::English)
}

fn ids() -> Vec<AudioTrackId> {
    routed_tracks(&default_document())
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

#[test]
fn the_routing_lists_its_recorded_tracks_by_name() {
    let document = default_document();
    let tracks = routed_tracks(&document);
    assert_eq!(tracks.len(), document.routes.recording.len());
    assert!(tracks.iter().all(|(_, name)| !name.is_empty()));
}

#[test]
fn switching_tracks_changes_the_choice_and_keeps_the_canvases() {
    let ids = ids();
    let both = RecordingSelection {
        canvases: RecordedCanvases::Both,
        tracks: RecordedTracks::All,
    };
    // Every track off: each track chosen one by one, all of them.
    let one_by_one = with_every_track(&both, false, &ids);
    assert_eq!(one_by_one.canvases, RecordedCanvases::Both);
    assert_eq!(one_by_one.tracks, RecordedTracks::only(ids.iter().copied()));
    // One track out, then back in.
    let without = with_track(&one_by_one, ids[1], false, &ids);
    assert!(!without.tracks.keeps(ids[1]));
    assert!(without.tracks.keeps(ids[0]));
    assert_eq!(with_track(&without, ids[1], true, &ids), one_by_one);
    // A track no longer routed leaves the choice at the next change.
    let stale = RecordingSelection {
        canvases: RecordedCanvases::Pc,
        tracks: RecordedTracks::only([ids[0], AudioTrackId::from_raw(9_999)]),
    };
    assert_eq!(
        with_track(&stale, ids[1], true, &ids).tracks,
        RecordedTracks::only([ids[0], ids[1]])
    );
    // Every track on again.
    assert_eq!(
        with_every_track(&without, true, &ids).tracks,
        RecordedTracks::All
    );
}

#[test]
fn the_section_says_what_opus_tracks_mean_for_the_file() {
    let mut document = default_document();
    let all = RecordedTracks::All;
    assert_eq!(opus_note(&document, &all, Language::English), None);
    for index in [0, 2] {
        let route = &mut document.routes.recording[index];
        route.encoding = route
            .encoding
            .with_codec(AudioCodecChoice::Opus, ChannelLayout::Stereo);
    }
    let said = opus_note(&document, &all, Language::English).expect("a note");
    assert!(
        said.starts_with("Recorded in Opus: Track 1, Track 3. "),
        "{said}"
    );
    assert!(said.contains("MOV does not"), "{said}");
    let french = opus_note(&document, &all, Language::French).expect("a note");
    assert!(french.contains("Track 1, Track 3"), "{french}");
    assert!(french.contains("pas MOV"), "{french}");
    // Only of the tracks the recording keeps.
    let second = RecordedTracks::only([document.routes.recording[1].track]);
    assert_eq!(opus_note(&document, &second, Language::English), None);
}

#[test]
fn the_section_says_when_the_choice_cannot_be_recorded() {
    let standard = read_of(None, CanvasSet::standard());
    let default = RecordingSelection::default();
    assert_eq!(
        problems(&default, &standard, RecordingContainer::FragmentedMp4),
        Vec::<String>::new()
    );

    // WebM refuses the AAC tracks, but not a choice of no track.
    let webm = problems(&default, &standard, RecordingContainer::WebM);
    assert_eq!(webm.len(), 1);
    assert!(
        webm[0].starts_with("WebM does not take AAC sound"),
        "{webm:?}"
    );
    let silent = RecordingSelection {
        canvases: RecordedCanvases::Pc,
        tracks: RecordedTracks::only([]),
    };
    assert_eq!(
        problems(&silent, &standard, RecordingContainer::WebM),
        Vec::<String>::new()
    );

    // Both with the Mobile canvas off on the Video page.
    let mut pc_only = CanvasSet::standard();
    pc_only.apply_setup(CanvasSetup::PcOnly).unwrap();
    let both = RecordingSelection {
        canvases: RecordedCanvases::Both,
        tracks: RecordedTracks::All,
    };
    let said = problems(&both, &read_of(None, pc_only), RecordingContainer::WebM);
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].starts_with("No Mobile canvas is on"), "{said:?}");
    for sentence in &said {
        assert!(sentence.starts_with(char::is_uppercase), "{sentence}");
        assert!(sentence.ends_with('.'), "{sentence}");
    }

    // No routing: the tracks are not checked.
    let no_routing = SelectionRead {
        routing: None,
        ..standard
    };
    assert_eq!(
        problems(&default, &no_routing, RecordingContainer::WebM),
        Vec::<String>::new()
    );
}

#[test]
fn a_refused_codec_is_said_in_french_with_the_formats_that_take_it() {
    let said = |codec: AudioCodecChoice, container| {
        let mut document = default_document();
        let route = &mut document.routes.recording[0];
        route.encoding = route.encoding.with_codec(codec, ChannelLayout::Stereo);
        let read = SelectionRead {
            routing: Some(document),
            ..read_of(None, CanvasSet::standard())
        };
        problems_in(
            &RecordingSelection::default(),
            &read,
            container,
            Language::French,
        )
    };
    for (codec, container, sentence) in [
        (
            AudioCodecChoice::AacLc,
            RecordingContainer::WebM,
            "WebM n’accepte pas le son AAC\u{a0}: choisissez MP4 ou MKV, un autre codec dans \
             Paramètres > Audio, ou aucune piste.",
        ),
        (
            AudioCodecChoice::Opus,
            RecordingContainer::Mov,
            "MOV n’accepte pas le son Opus\u{a0}: choisissez MP4, MKV ou WebM, un autre codec \
             dans Paramètres > Audio, ou aucune piste.",
        ),
        (
            AudioCodecChoice::Flac24,
            RecordingContainer::FragmentedMp4,
            "MP4 n’accepte pas le son FLAC\u{a0}: choisissez MKV, un autre codec dans \
             Paramètres > Audio, ou aucune piste.",
        ),
    ] {
        assert_eq!(said(codec, container), [sentence]);
    }
}

#[test]
fn a_notice_says_what_happened() {
    use crate::locale::Language;

    assert_eq!(
        SelectionNotice::Saved.text(Language::English),
        "Saved. The next recording records it."
    );
    assert_eq!(
        SelectionNotice::NotSaved("the disk is full".into()).text(Language::English),
        "Could not save what recordings record: the disk is full."
    );
    assert_eq!(
        SelectionNotice::NotSaved("le disque est plein".into()).text(Language::French),
        "Impossible d’enregistrer ce que les enregistrements enregistrent\u{a0}: le disque \
         est plein."
    );
}

/// Let the background executor run, draw a frame, and let what the frame
/// started run too.
fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// The Settings tab on its Recording page, over `preferences` and the
/// default routing.
fn open(preferences: Arc<dyn PreferencesStore>) -> (VisualTestContext, Entity<SettingsView>) {
    open_in(preferences, "en-US")
}

/// The Settings tab on its Recording page, over `preferences` and the
/// default routing, on a system whose language is `system`.
fn open_in(
    preferences: Arc<dyn PreferencesStore>,
    system: &str,
) -> (VisualTestContext, Entity<SettingsView>) {
    let repository = Arc::new(InMemoryAudioRoutingRepository::default());
    let routing = Arc::new(
        AudioRoutingService::open(repository, Arc::new(UnavailablePresetCodec))
            .expect("the routing opens"),
    );
    let mut app = TestAppContext::single();
    let services = UiServices::in_memory();
    app.set_global(UiServices {
        preferences,
        audio: AudioServices {
            routing: Some(routing),
            ..services.audio.clone()
        },
        ..services
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    app.set_global(Locale::from_system_tags([system]));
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

#[test]
fn the_section_opens_with_the_saved_choice() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let mobile = RecordingSelection {
        canvases: RecordedCanvases::Mobile,
        tracks: RecordedTracks::only([]),
    };
    preferences.save_recording_selection(Some(&mobile)).unwrap();
    let (cx, view) = open(preferences);
    let read = view
        .read_with(&cx, |view, _| view.recording.selection.read().cloned())
        .expect("read");
    assert_eq!(read.selection(), mobile);
    assert!(read.routing.is_some());
    // Tracks chosen one by one: a switch per track is drawn.
    let _ = control(&view, &cx, TRACK_SWITCH, 0);
}

#[test]
fn a_canvas_turned_on_or_off_elsewhere_is_seen_when_the_page_comes_back() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let both = RecordingSelection {
        canvases: RecordedCanvases::Both,
        tracks: RecordedTracks::All,
    };
    preferences.save_recording_selection(Some(&both)).unwrap();
    let mut pc_only = CanvasSet::standard();
    pc_only.apply_setup(CanvasSetup::PcOnly).unwrap();
    preferences.save_canvas_set(Some(&pc_only)).unwrap();
    let (mut cx, view) = open(Arc::clone(&preferences) as Arc<dyn PreferencesStore>);
    let shown = |cx: &VisualTestContext| {
        let read = view
            .read_with(cx, |view, _| view.recording.selection.read().cloned())
            .expect("read");
        problems(&read.selection(), &read, RecordingContainer::FragmentedMp4).len()
    };
    assert_eq!(shown(&cx), 1, "no Mobile canvas is on");

    // Turned on from the Video page.
    let go = |cx: &mut VisualTestContext, category| {
        view.update(cx, |view, cx| view.select(category, cx));
        frame(cx);
    };
    go(&mut cx, SettingsCategory::Video);
    preferences.save_canvas_set(None).unwrap();
    go(&mut cx, SettingsCategory::Recording);
    assert_eq!(shown(&cx), 0, "both canvases are on");

    // Turned off while the Settings tab is hidden on this page.
    view.update(&mut cx, SettingsView::leave);
    preferences.save_canvas_set(Some(&pc_only)).unwrap();
    cx.update(|window, _| window.refresh());
    frame(&mut cx);
    assert_eq!(shown(&cx), 1, "the Mobile canvas is off again");
}

#[test]
fn the_canvas_and_the_tracks_are_chosen_from_the_keyboard() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(Arc::clone(&preferences) as Arc<dyn PreferencesStore>);
    let ids = ids();

    // Both, with the arrow keys on the canvas choice.
    let canvases = control(&view, &cx, CANVAS_FOCUS, 0);
    tab_to(&mut cx, &canvases, "the canvas choice");
    press(&mut cx, "end");
    assert_eq!(
        preferences.recording_selection().unwrap(),
        Some(RecordingSelection {
            canvases: RecordedCanvases::Both,
            tracks: RecordedTracks::All,
        })
    );
    assert_eq!(
        view.read_with(&cx, |view, _| view.recording.selection.notice().cloned()),
        Some(SelectionNotice::Saved)
    );

    // Every track off: the tracks are chosen one by one, all of them.
    let every = control(&view, &cx, EVERY_TRACK, 0);
    tab_to(&mut cx, &every, "Every track");
    press(&mut cx, "space");
    assert_eq!(
        preferences
            .recording_selection()
            .unwrap()
            .map(|selection| selection.tracks),
        Some(RecordedTracks::only(ids.iter().copied()))
    );

    // The second track out.
    let second = control(&view, &cx, TRACK_SWITCH, 1);
    tab_to(&mut cx, &second, "the second track");
    press(&mut cx, "space");
    let tracks = preferences
        .recording_selection()
        .unwrap()
        .map(|selection| selection.tracks)
        .expect("saved");
    assert!(!tracks.keeps(ids[1]));
    assert!(tracks.keeps(ids[0]));

    // Back to PC and every track: nothing chosen is kept.
    let every = control(&view, &cx, EVERY_TRACK, 0);
    tab_to(&mut cx, &every, "Every track");
    press(&mut cx, "space");
    let canvases = control(&view, &cx, CANVAS_FOCUS, 0);
    tab_to(&mut cx, &canvases, "the canvas choice");
    press(&mut cx, "home");
    assert_eq!(preferences.recording_selection().unwrap(), None);
}

#[test]
fn the_section_names_its_controls_in_the_language_of_the_interface() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, _view) = open_in(preferences, "fr-FR");
    cx.simulate_accessibility_activation();
    cx.update(|window, _| window.refresh());
    frame(&mut cx);
    let tree = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a screen reader is attached");
    for name in ["Canevas", "Toutes les pistes"] {
        assert!(
            tree.contains(&format!("\"label\": \"{name}\"")),
            "{name} is not named: {tree}"
        );
    }
    assert!(!tree.contains("\"label\": \"Every track\""), "{tree}");
}
