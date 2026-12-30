//! Recordings and streams in AV1 on a graphics card that encodes it
//! (ADR-0360), planned on the WARP software rasterizer as on a computer
//! with a GeForce RTX 40. No encoder of a card is opened here: that is
//! `av1` of `crates/nvenc/tests/nvenc_live.rs`, on such a card.

use std::sync::Arc;

use openrecord_application::ports::encoding::{
    BackendDescriptor, BackendId, BackendKind, QualityPreset, RateControlMode, RateControlModeKind,
    VideoCodec,
};
use openrecord_application::ports::recorder::{RecordingCodec, RecordingLauncher};
use openrecord_application::services::encoder_settings::output::{
    EncoderControls, OutputVideoSettings,
};
use openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource;
use openrecord_application::services::multi_canvas::StreamEncode;
use openrecord_application::services::program_output::{ProgramLauncher, ProgramRate};
use openrecord_encoding::Rav1eBackend;
use openrecord_media_core::{MediaClock, SystemMediaClock};
use openrecord_nvenc::NVENC_BACKEND_ID;

use super::super::plan::VideoPath;
use super::super::program_record::ProgramSide;
use super::av1_recording::av1;
use super::prepared::KeptDevice;
use super::software_scene_tests::{program_with_sound, white_corner};
use super::*;
use crate::recording::graphics::AdapterPreference;

/// NVENC's controls on a card that encodes `codecs`.
fn nvenc(codecs: &[VideoCodec]) -> EncoderControls {
    let mut controls = Rav1eBackend::controls();
    controls.descriptor = BackendDescriptor {
        id: BackendId::new(NVENC_BACKEND_ID),
        display_name: "NVIDIA NVENC (test)".into(),
        kind: BackendKind::HardwareNvidia,
        supported_video_codecs: codecs.to_vec(),
        supported_audio_codecs: Vec::new(),
        supported_pixel_formats: vec![PixelFormat::Nv12],
        rate_control_modes: vec![
            RateControlModeKind::Cbr,
            RateControlModeKind::Vbr,
            RateControlModeKind::Cq,
            RateControlModeKind::Cqp,
        ],
        max_width: 4096,
        max_height: 4096,
        max_fps_num: 240,
        max_fps_den: 1,
        supports_b_frames: true,
        supports_hdr: false,
    };
    controls.max_b_frames = 4;
    controls
}

/// The app's program as probed on a computer whose NVENC encodes `codecs`.
fn on_a_card(codecs: &[VideoCodec]) -> Arc<SystemProgram> {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let program = program_with_sound(white_corner(), &clock, &CanvasSet::standard(), None);
    let device = Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    program.prepared.keep(Prepared {
        path: VideoPath::NvencH264,
        device: Some(device.into()),
        display: DisplayBackend::IN_TESTS,
        encoder: Some(nvenc(codecs)),
        passed: Vec::new(),
        scene_device: KeptDevice::on(AdapterPreference::Warp),
    });
    program
}

const RTX_40: [VideoCodec; 3] = [VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Av1];
const RTX_30: [VideoCodec; 2] = [VideoCodec::H264, VideoCodec::Hevc];

#[test]
fn av1_is_recorded_only_where_the_card_encodes_it() {
    let program = on_a_card(&RTX_40);
    assert_eq!(
        program.codec_setup(RecordingCodec::Av1).unwrap().unwrap(),
        "The active scene, 1920×1080 at 60 fps, AV1 (NVENC)."
    );
    let launcher = Arc::clone(&program)
        .codec_launcher(RecordingCodec::Av1, None)
        .expect("the card encodes it");
    assert_eq!(
        RecordingLauncher::setup(launcher.as_ref()).unwrap(),
        "The active scene, 1920×1080 at 60 fps, AV1 (NVENC)."
    );
    let source = ProgramEncoder::new(program);
    assert_eq!(source.records_av1(), Some(true));

    let program = on_a_card(&RTX_30);
    assert!(program.codec_setup(RecordingCodec::Av1).is_none());
    assert!(Arc::clone(&program)
        .codec_launcher(RecordingCodec::Av1, None)
        .is_none());
    assert_eq!(ProgramEncoder::new(program).records_av1(), Some(false));
}

/// A canvas beside the program is recorded in AV1 too, at its own size.
#[test]
fn a_canvas_beside_the_program_is_recorded_in_av1_too() {
    let program = on_a_card(&RTX_40);
    let set = CanvasSet::standard();
    let mobile = &set.canvases()[1];
    let beside = Arc::new(program.beside(mobile).expect("composed"));
    let size = mobile.settings().size;
    assert_eq!(
        beside.codec_setup(RecordingCodec::Av1).unwrap().unwrap(),
        format!(
            "The active scene, {}×{} at 60 fps, AV1 (NVENC).",
            size.width, size.height
        )
    );
    assert!(beside.codec_launcher(RecordingCodec::Av1, None).is_some());
}

/// What Settings > Output keeps reaches NVENC in AV1, on its scale and
/// without the B-frames.
#[test]
fn the_saved_settings_are_recorded_in_av1_without_b_frames() {
    let (_, config) = VideoPath::NvencH264.encoder(ProgramRate::Recording);
    let controls = nvenc(&RTX_40);
    let encoder = |saved| {
        let config = av1(config.clone(), Some(&controls), saved).unwrap();
        assert_eq!(config.codec, VideoCodec::Av1);
        assert_eq!(config.gop.max_b_frames, 0);
        openrecord_nvenc::config::settings(&config).expect("NVENC takes it");
        config
    };
    let unsaved = encoder(None);
    assert_eq!(unsaved.rate_control, config.rate_control);
    let saved = OutputVideoSettings {
        b_frames: 2,
        preset: QualityPreset::HighQuality,
        ..OutputVideoSettings::stream_default(&controls)
    };
    assert_eq!(encoder(Some(saved)).preset, QualityPreset::HighQuality);
}

/// A stream in AV1 is encoded on the card at the canvas's own size.
#[test]
fn a_stream_in_av1_is_encoded_on_a_card_that_does() {
    let program = on_a_card(&RTX_40);
    assert_eq!(program.stream_codecs(), RTX_40);
    let asked = StreamEncode {
        codec: Some(VideoCodec::Av1),
        video_kbps: Some(9_000),
        ..StreamEncode::default()
    };
    let make = stream_launchers(Arc::clone(&program));
    let stream = make(&CanvasSet::standard().canvases()[0], &asked).expect("composed");
    let path = stream.prepared.get().unwrap().path;
    assert_eq!(path, VideoPath::NvencH264, "not the software encoder");
    let shape = stream.scene_shape(path);
    assert_eq!(shape.encoded, (1920, 1080));
    let rate = ProgramRate::Stream {
        max_kbps: Some(9_000),
    };
    assert!(matches!(
        stream.rate_control(rate),
        Some(RateControlMode::ConstantBitrate {
            bitrate_kbps: 9_000,
            ..
        })
    ));
}
