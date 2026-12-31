//! The recordings of sources in a headless window: added, started, stopped
//! and set up through the view, over fake recorders.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{Entity, VisualTestContext};
use openrecord_application::ports::recorder::{
    RecordedFile, RecordedTracks, Recorder, RecorderError, RecorderStatus, RecordingContainer,
};
use openrecord_application::ports::source_recordings::InMemorySourceRecordings;
use openrecord_application::services::source_recordings::{CaptureRates, SourceRecordings};
use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::ids::AudioTrackId;
use openrecord_domain::source::SourceKindTag;
use openrecord_domain::source_recording::{EncoderPlace, SourceTarget};
use openrecord_domain::stream::profile::StreamCodec;

use super::model;
use super::SourceRecordingsView;
use crate::components::headless;
use crate::locale::Language;
use crate::services::UiServices;

/// A recorder that records at once.
#[derive(Default)]
struct Fake(Mutex<bool>);

impl Recorder for Fake {
    fn status(&self) -> RecorderStatus {
        if *self.0.lock().unwrap() {
            RecorderStatus::Recording {
                path: PathBuf::from("missing.mp4"),
                recorded: Duration::from_secs(65),
                note: None,
                paused: false,
            }
        } else {
            RecorderStatus::Ready {
                setup: String::new(),
                last: None,
                problem: None,
            }
        }
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        *self.0.lock().unwrap() = true;
        Ok(PathBuf::from("missing.mp4"))
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        *self.0.lock().unwrap() = false;
        Err(RecorderError::NotRecording)
    }
}

/// Services with a scene of one source named Camera.
fn services() -> (UiServices, Arc<SourceRecordings>) {
    let sources = SourceRecordings::new(
        Arc::new(InMemorySourceRecordings::default()),
        Arc::new(|_: &_| Arc::new(Fake::default()) as _),
        CaptureRates::default(),
    );
    let services = UiServices {
        source_recordings: Some(Arc::clone(&sources)),
        ..UiServices::in_memory()
    };
    let scenes = &services.scenes.service;
    let scene = scenes.add_scene(Some("Main")).unwrap();
    let kind = SourceKindTag::Color.default_kind();
    let (source, _) = scenes.add_source(scene, kind, None).unwrap();
    scenes.rename_source(source, "Camera").unwrap();
    (services, sources)
}

#[test]
fn every_source_scene_and_canvas_can_be_chosen_and_one_gone_is_said() {
    let (services, _) = services();
    let collection = services.scenes.service.snapshot();
    let canvases = CanvasSet::standard();
    let offer = model::targets(&collection, &canvases, None, Language::English);
    let labels: Vec<&str> = offer.labels.iter().map(AsRef::as_ref).collect();
    assert!(labels.contains(&"Source: Camera"), "{labels:?}");
    assert!(labels.contains(&"Scene: Main"), "{labels:?}");
    let on = canvases.enabled().count();
    let canvas = |label: &&&str| label.starts_with("Canvas: ");
    assert_eq!(labels.iter().filter(canvas).count(), on);
    let gone = SourceTarget::Source(openrecord_domain::ids::SourceId::from_raw(999));
    let offer = model::targets(&collection, &canvases, Some(gone), Language::French);
    assert_eq!((offer.values[offer.chosen], offer.chosen), (gone, 0));
}

#[test]
fn a_codec_takes_an_encoder_and_a_container_that_go_with_it() {
    let target = SourceTarget::Scene(openrecord_domain::ids::SceneId::from_raw(1));
    let id = openrecord_domain::source_recording::SourceRecordingId::from_raw(1);
    let mut recording = openrecord_application::ports::source_recordings::SourceRecording::new(
        id, "A", target, None,
    );
    recording.video.encoder = EncoderPlace::Processor;
    recording.container = RecordingContainer::WebM;
    let hevc = model::with_codec(recording, StreamCodec::Hevc);
    assert!(hevc.is_valid(), "{hevc:?}");
    assert_eq!(hevc.video.encoder, EncoderPlace::Automatic);
    let offered = model::containers(&hevc);
    assert!(!offered.values.contains(&RecordingContainer::WebM));
}

#[test]
fn tracks_are_chosen_one_by_one() {
    let (one, two) = (AudioTrackId::from_raw(1), AudioTrackId::from_raw(2));
    let tracks = model::with_track(&RecordedTracks::only([one]), two, true);
    assert_eq!(tracks, RecordedTracks::only([one, two]));
    assert_eq!(
        model::with_track(&tracks, one, false),
        RecordedTracks::only([two])
    );
}

#[test]
fn a_pattern_the_user_typed_stays_when_the_name_changes() {
    assert_eq!(
        model::pattern_after("Camera {date} {time}", "Camera", "Game"),
        "Game {date} {time}"
    );
    assert_eq!(
        model::pattern_after("mine {time}", "Camera", "Game"),
        "mine {time}"
    );
}

/// The view alone in a window.
fn open(services: UiServices) -> (VisualTestContext, Entity<SourceRecordingsView>) {
    let mut app = gpui::TestAppContext::single();
    app.update(|cx| {
        cx.set_global(crate::theme::Appearance {
            settings: crate::theme::ThemeSettings::default(),
        });
        cx.set_global(services);
    });
    let size = gpui::size(gpui::px(420.0), gpui::px(1_600.0));
    let window = app.open_window(size, |_, cx| SourceRecordingsView::new(cx));
    let view = window.root(&mut app).expect("the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    headless::frames(&mut cx, 2);
    (cx, view)
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let at = headless::centre(cx, selector);
    cx.simulate_click(at, gpui::Modifiers::default());
    headless::frames(cx, 3);
}

#[test]
fn one_is_added_started_stopped_and_removed_from_the_panel() {
    let (services, sources) = services();
    let (mut cx, view) = open(services);
    click(&mut cx, "source-recordings-add");
    // The first canvas is offered first; the camera is chosen instead.
    let camera = view.read_with(&cx, |_, cx| {
        let services = cx.global::<UiServices>();
        SourceTarget::Source(services.scenes.service.snapshot().sources()[0].id)
    });
    view.update(&mut cx, |view, cx| view.choose_target(camera, cx));
    headless::frames(&mut cx, 2);
    click(&mut cx, "source-recording-with-main");
    click(&mut cx, "source-recording-save");
    let kept = sources.recordings();
    assert_eq!(kept.len(), 1);
    assert_eq!((kept[0].name.as_str(), kept[0].target), ("Camera", camera));
    assert_eq!(kept[0].file_name.as_str(), "Camera {date} {time}");
    assert!(kept[0].with_main);

    click(&mut cx, "source-recording-toggle-1");
    assert!(sources.any_runs());
    let edits = cx.debug_bounds("source-recording-edit-1");
    assert!(edits.is_some(), "drawn, and off while it records");
    click(&mut cx, "source-recording-toggle-1");
    assert!(!sources.any_runs());
    click(&mut cx, "source-recording-remove-1");
    assert!(sources.recordings().is_empty());
}

#[test]
fn a_name_that_cannot_be_kept_leaves_the_settings_open() {
    let (services, sources) = services();
    let (mut cx, view) = open(services);
    click(&mut cx, "source-recordings-add");
    view.update(&mut cx, |view, cx| {
        let name = view.editor.as_ref().expect("open").name.clone();
        name.update(cx, |name, cx| name.set_text("  ", cx));
    });
    click(&mut cx, "source-recording-save");
    assert!(sources.recordings().is_empty());
    view.read_with(&cx, |view, _| assert!(view.editor.is_some()));
}

#[test]
fn its_shortcut_is_free_and_works_in_the_background() {
    use crate::views::production::hotkeys::{set_source_shortcuts, shortcut_table, Refusal};
    let (services, sources) = services();
    let (mut cx, _view) = open(services);
    let add = |name: &str, keys: &str| {
        sources
            .add(|id| {
                let target = SourceTarget::Scene(openrecord_domain::ids::SceneId::from_raw(1));
                let mut new =
                    openrecord_application::ports::source_recordings::SourceRecording::new(
                        id, name, target, None,
                    );
                new.shortcut = Some(keys.to_owned());
                new
            })
            .expect("added")
    };
    let camera = add("Camera", "ctrl-alt-9");
    cx.update(|_, cx| {
        set_source_shortcuts(cx);
        let table = shortcut_table(cx);
        assert_eq!(
            table.check_source(None, "ctrl-alt-9"),
            Err(Refusal::TakenBySource("Camera".to_owned()))
        );
        assert!(table.check_source(Some(camera), "ctrl-alt-9").is_ok());
        assert!(table.check_preset(0, "ctrl-alt-9").is_err());
        assert!(
            table.check_source(None, "a").is_err(),
            "it would catch typing"
        );
        let record = crate::views::production::actions::RECORD.keys;
        assert!(matches!(
            table.check_source(None, record),
            Err(Refusal::Taken(_))
        ));
    });
}
