//! A source edited while it is on air never leaves the canvas, and so
//! neither the recording, the stream nor the virtual camera (ADR-0295).
//! Every frame sent is looked at, whether composed for its slot or sent
//! again (ADR-0429): each fake that opens, decodes or draws waits until the
//! canvas sent a few frames more, so a picture dropped by the edit is
//! always seen missing.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{
    CaptureTarget, ChatWidget, MediaPlaylist, SlideTransition, Slides, Slideshow, SourceKind,
    SourceRegion, VideoFile, VideoModeChoice,
};
use openrecord_media_core::{ColorSpace, ManualMediaClock, PixelFormat, Timestamp};

use super::*;
use crate::ports::capture::{CaptureRegion, DisplayLayout};
use crate::ports::chat::WidgetLine;
use crate::ports::program::{VideoFileInfo, VideoFilePicture, VideoFileStream};
use crate::services::video_devices::fakes::{feeds_of, FakeCapture, FakeCatalog, CAMERA};

const CANVAS: CanvasFormat = crate::services::program_output::fakes::CANVAS;
const DISPLAY: &str = "display:1";

/// Frames the canvas sends while a fake makes a picture.
const FRAMES_MEANWHILE: usize = 5;

/// The shade of the one source of each frame sent, `None` when the frame
/// had no layer.
#[derive(Debug, Default)]
struct Sent(Mutex<Vec<Option<u8>>>);

impl Sent {
    fn len(&self) -> usize {
        self.0.lock().unwrap().len()
    }

    /// Wait until the canvas sent some frames more.
    fn meanwhile(&self) {
        let enough = self.len() + FRAMES_MEANWHILE;
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.len() < enough && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// Composes a picture that says whether it has a layer, and its shade.
#[derive(Debug)]
struct Recorder;

impl SceneComposer for Recorder {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn compose(
        &mut self,
        scene: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        let shade = scene
            .layers
            .first()
            .map(|layer| shade_of(&sources[layer.source]));
        let size = (CANVAS.width * CANVAS.height * 3 / 2) as usize;
        let mut picture = vec![0_u8; size];
        if let Some(shade) = shade {
            picture[..2].copy_from_slice(&[1, shade]);
        }
        Ok(VideoFrame::Cpu {
            format: CANVAS.pixel_format,
            width: CANVAS.width,
            height: CANVAS.height,
            stride: CANVAS.width,
            data: Arc::from(picture.into_boxed_slice()),
            color_space: CANVAS.color_space,
            pts,
        })
    }
}

/// A 2 × 2 frame whose every pixel starts with `shade`.
fn shaded(shade: u8) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 2,
        height: 2,
        stride: 8,
        data: Arc::from([shade, 0, 0, 255].repeat(4).into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

fn shade_of(frame: &VideoFrame) -> u8 {
    let VideoFrame::Cpu { data, .. } = frame else {
        panic!("a CPU frame");
    };
    data[0]
}

/// The number a path starts with.
fn number(path: &Path) -> u8 {
    let name = path.to_string_lossy();
    name.split('.').next().unwrap().parse().unwrap()
}

/// Everything the canvas opens, slowly: an image `<n>.png` of shade `n`,
/// a video `<n>.mp4` whose pictures, 100 ms apart, have the shades from
/// `n` on, a chat widget of the shade of its text size, and a display of
/// shade 1 with its cursor, 2 without, 3 for a region of it.
struct Slow(Arc<Sent>);

impl StillImageLoader for Slow {
    fn load(&self, path: &Path) -> Result<VideoFrame, String> {
        self.0.meanwhile();
        Ok(shaded(number(path)))
    }
}

struct Clip {
    first: u8,
    next: u8,
}

const CLIP_PICTURES: u8 = 50;

impl VideoFileReader for Slow {
    fn open(&self, path: &Path) -> Result<Box<dyn VideoFileStream>, String> {
        self.0.meanwhile();
        Ok(Box::new(Clip {
            first: number(path),
            next: 0,
        }))
    }
}

impl VideoFileStream for Clip {
    fn info(&self) -> VideoFileInfo {
        VideoFileInfo {
            width: 2,
            height: 2,
            duration_ns: Some(u64::from(CLIP_PICTURES) * 100_000_000),
            has_audio: false,
        }
    }

    fn next_picture(&mut self) -> Result<Option<VideoFilePicture>, String> {
        let index = self.next;
        self.next = self.next.saturating_add(1);
        Ok((index < CLIP_PICTURES).then(|| VideoFilePicture {
            at_ns: u64::from(index) * 100_000_000,
            duration_ns: Some(100_000_000),
            frame: shaded(self.first + index),
        }))
    }

    fn seek(&mut self, at_ns: u64) -> Result<(), String> {
        let index = u8::try_from(at_ns / 100_000_000).unwrap_or(u8::MAX);
        self.next = index.min(CLIP_PICTURES - 1);
        Ok(())
    }
}

impl ChatWidgetRenderer for Slow {
    fn render(&self, widget: &ChatWidget, _: &[WidgetLine]) -> Result<VideoFrame, String> {
        self.0.meanwhile();
        Ok(shaded(u8::try_from(widget.font_px).unwrap()))
    }
}

/// A session that sent its one picture: a display that stands still.
struct Still {
    source: VideoCaptureSourceDescriptor,
    _frames: Sender<CapturedVideoFrame>,
}

impl fmt::Debug for Still {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Still").finish_non_exhaustive()
    }
}

impl VideoCaptureSession for Still {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.source
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

fn still(source: &VideoCaptureSourceDescriptor, shade: u8) -> VideoCaptureOpenResult {
    let (sender, frames) = bounded(1);
    let (_, events) = bounded(1);
    sender
        .send(CapturedVideoFrame {
            frame: shaded(shade),
            source: source.id.clone(),
            capture_pts: Timestamp::from_nanos(0),
            dropped_since_last: 0,
        })
        .unwrap();
    VideoCaptureOpenResult {
        session: Box::new(Still {
            source: source.clone(),
            _frames: sender,
        }),
        frames,
        events,
    }
}

#[async_trait]
impl VideoCapturePort for Slow {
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
        self.0.meanwhile();
        Ok(still(source, if config.capture_cursor { 1 } else { 2 }))
    }
}

#[async_trait]
impl RegionCapturePort for Slow {
    async fn display_layout(&self) -> Result<Vec<DisplayLayout>, ApplicationError> {
        Ok(Vec::new())
    }

    async fn open_region(
        &self,
        source: &VideoCaptureSourceDescriptor,
        _config: VideoCaptureConfig,
        _region: CaptureRegion,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.0.meanwhile();
        Ok(still(source, 3))
    }
}

/// A canvas on air with one source, and the test's clock.
struct OnAir {
    scenes: Arc<SceneService>,
    source: SourceId,
    clock: Arc<ManualMediaClock>,
    sent: Arc<Sent>,
    opened: VideoCaptureOpenResult,
}

impl OnAir {
    /// Start with a source of `kind` and wait until it shows `shade`.
    fn with(kind: SourceKind, shade: u8) -> Self {
        let on_air = Self::showing(kind, None);
        on_air.wait_for(shade);
        on_air
    }

    /// Start with a source of `kind`, cameras opened by `devices`.
    fn showing(kind: SourceKind, devices: Option<Arc<VideoDeviceFeeds>>) -> Self {
        let scenes = Arc::new(SceneService::in_memory());
        let scene = scenes.add_scene(Some("Main")).unwrap();
        scenes.set_active(scene).unwrap();
        let (source, _) = scenes.add_source(scene, kind, None).unwrap();
        let sent = Arc::new(Sent::default());
        let slow = Arc::new(Slow(Arc::clone(&sent)));
        let clock = Arc::new(ManualMediaClock::new());
        let mut canvas = ProgramCanvas::new(
            Arc::clone(&scenes),
            CanvasPorts {
                capture: Some(Arc::clone(&slow) as _),
                capture_unavailable: String::new(),
                images: Arc::clone(&slow) as _,
                composer: Arc::new(move |_| Ok(Box::new(Recorder) as _)),
            },
            CanvasConfig {
                canvas: CANVAS,
                background: [0, 0, 0],
            },
            Arc::clone(&clock) as _,
        )
        .with_video_files(Arc::clone(&slow) as _)
        .with_region_capture(Arc::clone(&slow) as _)
        .with_chat(Arc::new(ChatService::default()), slow);
        if let Some(devices) = devices {
            canvas = canvas.with_video_devices(&devices);
        }
        let config = VideoCaptureConfig {
            frame_rate: FrameRate { num: 200, den: 1 },
            frame_queue_capacity: 4_096,
            ..VideoCaptureConfig::default()
        };
        let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
        opened.session.start().unwrap();
        // Ends with the canvas, which holds the other end.
        let (frames, seen) = (opened.frames.clone(), Arc::clone(&sent));
        std::thread::spawn(move || {
            for sent in frames {
                let VideoFrame::Cpu { data, .. } = sent.frame else {
                    panic!("a CPU frame");
                };
                seen.0
                    .lock()
                    .unwrap()
                    .push((data[0] == 1).then_some(data[1]));
            }
        });
        Self {
            scenes,
            source,
            clock,
            sent,
            opened,
        }
    }

    fn at_ms(&self, ms: i64) {
        self.clock
            .set(Timestamp::from_nanos(ms * 1_000_000))
            .unwrap();
    }

    /// Wait until the newest frame shows `shade`.
    fn wait_for(&self, shade: u8) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let last = self.sent.0.lock().unwrap().last().copied();
            if last == Some(Some(shade)) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "waited for {shade}, last {last:?}"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Edit the source, wait until it shows `shade` for a while, and
    /// return the shades seen since the edit, repeats left out.
    fn edit(&self, change: impl FnOnce(&SceneService, SourceId), shade: u8) -> Vec<Option<u8>> {
        let from = self.sent.len();
        change(&self.scenes, self.source);
        self.sent.meanwhile();
        self.wait_for(shade);
        self.sent.meanwhile();
        let mut seen = self.sent.0.lock().unwrap()[from..].to_vec();
        let missing = seen.iter().filter(|shade| shade.is_none()).count();
        assert_eq!(missing, 0, "frames without the source: {seen:?}");
        seen.dedup();
        seen
    }

    fn set_kind(&self, kind: SourceKind, shade: u8) -> Vec<Option<u8>> {
        self.edit(
            |scenes, source| {
                scenes.set_source_kind(source, kind, None).unwrap();
            },
            shade,
        )
    }

    fn stop(mut self) {
        self.opened.session.stop().unwrap();
    }
}

#[test]
fn a_slideshow_edited_on_air_stays_on_its_image() {
    let show = |files: &[&str], slide_ms| {
        SourceKind::Slideshow(Slideshow {
            slides: Slides::Files(files.iter().map(|&file| file.to_owned()).collect()),
            slide_ms,
            transition: SlideTransition::Cut,
            ..Slideshow::default()
        })
    };
    let on_air = OnAir::with(show(&["10.png", "20.png", "30.png"], 1_000), 10);
    on_air.at_ms(1_200);
    on_air.wait_for(20);
    // Another duration, then another image in the list: the image shown
    // stays, and gives way when its own time is over.
    let seen = on_air.set_kind(show(&["10.png", "20.png", "30.png"], 2_000), 20);
    assert_eq!(seen, [Some(20)]);
    let more = show(&["5.png", "10.png", "20.png", "30.png"], 2_000);
    assert_eq!(on_air.set_kind(more, 20), [Some(20)]);
    on_air.at_ms(2_900);
    on_air.sent.meanwhile();
    on_air.wait_for(20);
    on_air.at_ms(3_000);
    on_air.wait_for(30);
    // Its image removed, the next one still listed takes its place; and
    // so does the first one of a wholly new list.
    let without = show(&["5.png", "10.png", "20.png"], 2_000);
    assert_eq!(on_air.set_kind(without, 5), [Some(30), Some(5)]);
    let new = show(&["40.png", "50.png"], 2_000);
    assert_eq!(on_air.set_kind(new, 40), [Some(5), Some(40)]);
    on_air.stop();
}

#[test]
fn a_video_edited_on_air_goes_on_and_another_file_replaces_its_picture() {
    let clip = VideoFile {
        file: Some("10.mp4".into()),
        ..VideoFile::default()
    };
    let on_air = OnAir::with(SourceKind::VideoFile(clip.clone()), 10);
    on_air.at_ms(1_250);
    on_air.wait_for(22);
    let switched = VideoFile {
        looping: false,
        restart_on_activate: false,
        ..clip.clone()
    };
    let seen = on_air.set_kind(SourceKind::VideoFile(switched), 22);
    assert_eq!(seen, [Some(22)]);
    let other = VideoFile {
        file: Some("100.mp4".into()),
        ..clip
    };
    let seen = on_air.set_kind(SourceKind::VideoFile(other), 100);
    assert_eq!(seen, [Some(22), Some(100)]);
    on_air.stop();
}

#[test]
fn a_playlist_edited_on_air_goes_on_with_its_file() {
    let list = |files: &[&str], looping| {
        SourceKind::MediaPlaylist(MediaPlaylist {
            files: files.iter().map(|&file| file.to_owned()).collect(),
            looping,
            ..MediaPlaylist::default()
        })
    };
    let on_air = OnAir::with(list(&["10.mp4", "100.mp4"], true), 10);
    on_air.at_ms(6_250);
    on_air.wait_for(112);
    // A file added before the one playing, and looping switched off.
    let seen = on_air.set_kind(list(&["60.mp4", "10.mp4", "100.mp4"], false), 112);
    assert_eq!(seen, [Some(112)]);
    on_air.at_ms(6_350);
    on_air.wait_for(113);
    // The file playing taken off the list: the next one, the first here.
    let seen = on_air.set_kind(list(&["60.mp4", "10.mp4"], false), 60);
    assert_eq!(seen, [Some(113), Some(60)]);
    on_air.stop();
}

#[test]
fn a_chat_widget_edited_on_air_keeps_its_last_drawing() {
    let widget = |font_px, height| {
        SourceKind::ChatWidget(ChatWidget {
            font_px,
            size: Size::new(300, height),
            ..ChatWidget::default()
        })
    };
    let on_air = OnAir::with(widget(20, 200), 20);
    let seen = on_air.set_kind(widget(40, 400), 40);
    assert_eq!(seen, [Some(20), Some(40)]);
    on_air.stop();
}

fn display(cursor: bool) -> SourceKind {
    SourceKind::Display {
        target: Some(CaptureTarget {
            key: DISPLAY.into(),
            label: "Display".into(),
        }),
        cursor,
    }
}

#[test]
fn a_capture_edited_on_air_keeps_its_last_picture() {
    let on_air = OnAir::with(display(true), 1);
    assert_eq!(on_air.set_kind(display(false), 2), [Some(1), Some(2)]);
    let region = Some(SourceRegion::new(0, 0, 64, 64));
    let seen = on_air.edit(
        |scenes, source| {
            scenes.set_source_region(source, region, None).unwrap();
        },
        3,
    );
    assert_eq!(seen, [Some(2), Some(3)]);
    on_air.stop();
}

/// A camera is one device: its former session ends before the one in the
/// new format opens, and nothing of that is seen.
#[test]
fn a_camera_whose_format_changes_on_air_keeps_its_last_picture() {
    let camera = |mode| SourceKind::VideoDevice {
        device: Some(CaptureTarget {
            key: CAMERA.into(),
            label: "Camera".into(),
        }),
        mode,
    };
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let feeds = Arc::new(feeds_of(&catalog, &capture));
    // The fake's pictures are numbered, so any one will do.
    let on_air = OnAir::showing(camera(None), Some(feeds));
    let wait = |what: &str, done: &dyn Fn() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(Instant::now() < deadline, "waited for {what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    let pictured = || matches!(on_air.sent.0.lock().unwrap().last(), Some(Some(_)));
    wait("the camera", &pictured);
    let from = on_air.sent.len();
    let small = VideoModeChoice {
        width: 640,
        height: 480,
        frame_rate: FrameRate::FPS_30,
    };
    on_air
        .scenes
        .set_source_kind(on_air.source, camera(Some(small)), None)
        .unwrap();
    wait("the new format", &|| capture.device().opened.len() == 2);
    let reads = capture.device().reads;
    wait("its pictures", &|| capture.device().reads != reads);
    on_air.sent.meanwhile();
    let seen = on_air.sent.0.lock().unwrap()[from..].to_vec();
    let missing = seen.iter().filter(|shade| shade.is_none()).count();
    assert_eq!(missing, 0, "frames without the camera of {}", seen.len());
    on_air.stop();
}
