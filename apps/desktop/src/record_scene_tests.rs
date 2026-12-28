//! Record needs a scene, as Go Live does (ADR-0411).

use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedFile, RecorderError, RecorderStatus, RecordingChoice,
    RecordingContainer, SplitRequest,
};

use super::*;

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
    let (preferences, recordings) = recordings_in(&scratch.0);
    record_control(
        |_| Arc::new(Silent),
        &preferences,
        &recordings,
        &Arc::new(recovery::OutputsInUse::default()),
        studio_wiring::scene_on_air(services),
        notices::stop_notices(&Arc::default()),
    )
    .recorder
}

#[test]
fn record_waits_for_a_scene() {
    let scratch = Scratch::new("record-needs-a-scene");
    let (services, scenes) = services_without_a_scene();
    let recorder = control(&scratch, &services);
    assert_eq!(recorder.start(), Err(RecorderError::NoScene));
    assert!(matches!(
        recorder.status(),
        RecorderStatus::Ready { problem: None, .. }
    ));
    // A scene without a source is enough: it is recorded in black.
    scenes.add_scene(Some("Main")).unwrap();
    recorder.start().expect("the recording starts");
    recorder.stop().expect("the user stops it");
}
