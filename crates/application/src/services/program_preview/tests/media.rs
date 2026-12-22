//! Video files, slideshow folders, display regions and Reconnect in the
//! preview, as the program canvas has them (ADR-0165, ADR-0193, ADR-0196,
//! ADR-0197).

use std::path::PathBuf;

use openrecord_domain::source::{Slides, Slideshow, SourceRegion, VideoFile};

use super::*;
use crate::ports::capture::{CaptureRegion, DisplayLayout, RegionCapturePort};
use crate::ports::program::{ImageFolderReader, VideoFileReader, VideoFileStream};

/// Why the fake reader plays nothing.
const UNREADABLE: &str = "The test reader cannot play this video.";

/// Refuses every video with [`UNREADABLE`], and counts what it opened.
#[derive(Default)]
struct Videos {
    opened: AtomicUsize,
}

impl VideoFileReader for Videos {
    fn open(&self, _path: &Path) -> Result<Box<dyn VideoFileStream>, String> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        Err(UNREADABLE.into())
    }
}

/// Lists `ok.png` in every folder.
struct Folders;

impl ImageFolderReader for Folders {
    fn list(&self, _folder: &Path, _most: usize) -> Result<Vec<PathBuf>, String> {
        Ok(vec![PathBuf::from("ok.png")])
    }
}

/// Crops through the fixture's capture, remembering each region asked.
struct Regions {
    capture: Arc<Capture>,
    asked: Mutex<Vec<CaptureRegion>>,
}

#[async_trait]
impl RegionCapturePort for Regions {
    async fn display_layout(&self) -> Result<Vec<DisplayLayout>, ApplicationError> {
        Ok(Vec::new())
    }

    async fn open_region(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
        region: CaptureRegion,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.asked.lock().unwrap().push(region);
        self.capture.open(source, config).await
    }
}

fn display() -> SourceKind {
    SourceKind::Display {
        target: Some(CaptureTarget {
            key: DISPLAY_KEY.into(),
            label: "Display one".into(),
        }),
        cursor: true,
    }
}

fn video() -> SourceKind {
    SourceKind::VideoFile(VideoFile {
        file: Some("clip.mp4".into()),
        ..VideoFile::default()
    })
}

fn folder_slideshow() -> SourceKind {
    SourceKind::Slideshow(Slideshow {
        slides: Slides::Folder("slides".into()),
        ..Slideshow::default()
    })
}

fn running_reasons(preview: &ProgramPreviewService, count: usize) -> bool {
    matches!(
        preview.status(),
        PreviewStatus::Running { ref not_drawn, .. } if not_drawn.len() == count
    )
}

#[test]
fn without_readers_video_files_and_slideshow_folders_say_this_build_lacks_them() {
    let f = fixture();
    f.scenes.add_source(f.scene, video(), None).unwrap();
    f.scenes
        .add_source(f.scene, folder_slideshow(), None)
        .unwrap();
    f.preview.start(192, 108);
    wait_for("the reasons", || running_reasons(&f.preview, 2));
    let mut reasons = not_drawn(&f.preview);
    reasons.sort();
    assert_eq!(
        reasons,
        [
            "Slideshow folders are not read in this build.",
            "Video files are not played in this build.",
        ]
    );
    f.preview.stop();
}

#[test]
fn video_files_and_slideshow_folders_are_read_by_the_readers_given() {
    let f = fixture();
    let videos = Arc::new(Videos::default());
    let preview = f
        .preview
        .with_video_files(Arc::clone(&videos) as Arc<dyn VideoFileReader>)
        .with_image_folders(Arc::new(Folders));
    f.scenes.add_source(f.scene, video(), None).unwrap();
    f.scenes
        .add_source(f.scene, folder_slideshow(), None)
        .unwrap();
    preview.start(192, 108);
    // The folder's image is drawn; the video says what its reader said.
    wait_for("the slide and the video's reason", || {
        running_reasons(&preview, 1)
            && f.renderer
                .last()
                .is_some_and(|(scene, ..)| scene.layers.len() == 1)
    });
    assert_eq!(not_drawn(&preview), [UNREADABLE]);
    assert!(videos.opened.load(Ordering::SeqCst) >= 1);
    assert!(f.images.loads.load(Ordering::SeqCst) >= 1);
    preview.stop();
}

#[test]
fn a_display_with_a_region_is_captured_through_the_region_port() {
    let f = fixture();
    let regions = Arc::new(Regions {
        capture: Arc::clone(&f.capture),
        asked: Mutex::new(Vec::new()),
    });
    let preview = f
        .preview
        .with_region_capture(Arc::clone(&regions) as Arc<dyn RegionCapturePort>);
    let (source, _) = f.scenes.add_source(f.scene, display(), None).unwrap();
    f.scenes
        .set_source_region(source, Some(SourceRegion::new(200, 100, 640, 360)), None)
        .unwrap();
    preview.start(192, 108);
    wait_for("the region's capture", || f.capture.opened() == 1);
    assert_eq!(
        *regions.asked.lock().unwrap(),
        [CaptureRegion::new(200, 100, 640, 360)]
    );
    f.capture.push(640, 360);
    wait_for("the region's layer", || {
        f.renderer
            .last()
            .is_some_and(|(scene, ..)| scene.layers.len() == 1)
    });
    preview.stop();
}

#[test]
fn reconnect_opens_a_lost_display_again() {
    let f = fixture();
    let hub = Arc::new(SourceReconnects::new());
    let preview = f.preview.with_reconnects(Arc::clone(&hub));
    let (source, _) = f.scenes.add_source(f.scene, display(), None).unwrap();
    preview.start(192, 108);
    wait_for("the capture", || f.capture.opened() == 1);
    f.capture.close_source();
    wait_for("the loss", || running_reasons(&preview, 1));
    assert_eq!(not_drawn(&preview), ["The display is no longer available."]);
    assert!(f.capture.stopped());

    hub.request(source);
    wait_for("the display to open again", || f.capture.opened() == 2);
    f.capture.push(1920, 1080);
    wait_for("the display drawn again", || running_reasons(&preview, 0));
    assert!(!f.capture.stopped(), "the new capture runs");
    preview.stop();
    assert_eq!(f.capture.opened(), 2);
}

#[test]
fn reconnect_leaves_the_other_sources_open_and_ignores_sources_not_shown() {
    let f = fixture();
    let hub = Arc::new(SourceReconnects::new());
    let preview = f.preview.with_reconnects(Arc::clone(&hub));
    f.scenes.add_source(f.scene, display(), None).unwrap();
    let elsewhere = f.scenes.add_scene(Some("Elsewhere")).unwrap();
    let (hidden, _) = f
        .scenes
        .add_source(elsewhere, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    preview.start(192, 108);
    wait_for("the capture", || f.capture.opened() == 1);
    f.capture.push(1920, 1080);
    wait_for("the display layer", || {
        f.renderer
            .last()
            .is_some_and(|(scene, ..)| scene.layers.len() == 1)
    });
    // A still scene is not drawn again until something asks.
    let drawn = f.renderer.count();
    hub.request(hidden);
    wait_for("the frame drawn for the request", || {
        f.renderer.count() > drawn
    });
    assert_eq!(f.capture.opened(), 1, "the display was opened again");
    assert!(!f.capture.stopped(), "the display was closed");
    preview.stop();
}
