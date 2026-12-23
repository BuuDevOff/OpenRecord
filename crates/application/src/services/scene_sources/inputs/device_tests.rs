//! A camera or capture card source shows the frames of its shared
//! session and says in words why it has none (ADR-0271). Over a fake
//! catalog and a fake capture port; no real device is opened.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{CaptureTarget, SourceKind, VideoModeChoice};
use openrecord_media_core::{FrameRate, VideoFrame};

use super::{InputPorts, Inputs, CHOOSE_DEVICE, NO_DEVICES};
use crate::ports::program::StillImageLoader;
use crate::ports::video_devices::VideoDeviceError;
use crate::services::scene::SceneService;
use crate::services::video_devices::fakes::{feeds_of, FakeCapture, FakeCatalog, CAMERA};
use crate::services::video_devices::{DeviceProblem, VideoDeviceFeeds};

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

fn inputs(devices: Option<&Arc<VideoDeviceFeeds>>) -> Inputs {
    Inputs::new(InputPorts {
        capture: None,
        capture_unavailable: "No capture here.".into(),
        images: Arc::new(NoImages),
        frame_rate: FrameRate::FPS_30,
    })
    .with_video_devices(devices.cloned())
}

/// One scene showing a video device source, of the camera when `chosen`.
fn device_scene(chosen: bool) -> (SceneService, SourceId) {
    let scenes = SceneService::in_memory();
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let device = chosen.then(|| CaptureTarget {
        key: CAMERA.into(),
        label: "Camera".into(),
    });
    let (source, _) = scenes
        .add_source(scene, SourceKind::VideoDevice { device, mode: None }, None)
        .unwrap();
    (scenes, source)
}

fn wait_for(inputs: &mut Inputs, what: &str, mut done: impl FnMut(&Inputs) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        inputs.poll();
        if done(inputs) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn problem(inputs: &Inputs, source: SourceId) -> Option<String> {
    inputs
        .problems()
        .find(|(id, _)| *id == source)
        .map(|(_, reason)| reason.to_owned())
}

fn drawn(inputs: &Inputs, source: SourceId) -> bool {
    inputs.frames().1.contains_key(&source)
}

#[test]
fn a_camera_in_the_scene_is_drawn_from_its_frames() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let feeds = Arc::new(feeds_of(&catalog, &capture));
    let (scenes, source) = device_scene(true);
    let mut inputs = inputs(Some(&feeds));
    let needed = HashSet::from([source]);

    inputs.reconcile(&scenes.snapshot(), &needed);
    let before = inputs.generation();
    wait_for(&mut inputs, "a frame", |inputs| drawn(inputs, source));
    assert!(inputs.generation() > before);
    assert_eq!(problem(&inputs, source), None);
    let size = inputs.size_of(source).unwrap();
    assert_eq!((size.width, size.height), (4, 2));

    // A scene that stops showing it closes the device.
    inputs.reconcile(&scenes.snapshot(), &HashSet::new());
    let deadline = Instant::now() + Duration::from_secs(20);
    while capture.device().held > 0 {
        assert!(Instant::now() < deadline, "the device stayed open");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_camera_held_elsewhere_is_said_in_words() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    capture.device().refuse = Some(VideoDeviceError::Busy);
    let feeds = Arc::new(feeds_of(&catalog, &capture));
    let (scenes, source) = device_scene(true);
    let mut inputs = inputs(Some(&feeds));

    inputs.reconcile(&scenes.snapshot(), &HashSet::from([source]));
    wait_for(&mut inputs, "the busy camera", |inputs| {
        problem(inputs, source).is_some()
    });
    assert_eq!(
        problem(&inputs, source).as_deref(),
        Some(DeviceProblem::Busy.reason())
    );
    assert!(!drawn(&inputs, source));
}

#[test]
fn an_unplugged_camera_is_waited_for_and_shown_again() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let feeds = Arc::new(feeds_of(&catalog, &capture));
    let (scenes, source) = device_scene(true);
    let mut inputs = inputs(Some(&feeds));
    inputs.reconcile(&scenes.snapshot(), &HashSet::from([source]));
    wait_for(&mut inputs, "a frame", |inputs| drawn(inputs, source));

    catalog.unplug();
    capture.device().fail = Some(VideoDeviceError::NotFound);
    wait_for(&mut inputs, "the unplug", |inputs| {
        problem(inputs, source).as_deref() == Some(DeviceProblem::NotConnected.reason())
    });
    assert!(!drawn(&inputs, source), "a stale frame is drawn");

    catalog.plug();
    wait_for(&mut inputs, "the replug", |inputs| drawn(inputs, source));
    assert_eq!(problem(&inputs, source), None);
}

#[test]
fn without_a_device_or_without_device_capture_nothing_opens() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let feeds = Arc::new(feeds_of(&catalog, &capture));

    let (scenes, source) = device_scene(false);
    let mut with_feeds = inputs(Some(&feeds));
    with_feeds.reconcile(&scenes.snapshot(), &HashSet::from([source]));
    with_feeds.poll();
    assert_eq!(problem(&with_feeds, source).as_deref(), Some(CHOOSE_DEVICE));

    let (scenes, source) = device_scene(true);
    let mut without = inputs(None);
    without.reconcile(&scenes.snapshot(), &HashSet::from([source]));
    without.poll();
    assert_eq!(problem(&without, source).as_deref(), Some(NO_DEVICES));

    assert_eq!(feeds.open_sessions(), 0);
    assert_eq!(capture.device().opened.len(), 0);
}

/// Two items of one scene ask for one camera in two formats: the source
/// added first gets its own, however often the scene is opened.
#[test]
fn the_first_source_of_a_scene_gets_its_format_every_time() {
    let scenes = SceneService::in_memory();
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let small = VideoModeChoice {
        width: 640,
        height: 480,
        frame_rate: FrameRate::FPS_30,
    };
    let [first, second] = [Some(small), None].map(|mode| {
        let device = Some(CaptureTarget {
            key: CAMERA.into(),
            label: "Camera".into(),
        });
        let kind = SourceKind::VideoDevice { device, mode };
        scenes.add_source(scene, kind, None).unwrap().0
    });
    // A set of its own each time: its order is drawn at random.
    for _ in 0..24 {
        let catalog = FakeCatalog::with_camera();
        let capture = Arc::new(FakeCapture::default());
        let feeds = Arc::new(feeds_of(&catalog, &capture));
        let mut inputs = inputs(Some(&feeds));
        inputs.reconcile(&scenes.snapshot(), &HashSet::from([first, second]));
        wait_for(&mut inputs, "both pictures", |inputs| {
            drawn(inputs, first) && drawn(inputs, second)
        });
        assert_eq!(
            inputs.other_formats().into_iter().collect::<Vec<_>>(),
            [(second, small)]
        );
    }
}
