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
use openrecord_application::services::multi_canvas::{CanvasPipelines, CanvasRefusal};
use openrecord_application::services::program_canvas::FollowedProgram;
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramOutputs, ProgramRate,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::StudioService;
use openrecord_capture::ImageFileLoader;
use openrecord_compositor::Stinger;
use openrecord_domain::canvas::{CanvasColor, CanvasSet, CanvasSettings, ConfiguredCanvas, Size};
use openrecord_domain::source::SourceKind;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas, Transition};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, Timestamp, VideoFrame,
};
use openrecord_muxing::Muxer;
use openrecord_tests::mkv;

use super::super::launch::{AvLauncher, VideoSide};
use super::super::plan::VideoPath;
use super::super::program_record::ProgramRecorder;
use super::canvases::launchers_beside;
use super::prepared::SceneDevice;
use super::{
    software_scene, DisplayBackend, DisplayVideo, EncoderChoice, Prepared, SceneShape, SceneSource,
    SystemProgram,
};
use crate::recording::graphics::AdapterPreference;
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
        display: DisplayBackend::IN_TESTS,
        encoder: None,
        passed: Vec::new(),
        scene_device: SceneDevice::on(AdapterPreference::Warp),
    }
}

/// The app's program on a computer without NVENC, on the canvases of
/// `set`, its scene composed by WARP.
fn program(scene: SceneSource, clock: &Arc<dyn MediaClock>, set: &CanvasSet) -> Arc<SystemProgram> {
    program_with_sound(scene, clock, set, None)
}

/// [`program`] with the sound of `sound`.
pub(in crate::recording) fn program_with_sound(
    scene: SceneSource,
    clock: &Arc<dyn MediaClock>,
    set: &CanvasSet,
    sound: Option<Arc<AppAudio>>,
) -> Arc<SystemProgram> {
    let store = Arc::new(InMemoryPreferencesStore::default());
    store.save_canvas_set(Some(set)).unwrap();
    let program = SystemProgram::new(EncoderChoice::Software, sound, Arc::clone(clock))
        .with_scene(scene)
        .with_canvases(Arc::clone(&store) as Arc<dyn PreferencesStore>)
        .sharing_captures(store as Arc<dyn PreferencesStore>);
    program.prepared.keep(software());
    Arc::new(program)
}

/// The picture rav1e reads of the white corner on the canvas at `at` of
/// `set`, and the shape it was drawn in.
fn corner_on(set: &CanvasSet, at: usize) -> (SceneShape, VideoFrame) {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let program = program(white_corner(), &clock, set);
    let id = set.canvases()[at].id();
    let shape = SceneShape::of_canvas(VideoPath::SoftwareAv1, program.canvases.as_deref(), id);

    let prepared = program.prepared.get().unwrap();
    let device = prepared.composer().expect("WARP ships with Windows");
    let (mut parts, canvas) = software_scene::assemble(
        device,
        program.captures(prepared.display, device),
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
    (shape, frame)
}

/// Whether `frame` is white over its first 180 × 320 pixels, and black
/// over the rest.
fn assert_corner(frame: &VideoFrame, size: (u32, u32)) {
    let VideoFrame::Cpu {
        width,
        height,
        stride,
        data,
        ..
    } = frame
    else {
        panic!("rav1e reads frames on the CPU");
    };
    assert_eq!((*width, *height), size);
    let luma = |x: u32, y: u32| data[(y * stride + x) as usize];
    for (x, y) in [(0, 0), (178, 0), (0, 318), (178, 318)] {
        assert!(luma(x, y) > 230, "white at {x},{y}: {}", luma(x, y));
    }
    for (x, y) in [(181, 0), (0, 321), (181, 321), (size.0 - 1, size.1 - 1)] {
        assert_eq!(luma(x, y), 16, "black at {x},{y}");
    }
}

#[test]
fn a_scene_is_laid_out_on_its_canvas_and_encoded_small() {
    let (shape, frame) = corner_on(&CanvasSet::standard(), 1);
    assert_eq!((shape.canvas.width, shape.canvas.height), (1080, 1920));
    assert_eq!(
        (shape.encoded, shape.frame_rate),
        ((360, 640), FrameRate::FPS_30)
    );
    // The quarter the rectangle covers on its canvas.
    assert_corner(&frame, (360, 640));
}

/// The stage shows the same picture whatever the size of the canvas: a
/// smaller one records all of it, and not its top left part.
/// An active scene without a source, and its service.
fn empty_scene() -> (SceneSource, Arc<SceneService>) {
    let scenes = Arc::new(SceneService::in_memory());
    scenes.add_scene(Some("Empty")).unwrap();
    let source = SceneSource {
        scenes: Arc::clone(&scenes),
        images: Arc::new(ImageFileLoader::new()),
        reconnects: None,
        widgets: None,
    };
    (source, scenes)
}

/// A scene without a source is black, never the display, and its first
/// source is drawn while the program runs (ADR-0411).
#[test]
fn a_scene_without_a_source_is_black_until_its_first_source() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let (source, scenes) = empty_scene();
    let scene = scenes.active().expect("the first scene is active");
    let program = program(source, &clock, &CanvasSet::standard());
    let said = ProgramLauncher::setup(program.as_ref()).unwrap();
    assert!(said.starts_with("The active scene"), "{said}");
    let prepared = program.prepared.get().unwrap();
    let (mut parts, canvas, shape) = program.compose(&prepared).expect("the scene is composed");
    let config = VideoCaptureConfig {
        frame_rate: shape.frame_rate,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(parts.capture.open(&parts.source, config)).unwrap();
    opened.session.start().unwrap();
    // The darkest and the brightest luma of the next frame.
    let mut luma = || {
        let captured = opened.frames.recv_timeout(Duration::from_secs(30)).unwrap();
        let frame = parts.converter.convert(&captured.frame).unwrap();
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
        let rows = (0..*height).flat_map(|y| {
            let start = (y * stride) as usize;
            data[start..start + *width as usize].iter().copied()
        });
        rows.fold((u8::MAX, u8::MIN), |(low, high), luma| {
            (low.min(luma), high.max(luma))
        })
    };
    for _ in 0..3 {
        assert_eq!(luma(), (16, 16), "black in limited range");
    }
    assert_eq!(
        super::picture_note(&canvas).as_deref(),
        Some(super::SCENE_EMPTY)
    );
    let white = SourceKind::Color {
        rgba: 0xffff_ffff,
        size: Size::new(1920, 1080),
    };
    scenes.add_source(scene, white, None).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while luma().1 < 234 {
        assert!(Instant::now() < deadline, "the source is never drawn");
    }
    opened.session.stop().unwrap();
}

/// Without any scene the display is recorded and never streamed.
#[test]
fn no_stream_starts_without_a_scene() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let (source, scenes) = empty_scene();
    scenes.remove_scene(scenes.active().unwrap()).unwrap();
    let program = program(source, &clock, &CanvasSet::standard());
    let said = ProgramLauncher::setup(program.as_ref()).unwrap();
    assert!(said.starts_with("Primary display"), "{said}");
    let launched = program.launch(ProgramRate::Stream { max_kbps: None });
    assert_eq!(launched.unwrap_err(), "Add a scene first.");
}

#[test]
fn a_canvas_of_another_size_records_the_whole_layout_of_the_stage() {
    let mut set = CanvasSet::standard();
    for (at, size) in [(0, Size::new(1280, 720)), (1, Size::new(720, 1280))] {
        let id = set.canvases()[at].id();
        set.set_size(id, size).unwrap();
    }
    for (at, canvas, encoded) in [(0, (1280, 720), (640, 360)), (1, (720, 1280), (360, 640))] {
        let (shape, frame) = corner_on(&set, at);
        assert_eq!((shape.canvas.width, shape.canvas.height), canvas);
        // 540 × 960 pixels of the stage, as at its own size.
        assert_corner(&frame, encoded);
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
fn recorder(program: &Arc<SystemProgram>, clock: &Arc<dyn MediaClock>) -> ProgramRecorder {
    recorder_and_pipelines(program, clock).0
}

/// [`recorder`], and the pipelines of the canvases it records.
fn recorder_and_pipelines(
    program: &Arc<SystemProgram>,
    clock: &Arc<dyn MediaClock>,
) -> (ProgramRecorder, Arc<CanvasPipelines<SystemProgram>>) {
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
        DisplayVideo::new(EncoderChoice::Software).recording_scene_of(Arc::clone(program)),
        None,
        Arc::clone(clock),
    );
    let recorder = ProgramRecorder::new(Arc::clone(program), outputs, Arc::new(own))
        .with_canvases(Arc::clone(&pipelines) as _);
    (recorder, pipelines)
}

/// Wait until `run` has recorded `wanted`.
fn wait_recorded(run: &dyn LaunchedRecording, wanted: Duration) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while run.recorded() < wanted {
        assert!(Instant::now() < deadline, "nothing is recorded");
        std::thread::sleep(Duration::from_millis(50));
    }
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
    let (recorder, pipelines) = recorder_and_pipelines(&program, &clock);
    let scratch = Scratch::new("mobile-alone");
    let path = scratch.0.join("mobile.mkv");
    let run = record(&recorder, &path, &set.canvases()[1]);
    wait_recorded(run.as_ref(), Duration::from_millis(400));
    // One pipeline runs: the PC canvas, turned off, has none and gets none.
    assert_eq!(pipelines.made(), []);
    let pc = pipelines.pipeline(set.canvases()[0].id()).err();
    assert_eq!(pc, Some(CanvasRefusal::Disabled));
    assert!(run.stop().expect("it stops").complete);
    let data = std::fs::read(path).unwrap();
    let read = mkv::read(&data).expect("a readable Matroska file");
    assert_eq!(read.tracks[0].pixels, Some((144, 256)));
}

/// Media time set by the test, in milliseconds.
#[derive(Debug, Default)]
struct Clock(std::sync::Mutex<i64>);

impl Clock {
    fn set_ms(&self, ms: i64) {
        *self.0.lock().unwrap() = ms;
    }
}

impl MediaClock for Clock {
    fn now(&self) -> Timestamp {
        Timestamp::new(*self.0.lock().unwrap(), 1_000)
    }
}

/// White on its left half, clear on its right half, for a fifth of a
/// second; the scenes change halfway.
fn half_stinger() -> Stinger {
    let half = VideoFrame::Cpu {
        format: PixelFormat::Rgba8,
        width: 2,
        height: 1,
        stride: 8,
        data: Arc::from([255, 255, 255, 255, 0, 0, 0, 0].as_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 1_000),
    };
    Stinger::new(vec![half; 6], FrameRate::FPS_30, Duration::from_millis(100)).unwrap()
}

/// TASK.md 5.6 and 5.7b, on both canvases at once: each composes the scene
/// its own Program holds, laid out at its own size and in its own colour,
/// and a stinger of the Mobile one plays on it alone.
#[test]
fn each_canvas_composes_a_scene_a_colour_and_a_stinger_of_its_own() {
    const GREY: SourceKind = SourceKind::Color {
        rgba: 0x8080_80ff,
        size: Size::new(1920, 1920),
    };
    let test_clock = Arc::new(Clock::default());
    let clock = Arc::clone(&test_clock) as Arc<dyn MediaClock>;
    let mut set = CanvasSet::standard();
    let ids = [0, 1].map(|at: usize| set.canvases()[at].id());
    set.set_color(ids[1], CanvasColor::Rec709Full.space())
        .unwrap();
    let source = white_corner();
    let scenes = Arc::clone(&source.scenes);
    let corner = scenes.active().expect("the white corner");
    let grey = scenes.add_scene(Some("Grey")).unwrap();
    scenes.add_source(grey, GREY, None).unwrap();

    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    let mobile = CanvasTarget::One(StudioCanvas::Mobile);
    studio.set_canvas_transition(CanvasTarget::Both, Transition::CUT);
    studio.enter();
    studio
        .set_preview(CanvasTarget::One(StudioCanvas::Pc), grey)
        .unwrap();
    studio
        .transition(CanvasTarget::One(StudioCanvas::Pc))
        .unwrap();
    assert_eq!(studio.program(StudioCanvas::Pc), Some(grey));
    assert_eq!(studio.program(StudioCanvas::Mobile), Some(corner));

    let program = program(source, &clock, &set);
    let prepared = program.prepared.get().unwrap();
    let device = prepared.composer().expect("WARP ships with Windows");
    let mut running = [StudioCanvas::Pc, StudioCanvas::Mobile].map(|canvas| {
        let id = ids[usize::from(canvas == StudioCanvas::Mobile)];
        let followed = FollowedProgram::new(Arc::clone(&studio), canvas);
        followed.set_stinger(Some(Arc::new(half_stinger())));
        let shape = SceneShape::of_canvas(VideoPath::SoftwareAv1, program.canvases.as_deref(), id);
        let captures = program.captures(prepared.display, device);
        let (parts, _canvas) = software_scene::assemble(
            device,
            captures,
            &clock,
            program.scene.as_ref().unwrap(),
            Some(&followed),
            shape,
        );
        let config = VideoCaptureConfig {
            frame_rate: shape.frame_rate,
            ..VideoCaptureConfig::default()
        };
        let mut opened = block_on(parts.capture.open(&parts.source, config)).unwrap();
        opened.session.start().unwrap();
        (parts, opened)
    });
    // Wait for a frame of canvas `at` whose luma at its bottom left, its
    // bottom right and its top left is `wanted`.
    let mut wait_for = |at: usize, wanted: [u8; 3], what: &str| {
        let (parts, opened) = &mut running[at];
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let captured = opened.frames.recv_timeout(Duration::from_secs(30)).unwrap();
            let frame = parts.converter.convert(&captured.frame).unwrap();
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
            let luma = |x: u32, y: u32| data[(y * stride + x) as usize];
            let bottom = height - 1;
            let seen = [luma(0, bottom), luma(width - 1, bottom), luma(0, 0)];
            if seen.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 1) {
                return;
            }
            assert!(Instant::now() < deadline, "{what}: {seen:?}");
        }
    };
    // Grey is 126 in limited range and 128 in full range, where white is
    // 255 and black 0.
    let pc_grey = [126, 126, 126];
    wait_for(0, pc_grey, "grey all over the PC canvas");
    wait_for(1, [0, 0, 255], "white at the corner of the Mobile canvas");

    studio.set_canvas_transition(mobile, Transition::stinger(200, 100).unwrap());
    studio.set_preview(mobile, grey).unwrap();
    // At 0 ms still: a frame reads the clock, then the Program.
    studio.transition(mobile).unwrap();
    wait_for(1, [255, 0, 255], "the stinger over the white corner");
    wait_for(0, pc_grey, "the PC canvas has no stinger");
    test_clock.set_ms(150);
    wait_for(1, [255, 128, 255], "the stinger over the grey scene");
    test_clock.set_ms(400);
    wait_for(1, [128, 128, 128], "the grey scene alone");
    for (_, opened) in &mut running {
        opened.session.stop().unwrap();
    }
}

/// The colour chosen for a canvas is the one of its own file, beside a
/// canvas of another (TASK.md 5.6).
#[test]
fn each_canvas_records_in_the_colour_chosen_for_it() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let mut set = small_canvases();
    let mobile = set.canvases()[1].id();
    set.set_color(mobile, CanvasColor::Rec601Full.space())
        .unwrap();
    let program = program(white_corner(), &clock, &set);
    let recorder = recorder(&program, &clock);
    let scratch = Scratch::new("colours");
    let runs = set.canvases().iter().map(|canvas| {
        let path = scratch.0.join(format!("{}.mkv", canvas.id().get()));
        (record(&recorder, &path, canvas), path)
    });
    let runs: Vec<_> = runs.collect();
    for (run, _) in &runs {
        wait_recorded(run.as_ref(), Duration::from_millis(400));
    }
    let colours: Vec<_> = runs
        .into_iter()
        .map(|(run, path)| {
            assert!(run.stop().expect("it stops").complete);
            let data = std::fs::read(path).unwrap();
            mkv::read(&data).expect("a readable file").tracks[0].colour
        })
        .collect();
    // Matrix, range (1 limited, 2 full), transfer and primaries.
    assert_eq!(colours, [Some((1, 1, 1, 1)), Some((6, 2, 1, 1))]);
}

/// TASK.md 5.8, on running pipelines: the Mobile canvas is on in Settings
/// and nothing reads it, then it is recorded, then nothing reads it again.
#[test]
fn a_canvas_nothing_reads_is_not_composed_or_encoded_beside_the_one_recorded() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let set = small_canvases();
    let program = program(white_corner(), &clock, &set);
    let (recorder, pipelines) = recorder_and_pipelines(&program, &clock);
    let scratch = Scratch::new("idle-canvas");
    let [pc, mobile] = [&set.canvases()[0], &set.canvases()[1]];

    let pc_path = scratch.0.join("pc.mkv");
    let on_pc = record(&recorder, &pc_path, pc);
    wait_recorded(on_pc.as_ref(), Duration::from_millis(400));
    assert!(pipelines.made().is_empty(), "nothing asked for Mobile");
    // Asked for, as Settings and Go Live do before a start: still idle.
    let beside = pipelines.pipeline(mobile.id()).expect("it is on");
    let composed = |of: &Arc<SystemProgram>| of.canvas.lock().unwrap().is_some();
    let idle = |of: &ProgramOutputs| !of.is_recording() && !of.is_streaming();
    wait_recorded(
        on_pc.as_ref(),
        on_pc.recorded() + Duration::from_millis(400),
    );
    assert_eq!(on_pc.note(), None, "the PC canvas draws its scene");
    assert!(!composed(&beside.launcher), "the Mobile canvas is not");
    assert!(idle(&beside.outputs));

    let on_mobile = record(&recorder, &scratch.0.join("mobile.mkv"), mobile);
    wait_recorded(on_mobile.as_ref(), Duration::from_millis(400));
    assert!(composed(&beside.launcher) && beside.outputs.is_recording());
    assert!(on_mobile.stop().expect("it stops").complete);
    // Its pipeline ended with its only reader; the other canvas goes on.
    assert!(idle(&beside.outputs));
    wait_recorded(
        on_pc.as_ref(),
        on_pc.recorded() + Duration::from_millis(400),
    );
    assert!(on_pc.stop().expect("it stops").complete);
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

/// A recording of the program's scene is encoded as the program is, and
/// says so: not what an encoder looked for beside it would be.
#[test]
fn a_recording_of_the_programs_scene_names_the_programs_encoder() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let program = program_with_sound(white_corner(), &clock, &small_canvases(), None);
    let own = DisplayVideo::new(EncoderChoice::Auto);
    // Found before, so that nothing is looked for here.
    own.prepared.keep(Prepared {
        path: VideoPath::NvencH264,
        device: None,
        display: DisplayBackend::IN_TESTS,
        encoder: None,
        passed: Vec::new(),
        scene_device: SceneDevice::default(),
    });
    assert_eq!(own.name(), VideoPath::NvencH264.name());
    let beside = own.recording_scene_of(program);
    assert_eq!(beside.name(), VideoPath::SoftwareAv1.name());
}

/// What the app does on Linux with an NVIDIA card: its own probe picks
/// NVENC, and its Record launcher records the scene with it.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs an NVIDIA card with its Linux driver, and ffmpeg"]
fn the_launcher_records_the_scene_with_nvenc_live() {
    const SIZE: (usize, usize) = (256, 144);
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let mut set = small_canvases();
    // Narrower than NVENC takes.
    set.set_enabled(set.canvases()[1].id(), false).unwrap();
    let store = Arc::new(InMemoryPreferencesStore::default());
    store.save_canvas_set(Some(&set)).unwrap();
    let program = Arc::new(
        SystemProgram::new(EncoderChoice::Auto, None, Arc::clone(&clock))
            .with_scene(white_corner())
            .with_canvases(Arc::clone(&store) as Arc<dyn PreferencesStore>)
            .sharing_captures(store as Arc<dyn PreferencesStore>),
    );
    assert_eq!(program.prepared().path, VideoPath::NvencH264);

    let scratch = Scratch::new("nvenc");
    let path = scratch.0.join("nvenc.mkv");
    let run = record(&recorder(&program, &clock), &path, &set.canvases()[0]);
    wait_recorded(run.as_ref(), Duration::from_secs(2));
    assert_eq!(program.for_start().path, VideoPath::NvencH264);
    assert!(run.stop().expect("it stops").complete);

    let decoded = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&path)
        .args(["-f", "rawvideo", "-pix_fmt", "gray", "-"])
        .output()
        .expect("ffmpeg runs");
    assert!(decoded.status.success() && decoded.stderr.is_empty());
    let (pictures, rest) = decoded.stdout.as_chunks::<{ SIZE.0 * SIZE.1 }>();
    assert_eq!(rest, [0_u8; 0]);
    println!("{} pictures recorded", pictures.len());
    assert!(pictures.len() >= 9);
    // 540 x 960 of 1920 x 1080: white up to 72 x 128.
    let last = pictures[pictures.len() - 1];
    let luma = |x: usize, y: usize| last[y * SIZE.0 + x];
    for (x, y) in [(2, 2), (68, 2), (2, 124), (68, 124)] {
        assert!(luma(x, y) > 225, "white at {x},{y}: {}", luma(x, y));
    }
    for (x, y) in [(76, 2), (2, 132), (253, 141)] {
        assert!(luma(x, y) < 25, "black at {x},{y}: {}", luma(x, y));
    }
}
