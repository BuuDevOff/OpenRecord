//! The program of a stream with an encode of its own (ADR-0321): planned
//! on the WARP software rasterizer as on a computer with NVENC, and
//! without it. No encoder, capture or GPU of the machine is opened.

use std::sync::Arc;

use openrecord_application::ports::encoding::{RateControlMode, VideoCodec};
use openrecord_application::services::multi_canvas::StreamEncode;
use openrecord_application::services::program_output::{ProgramLauncher, ProgramRate};
use openrecord_application::services::scene::SceneService;
use openrecord_capture::ImageFileLoader;
use openrecord_domain::canvas::CanvasSet;
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
use openrecord_media_core::{FrameRate, MediaClock, SystemMediaClock};

use super::super::plan::{program_plan, VideoPath};
use super::canvases::NO_SCENE_BESIDE;
use super::prepared::SceneDevice;
use super::software_scene_tests::{program_with_sound, white_corner};
use super::{stream_launchers, DisplayBackend, Prepared, SceneSource, WindowsProgram};

/// The app's program as probed on a computer with NVENC, on WARP.
fn with_nvenc(scene: SceneSource) -> (Arc<WindowsProgram>, Arc<D3d11Device>) {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let program = program_with_sound(scene, &clock, &CanvasSet::standard(), None);
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    program.prepared.keep(Prepared {
        path: VideoPath::NvencH264,
        device: Some(Arc::clone(&device)),
        display: DisplayBackend::Duplication,
        encoder: None,
        passed: Vec::new(),
        scene_device: SceneDevice::on(AdapterPreference::Warp),
    });
    (program, device)
}

/// The program of a stream of canvas `at` of the standard set.
fn stream(program: &Arc<WindowsProgram>, at: usize, encode: StreamEncode) -> Arc<WindowsProgram> {
    let make = stream_launchers(Arc::clone(program));
    make(&CanvasSet::standard().canvases()[at], &encode).expect("composed beside the program")
}

/// What `stream` opens its encoder with for `max_kbps`, before the saved
/// settings.
fn encoder_of(
    stream: &WindowsProgram,
    max_kbps: Option<u32>,
) -> openrecord_application::ports::encoding::VideoEncoderConfig {
    let path = stream.prepared.get().unwrap().path;
    let rate = ProgramRate::Stream { max_kbps };
    let source = openrecord_application::ports::capture::VideoCaptureSourceDescriptor {
        id: openrecord_application::ports::capture::CaptureSourceId::new("program-canvas"),
        kind: openrecord_application::ports::capture::VideoSourceKind::Canvas,
        display_name: "Program".into(),
        native_resolution: None,
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    };
    let plan = stream
        .scene_shape(path)
        .apply(program_plan(path, rate, source));
    stream.own_encode(path, plan, Ok, rate).unwrap().encoder
}

#[test]
fn a_stream_is_encoded_as_its_destinations_ask() {
    let (program, _) = with_nvenc(white_corner());
    let shared = encoder_of(&program, None);
    assert_eq!(shared.frame_rate, FrameRate::FPS_60);
    let asked = stream(
        &program,
        1,
        StreamEncode {
            codec: Some(VideoCodec::Hevc),
            video_kbps: Some(9_000),
            frame_rate: Some(FrameRate::FPS_30),
            audio: None,
        },
    );
    let encoder = encoder_of(&asked, Some(9_000));
    assert_eq!(encoder.codec, VideoCodec::Hevc);
    assert_eq!((encoder.width, encoder.height), (1080, 1920));
    assert_eq!(encoder.frame_rate, FrameRate::FPS_30);
    assert_eq!(encoder.gop.keyframe_interval_frames, 60, "two seconds");
    // More than the program's own 6,000, as chosen.
    let kbps = |mode| match mode {
        RateControlMode::ConstantBitrate { bitrate_kbps, .. } => bitrate_kbps,
        other => panic!("not a constant bitrate: {other:?}"),
    };
    assert_eq!(kbps(encoder.rate_control), 9_000);
    // Lowered while live, it follows.
    let lowered = ProgramRate::Stream {
        max_kbps: Some(3_000),
    };
    assert_eq!(kbps(asked.rate_control(lowered).unwrap()), 3_000);
    // A rate above the canvas's leaves the canvas's.
    let fast = StreamEncode {
        frame_rate: Some(FrameRate { num: 120, den: 1 }),
        ..StreamEncode::default()
    };
    let fast = stream(&program, 0, fast);
    assert_eq!(encoder_of(&fast, None).frame_rate, FrameRate::FPS_60);
}

#[test]
fn av1_beside_nvenc_comes_from_rav1e_on_the_programs_device() {
    let (program, device) = with_nvenc(white_corner());
    assert_eq!(
        program.stream_codecs(),
        [VideoCodec::H264, VideoCodec::Av1],
        "no HEVC without a probe that says so"
    );
    let av1 = StreamEncode {
        codec: Some(VideoCodec::Av1),
        ..StreamEncode::default()
    };
    let asked = stream(&program, 0, av1);
    let prepared = asked.prepared.get().unwrap();
    assert_eq!(prepared.path, VideoPath::SoftwareAv1);
    assert!(Arc::ptr_eq(prepared.composer().unwrap(), &device));
    let encoder = encoder_of(&asked, None);
    assert_eq!(encoder.codec, VideoCodec::Av1);
    assert_eq!((encoder.width, encoder.height), (640, 360));
    assert_eq!(
        ProgramLauncher::setup(asked.as_ref()).unwrap(),
        "The active scene, 640×360 at 30 fps, AV1 (software)."
    );
    // The program itself is as it was.
    assert_eq!(program.prepared.get().unwrap().path, VideoPath::NvencH264);
}

#[test]
fn a_stream_of_the_programs_canvas_shows_the_display_as_the_program_does_without_a_scene() {
    let empty = SceneSource {
        scenes: Arc::new(SceneService::in_memory()),
        images: Arc::new(ImageFileLoader::new()),
        reconnects: None,
        widgets: None,
    };
    let (program, _) = with_nvenc(empty);
    let slow = StreamEncode {
        frame_rate: Some(FrameRate { num: 24, den: 1 }),
        ..StreamEncode::default()
    };
    let own = stream(&program, 0, slow);
    assert_eq!(
        ProgramLauncher::setup(own.as_ref()),
        ProgramLauncher::setup(program.as_ref())
    );
    // Another canvas never shows the display.
    assert_eq!(
        ProgramLauncher::setup(stream(&program, 1, slow).as_ref()).unwrap_err(),
        NO_SCENE_BESIDE
    );
}
