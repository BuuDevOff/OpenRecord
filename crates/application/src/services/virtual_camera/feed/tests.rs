//! The feed with a fake camera and a fake canvas: no thread composes and
//! no camera exists. The frames the test sends stand for the canvas's.

use std::sync::atomic::AtomicBool;

use async_trait::async_trait;
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp};

use super::*;
use crate::ports::capture::{
    CaptureSourceId, PermissionKind, PermissionState, VideoCaptureMetricsSnapshot,
    VideoCaptureOpenResult, VideoCaptureSourceDescriptor, VideoSourceKind,
};

const HD: CameraFeedFormat = CameraFeedFormat {
    width: 1280,
    height: 720,
    frame_rate: FrameRate::FPS_60,
};

const SMALL: CameraFeedFormat = CameraFeedFormat {
    width: 640,
    height: 360,
    frame_rate: FrameRate::FPS_30,
};

const FAST: FeedTiming = FeedTiming {
    poll: Duration::from_millis(10),
    retry: Duration::from_millis(60),
};

/// A camera whose watcher's format the test sets.
#[derive(Debug, Default)]
struct FakeCamera {
    running: AtomicBool,
    format: Mutex<Option<CameraFeedFormat>>,
    refuse: AtomicBool,
    pushed: Mutex<Vec<i64>>,
    log: Mutex<Vec<String>>,
}

impl FakeCamera {
    fn watched_at(&self, format: Option<CameraFeedFormat>) {
        *lock(&self.format) = format;
    }

    fn pushed(&self) -> Vec<i64> {
        lock(&self.pushed).clone()
    }
}

impl VirtualCameraPort for FakeCamera {
    fn status(&self) -> VirtualCameraStatus {
        if self.running.load(Ordering::SeqCst) {
            VirtualCameraStatus::Running
        } else {
            VirtualCameraStatus::Ready
        }
    }

    fn start(&self, name: &CameraName) -> Result<(), ApplicationError> {
        lock(&self.log).push(format!("start {name}"));
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn list(&self, name: &CameraName) -> Result<bool, ApplicationError> {
        lock(&self.log).push(format!("list {name}"));
        Ok(true)
    }

    fn stop(&self) -> Result<(), ApplicationError> {
        lock(&self.log).push("stop".into());
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }

    fn push_frame(&self, frame: &VideoFrame) -> Result<(), ApplicationError> {
        if self.refuse.load(Ordering::SeqCst) {
            return Err(ApplicationError::Adapter("refused".into()));
        }
        lock(&self.pushed).push(frame.pts().ticks);
        Ok(())
    }

    fn feed_format(&self) -> Option<CameraFeedFormat> {
        if self.running.load(Ordering::SeqCst) {
            *lock(&self.format)
        } else {
            None
        }
    }
}

/// A canvas the feed opened.
struct Opened {
    format: CameraFeedFormat,
    config: VideoCaptureConfig,
    frames: Sender<CapturedVideoFrame>,
    stopped: Arc<AtomicBool>,
}

#[derive(Default)]
struct Canvases {
    opened: Mutex<Vec<Opened>>,
    /// Opens still to refuse, as the app's canvas does: it is made at
    /// once and says when it is opened that it cannot compose.
    refuse: Mutex<u32>,
}

impl Canvases {
    fn count(&self) -> usize {
        lock(&self.opened).len()
    }

    fn format(&self, index: usize) -> CameraFeedFormat {
        lock(&self.opened)[index].format
    }

    fn rate(&self, index: usize) -> FrameRate {
        lock(&self.opened)[index].config.frame_rate
    }

    fn stopped(&self, index: usize) -> bool {
        lock(&self.opened)[index].stopped.load(Ordering::SeqCst)
    }

    /// Send a frame stamped `pts` from canvas `index`.
    fn send(&self, index: usize, pts: i64) {
        let frames = lock(&self.opened)[index].frames.clone();
        frames.send(captured(pts)).unwrap();
    }

    /// End canvas `index` as if its thread stopped.
    fn end(&self, index: usize) {
        let (sender, _) = bounded(1);
        lock(&self.opened)[index].frames = sender;
    }
}

fn captured(pts: i64) -> CapturedVideoFrame {
    CapturedVideoFrame {
        frame: VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width: 2,
            height: 2,
            stride: 2,
            data: Arc::from(vec![16_u8; 6].into_boxed_slice()),
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::new(pts, 30),
        },
        source: CaptureSourceId::new("program-canvas"),
        capture_pts: Timestamp::new(pts, 30),
        dropped_since_last: 0,
    }
}

struct FakeCanvas {
    format: CameraFeedFormat,
    canvases: Arc<Canvases>,
}

fn descriptor() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new("program-canvas"),
        kind: VideoSourceKind::Canvas,
        display_name: "Program".into(),
        native_resolution: None,
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

#[derive(Debug)]
struct FakeSession {
    descriptor: VideoCaptureSourceDescriptor,
    stopped: Arc<AtomicBool>,
}

impl VideoCaptureSession for FakeSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        self.stopped.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

#[async_trait]
impl VideoCapturePort for FakeCanvas {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![descriptor()])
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
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        let mut refuse = lock(&self.canvases.refuse);
        if *refuse > 0 {
            *refuse -= 1;
            return Err(CaptureError::InitializationFailed(
                "No picture here.".to_owned(),
            ));
        }
        drop(refuse);
        let (frames_tx, frames) = bounded(config.frame_queue_capacity);
        let (_events_tx, events) = bounded(1);
        let stopped = Arc::new(AtomicBool::new(false));
        lock(&self.canvases.opened).push(Opened {
            format: self.format,
            config,
            frames: frames_tx,
            stopped: Arc::clone(&stopped),
        });
        Ok(VideoCaptureOpenResult {
            session: Box::new(FakeSession {
                descriptor: source.clone(),
                stopped,
            }),
            frames,
            events,
        })
    }
}

struct Rig {
    camera: Arc<FakeCamera>,
    canvases: Arc<Canvases>,
    fed: FedVirtualCamera,
}

fn rig() -> Rig {
    let camera = Arc::new(FakeCamera::default());
    let canvases = Arc::new(Canvases::default());
    let made = Arc::clone(&canvases);
    let canvas: CameraCanvas = Arc::new(move |format| {
        Ok(Arc::new(FakeCanvas {
            format,
            canvases: Arc::clone(&made),
        }) as Arc<dyn VideoCapturePort>)
    });
    let program_feed = CameraFeed::new(Arc::clone(&camera) as _, canvas).with_timing(FAST);
    let fed = FedVirtualCamera::with_feed(Arc::clone(&camera) as _, program_feed);
    Rig {
        camera,
        canvases,
        fed,
    }
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn nothing_is_composed_while_no_application_watches() {
    let rig = rig();
    assert_eq!(rig.fed.feed().status(), FeedStatus::Stopped);
    rig.fed.start(&CameraName::default()).unwrap();
    assert_eq!(rig.fed.status(), VirtualCameraStatus::Running);
    std::thread::sleep(FAST.poll * 5);
    assert_eq!(rig.fed.feed().status(), FeedStatus::Idle);
    assert_eq!(rig.canvases.count(), 0);
    rig.fed.stop().unwrap();
    assert_eq!(rig.fed.feed().status(), FeedStatus::Stopped);
    assert_eq!(*lock(&rig.camera.log), ["start Open Record", "stop"]);
}

#[test]
fn program_frames_reach_the_camera_at_the_size_and_rate_it_asked_for() {
    let rig = rig();
    rig.camera.watched_at(Some(HD));
    rig.fed.start(&CameraName::default()).unwrap();
    wait_until("the canvas", || rig.canvases.count() == 1);
    assert_eq!(rig.canvases.format(0), HD);
    assert_eq!(rig.canvases.rate(0), FrameRate::FPS_60);
    // Said once the canvas is open, just after it is counted here.
    wait_until("the feed", || {
        rig.fed.feed().status() == FeedStatus::Feeding { format: HD }
    });
    for pts in 1..=5 {
        rig.canvases.send(0, pts);
    }
    wait_until("five frames", || rig.camera.pushed().len() == 5);
    assert_eq!(rig.camera.pushed(), [1, 2, 3, 4, 5]);
    assert_eq!(rig.fed.feed().frames_sent(), 5);
    assert_eq!(rig.fed.feed().frames_refused(), 0);

    // Stopping the camera closes the canvas before the camera stops.
    rig.fed.stop().unwrap();
    assert!(rig.canvases.stopped(0));
    assert_eq!(rig.fed.status(), VirtualCameraStatus::Ready);
    assert_eq!(rig.fed.feed().status(), FeedStatus::Stopped);
}

#[test]
fn another_format_opens_another_canvas_and_the_last_viewer_closes_it() {
    let rig = rig();
    rig.camera.watched_at(Some(HD));
    rig.fed.start(&CameraName::default()).unwrap();
    wait_until("the first canvas", || rig.canvases.count() == 1);

    rig.camera.watched_at(Some(SMALL));
    wait_until("the second canvas", || rig.canvases.count() == 2);
    assert!(rig.canvases.stopped(0));
    assert_eq!(rig.canvases.format(1), SMALL);
    assert_eq!(rig.canvases.rate(1), FrameRate::FPS_30);
    rig.canvases.send(1, 7);
    wait_until("a frame of the second canvas", || {
        rig.camera.pushed() == [7]
    });

    rig.camera.watched_at(None);
    wait_until("the canvas closed", || rig.canvases.stopped(1));
    wait_until("idle", || rig.fed.feed().status() == FeedStatus::Idle);
    assert_eq!(rig.canvases.count(), 2);

    // Back: a fresh canvas.
    rig.camera.watched_at(Some(SMALL));
    wait_until("the third canvas", || rig.canvases.count() == 3);
    rig.fed.stop().unwrap();
    assert!(rig.canvases.stopped(2));
}

#[test]
fn a_canvas_that_does_not_open_is_reported_then_tried_again() {
    let rig = rig();
    *lock(&rig.canvases.refuse) = 1;
    rig.camera.watched_at(Some(HD));
    rig.fed.start(&CameraName::default()).unwrap();
    wait_until("the failure", || {
        matches!(rig.fed.feed().status(), FeedStatus::Failed { .. })
    });
    assert_eq!(
        rig.fed.feed().status(),
        FeedStatus::Failed {
            reason: "No picture here.".into()
        }
    );
    // The camera still runs: its problem is what tells the user.
    assert_eq!(rig.fed.status(), VirtualCameraStatus::Running);
    assert_eq!(rig.fed.problem().as_deref(), Some("No picture here."));
    // Tried again after the retry delay: then it opens.
    wait_until("the canvas", || rig.canvases.count() == 1);
    wait_until("the feed", || {
        rig.fed.feed().status() == FeedStatus::Feeding { format: HD }
    });
    // Its picture is what ends the problem.
    rig.canvases.send(0, 1);
    wait_until("a picture", || rig.fed.problem().is_none());
    rig.fed.stop().unwrap();
}

#[test]
fn a_canvas_that_ends_is_reported_and_opened_again() {
    let rig = rig();
    rig.camera.watched_at(Some(SMALL));
    rig.fed.start(&CameraName::default()).unwrap();
    wait_until("the canvas", || rig.canvases.count() == 1);
    rig.canvases.end(0);
    wait_until("the report", || {
        rig.fed.feed().status()
            == FeedStatus::Failed {
                reason: CANVAS_ENDED.into(),
            }
    });
    assert!(rig.canvases.stopped(0));
    wait_until("a new canvas", || rig.canvases.count() == 2);
    rig.fed.stop().unwrap();
}

#[test]
fn refused_frames_are_counted_and_the_feed_goes_on() {
    let rig = rig();
    rig.camera.refuse.store(true, Ordering::SeqCst);
    rig.camera.watched_at(Some(SMALL));
    rig.fed.start(&CameraName::default()).unwrap();
    wait_until("the canvas", || rig.canvases.count() == 1);
    rig.canvases.send(0, 1);
    rig.canvases.send(0, 2);
    wait_until("two refusals", || rig.fed.feed().frames_refused() == 2);
    rig.camera.refuse.store(false, Ordering::SeqCst);
    rig.canvases.send(0, 3);
    wait_until("a frame", || rig.camera.pushed() == [3]);
    assert_eq!(rig.fed.feed().frames_sent(), 1);
    rig.fed.stop().unwrap();
}

#[test]
fn starting_twice_runs_one_feed_and_stop_returns_promptly() {
    let rig = rig();
    rig.camera.watched_at(Some(SMALL));
    rig.fed.start(&CameraName::default()).unwrap();
    rig.fed.feed().start().unwrap();
    wait_until("the canvas", || rig.canvases.count() == 1);
    std::thread::sleep(FAST.poll * 5);
    assert_eq!(rig.canvases.count(), 1);
    let asked = Instant::now();
    rig.fed.stop().unwrap();
    assert!(
        asked.elapsed() < Duration::from_secs(1),
        "{:?}",
        asked.elapsed()
    );
    rig.fed.stop().unwrap();
    assert_eq!(
        *lock(&rig.camera.log),
        ["start Open Record", "stop", "stop"]
    );
}

#[test]
fn a_camera_put_in_the_list_is_not_fed() {
    let camera = Arc::new(FakeCamera::default());
    camera.watched_at(Some(HD));
    let made = Arc::new(AtomicBool::new(false));
    let asked = Arc::clone(&made);
    let canvas: CameraCanvas = Arc::new(move |_| {
        asked.store(true, Ordering::SeqCst);
        Err("no canvas".into())
    });
    let program_feed = CameraFeed::new(Arc::clone(&camera) as _, canvas).with_timing(FAST);
    let fed = FedVirtualCamera::with_feed(Arc::clone(&camera) as _, program_feed);
    assert!(fed.list(&CameraName::default()).unwrap());
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(*lock(&camera.log), ["list Open Record"]);
    assert_eq!(fed.status(), VirtualCameraStatus::Ready);
    assert!(!made.load(Ordering::SeqCst), "nothing is composed");
}

#[test]
fn the_default_format_is_the_camera_s_default_type_while_it_runs() {
    struct Plain(AtomicBool);
    impl VirtualCameraPort for Plain {
        fn status(&self) -> VirtualCameraStatus {
            if self.0.load(Ordering::SeqCst) {
                VirtualCameraStatus::Running
            } else {
                VirtualCameraStatus::Ready
            }
        }
        fn start(&self, _name: &CameraName) -> Result<(), ApplicationError> {
            Ok(())
        }
        fn stop(&self) -> Result<(), ApplicationError> {
            Ok(())
        }
        fn push_frame(&self, _frame: &VideoFrame) -> Result<(), ApplicationError> {
            Ok(())
        }
    }
    let camera = Plain(AtomicBool::new(false));
    assert_eq!(camera.feed_format(), None);
    camera.0.store(true, Ordering::SeqCst);
    assert_eq!(camera.feed_format(), Some(CameraFeedFormat::DEFAULT));
    assert_eq!(
        CameraFeedFormat::DEFAULT,
        CameraFeedFormat {
            width: 1920,
            height: 1080,
            frame_rate: FrameRate::FPS_30
        }
    );
}

#[test]
fn a_canvas_that_goes_silent_is_said_failed_and_made_again() {
    let camera = Arc::new(FakeCamera::default());
    let canvases = Arc::new(Canvases::default());
    let made = Arc::clone(&canvases);
    let canvas: CameraCanvas = Arc::new(move |format| {
        Ok(Arc::new(FakeCanvas {
            format,
            canvases: Arc::clone(&made),
        }) as Arc<dyn VideoCapturePort>)
    });
    let program_feed = CameraFeed::new(Arc::clone(&camera) as _, canvas)
        .with_timing(FAST)
        .with_silence_limit(Duration::from_millis(50));
    let fed = FedVirtualCamera::with_feed(Arc::clone(&camera) as _, program_feed);
    camera.watched_at(Some(HD));
    fed.start(&CameraName::default()).unwrap();
    // As after a graphics reset: the canvas keeps its channel open and
    // composes nothing.
    wait_until("the failure", || {
        fed.feed().status()
            == FeedStatus::Failed {
                reason: CANVAS_ENDED.to_owned(),
            }
    });
    assert!(canvases.stopped(0));
    // It is silent too: what is said does not come and go with each try.
    wait_until("another canvas", || canvases.count() >= 2);
    assert_eq!(fed.problem().as_deref(), Some(CANVAS_ENDED));
    fed.stop().unwrap();
    assert_eq!(fed.problem(), None);
}
