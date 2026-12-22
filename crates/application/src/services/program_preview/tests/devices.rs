//! Cameras and capture cards in the preview, through the shared video
//! device sessions (ADR-0271), over a fake catalog and capture port that
//! deliver synthetic frames. No real device is opened.

use crate::services::video_devices::fakes::{feeds_of, FakeCapture, FakeCatalog, CAMERA};
use crate::services::video_devices::DeviceProblem;

use openrecord_domain::source::VideoModeChoice;

use super::*;
use crate::ports::source_status::{SourceStatus, SourceStatusPort};
use crate::services::source_status::PreviewSourceStatus;

fn camera() -> SourceKind {
    camera_in(None)
}

fn camera_in(mode: Option<VideoModeChoice>) -> SourceKind {
    SourceKind::VideoDevice {
        device: Some(CaptureTarget {
            key: CAMERA.into(),
            label: "Camera".into(),
        }),
        mode,
    }
}

#[test]
fn without_feeds_a_camera_says_this_build_lacks_them() {
    let f = fixture();
    f.scenes.add_source(f.scene, camera(), None).unwrap();
    f.preview.start(192, 108);
    wait_for("the reason", || !not_drawn(&f.preview).is_empty());
    assert_eq!(
        not_drawn(&f.preview),
        ["This build cannot capture cameras or capture cards."]
    );
    f.preview.stop();
}

#[test]
fn a_camera_is_drawn_from_its_session_and_closed_with_the_preview() {
    let f = fixture();
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let feeds = Arc::new(feeds_of(&catalog, &capture));
    let preview = f.preview.with_video_devices(Arc::clone(&feeds));
    f.scenes.add_source(f.scene, camera(), None).unwrap();
    assert_eq!(feeds.open_sessions(), 0, "nothing opens before the preview");

    preview.start(192, 108);
    wait_for("the camera's layer", || {
        f.renderer
            .last()
            .is_some_and(|(scene, ..)| scene.layers.len() == 1)
    });
    assert_eq!(not_drawn(&preview).len(), 0);
    assert_eq!(capture.device().opened.len(), 1);

    preview.stop();
    wait_for("the camera closed", || capture.device().held == 0);
    assert_eq!(feeds.open_sessions(), 0);
}

#[test]
fn a_camera_held_by_another_application_says_so() {
    let f = fixture();
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    capture.device().refuse = Some(crate::ports::video_devices::VideoDeviceError::Busy);
    let preview = f
        .preview
        .with_video_devices(Arc::new(feeds_of(&catalog, &capture)));
    f.scenes.add_source(f.scene, camera(), None).unwrap();
    preview.start(192, 108);
    wait_for("the reason", || !not_drawn(&preview).is_empty());
    assert_eq!(not_drawn(&preview), [DeviceProblem::Busy.reason()]);
    preview.stop();
}

#[test]
fn one_camera_in_two_formats_is_drawn_twice_and_the_tree_says_which_format_runs() {
    let f = fixture();
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let feeds = Arc::new(feeds_of(&catalog, &capture));
    let small = VideoModeChoice {
        width: 640,
        height: 480,
        frame_rate: FrameRate::FPS_30,
    };
    // Another view, such as the recorded program, has it in Automatic.
    let program = feeds.subscribe(
        crate::ports::video_devices::VideoDeviceId::new(CAMERA),
        None,
    );
    let preview = Arc::new(f.preview.with_video_devices(Arc::clone(&feeds)));
    let (same, _) = f.scenes.add_source(f.scene, camera(), None).unwrap();
    let (other, _) = f
        .scenes
        .add_source(f.scene, camera_in(Some(small)), None)
        .unwrap();
    preview.start(192, 108);
    wait_for("both layers", || {
        f.renderer
            .last()
            .is_some_and(|(scene, ..)| scene.layers.len() == 2)
    });
    assert_eq!(not_drawn(&preview).len(), 0);
    let reader = PreviewSourceStatus::new(
        Arc::clone(&f.scenes),
        Arc::clone(&preview) as Arc<dyn ProgramPreview>,
    );
    let running = VideoModeChoice {
        width: 1920,
        height: 1080,
        ..small
    };
    wait_for("the format said", || {
        reader.statuses().get(&other) == Some(&SourceStatus::OtherFormat { running })
    });
    assert_eq!(reader.statuses().get(&same), Some(&SourceStatus::Open));
    assert_eq!(capture.device().opened.len(), 1);

    preview.stop();
    assert!(preview.other_formats().is_empty());
    assert!(reader.statuses().is_empty());
    drop(program);
}
