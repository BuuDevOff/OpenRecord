//! A recording started without a scene says under Record, once there is
//! one, that it still shows the display (ADR-0411).

use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedCanvas, RecordedFile, RecordedTracks, RecorderStatus,
    RecordingChoice, RecordingContainer, SplitRequest,
};
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramPipeline, ProgramRate,
};
use openrecord_domain::canvas::CanvasMode;
use openrecord_domain::ids::CanvasId;

use super::*;

const SCENE_NOT_RECORDED: &str =
    "This recording shows the display, not the scene: stop and record again.";

/// A launcher whose recordings write nothing and have a note of their
/// own.
struct Silent;

struct Run(std::path::PathBuf);

impl LaunchedRecording for Run {
    fn recorded(&self) -> Duration {
        Duration::from_secs(3)
    }

    fn note(&self) -> Option<String> {
        Some("No sound.".to_owned())
    }

    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        Ok(RecordedFile {
            path: self.0,
            recorded: Duration::from_secs(3),
            bytes: 4096,
            frames: 90,
            dropped: 0,
            complete: true,
        })
    }
}

impl RecordingLauncher for Silent {
    fn setup(&self) -> Result<String, String> {
        Ok("Primary display".to_owned())
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        Ok(Box::new(Run(path.to_owned())))
    }

    fn launch_selected(
        &self,
        path: &Path,
        _container: RecordingContainer,
        _split: Option<SplitRequest>,
        _choice: &RecordingChoice,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.launch(path)
    }
}

/// A program that never runs: nothing streams.
struct NoProgram;

impl ProgramLauncher for NoProgram {
    fn setup(&self) -> Result<String, String> {
        Err("no program in this test".to_owned())
    }

    fn launch(&self, _rate: ProgramRate) -> Result<ProgramPipeline, String> {
        Err("no program in this test".to_owned())
    }
}

/// The services of the app with its studio, and no scene.
fn services_without_a_scene() -> (UiServices, Arc<SceneService>) {
    let scenes = Arc::new(SceneService::in_memory());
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
    (services, scenes)
}

/// The Record control of the app over [`Silent`], for `services`.
fn control(scratch: &Scratch, services: &UiServices) -> Arc<dyn Recorder> {
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::new(NoProgram),
        Arc::new(openrecord_muxing::Muxer::default()),
    ));
    let (preferences, recordings) = recordings_in(&scratch.0);
    record_control(
        |_| with_later_scene(Arc::new(Silent), services, &outputs),
        &preferences,
        &recordings,
        &Arc::new(recovery::OutputsInUse::default()),
        studio_wiring::scene_on_air(services),
        notices::stop_notices(&Arc::default()),
    )
    .recorder
}

fn note(recorder: &Arc<dyn Recorder>) -> Option<String> {
    match recorder.status() {
        RecorderStatus::Recording { note, .. } => note,
        other => panic!("not recording: {other:?}"),
    }
}

#[test]
fn a_recording_of_the_display_says_when_there_is_a_scene() {
    let scratch = Scratch::new("scene-later");
    let (services, scenes) = services_without_a_scene();
    let recorder = control(&scratch, &services);
    recorder.start().expect("the recording starts");
    assert_eq!(note(&recorder).as_deref(), Some("No sound."));
    scenes.add_scene(Some("Main")).unwrap();
    assert_eq!(note(&recorder).as_deref(), Some(SCENE_NOT_RECORDED));
    let french = openrecord_ui::service_sentence(SCENE_NOT_RECORDED, "fr");
    assert!(french.is_some_and(|said| said != SCENE_NOT_RECORDED));
    recorder.stop().expect("the user stops it");
    // The next one records the scene, though it has no source.
    recorder.start().expect("the next one starts");
    assert_eq!(note(&recorder).as_deref(), Some("No sound."));
    recorder.stop().expect("the user stops it");
}

/// A recording that joins a stream records what the stream shows, and
/// the Mobile canvas composes a scene of its own.
#[test]
fn a_recording_that_shows_no_display_is_not_told() {
    let choice = |mode| RecordingChoice {
        canvas: Some(RecordedCanvas {
            id: CanvasId::from_raw(1),
            name: "Canvas".to_owned(),
            mode,
        }),
        tracks: RecordedTracks::All,
    };
    for (streaming, mode, told) in [
        (false, CanvasMode::Pc, true),
        (true, CanvasMode::Pc, false),
        (false, CanvasMode::Mobile, false),
    ] {
        let holds = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let asked = Arc::clone(&holds);
        let launcher = recording::SceneLater::new(
            Arc::new(Silent),
            Arc::new(move || asked.load(std::sync::atomic::Ordering::SeqCst)),
            Arc::new(move || streaming),
        );
        let run = launcher
            .launch_selected(
                Path::new("clip.mp4"),
                RecordingContainer::default(),
                None,
                &choice(mode),
            )
            .expect("it starts");
        holds.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            run.note().as_deref() == Some(SCENE_NOT_RECORDED),
            told,
            "streaming {streaming}, {mode:?}"
        );
    }
}
