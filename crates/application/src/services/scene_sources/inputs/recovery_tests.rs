//! A capture whose graphics device was lost opens again by itself, timed
//! by a manual clock, over a fake capture.

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use crossbeam_channel::Sender;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{CaptureTarget, SourceKind};
use openrecord_media_core::{FrameRate, ManualMediaClock, Timestamp, VideoFrame};

use super::recovery::{DEVICE_LOST, FIRST_PAUSE, MAX_TRIES};
use super::{solid_frame, InputPorts, Inputs, DISPLAY, WINDOW_REFUSED};
use crate::errors::ApplicationError;
use crate::ports::capture::{
    CaptureError, CaptureEvent, CaptureSourceId, CapturedVideoFrame, PermissionKind,
    PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use crate::ports::program::StillImageLoader;
use crate::services::scene::SceneService;

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

#[derive(Debug)]
struct Idle(VideoCaptureSourceDescriptor, Arc<AtomicBool>);

impl VideoCaptureSession for Idle {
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

    fn is_device_lost(&self) -> bool {
        self.1.load(Ordering::Relaxed)
    }
}

/// What the graphics device lets the port do.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Device {
    Works,
    Fails,
    Refused,
    /// The window itself is refused.
    NotThisOne,
}

/// One display, each session of which sends a picture at once.
struct Port {
    /// Whether the device of the sessions is gone, which only they can say.
    gone: Arc<AtomicBool>,
    device: Mutex<Device>,
    /// How many times it was asked to list its sources: one per try.
    tries: Mutex<u32>,
    /// The ends of the sessions opened.
    sessions: Mutex<Vec<(Sender<CapturedVideoFrame>, Sender<CaptureEvent>)>>,
}

#[async_trait]
impl VideoCapturePort for Port {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        *self.tries.lock().unwrap() += 1;
        Ok(vec![VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new("one"),
            kind: VideoSourceKind::Display,
            display_name: "Display".into(),
            native_resolution: None,
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        }])
    }

    async fn permission_state(
        &self,
        _kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        Ok(match *self.device.lock().unwrap() {
            Device::Refused => PermissionState::Denied,
            _ => PermissionState::Granted,
        })
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        _config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        match *self.device.lock().unwrap() {
            Device::Works => {}
            Device::NotThisOne => return Err(CaptureError::WindowRefused),
            Device::Fails | Device::Refused => {
                return Err(CaptureError::DeviceLost { recoverable: true });
            }
        }
        let (frame_tx, frames) = crossbeam_channel::bounded(1);
        let (event_tx, events) = crossbeam_channel::bounded(4);
        frame_tx
            .send(CapturedVideoFrame {
                frame: solid_frame(0xFFFF_FFFF),
                source: source.id.clone(),
                capture_pts: Timestamp::from_nanos(0),
                dropped_since_last: 0,
            })
            .unwrap();
        self.sessions.lock().unwrap().push((frame_tx, event_tx));
        Ok(VideoCaptureOpenResult {
            session: Box::new(Idle(source.clone(), Arc::clone(&self.gone))),
            frames,
            events,
        })
    }
}

struct Rig {
    source: SourceId,
    clock: Arc<ManualMediaClock>,
    port: Arc<Port>,
    inputs: Inputs,
    now: Duration,
}

impl Rig {
    /// The display shown, with its picture.
    fn shown() -> Self {
        let scenes = SceneService::in_memory();
        let scene = scenes.add_scene(Some("Main")).unwrap();
        let kind = SourceKind::Display {
            target: Some(CaptureTarget {
                key: "one".into(),
                label: "Display".into(),
            }),
            cursor: true,
        };
        let (source, _) = scenes.add_source(scene, kind, None).unwrap();
        let clock = Arc::new(ManualMediaClock::new());
        let port = Arc::new(Port {
            gone: Arc::default(),
            device: Mutex::new(Device::Works),
            tries: Mutex::new(0),
            sessions: Mutex::new(Vec::new()),
        });
        let mut inputs = Inputs::new(InputPorts {
            capture: Some(Arc::clone(&port) as _),
            capture_unavailable: String::new(),
            images: Arc::new(NoImages),
            frame_rate: FrameRate::FPS_30,
        })
        .with_clock(Arc::clone(&clock) as _);
        inputs.reconcile(&scenes.snapshot(), &HashSet::from([source]));
        let mut rig = Self {
            source,
            clock,
            port,
            inputs,
            now: Duration::ZERO,
        };
        rig.poll_until("the first picture", Self::drawn);
        rig
    }

    fn device(&self, device: Device) {
        *self.port.device.lock().unwrap() = device;
    }

    /// The running session says `event`.
    fn say(&mut self, event: CaptureEvent) {
        let sessions = self.port.sessions.lock().unwrap();
        sessions.last().unwrap().1.send(event).unwrap();
        drop(sessions);
        self.poll_until("the end of the picture", |rig| !rig.drawn());
    }

    fn pass(&mut self, time: Duration) {
        self.now += time;
        let nanos = i64::try_from(self.now.as_nanos()).unwrap();
        self.clock.set(Timestamp::from_nanos(nanos)).unwrap();
        self.inputs.poll();
    }

    fn drawn(&self) -> bool {
        !self.inputs.frames().0.is_empty()
    }

    fn tries(&self) -> u32 {
        *self.port.tries.lock().unwrap()
    }

    fn problem(&self) -> Option<String> {
        self.inputs
            .problems()
            .find(|(source, _)| *source == self.source)
            .map(|(_, reason)| reason.to_owned())
    }

    fn poll_until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        self.inputs.poll();
        while !done(self) {
            assert!(Instant::now() < deadline, "waited for {what}");
            std::thread::sleep(Duration::from_millis(2));
            self.inputs.poll();
        }
    }
}

#[test]
fn a_display_comes_back_by_itself_after_its_device_was_lost() {
    let mut rig = Rig::shown();
    for _ in 0..=MAX_TRIES {
        let before = rig.tries();
        rig.say(CaptureEvent::DeviceLost);
        assert_eq!(rig.problem().as_deref(), Some(DEVICE_LOST));
        rig.pass(FIRST_PAUSE.checked_sub(Duration::from_millis(1)).unwrap());
        assert_eq!(rig.tries(), before, "opened again too soon");
        rig.pass(Duration::from_millis(1));
        // A picture gives the next loss all its tries.
        rig.poll_until("the picture back", Rig::drawn);
        assert_eq!(rig.problem(), None);
        assert_eq!(rig.tries(), before + 1);
    }
}

#[test]
fn a_still_display_whose_device_is_gone_comes_back_too() {
    let mut rig = Rig::shown();
    // No picture comes and nothing is said, as on a display that does not
    // change: captures of CPU frames do not ask.
    rig.port.gone.store(true, Ordering::Relaxed);
    rig.pass(Duration::from_secs(1));
    assert!(rig.drawn());
    rig.inputs = std::mem::replace(
        &mut rig.inputs,
        Inputs::new(InputPorts {
            capture: None,
            capture_unavailable: String::new(),
            images: Arc::new(NoImages),
            frame_rate: FrameRate::FPS_30,
        }),
    )
    .with_gpu_frames();
    rig.pass(Duration::from_millis(1));
    assert_eq!(rig.problem().as_deref(), Some(DEVICE_LOST));
    rig.port.gone.store(false, Ordering::Relaxed);
    rig.pass(FIRST_PAUSE);
    rig.poll_until("the picture back", Rig::drawn);
    assert_eq!((rig.problem(), rig.tries()), (None, 2));
}

#[test]
fn a_device_that_stays_lost_is_tried_a_few_times_then_waits_for_reconnect() {
    let mut rig = Rig::shown();
    rig.device(Device::Fails);
    rig.say(CaptureEvent::DeviceLost);
    for tried in 1..=MAX_TRIES {
        assert_eq!(rig.problem().as_deref(), Some(DEVICE_LOST));
        rig.pass(Duration::from_secs(8));
        rig.poll_until("the answer of the try", |rig| rig.problem().is_some());
        assert_eq!(rig.tries(), 1 + tried);
    }
    assert_eq!(rig.problem().as_deref(), Some(DISPLAY.failed));
    rig.pass(Duration::from_secs(3_600));
    assert_eq!(rig.tries(), 1 + MAX_TRIES);
    assert_eq!(rig.problem().as_deref(), Some(DISPLAY.failed));
}

#[test]
fn a_closed_source_and_a_refusal_are_not_opened_again() {
    let mut rig = Rig::shown();
    rig.say(CaptureEvent::SourceClosed);
    rig.pass(Duration::from_secs(3_600));
    assert_eq!(rig.tries(), 1);
    assert_eq!(rig.problem().as_deref(), Some(DISPLAY.lost));

    for (device, said) in [
        (Device::Refused, DISPLAY.refused),
        (Device::NotThisOne, WINDOW_REFUSED),
    ] {
        let mut rig = Rig::shown();
        rig.device(device);
        rig.say(CaptureEvent::DeviceLost);
        rig.pass(FIRST_PAUSE);
        rig.poll_until("the refusal", |rig| rig.problem().is_some());
        assert_eq!(rig.problem().as_deref(), Some(said));
        rig.pass(Duration::from_secs(3_600));
        assert_eq!(rig.tries(), 2, "a refusal is never asked again");
    }
}
