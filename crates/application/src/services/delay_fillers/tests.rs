//! Tests of the fillers (`TASK.md` 17.7b): which picture and which sound of
//! a file each moment of the clip gets, and a scene drawn from a copy with
//! its captures left out.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use openrecord_domain::source::SourceKindTag;

use super::*;
use crate::in_memory::InMemorySceneLibrary;
use crate::ports::compositor::{CompositorError, Scene as LayerScene};
use crate::ports::encoding::{GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec};
use crate::ports::program::video_file::VideoFileInfo;
use crate::services::scene::SceneCollections;

fn config(fps: u32) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: VideoCodec::H264,
        input_pixel_format: PixelFormat::Nv12,
        width: 64,
        height: 36,
        frame_rate: FrameRate { num: fps, den: 1 },
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantBitrate {
            bitrate_kbps: 1_000,
            buffer_ms: 1_000,
        },
        gop: GopConfig {
            keyframe_interval_frames: 60,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::Fast,
        latency: LatencyMode::LowLatency,
    }
}

fn frame(value: u8) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 1,
        height: 1,
        stride: 4,
        data: Arc::from(vec![value; 4]),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 1),
    }
}

fn value(frame: &VideoFrame) -> u8 {
    let VideoFrame::Cpu { data, .. } = frame else {
        panic!("a CPU frame")
    };
    data[0]
}

/// Pictures 1 to 5 at 10 fps with a gap: 0, 100, 200, 300 and 600 ms.
struct File {
    next: usize,
}

const SHOWN_MS: [u64; 5] = [0, 100, 200, 300, 600];

impl VideoFileStream for File {
    fn info(&self) -> VideoFileInfo {
        VideoFileInfo {
            width: 1,
            height: 1,
            duration_ns: Some(700_000_000),
            has_audio: true,
        }
    }

    fn next_picture(&mut self) -> Result<Option<VideoFilePicture>, String> {
        let Some(at) = SHOWN_MS.get(self.next) else {
            return Ok(None);
        };
        self.next += 1;
        Ok(Some(VideoFilePicture {
            at_ns: at * 1_000_000,
            duration_ns: Some(100_000_000),
            frame: frame(u8::try_from(self.next).unwrap()),
        }))
    }

    fn seek(&mut self, _at_ns: u64) -> Result<(), String> {
        unreachable!("read from its start")
    }

    fn skip_to(&mut self, _at_ns: u64) {}
}

struct Sound {
    at: usize,
}

impl DecodedAudio for Sound {
    /// The frame's number on the left, its opposite on the right; 1000
    /// frames.
    #[allow(clippy::cast_precision_loss)]
    fn read(&mut self, out: &mut [f32]) -> Result<usize, String> {
        let mut read = 0;
        for frame in out.as_chunks_mut::<2>().0 {
            if self.at == 1_000 {
                break;
            }
            frame[0] = self.at as f32;
            frame[1] = -(self.at as f32) * 0.5;
            self.at += 1;
            read += 1;
        }
        Ok(read)
    }

    fn seek(&mut self, _frame: u64) -> Result<(), String> {
        unreachable!("read from its start")
    }
}

/// Every reader of the tests.
struct Files;

impl StillImageLoader for Files {
    fn load(&self, path: &Path) -> Result<VideoFrame, String> {
        if path.ends_with("gone.png") {
            return Err("The picture cannot be read.".to_owned());
        }
        Ok(frame(77))
    }
}

impl VideoFileReader for Files {
    fn open(&self, _path: &Path) -> Result<Box<dyn VideoFileStream>, String> {
        Ok(Box::new(File { next: 0 }))
    }
}

impl AudioFileDecoder for Files {
    fn open(&self, _path: &Path) -> Result<Box<dyn DecodedAudio>, String> {
        Ok(Box::new(Sound { at: 0 }))
    }
}

fn media(scenes: Option<FillerScenes>) -> FillerMedia {
    FillerMedia {
        images: Arc::new(Files),
        videos: Arc::new(Files),
        sounds: Some(Arc::new(Files)),
        scenes,
    }
}

fn file(name: &str) -> DelayFiller {
    DelayFiller::Media(name.into())
}

#[test]
fn a_replay_opens_nothing_and_a_picture_is_held() {
    let media = media(None);
    assert!(media
        .open(&DelayFiller::Replay, &config(30))
        .unwrap()
        .is_none());
    let mut held = media.open(&file("brb.PNG"), &config(30)).unwrap().unwrap();
    assert_eq!(held.frames, 60);
    for index in [0, 59, 500] {
        assert_eq!(value(&held.media.picture(index).unwrap().unwrap()), 77);
    }
    let error = media.open(&file("gone.png"), &config(30)).unwrap_err();
    assert_eq!(error, "The picture cannot be read.");
}

#[test]
fn a_video_shows_its_picture_of_each_moment_and_ends_with_its_last() {
    let mut video = media(None)
        .open(&file("loop.mp4"), &config(20))
        .unwrap()
        .unwrap();
    assert_eq!(video.frames, 20 * MAX_FILLER_SECONDS);
    let mut shown = Vec::new();
    while let Some(picture) = video
        .media
        .picture(u32::try_from(shown.len()).unwrap())
        .unwrap()
    {
        shown.push(value(&picture));
    }
    // Every 50 ms up to 700 ms: each picture twice, the fourth over the
    // hole after it.
    assert_eq!(shown, [1, 1, 2, 2, 3, 3, 4, 4, 4, 4, 4, 4, 5, 5]);
}

#[test]
#[allow(clippy::cast_precision_loss)]
fn the_sound_of_a_video_plays_on_the_streams_channels_then_falls_silent() {
    let mut stereo = media(None)
        .open(&file("a.mp4"), &config(30))
        .unwrap()
        .unwrap();
    let mut out = vec![0.0; 1_024 * 2];
    stereo.media.sound(0, 48_000, 2, &mut out).unwrap();
    assert_eq!((out[2 * 999], out[2 * 999 + 1]), (999.0, -499.5));
    assert!(
        out[2_000..].iter().all(|sample| *sample == 0.0),
        "past its end"
    );

    let mut mono = media(None)
        .open(&file("a.mp4"), &config(30))
        .unwrap()
        .unwrap();
    let mut out = vec![0.0; 600];
    mono.media.sound(0, 48_000, 1, &mut out).unwrap();
    assert_eq!(out[400], 100.0);
    mono.media.sound(600, 48_000, 1, &mut out).unwrap();
    assert_eq!(out[10], 610.0 * 0.25, "where it was left");
    // Another rate than the decoder's: silent rather than at a wrong pitch.
    let mut out = vec![0.0; 100];
    mono.media.sound(1_200, 44_100, 1, &mut out).unwrap();
    assert!(out.iter().all(|sample| *sample == 0.0));
}

/// Counts the layers it is given, and keeps the last scene.
#[derive(Default)]
struct Renderer {
    draws: AtomicUsize,
    layers: Mutex<Vec<usize>>,
    last: Mutex<Option<LayerScene>>,
}

impl PreviewRenderer for Renderer {
    fn render(
        &self,
        scene: &LayerScene,
        _sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        self.draws.fetch_add(1, Ordering::SeqCst);
        self.layers.lock().unwrap().push(scene.layers.len());
        *self.last.lock().unwrap() = Some(scene.clone());
        Ok(vec![9; (width * height * 4) as usize])
    }
}

fn scene_filler(scene: SceneId, collection: Option<CollectionKey>) -> DelayFiller {
    DelayFiller::Scene { scene, collection }
}

/// Scene identifiers are per collection (ADR-0129), and what fills a delay
/// leaves at once: the scene of another collection must not.
#[test]
fn a_scene_chosen_in_one_collection_does_not_play_another_ones() {
    let collections = SceneCollections::open(Arc::new(InMemorySceneLibrary::default()))
        .unwrap()
        .collections;
    let scenes = Arc::clone(collections.service());
    let brb = scenes.add_scene(Some("BRB")).unwrap();
    let chosen = scene_filler(brb, Some(collections.open_key()));
    let first = collections.open_key();
    // The same numbers, for other scenes once they are edited.
    let other = collections.duplicate(None).unwrap();
    let media = media(Some(FillerScenes {
        scenes: Arc::clone(&scenes),
        renderer: Arc::new(Renderer::default()),
        text: None,
        folders: None,
    }));
    assert!(media.open(&chosen, &config(30)).is_ok());

    collections.switch(&other).unwrap();
    assert!(scenes.snapshot().scene(brb).is_some(), "the same number");
    assert_eq!(media.open(&chosen, &config(30)).unwrap_err(), SCENE_GONE);
    // Nor one saved without its collection.
    let unknown = scene_filler(brb, None);
    assert_eq!(media.open(&unknown, &config(30)).unwrap_err(), SCENE_GONE);

    collections.switch(&first).unwrap();
    assert!(media.open(&chosen, &config(30)).is_ok(), "its own again");
}

#[test]
fn a_scene_is_drawn_from_a_copy_with_its_captures_left_out() {
    let scenes = Arc::new(SceneService::new(Arc::new(InMemorySceneRepository::default())).unwrap());
    let live = scenes.add_scene(Some("Game")).unwrap();
    let brb = scenes.add_scene(Some("BRB")).unwrap();
    for kind in [
        SourceKindTag::Color,
        SourceKindTag::Display,
        SourceKindTag::VideoDevice,
    ] {
        scenes.add_source(brb, kind.default_kind(), None).unwrap();
    }
    scenes.set_active(live).unwrap();
    let renderer = Arc::new(Renderer::default());
    let media = media(Some(FillerScenes {
        scenes: Arc::clone(&scenes),
        renderer: Arc::clone(&renderer) as Arc<dyn PreviewRenderer>,
        text: None,
        folders: None,
    }));
    let config = config(30);
    let mut clip = media
        .open(&scene_filler(brb, None), &config)
        .unwrap()
        .unwrap();
    assert_eq!(clip.frames, 30 * SCENE_SECONDS);
    let first = clip.media.picture(0).unwrap().unwrap();
    assert_eq!(first.size(), (64, 36), "drawn at the stream's size");
    assert_eq!(value(&first), 9);
    let begun = Instant::now();
    assert!(clip.media.picture(3).unwrap().is_some());
    assert!(begun.elapsed() >= Duration::from_millis(90), "in real time");
    drop(clip);
    assert_eq!(scenes.active(), Some(live), "the program is untouched");
    assert!(
        renderer
            .layers
            .lock()
            .unwrap()
            .iter()
            .all(|layers| *layers == 1),
        "the colour alone: nothing captured"
    );
    let drawn = renderer.draws.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(renderer.draws.load(Ordering::SeqCst), drawn, "stopped");

    scenes.remove_scene(brb).unwrap();
    let error = media.open(&scene_filler(brb, None), &config).unwrap_err();
    assert_eq!(error, SCENE_GONE);
    let without = super::tests::media(None);
    assert_eq!(
        without
            .open(&scene_filler(live, None), &config)
            .unwrap_err(),
        NO_SCENES
    );
}

/// A scene is arranged on the stage, of 1920 × 1080 or 1080 × 1920: the
/// filler shows that layout at the size of the stream, and on a stream
/// taller than wide what the Mobile canvas shows of the scene.
#[test]
fn a_scene_fills_the_stream_as_it_is_arranged_on_the_stage() {
    use openrecord_domain::source::SourceKind;
    use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

    let scenes = Arc::new(SceneService::in_memory());
    let brb = scenes.add_scene(Some("BRB")).unwrap();
    let colour = |width, height| SourceKind::Color {
        rgba: 0xffff_ffff,
        size: Size::new(width, height),
    };
    let on = CanvasTarget::One;
    scenes
        .add_source_to(brb, on(StudioCanvas::Pc), colour(960, 540), None)
        .unwrap();
    scenes
        .add_source_to(brb, on(StudioCanvas::Mobile), colour(400, 400), None)
        .unwrap();
    let renderer = Arc::new(Renderer::default());
    let media = media(Some(FillerScenes {
        scenes: Arc::clone(&scenes),
        renderer: Arc::clone(&renderer) as Arc<dyn PreviewRenderer>,
        text: None,
        folders: None,
    }));
    let drawn = |width, height| {
        let config = VideoEncoderConfig {
            width,
            height,
            ..config(30)
        };
        let mut clip = media
            .open(&scene_filler(brb, None), &config)
            .unwrap()
            .unwrap();
        let picture = clip.media.picture(0).unwrap().unwrap();
        assert_eq!(picture.size(), (width, height));
        drop(clip);
        let scene = renderer.last.lock().unwrap().take().unwrap();
        assert_eq!(scene.layers.len(), 1);
        let rect = scene.layers[0].rect;
        (rect.x, rect.y, rect.width, rect.height)
    };
    // The top left quarter of the PC canvas, at any size.
    assert_eq!(drawn(192, 108), (0.0, 0.0, 96.0, 54.0));
    assert_eq!(drawn(1920, 1080), (0.0, 0.0, 960.0, 540.0));
    // The width of the Mobile canvas, in its middle.
    assert_eq!(drawn(108, 192), (0.0, 42.0, 108.0, 108.0));
}
