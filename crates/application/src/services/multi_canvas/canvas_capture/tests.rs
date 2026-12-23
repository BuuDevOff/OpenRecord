//! A camera that opens once, read by two canvases at different rates.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use crossbeam_channel::{bounded, Sender};
use futures::executor::block_on;
use openrecord_domain::canvas::CanvasSet;
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

use super::*;
use crate::in_memory::InMemoryPreferencesStore;
use crate::ports::capture::{
    CaptureSourceId, CapturedVideoFrame, VideoCaptureMetricsSnapshot, VideoCaptureSession,
    VideoSourceKind,
};

const CAMERA: &str = "camera:one";
const WAIT: Duration = Duration::from_secs(30);

fn camera() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new(CAMERA),
        kind: VideoSourceKind::Camera,
        display_name: String::new(),
        native_resolution: None,
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

fn frame(at: i64) -> CapturedVideoFrame {
    CapturedVideoFrame {
        frame: VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 1,
            height: 1,
            stride: 4,
            data: Arc::from(vec![0_u8; 4].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(at),
        },
        source: CaptureSourceId::new(CAMERA),
        capture_pts: Timestamp::from_nanos(at),
        dropped_since_last: 0,
    }
}

/// A camera: a second open while a session lives is refused, as a
/// device in use is. It keeps the rate of every open.
#[derive(Default)]
struct Camera {
    opens: AtomicUsize,
    live: Arc<AtomicUsize>,
    rates: Mutex<Vec<FrameRate>>,
    frames: Mutex<Option<Sender<CapturedVideoFrame>>>,
}

struct CameraSession {
    descriptor: VideoCaptureSourceDescriptor,
    live: Arc<AtomicUsize>,
    open: bool,
}

impl std::fmt::Debug for CameraSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CameraSession").finish_non_exhaustive()
    }
}

impl VideoCaptureSession for CameraSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        if std::mem::replace(&mut self.open, false) {
            self.live.fetch_sub(1, Ordering::SeqCst);
        }
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

impl Drop for CameraSession {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[async_trait]
impl VideoCapturePort for Camera {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![camera()])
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
        if self.live.load(Ordering::SeqCst) > 0 {
            return Err(CaptureError::InitializationFailed(
                "the camera is in use".into(),
            ));
        }
        self.live.fetch_add(1, Ordering::SeqCst);
        self.opens.fetch_add(1, Ordering::SeqCst);
        self.rates.lock().unwrap().push(config.frame_rate);
        let (frames_tx, frames) = bounded(4);
        let (_events_tx, events) = bounded(4);
        *self.frames.lock().unwrap() = Some(frames_tx);
        Ok(VideoCaptureOpenResult {
            session: Box::new(CameraSession {
                descriptor: source.clone(),
                live: Arc::clone(&self.live),
                open: true,
            }),
            frames,
            events,
        })
    }
}

fn config(rate: FrameRate) -> VideoCaptureConfig {
    VideoCaptureConfig {
        frame_rate: rate,
        capture_cursor: false,
        frame_queue_capacity: 2,
        event_queue_capacity: 8,
    }
}

/// The standard set with the PC canvas at 60 fps, the Mobile one at 30.
fn sixty_and_thirty() -> CanvasSet {
    let mut set = CanvasSet::standard();
    let mobile = set.canvases()[1].id();
    set.set_frame_rate(mobile, FrameRate::FPS_30).unwrap();
    set
}

#[test]
fn the_fastest_rate_is_that_of_the_fastest_enabled_canvas() {
    let set = sixty_and_thirty();
    assert_eq!(fastest_of(&set), Some(FrameRate::FPS_60));
    let mut pc_off = set.clone();
    let pc = pc_off.canvases()[0].id();
    let mobile = pc_off.canvases()[1].id();
    pc_off.set_enabled(pc, false).unwrap();
    assert_eq!(fastest_of(&pc_off), Some(FrameRate::FPS_30));
    // The last enabled canvas cannot be turned off.
    assert!(pc_off.set_enabled(mobile, false).is_err());

    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let fastest = fastest_enabled(Arc::clone(&preferences) as Arc<dyn PreferencesStore>);
    // No set saved: the standard one, both canvases at 60 fps.
    assert_eq!(fastest(), Some(FrameRate::FPS_60));
    preferences.save_canvas_set(Some(&pc_off)).unwrap();
    assert_eq!(fastest(), Some(FrameRate::FPS_30));
}

#[test]
fn a_camera_two_canvases_read_at_different_rates_opens_once() {
    let inner = Arc::new(Camera::default());
    let port = CanvasCapturePort::new(
        Arc::clone(&inner) as Arc<dyn VideoCapturePort>,
        Arc::new(|| Some(FrameRate::FPS_60)),
    );
    // The PC canvas asks at 60 fps, the Mobile one at 30.
    let mut pc = block_on(port.open(&camera(), config(FrameRate::FPS_60))).unwrap();
    let mut mobile = block_on(port.open(&camera(), config(FrameRate::FPS_30))).unwrap();
    pc.session.start().unwrap();
    mobile.session.start().unwrap();
    assert_eq!(inner.opens.load(Ordering::SeqCst), 1);
    assert_eq!(*inner.rates.lock().unwrap(), [FrameRate::FPS_60]);

    // Both read the camera's frames.
    let sender = inner.frames.lock().unwrap().clone().unwrap();
    sender.send(frame(1)).unwrap();
    assert_eq!(
        pc.frames
            .recv_timeout(WAIT)
            .unwrap()
            .capture_pts
            .as_nanos()
            .ok(),
        Some(1)
    );
    assert_eq!(
        mobile
            .frames
            .recv_timeout(WAIT)
            .unwrap()
            .capture_pts
            .as_nanos()
            .ok(),
        Some(1)
    );

    // The camera closes with the last canvas that reads it.
    pc.session.stop().unwrap();
    assert_eq!(inner.live.load(Ordering::SeqCst), 1);
    mobile.session.stop().unwrap();
    assert_eq!(inner.live.load(Ordering::SeqCst), 0);
}

#[test]
fn without_the_canvas_port_the_slower_canvas_opens_the_camera_again_and_is_refused() {
    let inner = Arc::new(Camera::default());
    let port = SharedCapturePort::new(Arc::clone(&inner) as Arc<dyn VideoCapturePort>);
    let pc = block_on(port.open(&camera(), config(FrameRate::FPS_60))).unwrap();
    let mobile = block_on(port.open(&camera(), config(FrameRate::FPS_30)));
    assert!(mobile.is_err(), "a second session of the camera");
    drop(pc);
}

#[test]
fn an_open_faster_than_every_canvas_keeps_its_own_rate() {
    let inner = Arc::new(Camera::default());
    let port = CanvasCapturePort::new(
        Arc::clone(&inner) as Arc<dyn VideoCapturePort>,
        Arc::new(|| Some(FrameRate::FPS_30)),
    );
    let opened = block_on(port.open(&camera(), config(FrameRate::FPS_60))).unwrap();
    assert_eq!(*inner.rates.lock().unwrap(), [FrameRate::FPS_60]);
    drop(opened);
    // Without a rate to raise to, each open keeps its own.
    let port = CanvasCapturePort::new(
        Arc::clone(&inner) as Arc<dyn VideoCapturePort>,
        Arc::new(|| None),
    );
    let opened = block_on(port.open(&camera(), config(FrameRate::FPS_30))).unwrap();
    assert_eq!(
        *inner.rates.lock().unwrap(),
        [FrameRate::FPS_60, FrameRate::FPS_30]
    );
    drop(opened);
}
