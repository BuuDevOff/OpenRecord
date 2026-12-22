//! The last change of a display that changes faster than it is drawn is
//! the one drawn, through a fake capture that sends synthetic frames.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use crossbeam_channel::Sender;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{CaptureTarget, SourceKind};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};

use super::{InputPorts, Inputs, State};
use crate::ports::capture::{
    CaptureError, CaptureSourceId, CapturedVideoFrame, PermissionKind, PermissionState,
    VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCapturePort,
    VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use crate::ports::program::StillImageLoader;
use crate::services::scene::SceneService;
use crate::ApplicationError;

const DISPLAY: &str = "display:1";

/// No still images here.
struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".to_owned())
    }
}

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

/// One display, whose frames the test sends through the queue the inputs
/// asked for.
#[derive(Default)]
struct Screen {
    frames: Mutex<Option<Sender<CapturedVideoFrame>>>,
}

#[async_trait]
impl VideoCapturePort for Screen {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new(DISPLAY),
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
        Ok(PermissionState::Granted)
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        let (sender, frames) = crossbeam_channel::bounded(config.frame_queue_capacity);
        let (_, events) = crossbeam_channel::bounded(1);
        *self.frames.lock().unwrap() = Some(sender);
        Ok(VideoCaptureOpenResult {
            session: Box::new(Quiet(source.clone())),
            frames,
            events,
        })
    }
}

/// A 1 x 1 frame of blue `shade`.
fn change(shade: u8) -> CapturedVideoFrame {
    let at = Timestamp::from_nanos(i64::from(shade));
    CapturedVideoFrame {
        frame: VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 1,
            height: 1,
            stride: 4,
            data: Arc::from(vec![shade, 0, 0, 255].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: at,
        },
        source: CaptureSourceId::new(DISPLAY),
        capture_pts: at,
        dropped_since_last: 0,
    }
}

fn shade_of(inputs: &Inputs, source: SourceId) -> Option<u8> {
    let (frames, infos) = inputs.frames();
    match frames.get(infos.get(&source)?.index)? {
        VideoFrame::Cpu { data, .. } => data.first().copied(),
        VideoFrame::Gpu { .. } => None,
    }
}

#[test]
fn the_last_change_between_two_ticks_is_the_one_drawn() {
    let scenes = SceneService::in_memory();
    let scene = scenes.add_scene(Some("Main")).unwrap();
    let kind = SourceKind::Display {
        target: Some(CaptureTarget {
            key: DISPLAY.into(),
            label: "Display".into(),
        }),
        cursor: true,
    };
    let (source, _) = scenes.add_source(scene, kind, None).unwrap();
    let screen = Arc::new(Screen::default());
    let mut inputs = Inputs::new(InputPorts {
        capture: Some(Arc::clone(&screen) as _),
        capture_unavailable: "No capture here.".into(),
        images: Arc::new(NoImages),
        frame_rate: FrameRate::FPS_30,
    });
    inputs.reconcile(&scenes.snapshot(), &HashSet::from([source]));
    let deadline = Instant::now() + Duration::from_secs(30);
    while !matches!(inputs.entries[&source].state, State::Live(_)) {
        assert!(Instant::now() < deadline, "the display never opened");
        std::thread::sleep(Duration::from_millis(2));
        inputs.poll();
    }
    // Ten changes and no tick between them, more than the queue holds. A
    // capture would drop what does not fit; here the test waits for room,
    // which only the input makes.
    let frames = screen.frames.lock().unwrap().take().unwrap();
    for shade in 1..=10 {
        frames
            .send_timeout(change(shade), Duration::from_secs(30))
            .expect("the input leaves room for the last change");
    }
    inputs.poll();
    assert_eq!(shade_of(&inputs, source), Some(10));
    // The display stays still: the last change stays drawn.
    inputs.poll();
    assert_eq!(shade_of(&inputs, source), Some(10));
}
