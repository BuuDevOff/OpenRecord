//! Scenes on computers without NVENC (ADR-0321): each canvas composed at
//! its own size on the WARP software rasterizer, encoded by rav1e at the
//! size it keeps up with, recorded by the app's launcher. The scenes hold
//! colours only: no display, camera, hardware GPU or audio device is
//! opened.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::capture::VideoCaptureConfig;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::recorder::{
    LaunchedRecording, RecordedCanvas, RecordedTracks, RecordingChoice, RecordingContainer,
    RecordingLauncher,
};
use openrecord_application::services::multi_canvas::CanvasPipelines;
use openrecord_application::services::program_output::{ProgramLauncher, ProgramOutputs};
use openrecord_application::services::scene::SceneService;
use openrecord_capture::ImageFileLoader;
use openrecord_domain::canvas::{CanvasSet, CanvasSettings, ConfiguredCanvas, Size};
use openrecord_domain::source::SourceKind;
use openrecord_gpu::d3d11::AdapterPreference;
use openrecord_media_core::{FrameRate, MediaClock, SystemMediaClock, VideoFrame};
use openrecord_muxing::Muxer;
use openrecord_tests::mkv;

use super::super::launch::AvLauncher;
use super::super::plan::VideoPath;
use super::super::program_record::ProgramRecorder;
use super::canvases::launchers_beside;
use super::prepared::SceneDevice;
use super::{
    software_scene, DisplayBackend, EncoderChoice, Prepared, SceneShape, SceneSource, WgcVideo,
    WindowsProgram,
};
use crate::sound::AppAudio;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-software-scene-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An active scene of a white rectangle at the top left of the canvas,
/// 540 pixels wide and 960 high: a quarter of a 1080 × 1920 canvas.
pub(in crate::recording) fn white_corner() -> SceneSource {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("On air")).unwrap();
    scenes.set_active(scene).unwrap();
    let white = SourceKind::Color {
        rgba: 0xffff_ffff,
        size: Size::new(540, 960),
    };
    scenes.add_source(scene, white, None).unwrap();
    SceneSource {
        scenes,
        images: Arc::new(ImageFileLoader::new()),
        reconnects: None,
        widgets: None,
    }
}

fn software() -> Prepared {
    Prepared {
        path: VideoPath::SoftwareAv1,
        device: None,
        display: DisplayBackend::Duplication,
        encoder: None,
        passed: Vec::new(),
        scene_device: SceneDevice::on(AdapterPreference::Warp),
    }
}

/// The app's program on a computer without NVENC, on the canvases of
/// `set`, its scene composed by WARP.
fn program(
    scene: SceneSource,
    clock: &Arc<dyn MediaClock>,
    set: &CanvasSet,
) -> Arc<WindowsProgram> {
    program_with_sound(scene, clock, set, None)
}

/// [`program`] with the sound of `sound`.
pub(in crate::recording) fn program_with_sound(
    scene: SceneSource,
    clock: &Arc<dyn MediaClock>,
    set: &CanvasSet,
    sound: Option<Arc<AppAudio>>,
) -> Arc<WindowsProgram> {
    let store = Arc::new(InMemoryPreferencesStore::default());
    store.save_canvas_set(Some(set)).unwrap();
    let program = WindowsProgram::new(EncoderChoice::Software, sound, Arc::clone(clock))
        .with_scene(scene)
        .with_canvases(Arc::clone(&store) as Arc<dyn PreferencesStore>)
        .sharing_captures(store as Arc<dyn PreferencesStore>);
    program.prepared.keep(software());
    Arc::new(program)
}

#[test]
fn a_scene_is_laid_out_on_its_canvas_and_encoded_small() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let program = program(white_corner(), &clock, &CanvasSet::standard());
    let mobile = CanvasSet::standard().canvases()[1].id();
    let shape = SceneShape::of_canvas(VideoPath::SoftwareAv1, program.canvases.as_deref(), mobile);
    assert_eq!((shape.canvas.width, shape.canvas.height), (1080, 1920));
    assert_eq!(
        (shape.encoded, shape.frame_rate),
        ((360, 640), FrameRate::FPS_30)
    );

    let prepared = program.prepared.get().unwrap();
    let device = prepared.composer().expect("WARP ships with Windows");
    let (mut parts, canvas) = software_scene::assemble(
        device,
        (
            prepared.display,
            program.capture_port(prepared.display, device),
        ),
        &clock,
        program.scene.as_ref().unwrap(),
        None,
        shape,
    );
    let config = VideoCaptureConfig {
        frame_rate: shape.frame_rate,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(parts.capture.open(&parts.source, config)).expect("it opens");
    opened.session.start().unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let frame = loop {
        assert!(Instant::now() < deadline, "no picture of the scene");
        let captured = opened.frames.recv_timeout(Duration::from_secs(30)).unwrap();
        if canvas.shown().layers == 1 {
            break parts.converter.convert(&captured.frame).unwrap();
        }
    };
    opened.session.stop().unwrap();
    let VideoFrame::Cpu {
        width,
        height,
        stride,
        data,
        ..
    } = &frame
    else {
        panic!("rav1e reads frames on the CPU");
    };
    assert_eq!((*width, *height), (360, 640));
    let luma = |x: u32, y: u32| data[(y * stride + x) as usize];
    // The quarter the rectangle covers on its canvas, and the rest.
    for (x, y) in [(0, 0), (178, 0), (0, 318), (178, 318)] {
        assert!(luma(x, y) > 230, "white at {x},{y}: {}", luma(x, y));
    }
    for (x, y) in [(181, 0), (0, 321), (181, 321), (359, 639)] {
        assert_eq!(luma(x, y), 16, "black at {x},{y}");
    }
}

#[test]
fn the_software_encoder_says_a_streams_bitrate_before_it_starts() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let program = program(white_corner(), &clock, &CanvasSet::standard());
    let outputs = ProgramOutputs::new(
        program as Arc<dyn ProgramLauncher>,
        Arc::new(Muxer::default()),
    );
    // It cannot switch to a stream's rate while it runs, but what it opens
    // with is what Go Live estimates the upload from.
    assert_eq!(outputs.planned_stream(None).video_kbps, None);
    assert_eq!(outputs.start_kbps(None), Some(1_000));
    assert_eq!(outputs.start_kbps(Some(600)), Some(600));
    assert_eq!(outputs.own_encode_kbps(6_000), 1_000);
}

/// The app's Record launcher over `program`, as the composition root
/// makes it.
fn recorder(program: &Arc<WindowsProgram>, clock: &Arc<dyn MediaClock>) -> ProgramRecorder {
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(program) as Arc<dyn ProgramLauncher>,
        Arc::new(Muxer::default()),
    ));
    let pipelines = Arc::new(CanvasPipelines::new(
        program.preferences().unwrap(),
        Arc::clone(program),
        Arc::clone(&outputs),
        Arc::new(Muxer::default()),
        launchers_beside(Arc::clone(program)),
    ));
    let own = AvLauncher::new(
        WgcVideo::new(EncoderChoice::Software).recording_scene_of(Arc::clone(program)),
        None,
        Arc::clone(clock),
    );
    ProgramRecorder::new(Arc::clone(program), outputs, Arc::new(own)).with_canvases(pipelines)
}

/// The PC and the Mobile canvas, small and slow enough for a debug build
/// of rav1e to keep up with both.
pub(in crate::recording) fn small_canvases() -> CanvasSet {
    let mut set = CanvasSet::standard();
    for (at, (width, height)) in [(256, 144), (144, 256)].into_iter().enumerate() {
        let (id, settings) = {
            let canvas = &set.canvases()[at];
            (canvas.id(), canvas.settings())
        };
        let settings = CanvasSettings {
            size: Size::new(width, height),
            frame_rate: FrameRate { num: 5, den: 1 },
            ..settings
        };
        set.set_settings(id, settings).unwrap();
    }
    set
}

fn record(
    recorder: &ProgramRecorder,
    path: &Path,
    canvas: &ConfiguredCanvas,
) -> Box<dyn LaunchedRecording> {
    let choice = RecordingChoice {
        canvas: Some(RecordedCanvas {
            id: canvas.id(),
            name: canvas.name().to_owned(),
            mode: canvas.settings().mode,
        }),
        tracks: RecordedTracks::All,
    };
    recorder
        .launch_selected(path, RecordingContainer::Matroska, None, &choice)
        .unwrap_or_else(|error| panic!("{} records: {error:?}", canvas.name()))
}

#[test]
fn the_mobile_canvas_records_alone_when_it_is_the_programs() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let mut set = small_canvases();
    set.set_enabled(set.canvases()[0].id(), false).unwrap();
    let program = program(white_corner(), &clock, &set);
    let recorder = recorder(&program, &clock);
    let scratch = Scratch::new("mobile-alone");
    let path = scratch.0.join("mobile.mkv");
    let run = record(&recorder, &path, &set.canvases()[1]);
    let deadline = Instant::now() + Duration::from_secs(60);
    while run.recorded() < Duration::from_millis(400) {
        assert!(Instant::now() < deadline, "nothing is recorded");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(run.stop().expect("it stops").complete);
    let data = std::fs::read(path).unwrap();
    let read = mkv::read(&data).expect("a readable Matroska file");
    assert_eq!(read.tracks[0].pixels, Some((144, 256)));
}

#[test]
fn each_canvas_records_the_scene_without_nvenc() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let set = small_canvases();
    let program = program(white_corner(), &clock, &set);
    let recorder = recorder(&program, &clock);
    assert_eq!(
        recorder.setup().unwrap(),
        "The active scene, 256×144 at 5 fps, AV1 (software)."
    );
    let scratch = Scratch::new("canvases");
    // Both at once, as one Record of both canvases starts them.
    let runs: Vec<_> = set
        .canvases()
        .iter()
        .map(|canvas| {
            let path = scratch.0.join(format!("{}.mkv", canvas.name()));
            let run = record(&recorder, &path, canvas);
            (run, path, canvas.settings().size)
        })
        .collect();
    let deadline = Instant::now() + Duration::from_secs(60);
    while runs
        .iter()
        .any(|(run, ..)| run.recorded() < Duration::from_millis(700))
    {
        assert!(Instant::now() < deadline, "a canvas records nothing");
        std::thread::sleep(Duration::from_millis(50));
    }
    for (run, path, size) in runs {
        assert_eq!(run.note(), None, "the scene is drawn");
        let file = run.stop().expect("it stops");
        assert!(file.complete && file.frames > 0, "{file:?}");
        let data = std::fs::read(path).unwrap();
        let read = mkv::read(&data).expect("a readable Matroska file");
        let video = &read.tracks[0];
        assert_eq!(video.codec_id, "V_AV1");
        let pixels = (u64::from(size.width), u64::from(size.height));
        assert_eq!(video.pixels, Some(pixels));
        assert_eq!(read.blocks(video.number).len() as u64, file.frames);
    }
}
