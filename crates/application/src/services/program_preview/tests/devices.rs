//! Cameras and capture cards in the preview, through the shared video
//! device sessions (ADR-0271), over a fake catalog and capture port that
//! deliver synthetic frames. No real device is opened.

use crate::services::video_devices::fakes::{feeds_of, FakeCapture, FakeCatalog, CAMERA};
use crate::services::video_devices::DeviceProblem;

use super::*;

fn camera() -> SourceKind {
    SourceKind::VideoDevice {
        device: Some(CaptureTarget {
            key: CAMERA.into(),
            label: "Camera".into(),
        }),
        mode: None,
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
