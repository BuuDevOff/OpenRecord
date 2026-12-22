//! The saved Settings > Output encoder settings reach the encoder Record
//! and Go Live open (ADR-0263): rav1e opened with them, NVENC through its
//! parameter builder only (never opened), nothing changed while nothing
//! is saved, and a refused setting named and not opened. No GPU, no
//! capture.

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::encoding::{
    BackendId, EncoderError, EncodingPort, LatencyMode, QualityPreset, RateControlMode,
    RateControlModeKind,
};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::services::encoder_settings::output::{
    EncoderControls, OutputVideoSettings, CBR_BUFFER_MS,
};
use openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource;
use openrecord_application::services::encoder_settings::EncoderLimits;
use openrecord_application::services::program_output::ProgramRate;
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::SystemMediaClock;
use openrecord_nvenc::config::{settings as nvenc_settings, RateControl as NvencRate, Tuning};

use openrecord_application::ports::recorder::LaunchError;
use openrecord_media_core::MediaClock;

use super::super::launch::VideoSide;
use super::super::plan::{VideoPath, FRAME_RATE, NO_DISPLAY};
use super::output_settings::{
    path_controls, saved, settle, switched_rate, ProgramEncoder, SETTING_REFUSED,
};
use super::{EncoderChoice, WgcVideo, WindowsProgram};

/// NVENC's controls as `openrecord_nvenc::controls` gives them for a GPU
/// with H.264 and HEVC and up to 4 B-frames, without a probe.
fn nvenc() -> EncoderControls {
    let mut controls = Rav1eBackend::controls();
    controls.descriptor = openrecord_application::ports::encoding::BackendDescriptor {
        id: BackendId::new(openrecord_nvenc::NVENC_BACKEND_ID),
        display_name: "NVIDIA NVENC (test)".into(),
        kind: openrecord_application::ports::encoding::BackendKind::HardwareNvidia,
        supported_video_codecs: vec![
            openrecord_application::ports::encoding::VideoCodec::H264,
            openrecord_application::ports::encoding::VideoCodec::Hevc,
        ],
        supported_audio_codecs: Vec::new(),
        supported_pixel_formats: vec![openrecord_media_core::PixelFormat::Nv12],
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
    controls.limits = EncoderLimits {
        min_width: 145,
        min_height: 49,
        max_keyframe_interval: u32::MAX,
        max_bitrate_kbps: u32::MAX / 1_000,
        holds_peak_bitrate: true,
    };
    controls.max_b_frames = 4;
    controls
}

fn kept() -> OutputVideoSettings {
    OutputVideoSettings {
        rate_control: RateControlModeKind::Vbr,
        bitrate_kbps: 1_500,
        peak_kbps: 3_000,
        quality: 30,
        keyframe_seconds: 1,
        b_frames: 2,
        low_latency: false,
        preset: QualityPreset::Fast,
    }
}

const OUTPUTS: [ProgramRate; 3] = [
    ProgramRate::Recording,
    ProgramRate::Stream { max_kbps: None },
    ProgramRate::Stream {
        max_kbps: Some(2_500),
    },
];

#[test]
fn nothing_saved_keeps_each_outputs_own_settings() {
    let nvenc = nvenc();
    for path in [VideoPath::NvencH264, VideoPath::SoftwareAv1] {
        let controls = path_controls(path, Some(&nvenc));
        for rate in OUTPUTS {
            let (_, built) = path.encoder(rate);
            let settled = settle(built.clone(), controls.as_ref(), None, rate).unwrap();
            assert_eq!(format!("{settled:?}"), format!("{built:?}"), "{path:?}");
            let fallback = path.rate_control(rate);
            assert_eq!(
                switched_rate(controls.as_ref(), None, rate, fallback),
                fallback
            );
        }
    }
    // An NVENC path whose controls were not kept opens as it always did.
    let (_, built) = VideoPath::NvencH264.encoder(ProgramRate::Recording);
    let settled = settle(built.clone(), None, Some(kept()), ProgramRate::Recording).unwrap();
    assert_eq!(format!("{settled:?}"), format!("{built:?}"));
}

#[test]
fn saved_settings_open_rav1e_for_a_recording() {
    let path = VideoPath::SoftwareAv1;
    let (backend, built) = path.encoder(ProgramRate::Recording);
    let controls = path_controls(path, None).unwrap();
    let settled = settle(
        built.clone(),
        Some(&controls),
        Some(kept()),
        ProgramRate::Recording,
    )
    .unwrap();
    assert_eq!(
        settled.rate_control,
        RateControlMode::VariableBitrate {
            average_kbps: 1_500,
            max_kbps: 3_000
        }
    );
    assert_eq!(settled.gop.keyframe_interval_frames, 30, "1 s at 30 fps");
    assert_eq!(settled.gop.max_b_frames, 0, "rav1e reorders none");
    assert_eq!(settled.preset, QualityPreset::Fast);
    assert_eq!(settled.latency, LatencyMode::Balanced);
    assert_eq!((settled.width, settled.height), (built.width, built.height));
    assert_eq!(backend.as_str(), RAV1E_BACKEND_ID);
    block_on(Rav1eBackend.open_video_encoder(&backend, settled))
        .expect("rav1e opens with the saved settings");
}

#[test]
fn saved_settings_reach_nvencs_parameters_for_a_stream() {
    let path = VideoPath::NvencH264;
    let nvenc = nvenc();
    let rate = ProgramRate::Stream {
        max_kbps: Some(2_500),
    };
    let (_, built) = path.encoder(rate);
    let settled = settle(built, Some(&nvenc), Some(kept()), rate).unwrap();
    let parameters = nvenc_settings(&settled).expect("NVENC's builder takes them");
    assert_eq!(
        parameters.rate_control,
        NvencRate::Vbr {
            average: 1_500_000,
            max: 2_500_000
        },
        "the peak held to the destination's limit"
    );
    assert_eq!(parameters.gop_length, 30);
    assert_eq!(parameters.b_frames, 2);
    assert_eq!(parameters.preset, 3, "Fast is P3");
    assert_eq!(parameters.tuning, Tuning::HighQuality, "low latency off");

    // A constant quality streams at the saved bitrate, held the same way.
    let quality = OutputVideoSettings {
        rate_control: RateControlModeKind::Cq,
        low_latency: true,
        ..kept()
    };
    let (_, built) = path.encoder(rate);
    let settled = settle(built, Some(&nvenc), Some(quality), rate).unwrap();
    assert_eq!(
        settled.rate_control,
        RateControlMode::ConstantBitrate {
            bitrate_kbps: 1_500,
            buffer_ms: CBR_BUFFER_MS
        }
    );
    let parameters = nvenc_settings(&settled).unwrap();
    assert_eq!(parameters.tuning, Tuning::LowLatency);
    // And records at that quality.
    let (_, built) = path.encoder(ProgramRate::Recording);
    let settled = settle(built, Some(&nvenc), Some(quality), ProgramRate::Recording).unwrap();
    assert_eq!(
        nvenc_settings(&settled).unwrap().rate_control,
        NvencRate::ConstantQuality { target: 30 }
    );
}

#[test]
fn a_running_encoder_switches_to_the_saved_stream_rate() {
    let nvenc = nvenc();
    let quality = OutputVideoSettings {
        rate_control: RateControlModeKind::Cq,
        bitrate_kbps: 8_000,
        ..kept()
    };
    let rate = ProgramRate::Stream {
        max_kbps: Some(4_500),
    };
    let fallback = VideoPath::NvencH264.rate_control(rate);
    assert_eq!(
        switched_rate(Some(&nvenc), Some(quality), rate, fallback),
        RateControlMode::ConstantBitrate {
            bitrate_kbps: 4_500,
            buffer_ms: CBR_BUFFER_MS
        }
    );
    assert_eq!(
        switched_rate(
            Some(&nvenc),
            Some(quality),
            ProgramRate::Recording,
            fallback
        ),
        RateControlMode::ConstantQuality { quality: 30 }
    );
}

#[test]
fn a_setting_the_encoder_refuses_is_named_and_not_opened() {
    // The NVENC plan (H.264 from NV12) on rav1e's controls: every
    // refused setting is named.
    let (_, built) = VideoPath::NvencH264.encoder(ProgramRate::Recording);
    let rav1e = Rav1eBackend::controls();
    let error = settle(built, Some(&rav1e), Some(kept()), ProgramRate::Recording).unwrap_err();
    let EncoderError::UnsupportedConfig(sentence) = error else {
        panic!("not a refusal: {error}");
    };
    assert!(sentence.contains(RAV1E_BACKEND_ID), "{sentence}");
    assert!(
        sentence.contains("H264") || sentence.contains("H.264"),
        "{sentence}"
    );
    assert!(SETTING_REFUSED.chars().count() <= 31);
}

#[test]
fn the_saved_settings_are_read_from_the_store() {
    assert_eq!(saved(None), None);
    let store = InMemoryPreferencesStore::default();
    assert_eq!(saved(Some(&store)), None);
    store.save_output_video(kept()).unwrap();
    assert_eq!(saved(Some(&store)), Some(kept()));
}

#[test]
fn the_output_page_learns_the_encoder_once_the_program_chose_it() {
    let clock: Arc<dyn openrecord_media_core::MediaClock> = Arc::new(SystemMediaClock::new());
    let program = Arc::new(WindowsProgram::new(EncoderChoice::Software, None, clock));
    let source = ProgramEncoder::new(Arc::clone(&program));
    // The first look starts the choice on a thread of its own.
    let started = Instant::now();
    let named = loop {
        if let Some(named) = source.output_encoder() {
            break named;
        }
        assert!(
            started.elapsed() < Duration::from_secs(120),
            "the encoder was never named"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(named.controls.descriptor.id.as_str(), RAV1E_BACKEND_ID);
    assert_eq!(named.frame_rate, FRAME_RATE);
}

/// Record on a pipeline of its own (rav1e) opens with the saved settings
/// through the launcher's own call: the capture is built and its
/// displays listed, nothing is started.
#[test]
fn record_on_its_own_pipeline_plans_the_saved_settings() {
    let store: Arc<dyn PreferencesStore> = Arc::new(InMemoryPreferencesStore::default());
    store.save_output_video(kept()).unwrap();
    let video =
        WgcVideo::new(EncoderChoice::Software).with_output_settings(Some(Arc::clone(&store)));
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    match video.open(&clock, 1) {
        Ok(parts) => {
            let encoder = parts.plan.encoder;
            assert_eq!(
                encoder.rate_control,
                RateControlMode::VariableBitrate {
                    average_kbps: 1_500,
                    max_kbps: 3_000
                }
            );
            assert_eq!(encoder.gop.keyframe_interval_frames, 30);
            assert_eq!(encoder.gop.max_b_frames, 0);
            assert_eq!(encoder.preset, QualityPreset::Fast);
        }
        Err(LaunchError::Failed(reason)) => {
            assert_eq!(reason, NO_DISPLAY, "only a computer without a display");
        }
        Err(other) => panic!("{other}"),
    }
}
