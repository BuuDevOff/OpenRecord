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

use super::newest::Newest;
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

/// The shade newly drawn, if any, at each of 60 ticks a second when a frame comes at
/// each of `at` milliseconds, on ticks that start at `phase` ms.
fn drawn(at: &[u32], phase: f64) -> Vec<Option<u8>> {
    let tick = Duration::from_secs(1) / 60;
    let (sender, frames) = crossbeam_channel::bounded(at.len());
    let newest = Newest::follow(frames, tick);
    let mut coming = at.iter().zip(1_u8..).peekable();
    let mut shades = Vec::new();
    let mut now = phase;
    while coming.peek().is_some() {
        while let Some((at, shade)) = coming.next_if(|(at, _)| f64::from(**at) <= now) {
            let mut frame = change(shade);
            frame.capture_pts = Timestamp::from_nanos(i64::from(*at) * 1_000_000);
            sender.send(frame).unwrap();
        }
        shades.push(newest.take().map(|taken| match taken.frame {
            VideoFrame::Cpu { data, .. } => data[0],
            VideoFrame::Gpu { .. } => unreachable!("the test sends CPU frames"),
        }));
        now += tick.as_secs_f64() * 1_000.0;
    }
    shades
}

#[test]
fn a_reader_is_told_of_the_frames_that_come_after_it_asked() {
    let (sender, frames) = crossbeam_channel::bounded(4);
    let newest = Newest::follow(frames, Duration::from_millis(16));
    let (told, reads) = crossbeam_channel::bounded(1);
    newest.tell(&told);
    assert!(reads.try_recv().is_err(), "no frame came yet");
    sender.send(change(1)).unwrap();
    reads
        .recv_timeout(Duration::from_secs(5))
        .expect("told of the frame");
    assert!(newest.take().is_some(), "the frame is there once told");
}

#[test]
fn a_drawn_frame_goes_as_soon_as_a_newer_one_comes() {
    let (sender, frames) = crossbeam_channel::bounded(4);
    let newest = Newest::follow(frames, Duration::from_millis(16));
    let pixels: Arc<[u8]> = Arc::from(vec![1, 0, 0, 255].into_boxed_slice());
    let mut first = change(1);
    if let VideoFrame::Cpu { data, .. } = &mut first.frame {
        *data = Arc::clone(&pixels);
    }
    sender.send(first).unwrap();
    let drawn = newest.take().expect("the first frame").frame;
    newest.lay_by(drawn);
    let again = newest.take_back().expect("no other came: drawn again");
    newest.lay_by(again);
    assert_eq!(Arc::strong_count(&pixels), 2, "kept until the next");
    let (told, reads) = crossbeam_channel::bounded(1);
    newest.tell(&told);
    sender.send(change(2)).unwrap();
    reads.recv_timeout(Duration::from_secs(5)).expect("it came");
    assert_eq!(Arc::strong_count(&pixels), 1, "given back without a tick");
    assert!(newest.take_back().is_none());
    assert!(newest.take().is_some(), "the newer one takes its place");
}

/// 60 pictures a second as a screen composed at 100 Hz shows them.
#[test]
fn a_source_as_fast_as_the_ticks_has_every_picture_drawn_wherever_the_ticks_fall() {
    let at: Vec<u32> = (0..40)
        .flat_map(|n| [50 * n, 50 * n + 20, 50 * n + 40])
        .collect();
    let all: Vec<u8> = (1..=120).collect();
    for phase in 0..17 {
        let ticks = drawn(&at, f64::from(phase) + 0.5);
        // Until two frames wait at once, a tick may find none.
        let repeats = ticks.iter().filter(|shade| shade.is_none()).count();
        assert!(repeats <= 1, "phase {phase}: {repeats} repeats");
        let shades: Vec<u8> = ticks.into_iter().flatten().collect();
        assert!(shades.len() >= 118, "phase {phase}: {} drawn", shades.len());
        assert_eq!(shades, all[..shades.len()], "phase {phase}");
    }
}

#[test]
fn a_source_twice_as_fast_as_the_ticks_is_drawn_at_its_newest() {
    let at: Vec<u32> = (0..100).map(|n| n * 8).collect();
    for (tick, shade) in (0_u32..).zip(drawn(&at, 0.5)) {
        let now = 0.5 + f64::from(tick) * 1_000.0 / 60.0;
        let newest = at.iter().filter(|at| f64::from(**at) <= now).count();
        assert_eq!(shade.map(usize::from), Some(newest), "tick {tick}");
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
