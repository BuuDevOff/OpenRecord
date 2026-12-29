//! Per-source statuses over a fake preview, Reconnect through the scene
//! inputs with a fake capture port, and a camera link's states.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::source::CaptureTarget;
use openrecord_domain::studio::CanvasTarget;
use openrecord_media_core::{FrameRate, VideoFrame};

use super::*;
use crate::ports::capture::{
    CaptureError, CaptureSourceId, PermissionKind, PermissionState, VideoCaptureConfig,
    VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSession,
    VideoCaptureSourceDescriptor, VideoSourceKind,
};
use crate::ports::program::{DrawnFrame, PreviewFrame, StillImageLoader};
use crate::ports::video_devices::{
    DevicePixelFormat, VideoDeviceId, VideoDeviceInfo, VideoDeviceMode,
};
use crate::services::scene_sources::inputs::InputPorts;
use crate::services::video_devices::NegotiationError;
use crate::ApplicationError;

/// A preview whose status and sizes the test sets.
#[derive(Default)]
struct FakePreview {
    status: Mutex<Option<PreviewStatus>>,
    sizes: Mutex<HashMap<SourceId, Size>>,
    /// The scenes and the scene drawn last, for the Mobile canvas.
    drawn: Mutex<Option<(Arc<SceneCollection>, SceneId)>>,
    other_formats: Mutex<HashMap<SourceId, VideoModeChoice>>,
}

impl FakePreview {
    fn running(&self, not_drawn: Vec<NotDrawn>) {
        *self.status.lock().unwrap() = Some(PreviewStatus::Running {
            not_drawn,
            problem: None,
        });
    }

    fn sized(&self, source: SourceId) {
        self.sizes
            .lock()
            .unwrap()
            .insert(source, Size::new(640, 360));
    }
}

impl ProgramPreview for FakePreview {
    fn status(&self) -> PreviewStatus {
        self.status
            .lock()
            .unwrap()
            .clone()
            .unwrap_or(PreviewStatus::Stopped)
    }

    fn start(&self, _width: u32, _height: u32) {}

    fn stop(&self) {}

    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        None
    }

    fn source_sizes(&self) -> Arc<HashMap<SourceId, Size>> {
        Arc::new(self.sizes.lock().unwrap().clone())
    }

    fn drawn(&self) -> Option<DrawnFrame> {
        let (collection, scene) = self.drawn.lock().unwrap().clone()?;
        Some(DrawnFrame {
            frame: Arc::new(PreviewFrame {
                width: 1,
                height: 1,
                bgra: Arc::from(vec![0; 4]),
                sequence: 1,
            }),
            collection,
            scene: Some(scene),
            sizes: self.source_sizes(),
            revision: 0,
        })
    }

    fn other_formats(&self) -> HashMap<SourceId, VideoModeChoice> {
        self.other_formats.lock().unwrap().clone()
    }
}

/// Answers the same protection for every window, and counts the
/// questions.
struct FixedProtection {
    answer: CaptureProtection,
    asked: AtomicUsize,
}

impl FixedProtection {
    fn new(answer: CaptureProtection) -> Arc<Self> {
        Arc::new(Self {
            answer,
            asked: AtomicUsize::new(0),
        })
    }
}

impl ContentProtectionProbe for FixedProtection {
    fn window_protection(&self, _key: &str) -> CaptureProtection {
        self.asked.fetch_add(1, Ordering::Relaxed);
        self.answer
    }
}

struct Fixture {
    scenes: Arc<SceneService>,
    scene: SceneId,
    preview: Arc<FakePreview>,
}

impl Fixture {
    fn new() -> Self {
        let scenes = Arc::new(SceneService::in_memory());
        let scene = scenes.add_scene(Some("Main")).unwrap();
        scenes.set_active(scene).unwrap();
        Self {
            scenes,
            scene,
            preview: Arc::new(FakePreview::default()),
        }
    }

    fn add(&self, kind: SourceKind) -> (SourceId, SceneItemId) {
        self.scenes.add_source(self.scene, kind, None).unwrap()
    }

    fn reader(&self) -> PreviewSourceStatus {
        PreviewSourceStatus::new(
            Arc::clone(&self.scenes),
            Arc::clone(&self.preview) as Arc<dyn ProgramPreview>,
        )
    }
}

fn target(key: &str) -> CaptureTarget {
    CaptureTarget {
        key: key.to_owned(),
        label: "Target".to_owned(),
    }
}

fn display(key: &str) -> SourceKind {
    SourceKind::Display {
        target: Some(target(key)),
        cursor: true,
    }
}

fn window(key: &str) -> SourceKind {
    SourceKind::Window {
        target: Some(target(key)),
        cursor: true,
    }
}

fn not_drawn(source: SourceId, reason: &str) -> NotDrawn {
    NotDrawn {
        source,
        reason: reason.to_owned(),
    }
}

#[test]
fn nothing_is_known_while_the_preview_is_stopped() {
    let f = Fixture::new();
    let (lost, _) = f.add(window("w:1"));
    *f.preview.status.lock().unwrap() = Some(PreviewStatus::Stopped);
    assert!(f.reader().statuses().is_empty());
    *f.preview.status.lock().unwrap() = Some(PreviewStatus::Unavailable {
        reason: "No preview here.".into(),
    });
    assert!(f.reader().statuses().is_empty());
    // Once it runs, the same source is said lost.
    f.preview
        .running(vec![not_drawn(lost, "The window was closed.")]);
    assert_eq!(f.reader().statuses().len(), 1);
}

#[test]
fn a_drawn_capture_is_open_and_one_without_a_picture_waits() {
    let f = Fixture::new();
    let (drawn, _) = f.add(display("d:1"));
    let (opening, _) = f.add(display("d:2"));
    let (color, _) = f.add(SourceKind::Color {
        rgba: 0xff00_00ff,
        size: Size::new(10, 10),
    });
    f.preview.sized(drawn);
    f.preview.running(Vec::new());
    let statuses = f.reader().statuses();
    assert_eq!(statuses.get(&drawn), Some(&SourceStatus::Open));
    assert_eq!(statuses.get(&opening), Some(&SourceStatus::Waiting));
    assert_eq!(statuses.get(&color), Some(&SourceStatus::Open));
    assert_eq!(statuses.len(), 3);
}

#[test]
fn an_audio_file_is_open_without_a_picture() {
    let f = Fixture::new();
    let (audio, _) = f.add(SourceKind::AudioFile(
        openrecord_domain::source::AudioFile::default(),
    ));
    f.preview.running(Vec::new());
    assert_eq!(f.reader().statuses().get(&audio), Some(&SourceStatus::Open));
}

#[test]
fn a_capture_with_a_target_that_is_not_drawn_is_lost_and_can_be_reconnected() {
    let f = Fixture::new();
    let (closed, _) = f.add(window("w:1"));
    let (unplugged, _) = f.add(display("d:9"));
    let (unchosen, _) = f.add(SourceKind::Window {
        target: None,
        cursor: true,
    });
    let (image, _) = f.add(SourceKind::Image { file: None });
    f.preview.running(vec![
        not_drawn(closed, "The window was closed."),
        not_drawn(unplugged, "This display is not connected."),
        not_drawn(unchosen, "Choose a window."),
        not_drawn(image, "Choose an image file."),
    ]);
    let statuses = f.reader().statuses();
    assert_eq!(
        statuses[&closed],
        SourceStatus::Lost {
            reason: "The window was closed.".into()
        }
    );
    assert!(statuses[&closed].can_reconnect());
    assert_eq!(
        statuses[&unplugged],
        SourceStatus::Lost {
            reason: "This display is not connected.".into()
        }
    );
    assert_eq!(
        statuses[&unchosen],
        SourceStatus::NotDrawn {
            reason: "Choose a window.".into()
        }
    );
    assert!(!statuses[&unchosen].can_reconnect());
    assert_eq!(
        statuses[&image],
        SourceStatus::NotDrawn {
            reason: "Choose an image file.".into()
        }
    );
}

#[test]
fn a_capture_left_out_by_the_layout_is_not_lost() {
    let f = Fixture::new();
    let (skewed, _) = f.add(display("d:1"));
    let (pictured, _) = f.add(display("d:2"));
    f.preview.sized(skewed);
    f.preview.sized(pictured);
    f.preview.running(vec![
        not_drawn(skewed, Skipped::Unsupported.reason()),
        not_drawn(pictured, "Some other reason."),
    ]);
    let statuses = f.reader().statuses();
    assert_eq!(
        statuses[&skewed],
        SourceStatus::NotDrawn {
            reason: Skipped::Unsupported.reason().into()
        }
    );
    // A source the layout was made with delivered a picture: whatever the
    // reason, it is not a lost capture.
    assert!(!statuses[&pictured].can_reconnect());
}

#[test]
fn hidden_sources_and_other_scenes_have_no_status() {
    let f = Fixture::new();
    let (hidden, item) = f.add(display("d:1"));
    f.scenes.set_item_visible(f.scene, item, false).unwrap();
    let other = f.scenes.add_scene(Some("Other")).unwrap();
    let (elsewhere, _) = f.scenes.add_source(other, display("d:2"), None).unwrap();
    f.preview.running(vec![not_drawn(elsewhere, "Stale.")]);
    let statuses = f.reader().statuses();
    assert!(!statuses.contains_key(&hidden));
    assert!(!statuses.contains_key(&elsewhere));
}

#[test]
fn a_window_says_when_the_system_draws_it_black_or_leaves_it_out() {
    for (answer, when_open, when_waiting) in [
        (
            CaptureProtection::DrawnBlack,
            SourceStatus::Protected,
            SourceStatus::Protected,
        ),
        (
            CaptureProtection::Excluded,
            SourceStatus::Excluded,
            SourceStatus::Excluded,
        ),
        (
            CaptureProtection::Visible,
            SourceStatus::Open,
            SourceStatus::Waiting,
        ),
    ] {
        let f = Fixture::new();
        let (open, _) = f.add(window("w:1"));
        let (waiting, _) = f.add(window("w:2"));
        let (screen, _) = f.add(display("d:1"));
        f.preview.sized(open);
        f.preview.sized(screen);
        f.preview.running(Vec::new());
        let probe = FixedProtection::new(answer);
        let statuses = f
            .reader()
            .with_protection(Arc::clone(&probe) as Arc<dyn ContentProtectionProbe>)
            .statuses();
        assert_eq!(statuses[&open], when_open);
        // A protected window may never deliver a first picture.
        assert_eq!(statuses[&waiting], when_waiting);
        assert_eq!(statuses[&screen], SourceStatus::Open);
        // Only the windows were asked about.
        assert_eq!(probe.asked.load(Ordering::Relaxed), 2);
    }
}

/// Some versions of Windows refuse a capture of a protected window. The
/// protection is why: there is nothing to reconnect.
#[test]
fn a_refused_window_is_said_protected_when_it_is() {
    for (answer, expected) in [
        (CaptureProtection::DrawnBlack, Some(SourceStatus::Protected)),
        (CaptureProtection::Excluded, Some(SourceStatus::Excluded)),
        (CaptureProtection::Visible, None),
    ] {
        let f = Fixture::new();
        let (refused, _) = f.add(window("w:1"));
        let (closed, _) = f.add(window("w:2"));
        f.preview.running(vec![
            not_drawn(refused, WINDOW_REFUSED),
            not_drawn(closed, "The window was closed."),
        ]);
        let statuses = f
            .reader()
            .with_protection(FixedProtection::new(answer) as Arc<dyn ContentProtectionProbe>)
            .statuses();
        let protected = |status: &SourceStatus| {
            matches!(status, SourceStatus::Protected | SourceStatus::Excluded)
        };
        match expected {
            Some(expected) => assert_eq!(statuses[&refused], expected),
            None => assert!(!protected(&statuses[&refused])),
        }
        assert!(!protected(&statuses[&closed]));
    }
}

/// The fixture with a preview of the Mobile canvas, which drew the scene as
/// it is now.
fn with_mobile(f: &Fixture) -> (Arc<FakePreview>, PreviewSourceStatus) {
    let mobile = Arc::new(FakePreview::default());
    *mobile.drawn.lock().unwrap() = Some((f.scenes.snapshot(), f.scene));
    let port = Arc::clone(&mobile) as Arc<dyn ProgramPreview>;
    (mobile, f.reader().with_mobile(Some(port)))
}

/// Adds `kind` to the Mobile canvas alone.
fn add_on_mobile(f: &Fixture, kind: SourceKind) -> SourceId {
    let target = CanvasTarget::One(StudioCanvas::Mobile);
    let added = f.scenes.add_source_to(f.scene, target, kind, None);
    added.unwrap().0
}

#[test]
fn a_source_only_the_mobile_canvas_shows_has_the_status_its_preview_says() {
    let f = Fixture::new();
    let open = add_on_mobile(&f, display("d:1"));
    let waiting = add_on_mobile(&f, display("d:2"));
    let lost = add_on_mobile(&f, window("w:1"));
    let (mobile, reader) = with_mobile(&f);
    mobile.sized(open);
    f.preview.running(Vec::new());
    // Stopped, it says nothing; the PC canvas does not show them.
    assert!(reader.statuses().is_empty());

    mobile.running(vec![not_drawn(lost, "The window was closed.")]);
    let lost_window = SourceStatus::Lost {
        reason: "The window was closed.".into(),
    };
    let expected = HashMap::from([
        (open, SourceStatus::Open),
        (waiting, SourceStatus::Waiting),
        (lost, lost_window),
    ]);
    assert_eq!(reader.statuses(), expected);
    // Whether the PC preview runs or not.
    *f.preview.status.lock().unwrap() = Some(PreviewStatus::Stopped);
    assert_eq!(reader.statuses(), expected);
    // Without a preview of the Mobile canvas nothing is known of them.
    f.preview.running(Vec::new());
    assert!(f.reader().statuses().is_empty());
    assert!(f.reader().with_mobile(None).statuses().is_empty());
    // Running, and nothing drawn yet.
    *mobile.drawn.lock().unwrap() = None;
    assert!(reader.statuses().is_empty());
}

#[test]
fn what_the_pc_preview_says_of_a_source_both_canvases_show_counts() {
    let f = Fixture::new();
    let (both, _) = f.add(window("w:1"));
    let mine = add_on_mobile(&f, window("w:2"));
    let (mobile, reader) = with_mobile(&f);
    f.preview.sized(both);
    f.preview.running(Vec::new());
    mobile.sized(mine);
    let running = VideoModeChoice {
        width: 640,
        height: 480,
        frame_rate: FrameRate::FPS_30,
    };
    *mobile.other_formats.lock().unwrap() = HashMap::from([(both, running), (mine, running)]);
    mobile.running(vec![not_drawn(both, "The window was closed.")]);
    let probe = FixedProtection::new(CaptureProtection::Visible);
    let reader = reader.with_protection(Arc::clone(&probe) as Arc<dyn ContentProtectionProbe>);
    let statuses = reader.statuses();
    assert_eq!(statuses[&both], SourceStatus::Open);
    assert_eq!(statuses[&mine], SourceStatus::OtherFormat { running });
    assert_eq!(statuses.len(), 2);
    // Each window is asked about once.
    assert_eq!(probe.asked.load(Ordering::Relaxed), 2);
}

/// In studio mode the Mobile canvas may prepare another scene, from other
/// scenes than those of now.
#[test]
fn the_mobile_statuses_are_those_of_the_scene_it_drew() {
    let f = Fixture::new();
    let other = f.scenes.add_scene(Some("Other")).unwrap();
    let (elsewhere, _) = f.scenes.add_source(other, display("d:2"), None).unwrap();
    let (mobile, reader) = with_mobile(&f);
    *mobile.drawn.lock().unwrap() = Some((f.scenes.snapshot(), other));
    mobile.running(Vec::new());
    f.preview.running(Vec::new());
    f.scenes.remove_scene(other).unwrap();
    let statuses = reader.statuses();
    assert_eq!(
        statuses,
        HashMap::from([(elsewhere, SourceStatus::Waiting)])
    );
}

#[test]
fn reconnect_needs_the_requests_and_reaches_every_cursor_once() {
    let f = Fixture::new();
    let (source, _) = f.add(window("w:1"));
    let reader = f.reader();
    assert!(!reader.can_reconnect());
    assert!(!reader.reconnect(source));

    let reconnects = Arc::new(SourceReconnects::new());
    let reader = f.reader().with_reconnects(Some(Arc::clone(&reconnects)));
    let mut preview = reconnects.cursor();
    let mut canvas = reconnects.cursor();
    assert!(reader.can_reconnect());
    assert!(reader.reconnect(source));
    assert!(reader.reconnect(source));
    assert_eq!(preview.take(), [source]);
    assert_eq!(preview.take(), Vec::<SourceId>::new());
    assert_eq!(canvas.take(), [source]);
    // A cursor made later does not see older requests.
    let mut late = reconnects.cursor();
    assert_eq!(late.take(), Vec::<SourceId>::new());
    reconnects.request(source);
    assert_eq!(late.take(), [source]);
    assert_eq!(preview.take(), [source]);
}

// ---------------------------------------------------------------------------
// Reconnect through the scene inputs
// ---------------------------------------------------------------------------

/// A session that never delivers a frame.
#[derive(Debug)]
struct Quiet(VideoCaptureSourceDescriptor);

impl VideoCaptureSession for Quiet {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.0
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

/// Lists two displays and counts the captures it opened of each.
#[derive(Default)]
struct Displays {
    opened: Mutex<Vec<String>>,
}

impl Displays {
    fn opened(&self, key: &str) -> usize {
        self.opened
            .lock()
            .unwrap()
            .iter()
            .filter(|opened| *opened == key)
            .count()
    }
}

fn descriptor(key: &str) -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new(key),
        kind: VideoSourceKind::Display,
        display_name: "Display".to_owned(),
        native_resolution: Some((64, 36)),
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

#[async_trait]
impl VideoCapturePort for Displays {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![descriptor("d:1"), descriptor("d:2")])
    }

    async fn permission_state(
        &self,
        _kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        Ok(PermissionState::Granted)
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        _config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.opened
            .lock()
            .unwrap()
            .push(source.id.as_str().to_owned());
        let (_frames_in, frames) = crossbeam_channel::bounded(1);
        let (_events_in, events) = crossbeam_channel::bounded(1);
        Ok(VideoCaptureOpenResult {
            session: Box::new(Quiet(source.clone())),
            frames,
            events,
        })
    }
}

/// Refuses every image.
struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _path: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_reconnect_reopens_the_asked_capture_and_leaves_the_others_open() {
    let f = Fixture::new();
    let (asked, _) = f.add(display("d:1"));
    let (other, _) = f.add(display("d:2"));
    let capture = Arc::new(Displays::default());
    let mut inputs = Inputs::new(InputPorts {
        capture: Some(Arc::clone(&capture) as Arc<dyn VideoCapturePort>),
        capture_unavailable: "No capture here.".into(),
        images: Arc::new(NoImages),
        frame_rate: FrameRate::FPS_30,
    });
    let collection = f.scenes.snapshot();
    let needed: HashSet<SourceId> = [asked, other].into_iter().collect();
    let reconnects = Arc::new(SourceReconnects::new());
    let mut cursor = reconnects.cursor();

    inputs.reconcile(&collection, &needed);
    wait_for("both captures", || {
        capture.opened("d:1") == 1 && capture.opened("d:2") == 1
    });
    // Nothing asked: nothing closed.
    assert!(!cursor.close_asked(&mut inputs, &collection, &needed));

    reconnects.request(asked);
    let before = inputs.generation();
    assert!(cursor.close_asked(&mut inputs, &collection, &needed));
    assert!(inputs.generation() > before);
    inputs.reconcile(&collection, &needed);
    wait_for("the asked capture again", || capture.opened("d:1") == 2);
    assert_eq!(capture.opened("d:2"), 1);

    // A source the scene no longer needs is not reopened.
    reconnects.request(other);
    let only: HashSet<SourceId> = [asked].into_iter().collect();
    assert!(!cursor.close_asked(&mut inputs, &collection, &only));
    inputs.close_all();
}

// ---------------------------------------------------------------------------
// Cameras and capture cards
// ---------------------------------------------------------------------------

fn device() -> VideoDeviceInfo {
    VideoDeviceInfo {
        id: VideoDeviceId("usb#cam".to_owned()),
        name: "Camera".to_owned(),
    }
}

fn mode() -> VideoDeviceMode {
    VideoDeviceMode {
        width: 1280,
        height: 720,
        frame_rate: FrameRate::FPS_30,
        format: DevicePixelFormat::Nv12,
    }
}

#[test]
fn a_camera_link_state_reads_as_a_source_status() {
    assert!(matches!(
        video_device_status(&LinkState::Idle, false),
        SourceStatus::NotDrawn { .. }
    ));
    let opening = LinkState::Opening {
        device: device(),
        mode: mode(),
    };
    assert_eq!(video_device_status(&opening, false), SourceStatus::Waiting);
    let active = LinkState::Active {
        device: device(),
        mode: mode(),
    };
    assert_eq!(video_device_status(&active, false), SourceStatus::Waiting);
    assert_eq!(video_device_status(&active, true), SourceStatus::Open);
    let lost = LinkState::Lost {
        device: device(),
        last_mode: mode(),
    };
    assert_eq!(
        video_device_status(&lost, true),
        SourceStatus::AwaitingDevice
    );
    assert!(!SourceStatus::AwaitingDevice.can_reconnect());
    for problem in [
        LinkProblem::AccessDenied,
        LinkProblem::TooManyFailures { attempts: 5 },
        LinkProblem::NoCompatibleMode(NegotiationError::NoModes),
    ] {
        let stopped = LinkState::Stopped {
            device: device(),
            last_mode: mode(),
            problem,
        };
        let status = video_device_status(&stopped, false);
        assert!(status.can_reconnect(), "{status:?}");
        // The device's name never reaches the status.
        assert!(!format!("{status:?}").contains("Camera\""), "{status:?}");
    }
}

#[test]
fn statuses_never_carry_a_label_or_a_key() {
    let f = Fixture::new();
    let (closed, _) = f.add(SourceKind::Window {
        target: Some(CaptureTarget {
            key: "w:secret-key".to_owned(),
            label: "Secret title".to_owned(),
        }),
        cursor: true,
    });
    f.preview
        .running(vec![not_drawn(closed, "The window was closed.")]);
    let shown = format!("{:?}", f.reader().statuses());
    assert!(!shown.contains("Secret"), "{shown}");
    assert!(!shown.contains("secret-key"), "{shown}");
}

#[test]
fn a_camera_waits_for_its_device_and_is_lost_for_its_other_problems() {
    let f = Fixture::new();
    let camera = |key: &str| SourceKind::VideoDevice {
        device: Some(target(key)),
        mode: None,
    };
    let (unplugged, _) = f.add(camera("cam:1"));
    let (busy, _) = f.add(camera("cam:2"));
    let (refused, _) = f.add(camera("cam:3"));
    let (unchosen, _) = f.add(SourceKind::VideoDevice {
        device: None,
        mode: None,
    });
    f.preview.running(vec![
        not_drawn(unplugged, DeviceProblem::NotConnected.reason()),
        not_drawn(busy, DeviceProblem::Busy.reason()),
        not_drawn(refused, DeviceProblem::AccessDenied.reason()),
        not_drawn(unchosen, "Choose a camera or capture card."),
    ]);
    let statuses = f.reader().statuses();
    assert_eq!(statuses[&unplugged], SourceStatus::AwaitingDevice);
    assert_eq!(
        statuses[&busy],
        SourceStatus::Lost {
            reason: "Another application is using the camera or capture card.".into()
        }
    );
    assert!(statuses[&busy].can_reconnect());
    assert_eq!(
        statuses[&refused],
        SourceStatus::Lost {
            reason: DeviceProblem::AccessDenied.reason().into()
        }
    );
    assert_eq!(
        statuses[&unchosen],
        SourceStatus::NotDrawn {
            reason: "Choose a camera or capture card.".into()
        }
    );
}
