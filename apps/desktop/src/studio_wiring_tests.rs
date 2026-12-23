//! Studio mode as the composition root wires it: the scene a recording
//! names, and the studio put back after a restart. The studio is the one
//! `with_studio` shares with the studio row, its Program view drawn on
//! the CPU; no GPU, no display and no device is used.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use openrecord_application::ports::capture::{
    CaptureError, PermissionKind, PermissionState, VideoCaptureConfig, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSourceDescriptor,
};
use openrecord_application::services::program_preview::PreviewPorts;
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::source_status::SourceReconnects;
use openrecord_application::ApplicationError;
use openrecord_capture::ImageFileLoader;
use openrecord_domain::canvas::CanvasMode;
use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas, Transition};
use openrecord_media_core::{MediaClock, SystemMediaClock};
use openrecord_storage::STUDIO_STATE_FILE;
use openrecord_ui::{ScenePersistence, UiServices};

use super::{keep_studio_in, on_air_of, scene_on_air, with_mobile_program};
use crate::{preview_media, with_scene_library, with_studio};

/// Counts every call: the studio must not list, ask for or open a
/// capture at startup.
#[derive(Default)]
pub(super) struct CountedCapture {
    calls: AtomicUsize,
}

#[async_trait]
impl VideoCapturePort for CountedCapture {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(Vec::new())
    }

    async fn permission_state(
        &self,
        _kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(PermissionState::Granted)
    }

    async fn open(
        &self,
        _source: &VideoCaptureSourceDescriptor,
        _config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Err(CaptureError::InitializationFailed(
            "no capture in this test".to_owned(),
        ))
    }
}

/// A folder under the system's temporary directory, removed on drop.
pub(super) struct Scratch(pub(super) std::path::PathBuf);

impl Scratch {
    pub(super) fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-desktop-studio-{name}-{}",
            std::process::id()
        ));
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

/// `services` with the studio the app shares with the studio row, its
/// Program view on the CPU, capturing through `capture`.
pub(super) fn studied(services: UiServices, capture: &Arc<CountedCapture>) -> UiServices {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let media = preview_media::PreviewMedia::new(&clock, Arc::new(SourceReconnects::new()));
    let ports = || PreviewPorts {
        capture: Some(Arc::clone(capture) as _),
        capture_unavailable: "No capture in this test.".to_owned(),
        images: Arc::new(ImageFileLoader::new()),
        renderer: Arc::new(openrecord_compositor::CpuPreviewRenderer::new()),
    };
    let services = with_studio(services, ports(), Arc::clone(&clock), &media);
    with_mobile_program(services, ports(), clock, &media)
}

/// Wait, generously for a loaded machine, for `done`.
pub(super) fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A recording's `{scene}` names the PC Program the studio row drives:
/// in studio mode a scene picked for the Preview is not named until it
/// is sent on air. Without a shared studio it is the active scene.
#[test]
fn a_recording_names_the_scene_on_air_on_the_pc_canvas() {
    let scenes = Arc::new(SceneService::in_memory());
    let intro = scenes.add_scene(Some("Intro")).unwrap();
    let gameplay = scenes.add_scene(Some("Gameplay")).unwrap();
    scenes.set_active(intro).unwrap();
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::clone(&scenes);
    let services = studied(services, &Arc::default());
    let studio = Arc::clone(services.studio.service.as_ref().unwrap());
    let on_air = scene_on_air(&services);
    assert_eq!(on_air.scene_on_air().as_deref(), Some("Intro"));
    studio.enter();
    // What the studio row does when Gameplay is picked in Production.
    scenes.set_active(gameplay).unwrap();
    studio.pick_scene(CanvasTarget::Both, gameplay).unwrap();
    assert_eq!(on_air.scene_on_air().as_deref(), Some("Intro"));
    studio.transition(CanvasTarget::Both).unwrap();
    assert_eq!(on_air.scene_on_air().as_deref(), Some("Gameplay"));

    // The Mobile canvas on another scene: its file is named after it.
    let tall = CanvasTarget::One(StudioCanvas::Mobile);
    studio.pick_scene(tall, intro).unwrap();
    studio.transition(tall).unwrap();
    let named = |mode| on_air.scene_on_air_on(mode);
    assert_eq!(named(CanvasMode::Pc).as_deref(), Some("Gameplay"));
    assert_eq!(named(CanvasMode::Mobile).as_deref(), Some("Intro"));

    // No shared studio: the active scene.
    scenes.set_active(intro).unwrap();
    let alone = on_air_of(None, &scenes);
    assert_eq!(alone.scene_on_air().as_deref(), Some("Intro"));
}

/// Studio mode, each canvas's Program, Preview and transition come back
/// after a restart on the same collection; startup reads one small file
/// and opens no capture, and the Program view stays stopped.
#[test]
fn studio_mode_comes_back_after_a_restart_and_opens_nothing_at_startup() {
    let scratch = Scratch::new("restart");
    let capture = Arc::new(CountedCapture::default());
    let services = studied(
        with_scene_library(UiServices::in_memory(), &scratch.0),
        &capture,
    );
    assert_eq!(services.scenes.persistence, ScenePersistence::Saved);
    let scenes = Arc::clone(&services.scenes.service);
    let live = scenes.add_scene(Some("Live")).unwrap();
    let next = scenes.add_scene(Some("Next")).unwrap();
    scenes.set_active(live).unwrap();
    let studio = Arc::clone(services.studio.service.as_ref().unwrap());
    studio.reconcile();
    let kept = keep_studio_in(&services, &scratch.0).expect("the studio is kept");
    studio.enter();
    studio
        .set_preview(CanvasTarget::One(StudioCanvas::Pc), next)
        .unwrap();
    studio.set_canvas_transition(
        CanvasTarget::One(StudioCanvas::Mobile),
        Transition::wipe(900).unwrap(),
    );
    let file = scratch.0.join(STUDIO_STATE_FILE);
    wait_for("the change is written", || {
        std::fs::read_to_string(&file).is_ok_and(|text| text.contains("\"wipe\""))
    });
    // What the exit does.
    drop(kept);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("Live") && !text.contains("Next"), "{text}");

    // The next run: a new studio over the same collection.
    let mut again = UiServices::in_memory();
    again.scenes = services.scenes.clone();
    let again = studied(again, &capture);
    let restarted = Arc::clone(again.studio.service.as_ref().unwrap());
    assert!(!restarted.is_enabled());
    let _kept = keep_studio_in(&again, &scratch.0).expect("the studio is kept");
    assert!(restarted.is_enabled());
    assert_eq!(restarted.preview(StudioCanvas::Pc), Some(next));
    assert_eq!(restarted.preview(StudioCanvas::Mobile), Some(live));
    assert_eq!(restarted.program(StudioCanvas::Pc), Some(live));
    assert_eq!(
        restarted.transition_for(StudioCanvas::Mobile),
        Transition::wipe(900).unwrap()
    );
    assert_eq!(
        restarted.transition_for(StudioCanvas::Pc),
        Transition::DEFAULT
    );
    assert_eq!(capture.calls.load(Ordering::SeqCst), 0);
    assert!(again.studio.program.latest().is_none());
}

/// A session whose scenes live in memory neither reads nor writes the
/// studio file: its scene identifiers would name nothing next time.
#[test]
fn scenes_in_memory_keep_no_studio() {
    let scratch = Scratch::new("memory");
    let scenes = Arc::new(SceneService::in_memory());
    let only: SceneId = scenes.add_scene(Some("Only")).unwrap();
    let mut services = UiServices::in_memory();
    services.scenes.service = scenes;
    let services = studied(services, &Arc::default());
    assert_eq!(services.scenes.persistence, ScenePersistence::Memory);
    assert!(keep_studio_in(&services, &scratch.0).is_none());
    let studio = services.studio.service.as_ref().unwrap();
    studio.enter();
    assert_eq!(studio.program(StudioCanvas::Pc), Some(only));
    std::thread::sleep(Duration::from_millis(50));
    assert!(!scratch.0.join(STUDIO_STATE_FILE).exists());
}
