//! The Stream section in a headless window, over in-memory ports: what it
//! saves, what it refuses and what an edit shows.

use std::sync::Arc;

use gpui::{px, size, Entity, EntityInputHandler, TestAppContext, VisualTestContext, Window};
use openrecord_application::in_memory::{
    InMemoryCredentialStore, InMemoryDestinationRepository, InMemoryPreferencesStore,
};
use openrecord_application::ports::destinations::{CredentialStore, DestinationRepository};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_domain::canvas::{CanvasSet, CanvasSetup};
use openrecord_domain::ids::CanvasId;
use openrecord_domain::platform::{self, PlatformId, CUSTOM};
use openrecord_domain::stream::profile::{
    AudioProfile, CanvasChoice, DestinationProfile, StreamCodec,
};
use openrecord_domain::stream::Protocol;

use super::super::form::FormModel;
use super::super::Flow;
use crate::components::TextInput;
use crate::locale::Sentence;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::{SettingsCategory, SettingsView};

struct Rig {
    cx: VisualTestContext,
    view: Entity<SettingsView>,
    destinations: Arc<InMemoryDestinationRepository>,
    preferences: Arc<InMemoryPreferencesStore>,
}

fn open() -> Rig {
    let destinations = Arc::new(InMemoryDestinationRepository::default());
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let mut app = TestAppContext::single();
    app.set_global(
        UiServices {
            destinations: Arc::clone(&destinations) as Arc<dyn DestinationRepository>,
            credentials: Arc::new(InMemoryCredentialStore::default()) as Arc<dyn CredentialStore>,
            preferences: Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
            ..UiServices::in_memory()
        }
        .with_destination_service(),
    );
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1200.0), px(900.0)), |_, cx| {
        let mut view = SettingsView::new(gpui::WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Destinations, cx);
        view
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frame(&mut cx);
    Rig {
        cx,
        view,
        destinations,
        preferences,
    }
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

fn form_open(rig: &Rig) -> bool {
    rig.view.read_with(&rig.cx, |view, _| {
        matches!(view.destinations.flow, Flow::Form(_))
    })
}

fn field(rig: &Rig, pick: impl Fn(&super::super::Form) -> Entity<TextInput>) -> Entity<TextInput> {
    rig.view
        .read_with(&rig.cx, |view, _| match &view.destinations.flow {
            Flow::Form(form) => pick(form),
            _ => panic!("the form is open"),
        })
}

fn type_into(rig: &mut Rig, input: &Entity<TextInput>, text: &str) {
    let input = input.clone();
    rig.cx.update(|window, cx| {
        input.update(cx, |input, cx| {
            let all = 0..input.text().encode_utf16().count();
            input.replace_text_in_range(Some(all), text, window, cx);
        });
    });
}

/// Open the add form for a custom RTMPS server with valid fields.
fn fill_custom(rig: &mut Rig) {
    rig.view.update(&mut rig.cx, |view, cx| {
        view.open_form(
            FormModel::add(&CUSTOM),
            "Backup",
            "rtmps://backup.example.invalid/app",
            cx,
        );
        view.set_form_protocol(Protocol::Rtmps, cx);
    });
    frame(&mut rig.cx);
}

fn stream_error(rig: &Rig) -> Option<String> {
    rig.view
        .read_with(&rig.cx, |view, _| match &view.destinations.flow {
            Flow::Form(form) => form.model.stream.error.clone(),
            _ => None,
        })
}

#[test]
fn a_new_destination_is_saved_with_the_profile_chosen_in_the_form() {
    let mut rig = open();
    fill_custom(&mut rig);
    // The canvases were read for the section.
    let canvases = rig
        .view
        .read_with(&rig.cx, |view, _| match &view.destinations.flow {
            Flow::Form(form) => form.model.stream.canvases.clone(),
            _ => None,
        });
    assert_eq!(canvases, Some(CanvasSet::standard()));
    // Every choice of the section was drawn, each one Tab stop.
    for id in [
        "stream-canvas",
        "stream-codec",
        "stream-frame-rate",
        "stream-audio-bitrate",
        "stream-audio-channels",
    ] {
        let drawn = rig
            .view
            .read_with(&rig.cx, |view, _| view.focus.existing(id, 0).is_some());
        assert!(drawn, "{id} is drawn");
    }

    rig.view.update(&mut rig.cx, |view, cx| {
        view.set_stream_choice(
            |profile| {
                profile.codec = Some(StreamCodec::Av1);
                profile.canvas = CanvasChoice::Canvas(CanvasId::from_raw(2));
                profile.frame_rate = Some(30);
                profile.audio.bitrate_kbps = 96;
            },
            cx,
        );
    });
    let kbps = field(&rig, |form| form.video_kbps.clone());
    type_into(&mut rig, &kbps, "4500");
    rig.view.update(&mut rig.cx, SettingsView::save_form);
    frame(&mut rig.cx);
    assert!(!form_open(&rig), "saved");
    let id = rig.destinations.list().unwrap()[0].id;
    assert_eq!(
        rig.destinations.profile(id).unwrap(),
        Some(DestinationProfile {
            canvas: CanvasChoice::Canvas(CanvasId::from_raw(2)),
            codec: Some(StreamCodec::Av1),
            video_kbps: Some(4500),
            frame_rate: Some(30),
            audio: AudioProfile {
                bitrate_kbps: 96,
                ..AudioProfile::default()
            },
        })
    );

    // Editing shows it again: the bitrate in its field, the choices in
    // the section.
    rig.view
        .update(&mut rig.cx, |view, cx| view.open_edit(id, cx));
    frame(&mut rig.cx);
    let kbps = field(&rig, |form| form.video_kbps.clone());
    assert_eq!(rig.cx.read(|cx| kbps.read(cx).text().to_owned()), "4500");
    let shown = rig
        .view
        .read_with(&rig.cx, |view, _| match &view.destinations.flow {
            Flow::Form(form) => form.model.stream.profile.codec,
            _ => None,
        });
    assert_eq!(shown, Some(StreamCodec::Av1));
    // Back to automatic: the profile is forgotten.
    rig.view.update(&mut rig.cx, |view, cx| {
        view.set_stream_choice(|profile| *profile = DestinationProfile::default(), cx);
    });
    type_into(&mut rig, &kbps, "");
    rig.view.update(&mut rig.cx, SettingsView::save_form);
    frame(&mut rig.cx);
    assert!(!form_open(&rig));
    assert_eq!(rig.destinations.profile(id).unwrap(), None);
}

#[test]
fn a_refused_profile_is_said_under_the_section_and_nothing_is_saved() {
    let mut rig = open();
    fill_custom(&mut rig);
    let kbps = field(&rig, |form| form.video_kbps.clone());
    type_into(&mut rig, &kbps, "12");
    rig.view.update(&mut rig.cx, SettingsView::save_form);
    frame(&mut rig.cx);
    assert!(form_open(&rig), "the form stays open");
    assert_eq!(
        stream_error(&rig).as_deref(),
        Some("The video bitrate must be from 250 to 200000 kbit/s.")
    );
    assert_eq!(rig.destinations.list().unwrap().len(), 0);

    // Fixed as the user types: the error goes.
    type_into(&mut rig, &kbps, "2500");
    frame(&mut rig.cx);
    assert_eq!(stream_error(&rig), None);
}

#[test]
fn a_canvas_turned_off_after_the_form_opened_is_refused_at_save() {
    let mut rig = open();
    fill_custom(&mut rig);
    rig.view.update(&mut rig.cx, |view, cx| {
        view.set_stream_choice(
            |profile| profile.canvas = CanvasChoice::Canvas(CanvasId::from_raw(2)),
            cx,
        );
    });
    // The Video page turns the Mobile canvas off while the form is open.
    let mut pc_only = CanvasSet::standard();
    pc_only.apply_setup(CanvasSetup::PcOnly).unwrap();
    rig.preferences.save_canvas_set(Some(&pc_only)).unwrap();
    rig.view.update(&mut rig.cx, SettingsView::save_form);
    frame(&mut rig.cx);
    assert!(form_open(&rig), "the form stays open");
    let said = rig
        .view
        .read_with(&rig.cx, |view, _| match &view.destinations.flow {
            Flow::Form(form) => form.model.save_error.as_ref().map(Sentence::said),
            _ => None,
        });
    assert_eq!(
        said.as_deref(),
        Some(
            "Could not save this destination: the canvas Mobile is turned off; turn it on in \
             Settings > Video or pick another one."
        )
    );
    assert_eq!(rig.destinations.list().unwrap().len(), 0, "nothing added");
}

#[test]
fn a_vertical_platform_shows_the_mobile_canvas_as_automatic() {
    let mut rig = open();
    let instagram = *platform::find(&PlatformId::new("instagram")).unwrap();
    rig.view.update(&mut rig.cx, |view, cx| {
        view.open_form(FormModel::add(&instagram), "", "", cx);
    });
    frame(&mut rig.cx);
    let label = rig
        .view
        .read_with(&rig.cx, |view, _| match &view.destinations.flow {
            Flow::Form(form) => form
                .model
                .stream
                .canvas_label(CanvasChoice::Automatic, &instagram),
            _ => String::new(),
        });
    assert_eq!(label, "Automatic: Mobile");
    // HEVC and AV1 are not offered to Instagram.
    let codecs = rig
        .view
        .read_with(&rig.cx, |view, _| match &view.destinations.flow {
            Flow::Form(form) => form
                .model
                .stream
                .codec_options(&instagram, form.model.protocol),
            _ => Vec::new(),
        });
    assert_eq!(codecs, [None, Some(StreamCodec::H264)]);
}
