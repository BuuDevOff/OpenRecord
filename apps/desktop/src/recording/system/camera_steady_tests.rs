//! The virtual camera keeps getting frames while sources of the scene are
//! slow: a video file that takes forever to open, a playlist whose
//! decoder stops half way and an image that is still loading hold back
//! their own picture, never the camera's (ADR-0332). On WARP, with a fake
//! camera; the slow sources wait until the test lets them go.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_application::ports::program::{
    StillImageLoader, VideoFileInfo, VideoFilePicture, VideoFileReader, VideoFileStream,
};
use openrecord_application::ports::virtual_camera::{
    CameraFeedFormat, CameraName, VirtualCameraPort, VirtualCameraStatus,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::virtual_camera::feed::{CameraFeed, FeedStatus, FeedTiming};
use openrecord_application::ApplicationError;
use openrecord_domain::source::{MediaPlaylist, SourceKind, SourceKindTag, VideoFile};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, Timestamp, VideoFrame,
};

use super::camera::format_canvas;
use super::SceneSource;
use crate::recording::graphics::AdapterPreference;
use crate::scene_inputs::stand_ins;

/// Generous: WARP is slow on a loaded machine.
const LONGEST: Duration = Duration::from_secs(90);

/// What the slow sources wait for, and how many wait.
#[derive(Default)]
struct Gate {
    open: AtomicBool,
    waiting: AtomicUsize,
}

impl Gate {
    fn wait(&self) {
        self.waiting.fetch_add(1, Ordering::SeqCst);
        while !self.open.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

/// Lets the slow sources go however the test ends.
struct Release(Arc<Gate>);

impl Drop for Release {
    fn drop(&mut self) {
        self.0.open.store(true, Ordering::SeqCst);
    }
}

fn white() -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 16,
        height: 9,
        stride: 64,
        data: Arc::from(vec![255; 64 * 9]),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

struct SlowImages(Arc<Gate>);

impl StillImageLoader for SlowImages {
    fn load(&self, _path: &Path) -> Result<VideoFrame, String> {
        self.0.wait();
        Ok(white())
    }
}

/// `opens.mp4` is slow to open, any other file to give its second
/// picture.
struct SlowVideos(Arc<Gate>);

impl VideoFileReader for SlowVideos {
    fn open(&self, path: &Path) -> Result<Box<dyn VideoFileStream>, String> {
        if path.ends_with("opens.mp4") {
            self.0.wait();
        }
        Ok(Box::new(SlowVideo {
            gate: Arc::clone(&self.0),
            pictures: 0,
        }))
    }
}

struct SlowVideo {
    gate: Arc<Gate>,
    pictures: u64,
}

impl VideoFileStream for SlowVideo {
    fn info(&self) -> VideoFileInfo {
        VideoFileInfo {
            width: 16,
            height: 9,
            duration_ns: None,
            has_audio: false,
        }
    }

    fn next_picture(&mut self) -> Result<Option<VideoFilePicture>, String> {
        if self.pictures == 1 {
            self.gate.wait();
        }
        let at_ns = self.pictures * 100_000_000;
        self.pictures += 1;
        Ok(Some(VideoFilePicture {
            at_ns,
            duration_ns: Some(100_000_000),
            frame: white(),
        }))
    }

    fn seek(&mut self, _at_ns: u64) -> Result<(), String> {
        Ok(())
    }
}

/// A camera watched at 320 × 180 that keeps the time of each frame.
#[derive(Default)]
struct Watched {
    frames: Mutex<Vec<Timestamp>>,
}

impl VirtualCameraPort for Watched {
    fn status(&self) -> VirtualCameraStatus {
        VirtualCameraStatus::Running
    }

    fn start(&self, _name: &CameraName) -> Result<(), ApplicationError> {
        Ok(())
    }

    fn stop(&self) -> Result<(), ApplicationError> {
        Ok(())
    }

    fn push_frame(&self, frame: &VideoFrame) -> Result<(), ApplicationError> {
        self.frames.lock().unwrap().push(frame.pts());
        Ok(())
    }

    fn feed_format(&self) -> Option<CameraFeedFormat> {
        Some(FORMAT)
    }
}

const FORMAT: CameraFeedFormat = CameraFeedFormat {
    width: 320,
    height: 180,
    frame_rate: FrameRate::FPS_30,
};

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + LONGEST;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn slow_sources_hold_back_their_own_picture_and_never_the_camera() {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Slow")).unwrap();
    scenes.set_active(scene).unwrap();
    for kind in [
        SourceKindTag::Color.default_kind(),
        SourceKind::Image {
            file: Some("loads.png".into()),
        },
        SourceKind::VideoFile(VideoFile {
            file: Some("opens.mp4".into()),
            ..VideoFile::default()
        }),
        SourceKind::MediaPlaylist(MediaPlaylist {
            files: vec!["stalls.mp4".into()],
            ..MediaPlaylist::default()
        }),
    ] {
        scenes.add_source(scene, kind, None).unwrap();
    }
    let gate = Arc::new(Gate::default());
    let _release = Release(Arc::clone(&gate));
    let source = SceneSource {
        scenes,
        images: Arc::new(SlowImages(Arc::clone(&gate))),
        reconnects: None,
        widgets: None,
    };
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    // The camera's own canvas, made here so that it is given the slow
    // reader, and fed to the camera by the camera's own feed.
    let canvas = stand_ins::with_videos(Arc::new(SlowVideos(Arc::clone(&gate))), || {
        format_canvas(AdapterPreference::Warp, &source, &clock, None, FORMAT)
    });
    let camera = Arc::new(Watched::default());
    let shown = canvas.clone();
    let feed = CameraFeed::new(
        Arc::clone(&camera) as _,
        Arc::new(move |_| Ok(Arc::new(canvas.clone()) as _)),
    )
    .with_timing(FeedTiming {
        poll: Duration::from_millis(10),
        retry: Duration::from_secs(1),
    });
    feed.start().unwrap();

    // Three sources wait, and the camera gets a picture on every slot
    // none the less: the colour and the playlist's first picture.
    wait_until("frames while the sources wait", || {
        camera.frames.lock().unwrap().len() >= 60
    });
    assert_eq!(gate.waiting.load(Ordering::SeqCst), 3, "all three wait");
    assert_eq!(shown.shown().layers, 2, "{:?}", shown.shown());
    assert_eq!(feed.status(), FeedStatus::Feeding { format: FORMAT });
    let frames = camera.frames.lock().unwrap().clone();
    assert!(
        frames
            .windows(2)
            .all(|pair| pair[0].as_nanos().unwrap() < pair[1].as_nanos().unwrap()),
        "a frame was sent twice or out of order"
    );

    // Each joins once it is ready, on the same canvas.
    gate.open.store(true, Ordering::SeqCst);
    wait_until("the slow sources drawn", || shown.shown().layers == 4);

    // Slow again, the feed still stops: nothing waits for a source.
    gate.open.store(false, Ordering::SeqCst);
    feed.stop();
    assert_eq!(feed.status(), FeedStatus::Stopped);
}
