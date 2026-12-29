//! The composition root's wiring, checked over in-memory stores and
//! temporary folders: nothing here opens a window, a device or the
//! user's config directory.

use openrecord_application::ports::system_contrast::SystemContrast;
use openrecord_application::ports::system_languages::SystemLanguages;
use openrecord_application::ports::system_motion::SystemMotion;

use super::*;

#[test]
fn the_interface_follows_the_languages_the_system_prefers() {
    let services = with_system_languages(UiServices::in_memory());
    let wired = services.system_languages.preferred();
    assert_eq!(wired, SystemDisplayLanguages.preferred());
    // Windows always names at least its own display language; the
    // in-memory services name none.
    if cfg!(windows) {
        assert!(!wired.is_empty(), "no language was read from the system");
    }
    let none: Vec<String> = Vec::new();
    assert_eq!(UiServices::in_memory().system_languages.preferred(), none);
}

#[test]
fn the_palette_follows_the_high_contrast_setting_of_the_system() {
    let services = with_system_contrast(UiServices::in_memory());
    // What the machine running the test has set is not known: the wired
    // port answers what the system adapter reads.
    assert_eq!(
        services.system_contrast.high_contrast(),
        SystemHighContrast.high_contrast()
    );
    // Nothing else is replaced.
    assert_eq!(services.persistence, Persistence::Memory);
    // The in-memory services answer the standard palette whatever the
    // system says.
    assert!(!UiServices::in_memory().system_contrast.high_contrast());
}

#[test]
fn the_motion_follows_the_animation_setting_of_the_system() {
    let services = with_system_motion(UiServices::in_memory());
    // What the machine running the test has set is not known: the wired
    // port answers what the system adapter reads, which Windows always
    // can.
    let wired = services.system_motion.reduces_motion();
    assert_eq!(wired, SystemAnimations.reduces_motion());
    if cfg!(windows) {
        assert!(wired.is_some(), "the animation setting was not read");
    }
    // The in-memory services cannot tell, so motion stays full.
    assert_eq!(UiServices::in_memory().system_motion.reduces_motion(), None);
}

/// Settings > Advanced reports what this computer can do (ADR-0167).
/// Building the service probes nothing: no driver is loaded here.
#[test]
fn the_advanced_page_reports_the_capabilities_of_this_computer() {
    assert!(UiServices::in_memory().capabilities.is_none());
    let services = with_capabilities(UiServices::in_memory());
    assert!(services.capabilities.is_some());
    assert_eq!(services.persistence, Persistence::Memory);
}

/// The source menu lists cameras and capture cards through the system's own
/// interface (ADR-0164). Only the backend is asked here: no device is
/// listed or opened.
#[test]
fn the_source_menu_lists_video_devices_through_the_backend_of_the_system() {
    assert_eq!(UiServices::in_memory().video_devices.backend_id(), "none");
    let services = with_video_devices(UiServices::in_memory());
    assert_eq!(
        services.video_devices.backend_id(),
        preview_media::devices::BACKEND
    );
}

/// The preview's capture comes from the port that falls back to DXGI
/// Desktop Duplication (ADR-0140). Building it and listing its sources
/// opens no capture.
#[cfg(windows)]
#[test]
fn the_preview_captures_through_the_port_with_the_duplication_fallback() {
    use openrecord_application::ports::capture::VideoSourceKind;
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let (port, unavailable) = display_capture(&clock);
    assert_eq!(unavailable, "");
    let port = port.expect("a capture port on Windows");
    let listed = futures::executor::block_on(port.enumerate()).expect("the sources are listed");
    // Whichever backend answers, its displays carry the ids of WGC, so a
    // scene's display source opens on either.
    for display in listed
        .iter()
        .filter(|source| source.kind == VideoSourceKind::Display)
    {
        assert!(
            display.id.as_str().starts_with("windows.display:"),
            "{}",
            display.id.as_str()
        );
    }
}

/// The region picker places the displays through the capture ports
/// (ADR-0196) instead of saying it cannot. Placing them lists the
/// displays; no picture is taken, so no capture is opened.
#[test]
fn the_region_picker_places_the_displays_through_the_capture_ports() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let unwired = UiServices::in_memory().display_pictures.arrangement();
    assert!(unwired.is_err(), "{unwired:?}");
    let services = with_display_pictures(UiServices::in_memory(), &clock);
    let placed = services.display_pictures.arrangement();
    if cfg!(windows) {
        let placed = placed.expect("the displays are placed");
        assert!(
            placed.iter().filter(|display| display.primary).count() <= 1,
            "at most one primary display"
        );
    } else {
        // A machine with no desktop session places nothing, but the ports
        // are asked and say why.
        assert_ne!(placed, unwired, "the capture ports are wired");
    }
}

/// The source statuses ask the system whether a window hides itself from
/// capture (ADR-0197). A source that names no window is visible whatever
/// the probe; no window is created here.
#[test]
fn window_sources_are_checked_for_content_protection() {
    use openrecord_application::ports::source_status::CaptureProtection;
    let services = with_content_protection(UiServices::in_memory());
    for key in ["windows.display:primary", "windows.window:0:0", "not a key"] {
        assert_eq!(
            services.content_protection.window_protection(key),
            CaptureProtection::Visible,
            "{key}"
        );
    }
}

/// The media the app gives its previews, with a Reconnect hub of their
/// own: nothing is opened until a preview shows such a source.
fn media() -> preview_media::PreviewMedia {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    preview_media::PreviewMedia::new(&clock, Arc::new(SourceReconnects::new()))
}

/// A folder under the system's temporary directory, removed on drop.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("openrecord-desktop-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The files in `dir`, sorted.
fn file_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn the_scenes_of_an_older_scenes_json_open_as_a_collection_of_the_library() {
    let scratch = Scratch::new("scene-library-adopt");
    let older = SceneService::in_memory();
    older.add_scene(Some("Intro")).unwrap();
    older.add_scene(Some("Gameplay")).unwrap();
    let legacy = scratch.0.join(SCENES_FILE);
    JsonSceneFiles::new()
        .write_file(&legacy, &older.document())
        .unwrap();
    let before = std::fs::read(&legacy).unwrap();

    let services = with_scene_library(UiServices::in_memory(), &scratch.0);
    assert_eq!(services.scenes.persistence, ScenePersistence::Saved);
    let collections = services
        .scenes
        .library()
        .expect("the collection menu edits the wired service");
    let names: Vec<String> = services
        .scenes
        .service
        .snapshot()
        .scenes()
        .iter()
        .map(|scene| scene.name.clone())
        .collect();
    assert_eq!(names, ["Intro", "Gameplay"]);
    assert_eq!(collections.list().unwrap().len(), 1);
    // The older file is copied, never changed.
    assert_eq!(std::fs::read(&legacy).unwrap(), before);
    assert_ne!(file_names(&scratch.0.join(SCENE_COLLECTIONS_DIR)).len(), 0);

    // An edit is saved into the open collection, not into scenes.json.
    services.scenes.service.add_scene(Some("Outro")).unwrap();
    services.scenes.service.flush().unwrap();
    assert_eq!(std::fs::read(&legacy).unwrap(), before);
    drop(services);
    let again = with_scene_library(UiServices::in_memory(), &scratch.0);
    assert_eq!(again.scenes.service.snapshot().scenes().len(), 3);
    assert_eq!(again.scenes.library().unwrap().list().unwrap().len(), 1);
}

#[test]
fn without_any_collection_an_empty_one_is_made_and_saved() {
    let scratch = Scratch::new("scene-library-empty");
    let services = with_scene_library(UiServices::in_memory(), &scratch.0);
    assert_eq!(services.scenes.persistence, ScenePersistence::Saved);
    assert!(services.scenes.library().is_some());
    assert_eq!(services.scenes.service.snapshot().scenes().len(), 0);
    assert!(!scratch.0.join(SCENES_FILE).exists());
    assert_ne!(file_names(&scratch.0.join(SCENE_COLLECTIONS_DIR)).len(), 0);
}

#[test]
fn a_library_already_open_keeps_the_scenes_in_memory() {
    let scratch = Scratch::new("scene-library-busy");
    let first = with_scene_library(UiServices::in_memory(), &scratch.0);
    assert_eq!(first.scenes.persistence, ScenePersistence::Saved);
    let second = with_scene_library(UiServices::in_memory(), &scratch.0);
    assert_eq!(second.scenes.persistence, ScenePersistence::Memory);
    assert!(second.scenes.library().is_none());
}

/// Wait up to 30 seconds for `done`.
fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(std::time::Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_preview_draws_text_sources_with_the_system_fonts() {
    use openrecord_application::ports::program::{PreviewStatus, ProgramPreview};
    use openrecord_domain::source::{SourceKind, SourceKindTag};

    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let kind = match SourceKindTag::Text.default_kind() {
        SourceKind::Text {
            rgba,
            align,
            outline,
            ..
        } => SourceKind::Text {
            text: "Hello".to_owned(),
            size_px: 40,
            rgba,
            align,
            outline,
        },
        other => panic!("not a text source: {other:?}"),
    };
    let (source, _) = scenes.add_source(scene, kind, None).unwrap();
    // The CPU renderer: no GPU and no capture in this test.
    let preview = program_preview(
        Arc::clone(&scenes),
        PreviewPorts {
            capture: None,
            capture_unavailable: "No capture in this test.".to_owned(),
            images: Arc::new(ImageFileLoader::new()),
            renderer: Arc::new(openrecord_compositor::CpuPreviewRenderer::new()),
        },
        &media(),
    );
    preview.start(192, 108);
    wait_for("the text drawn", || {
        preview.source_sizes().contains_key(&source)
    });
    let size = preview.source_sizes()[&source];
    assert!(size.width > 0 && size.height > 0, "{size:?}");
    match preview.status() {
        PreviewStatus::Running { not_drawn, .. } => assert!(
            not_drawn.iter().all(|missing| missing.source != source),
            "{not_drawn:?}"
        ),
        other => panic!("the preview is not running: {other:?}"),
    }
    preview.stop();
}

/// A launcher whose recordings write nothing; it keeps the path and the
/// choice of each start.
#[derive(Default)]
struct PathOnly {
    launched: std::sync::Mutex<Vec<std::path::PathBuf>>,
    chosen: std::sync::Mutex<Vec<openrecord_application::ports::recorder::RecordingChoice>>,
}

/// A recording of [`PathOnly`].
struct NothingWritten(std::path::PathBuf);

impl openrecord_application::ports::recorder::LaunchedRecording for NothingWritten {
    fn recorded(&self) -> Duration {
        Duration::ZERO
    }

    fn stop(
        self: Box<Self>,
    ) -> Result<openrecord_application::ports::recorder::RecordedFile, String> {
        Ok(openrecord_application::ports::recorder::RecordedFile {
            path: self.0,
            recorded: Duration::ZERO,
            bytes: 0,
            frames: 0,
            dropped: 0,
            complete: true,
        })
    }
}

impl RecordingLauncher for PathOnly {
    fn setup(&self) -> Result<String, String> {
        Ok("Nothing written".to_owned())
    }

    fn launch(
        &self,
        path: &Path,
    ) -> Result<
        Box<dyn openrecord_application::ports::recorder::LaunchedRecording>,
        openrecord_application::ports::recorder::LaunchError,
    > {
        self.launched.lock().unwrap().push(path.to_owned());
        Ok(Box::new(NothingWritten(path.to_owned())))
    }

    /// Records any choice, so that a test sees what reached it.
    fn launch_selected(
        &self,
        path: &Path,
        _container: openrecord_application::ports::recorder::RecordingContainer,
        _split: Option<openrecord_application::ports::recorder::SplitRequest>,
        choice: &openrecord_application::ports::recorder::RecordingChoice,
    ) -> Result<
        Box<dyn openrecord_application::ports::recorder::LaunchedRecording>,
        openrecord_application::ports::recorder::LaunchError,
    > {
        self.chosen.lock().unwrap().push(choice.clone());
        self.launch(path)
    }
}

/// Scenes with one on air: Record needs one (ADR-0411).
pub(crate) fn a_scene() -> Arc<SceneService> {
    let scenes = SceneService::in_memory();
    scenes.add_scene(None).unwrap();
    Arc::new(scenes)
}

/// The recordings folder `dir`, with the preferences it reads.
fn recordings_in(dir: &Path) -> (Arc<dyn PreferencesStore>, Arc<RecordingsFolderService>) {
    let preferences: Arc<dyn PreferencesStore> =
        Arc::new(openrecord_application::in_memory::InMemoryPreferencesStore::default());
    let folder = Arc::new(RecordingsFolderService::new(
        Arc::clone(&preferences),
        Arc::new(openrecord_storage::FsFolderCheck),
        Some(dir.to_owned()),
        openrecord_platform::clock::local_time,
    ));
    (preferences, folder)
}

/// The transport bar reads the free space of the Record control's space
/// watch (ADR-0162).
#[test]
fn the_record_control_hands_its_free_space_to_the_transport_bar() {
    let scratch = Scratch::new("record-meters");
    let (preferences, recordings) = recordings_in(&scratch.0);
    let RecordControl {
        recorder, meters, ..
    } = record_control(
        |_| Arc::new(PathOnly::default()),
        &preferences,
        &recordings,
        &Arc::new(recovery::OutputsInUse::default()),
        a_scene(),
        notices::stop_notices(&Arc::default()),
    );
    let meters = meters.expect("the space watch gives the output meters");
    assert_eq!(meters.sample().free_space, None, "nothing is recorded yet");
    recorder.start().expect("the recording starts");
    let space = meters
        .sample()
        .free_space
        .expect("the free space is known while the recording is watched");
    assert!(space.total >= space.available, "{space:?}");
    recorder.stop().expect("the recording stops");
    assert_eq!(meters.sample().free_space, None, "the watch ended");
}

/// The R'G'B' of the middle pixel of the preview's newest frame.
fn middle_pixel(
    preview: &dyn openrecord_application::ports::program::ProgramPreview,
) -> Option<[u8; 3]> {
    let frame = preview.latest()?;
    let at = ((frame.height / 2 * frame.width + frame.width / 2) * 4) as usize;
    Some([frame.bgra[at + 2], frame.bgra[at + 1], frame.bgra[at]])
}

/// Whether the middle pixel of the preview's newest frame is `rgb`, to
/// within one step of rounding.
fn middle_is(
    preview: &dyn openrecord_application::ports::program::ProgramPreview,
    rgb: [u8; 3],
) -> bool {
    middle_pixel(preview).is_some_and(|got| got.iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= 1))
}

#[test]
fn the_preview_passes_each_layer_through_its_filters() {
    use openrecord_application::ports::program::ProgramPreview;
    use openrecord_domain::canvas::Size;
    use openrecord_domain::scene::{ChromaKey, SourceFilter};
    use openrecord_domain::source::SourceKind;

    let color = |[r, g, b]: [u8; 3]| SourceKind::Color {
        rgba: u32::from_be_bytes([r, g, b, 0xFF]),
        size: Size::new(1920, 1080),
    };
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    scenes
        .add_source(scene, color([200, 100, 50]), None)
        .unwrap();
    let (_, top) = scenes.add_source(scene, color([0, 255, 0]), None).unwrap();
    // The CPU renderer: no GPU and no capture in this test.
    let preview = program_preview(
        Arc::clone(&scenes),
        PreviewPorts {
            capture: None,
            capture_unavailable: "No capture in this test.".to_owned(),
            images: Arc::new(ImageFileLoader::new()),
            renderer: Arc::new(openrecord_compositor::CpuPreviewRenderer::new()),
        },
        &media(),
    );
    preview.start(192, 108);
    wait_for("the top layer drawn", || middle_is(&preview, [0, 255, 0]));
    // A key on the top layer's own colour takes it out: the layer under it
    // shows.
    scenes
        .add_item_filter(
            scene,
            top,
            SourceFilter::ChromaKey(ChromaKey {
                key: [0, 255, 0],
                similarity: 0.2,
                smoothness: 0.0,
                spill: 0.0,
            }),
        )
        .unwrap();
    wait_for("the top layer keyed out", || {
        middle_is(&preview, [200, 100, 50])
    });
    preview.stop();
}

/// A file name pattern's `{scene}` is the scene on air at the start: the
/// active scene of the scene service the Production tab edits.
#[test]
fn the_record_control_names_files_after_the_scene_on_air() {
    use openrecord_domain::naming::FileNameTemplate;

    let scratch = Scratch::new("record-scene-name");
    let (preferences, recordings) = recordings_in(&scratch.0);
    preferences
        .save_file_name_template(Some(&FileNameTemplate::parse("{scene} take").unwrap()))
        .unwrap();
    let scenes = Arc::new(SceneService::in_memory());
    scenes.add_scene(Some("Intro")).unwrap();
    let gameplay = scenes.add_scene(Some("Gameplay")).unwrap();
    scenes.set_active(gameplay).unwrap();
    let launcher = Arc::new(PathOnly::default());
    let control = record_control(
        |_| Arc::clone(&launcher) as _,
        &preferences,
        &recordings,
        &Arc::new(recovery::OutputsInUse::default()),
        Arc::clone(&scenes) as _,
        notices::stop_notices(&Arc::default()),
    );
    let path = control.recorder.start().expect("the recording starts");
    assert_eq!(
        path.file_name().unwrap().to_string_lossy(),
        "Gameplay take.mp4"
    );
    assert_eq!(launcher.launched.lock().unwrap().as_slice(), [path]);
    control.recorder.stop().expect("the recording stops");
}

/// The tracks chosen on the Recording page reach the launcher through
/// the automatic remux and the recovery tracking (ADR-0191), which
/// would otherwise refuse any choice but every track.
#[test]
fn the_record_control_hands_the_chosen_tracks_to_the_launcher() {
    use openrecord_application::ports::recorder::{
        RecordedCanvases, RecordedTracks, RecordingSelection,
    };
    use openrecord_application::ports::startup_recovery::ActiveOutputs;
    use openrecord_domain::canvas::CanvasMode;
    use openrecord_domain::ids::AudioTrackId;

    let scratch = Scratch::new("record-chosen-tracks");
    let (preferences, recordings) = recordings_in(&scratch.0);
    let tracks = RecordedTracks::only([AudioTrackId::from_raw(2)]);
    preferences
        .save_recording_selection(Some(&RecordingSelection {
            canvases: RecordedCanvases::Pc,
            tracks: tracks.clone(),
        }))
        .unwrap();
    let launcher = Arc::new(PathOnly::default());
    let outputs = Arc::new(recovery::OutputsInUse::default());
    let control = record_control(
        |_| Arc::clone(&launcher) as _,
        &preferences,
        &recordings,
        &outputs,
        a_scene(),
        notices::stop_notices(&Arc::default()),
    );
    let path = control.recorder.start().expect("the recording starts");
    let chosen = launcher.chosen.lock().unwrap().clone();
    assert_eq!(chosen.len(), 1);
    assert_eq!(chosen[0].tracks, tracks);
    assert!(chosen[0]
        .canvas
        .as_ref()
        .is_some_and(|canvas| canvas.mode == CanvasMode::Pc));
    // The file is listed while it is written.
    assert_eq!(outputs.in_progress().files, [path]);
    control.recorder.stop().expect("the recording stops");
    assert_eq!(
        outputs.in_progress().files,
        Vec::<std::path::PathBuf>::new()
    );
}

/// The studio row and its Program view share one studio over the scene
/// service the Production tab edits (ADR-0194): in studio mode the
/// Program view keeps drawing the Program while another scene is picked
/// for the Preview, and draws that scene once it is sent on air.
#[test]
fn the_program_view_draws_the_program_of_the_shared_studio() {
    use openrecord_domain::canvas::Size;
    use openrecord_domain::source::SourceKind;
    use openrecord_domain::studio::CanvasTarget;

    let scenes = Arc::new(SceneService::in_memory());
    let add = |name: &str, [r, g, b]: [u8; 3]| {
        let scene = scenes.add_scene(Some(name)).unwrap();
        let color = SourceKind::Color {
            rgba: u32::from_be_bytes([r, g, b, 0xFF]),
            size: Size::new(1920, 1080),
        };
        scenes.add_source(scene, color, None).unwrap();
        scene
    };
    let red = add("Red", [255, 0, 0]);
    let blue = add("Blue", [0, 0, 255]);
    scenes.set_active(red).unwrap();
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::clone(&scenes);
    // The CPU renderer: no GPU and no capture in this test.
    let services = with_studio(
        services,
        PreviewPorts {
            capture: None,
            capture_unavailable: "No capture in this test.".to_owned(),
            images: Arc::new(ImageFileLoader::new()),
            renderer: Arc::new(openrecord_compositor::CpuPreviewRenderer::new()),
        },
        Arc::new(SystemMediaClock::new()),
        &media(),
    );
    let studio = Arc::clone(
        services
            .studio
            .shared(&services.scenes.service)
            .expect("the studio row drives the shared studio"),
    );
    assert!(services.studio.stingers.is_some());
    let program = Arc::clone(&services.studio.program);
    program.start(192, 108);
    wait_for("the Program drawn", || {
        middle_is(program.as_ref(), [255, 0, 0])
    });

    studio.enter();
    studio.pick_scene(CanvasTarget::Both, blue).unwrap();
    assert_eq!(studio.program(StudioCanvas::Pc), Some(red));
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        middle_is(program.as_ref(), [255, 0, 0]),
        "the Program view shows the Preview: {:?}",
        middle_pixel(program.as_ref())
    );
    studio.transition(CanvasTarget::Both).unwrap();
    wait_for("the new Program drawn", || {
        middle_is(program.as_ref(), [0, 0, 255])
    });
    program.stop();
}

/// Record and Go Live compose the Program of the studio the studio row
/// drives (TASK.md 5.7b): out of studio mode each scene picked goes on
/// air; in studio mode a pick goes to the Preview and the Program moves
/// on Transition only. Without a shared studio there is nothing to follow.
#[test]
fn the_program_follows_the_studio_the_studio_row_drives() {
    use openrecord_domain::studio::CanvasTarget;

    assert!(followed_program(&UiServices::in_memory()).is_none());
    let scenes = Arc::new(SceneService::in_memory());
    let first = scenes.add_scene(Some("First")).unwrap();
    let second = scenes.add_scene(Some("Second")).unwrap();
    scenes.set_active(first).unwrap();
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::clone(&scenes);
    let services = with_studio(
        services,
        PreviewPorts {
            capture: None,
            capture_unavailable: "No capture in this test.".to_owned(),
            images: Arc::new(ImageFileLoader::new()),
            renderer: Arc::new(openrecord_compositor::CpuPreviewRenderer::new()),
        },
        Arc::new(SystemMediaClock::new()),
        &media(),
    );
    let studio = Arc::clone(services.studio.service.as_ref().unwrap());
    let followed = followed_program(&services).expect("the program follows the studio");
    assert_eq!(followed.canvas(), StudioCanvas::Pc);
    assert_eq!(followed.scene(), Some(first));

    // What the studio row does when a scene is picked in Production.
    studio.pick_scene(CanvasTarget::Both, second).unwrap();
    assert_eq!(followed.scene(), Some(second), "on air out of studio mode");
    studio.enter();
    studio.pick_scene(CanvasTarget::Both, first).unwrap();
    assert_eq!(
        followed.scene(),
        Some(second),
        "a Preview pick stays off air"
    );
    studio.transition(CanvasTarget::Both).unwrap();
    assert_eq!(followed.scene(), Some(first), "sent on air");
}

#[test]
fn the_upload_settings_are_kept_beside_the_saved_destinations() {
    let scratch = Scratch::new("upload-settings");
    let services = UiServices::in_memory();
    let upload = upload_service(&services, Some(&scratch.0));
    assert_eq!(upload.settings().unwrap().upload_kbps, None);
    upload.set_upload(Some(20_000)).unwrap();
    assert_eq!(file_names(&scratch.0), [UPLOAD_SETTINGS_FILE]);
    // The next run reads them back.
    let reopened = upload_service(&services, Some(&scratch.0));
    assert_eq!(reopened.settings().unwrap().upload_kbps, Some(20_000));
}

#[test]
fn without_a_saved_list_or_with_an_unreadable_file_the_upload_settings_start_empty() {
    let services = UiServices::in_memory();
    let in_memory = upload_service(&services, None);
    in_memory.set_upload(Some(8_000)).unwrap();
    assert_eq!(in_memory.settings().unwrap().upload_kbps, Some(8_000));
    assert_eq!(
        upload_service(&services, None)
            .settings()
            .unwrap()
            .upload_kbps,
        None
    );
    // A file this build cannot read is left as it was.
    let scratch = Scratch::new("upload-settings-corrupt");
    let file = scratch.0.join(UPLOAD_SETTINGS_FILE);
    std::fs::write(&file, b"not json").unwrap();
    let upload = upload_service(&services, Some(&scratch.0));
    assert_eq!(
        upload.settings().unwrap(),
        openrecord_application::ports::live::upload::UploadSettings::default()
    );
    assert_eq!(std::fs::read(&file).unwrap(), b"not json");
}

/// The log lines of one test.
#[derive(Clone, Default)]
struct LogLines(Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for LogLines {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The HTTPS client prints the head of each request at the trace level,
/// sixteen bytes a line: a token cut that way is past what the log's
/// redaction can recognize.
#[test]
fn what_the_https_client_sends_is_not_logged() {
    for filter in ["info,openrecord=debug", "trace"] {
        let lines = LogLines::default();
        let writer = lines.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_env_filter(without_stream_secrets(EnvFilter::new(filter)))
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            // The targets of ureq and of the crate that writes its requests.
            tracing::trace!(target: "ureq_proto::util", "4265 6172 6572 Bearer.sample-ac");
            tracing::debug!(target: "ureq::run", "GET https://api.example.test/u?id=42");
            warn!(target: "wgpu_core", "another crate");
        });
        let logged = String::from_utf8(lines.0.lock().unwrap().clone()).unwrap();
        assert!(logged.contains("another crate"), "{filter}: {logged}");
        assert!(!logged.contains("Bearer"), "{filter}: {logged}");
        assert!(!logged.contains("id=42"), "{filter}: {logged}");
    }
}

#[test]
fn the_text_the_user_draws_is_not_logged() {
    // The filter of the app, and one asked for with RUST_LOG.
    for filter in ["info,openrecord=debug", "trace"] {
        let lines = LogLines::default();
        let writer = lines.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_env_filter(without_drawn_text(EnvFilter::new(filter)))
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            // The target and words of usvg's warning.
            warn!(target: "usvg::text::layout", "No fonts with a X/U+58 character were found.");
            warn!(target: "wgpu_core", "another crate");
        });
        let logged = String::from_utf8(lines.0.lock().unwrap().clone()).unwrap();
        assert!(logged.contains("another crate"), "{filter}: {logged}");
        assert!(!logged.contains("No fonts with"), "{filter}: {logged}");
    }
}

/// The log the app installs, with nothing put together by the test: the
/// default level, and everything asked for with `RUST_LOG`.
#[test]
fn the_log_of_the_app_holds_no_secret_whatever_is_asked_for() {
    // Not the shape of any real service's key.
    const KEY: &str = "abcd1234efgh5678ijkl9012";
    for filter in ["info,openrecord=debug", "trace"] {
        let lines = LogLines::default();
        let writer = lines.clone();
        let redactor = openrecord_telemetry::Redactor::from_identity(
            [r"C:\Users\nadine".into()],
            ["NADINE-PC".into()],
        );
        let log = log_to(
            move || writer.clone(),
            EnvFilter::new(filter),
            redactor,
            openrecord_telemetry::RecentLog::default(),
        );
        tracing::subscriber::with_default(log, || {
            // Taken out of a line that is written.
            warn!(url = %format!("rtmp://live.example/app/{KEY}"), "a server");
            warn!(token = "hunter2", "a named secret");
            warn!(file = ?r"C:\Users\nadine\Videos\match.mp4", "a recording");
            warn!("from NADINE-PC");
            // Lines the redaction cannot read, which are never written.
            warn!(target: "srt_protocol::connection", "handshake sid: 73 65 63 72 65 74");
            tracing::trace!(target: "ureq_proto::util", "4265 6172 6572 Bearer.sample-ac");
            warn!(target: "usvg::text::layout", "No fonts with a X/U+58 character were found.");
        });
        let logged = String::from_utf8(lines.0.lock().unwrap().clone()).unwrap();
        assert_eq!(logged.lines().count(), 4, "{filter}: {logged}");
        assert!(logged.contains("a recording"), "{filter}: {logged}");
        for secret in [KEY, "hunter2", "nadine", "match.mp4", "NADINE"] {
            assert!(!logged.contains(secret), "{filter}: {secret} in {logged}");
        }
        for kept_out in ["handshake", "Bearer", "No fonts with"] {
            assert!(
                !logged.contains(kept_out),
                "{filter}: {kept_out} in {logged}"
            );
        }
    }
}

#[path = "recording_end_tests.rs"]
mod recording_end;

#[path = "record_scene_tests.rs"]
mod record_scene;

#[path = "set_aside_tests.rs"]
mod set_aside;

/// Settings kept elsewhere, as a measurement has, never rename the user's
/// camera in the lists of other programs (ADR-0426).
#[test]
fn only_a_launch_with_the_users_own_settings_lists_the_camera() {
    let normal = StartupMode::NORMAL;
    assert!(lists_camera(normal, Persistence::Saved, false));
    assert!(!lists_camera(normal, Persistence::Saved, true));
    assert!(!lists_camera(normal, Persistence::Memory, false));
    let safe = StartupMode::decide(
        true,
        openrecord_application::ports::start_history::StartRecord::default(),
    );
    assert!(!lists_camera(safe, Persistence::Saved, false));
}
