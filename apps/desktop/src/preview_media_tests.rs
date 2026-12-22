//! The previews of the shipped app play video files and slideshow
//! folders, capture display regions through the display backend and
//! reopen a source on Reconnect (ADR-0165, ADR-0193, ADR-0196, ADR-0197).
//! The previews here draw on the CPU, open no display capture (the
//! display named is not connected), and open no window or device.

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::program::{PreviewStatus, ProgramPreview};
use openrecord_application::ports::video_devices::capture::NoVideoDeviceCapture;
use openrecord_application::ports::video_devices::{
    VideoDeviceCatalog, VideoDeviceError, VideoDeviceId, VideoDeviceInfo, VideoDeviceMode,
};
use openrecord_application::services::program_preview::{PreviewPorts, ProgramPreviewService};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::source_status::SourceReconnects;
use openrecord_application::services::video_devices::{DeviceProblem, VideoDeviceFeeds};
use openrecord_compositor::CpuPreviewRenderer;
use openrecord_domain::ids::SceneId;
use openrecord_domain::source::CaptureTarget;
use openrecord_domain::source::{Slides, Slideshow, SourceKind, SourceKindTag, VideoFile};
use openrecord_media_core::{MediaClock, SystemMediaClock};
use openrecord_ui::UiServices;

use super::PreviewMedia;

/// What a preview without the readers says.
const NO_VIDEO_READER: &str = "Video files are not played in this build.";
const NO_FOLDER_READER: &str = "Slideshow folders are not read in this build.";

/// A folder under the system's temporary directory, removed on drop.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("openrecord-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An in-memory scene service with an active, empty scene.
fn scenes() -> (Arc<SceneService>, SceneId) {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    (scenes, scene)
}

/// The preview the app builds for Production, through the display
/// capture of this system, drawn on the CPU, with `reconnects`.
fn app_preview(
    scenes: &Arc<SceneService>,
    reconnects: &Arc<SourceReconnects>,
) -> ProgramPreviewService {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let (capture, capture_unavailable) = crate::display_capture(&clock);
    crate::program_preview(
        Arc::clone(scenes),
        PreviewPorts {
            capture,
            capture_unavailable,
            images: Arc::new(openrecord_capture::ImageFileLoader::new()),
            renderer: Arc::new(CpuPreviewRenderer::new()),
        },
        &PreviewMedia::new(&clock, Arc::clone(reconnects)),
    )
}

/// Wait up to ten seconds for `done`.
fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The reasons `preview` gives for the sources it does not draw, sorted.
fn reasons(preview: &ProgramPreviewService) -> Vec<String> {
    let PreviewStatus::Running { not_drawn, .. } = preview.status() else {
        return Vec::new();
    };
    let mut reasons: Vec<String> = not_drawn.into_iter().map(|entry| entry.reason).collect();
    reasons.sort();
    reasons
}

#[test]
fn the_app_wires_reconnect_into_the_views_and_starts_no_preview() {
    let services = crate::with_program_preview(UiServices::in_memory());
    assert!(
        services.source_reconnects.is_some(),
        "Reconnect is greyed out in the app"
    );
    // Nothing is drawn, captured or read until the stage shows a preview.
    assert_eq!(services.preview.status(), PreviewStatus::Stopped);
    assert!(UiServices::in_memory().source_reconnects.is_none());
}

#[test]
fn the_previews_read_video_files_and_slideshow_folders() {
    let scratch = Scratch::new("preview-media");
    let (scenes, scene) = scenes();
    scenes
        .add_source(
            scene,
            SourceKind::VideoFile(VideoFile {
                file: Some(scratch.path("missing.mp4")),
                ..VideoFile::default()
            }),
            None,
        )
        .unwrap();
    // An empty folder: the lister says it holds no image.
    scenes
        .add_source(
            scene,
            SourceKind::Slideshow(Slideshow {
                slides: Slides::Folder(scratch.path("")),
                ..Slideshow::default()
            }),
            None,
        )
        .unwrap();
    let preview = app_preview(&scenes, &Arc::new(SourceReconnects::new()));
    preview.start(192, 108);
    wait_for("both reasons", || reasons(&preview).len() == 2);
    let said = reasons(&preview);
    preview.stop();
    assert!(
        !said.iter().any(|reason| reason == NO_FOLDER_READER),
        "{said:?}"
    );
    // Media Foundation reads video files on Windows only.
    let video_read = !said.iter().any(|reason| reason == NO_VIDEO_READER);
    assert_eq!(video_read, cfg!(windows), "{said:?}");
}

#[cfg(windows)]
#[test]
fn a_display_region_is_opened_through_the_display_backend() {
    use openrecord_domain::source::SourceRegion;
    /// What a preview without a region port says of such a display.
    const NO_REGIONS: &str = "This build cannot capture part of a display.";

    let (scenes, scene) = scenes();
    let (source, _) = scenes
        .add_source(
            scene,
            SourceKind::Display {
                target: Some(CaptureTarget {
                    key: "display:not-connected".into(),
                    label: "Not connected".into(),
                }),
                cursor: true,
            },
            None,
        )
        .unwrap();
    scenes
        .set_source_region(source, Some(SourceRegion::new(0, 0, 640, 360)), None)
        .unwrap();
    let preview = app_preview(&scenes, &Arc::new(SourceReconnects::new()));
    preview.start(192, 108);
    wait_for("the reason", || reasons(&preview).len() == 1);
    let said = reasons(&preview);
    preview.stop();
    // The region port looked for the display, instead of the preview
    // refusing the region.
    assert_eq!(said, ["This display is not connected."], "{NO_REGIONS}");
}

#[test]
fn reconnect_asked_in_the_views_reaches_the_app_preview() {
    let (scenes, scene) = scenes();
    let (source, _) = scenes
        .add_source(scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    let reconnects = Arc::new(SourceReconnects::new());
    let preview = app_preview(&scenes, &reconnects);
    preview.start(192, 108);
    wait_for("a frame", || preview.latest().is_some());
    // A still scene is drawn once; a request is drawn again at once.
    std::thread::sleep(Duration::from_millis(50));
    let before = preview.latest().unwrap().sequence;
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(preview.latest().unwrap().sequence, before, "a still scene");
    reconnects.request(source);
    wait_for("the frame drawn for the request", || {
        preview
            .latest()
            .is_some_and(|frame| frame.sequence > before)
    });
    preview.stop();
}

/// A device list without any device: nothing is activated or opened.
#[derive(Debug)]
struct NoDevicesListed;

impl VideoDeviceCatalog for NoDevicesListed {
    fn backend_id(&self) -> &'static str {
        "empty"
    }

    fn devices(&self) -> Result<Vec<VideoDeviceInfo>, VideoDeviceError> {
        Ok(Vec::new())
    }

    fn modes(&self, _id: &VideoDeviceId) -> Result<Vec<VideoDeviceMode>, VideoDeviceError> {
        Err(VideoDeviceError::NotFound)
    }
}

/// A scene showing a camera that is not connected.
fn camera_scene() -> Arc<SceneService> {
    let (scenes, scene) = scenes();
    let camera = SourceKind::VideoDevice {
        device: Some(CaptureTarget {
            key: "camera:not-connected".into(),
            label: "Not connected".into(),
        }),
        mode: None,
    };
    scenes.add_source(scene, camera, None).unwrap();
    scenes
}

/// A preview of `scenes` drawn on the CPU, without display capture.
fn cpu_preview(scenes: &Arc<SceneService>) -> ProgramPreviewService {
    ProgramPreviewService::new(
        Arc::clone(scenes),
        PreviewPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(openrecord_capture::ImageFileLoader::new()),
            renderer: Arc::new(CpuPreviewRenderer::new()),
        },
        openrecord_application::services::program_preview::PreviewConfig::DEFAULT,
    )
}

#[test]
fn the_app_shows_cameras_through_one_table_that_opens_nothing_at_startup() {
    let services = crate::with_program_preview(UiServices::in_memory());
    let scenes = camera_scene();
    let _preview = app_preview(&scenes, &Arc::new(SourceReconnects::new()));
    let feeds = super::devices::video_device_feeds();
    // Media Foundation opens cameras on Windows only.
    assert_eq!(feeds.is_some(), cfg!(windows));
    if let Some(feeds) = feeds {
        assert_eq!(feeds.capture_backend(), "media-foundation");
        // Built, wired into both previews, and nothing listed or opened
        // while no preview runs.
        assert_eq!(feeds.open_sessions(), 0);
        let again = super::devices::video_device_feeds().unwrap();
        assert!(Arc::ptr_eq(&feeds, &again), "every view shares one table");
    }
    assert_eq!(services.preview.status(), PreviewStatus::Stopped);
}

#[test]
fn a_camera_source_reaches_the_sessions_the_previews_are_given() {
    let scenes = camera_scene();
    let feeds = Arc::new(VideoDeviceFeeds::new(
        Arc::new(NoDevicesListed),
        Arc::new(NoVideoDeviceCapture),
    ));
    let media = |devices| PreviewMedia {
        regions: None,
        reconnects: Arc::new(SourceReconnects::new()),
        devices,
        widgets: None,
    };
    let preview = media(Some(Arc::clone(&feeds))).apply(cpu_preview(&scenes));
    preview.start(192, 108);
    wait_for("the reason", || !reasons(&preview).is_empty());
    assert_eq!(reasons(&preview), [DeviceProblem::NotConnected.reason()]);
    assert_eq!(feeds.open_sessions(), 1);
    preview.stop();
    wait_for("the session closed", || feeds.open_sessions() == 0);

    let without = media(None).apply(cpu_preview(&scenes));
    without.start(192, 108);
    wait_for("the reason", || !reasons(&without).is_empty());
    assert_eq!(
        reasons(&without),
        ["This build cannot capture cameras or capture cards."]
    );
    without.stop();
}
