use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat};

use super::*;
use crate::ports::encoding::{
    BackendDescriptor, BackendId, BackendKind, GopConfig, LatencyMode, QualityPreset, VideoCodec,
};
use crate::services::encoder_settings::output::PRESETS;
use crate::services::encoder_settings::EncoderLimits;

/// A backend like rav1e: no B-frames, every rate control.
fn software() -> EncoderControls {
    EncoderControls {
        descriptor: BackendDescriptor {
            id: BackendId::new("software.test"),
            display_name: "software".into(),
            kind: BackendKind::Software,
            supported_video_codecs: vec![VideoCodec::Av1],
            supported_audio_codecs: vec![],
            supported_pixel_formats: vec![PixelFormat::I420],
            rate_control_modes: vec![
                RateControlModeKind::Cbr,
                RateControlModeKind::Vbr,
                RateControlModeKind::Cq,
                RateControlModeKind::Cqp,
            ],
            max_width: 7680,
            max_height: 4320,
            max_fps_num: 240,
            max_fps_den: 1,
            supports_b_frames: false,
            supports_hdr: false,
        },
        limits: EncoderLimits {
            min_width: 16,
            min_height: 16,
            max_keyframe_interval: 1_000,
            max_bitrate_kbps: 100_000,
            holds_peak_bitrate: false,
        },
        max_b_frames: 0,
        presets: PRESETS.map(|preset| (preset, format!("speed {preset:?}"))),
    }
}

/// A backend like NVENC: up to 4 B-frames, no constant QP.
fn hardware() -> EncoderControls {
    let mut controls = software();
    controls.descriptor.id = BackendId::new("hardware.test");
    controls.descriptor.supported_video_codecs = vec![VideoCodec::H264];
    controls.descriptor.supported_pixel_formats = vec![PixelFormat::Nv12];
    controls.descriptor.rate_control_modes = vec![
        RateControlModeKind::Cbr,
        RateControlModeKind::Vbr,
        RateControlModeKind::Cq,
    ];
    controls.descriptor.supports_b_frames = true;
    controls.max_b_frames = 4;
    controls.limits = EncoderLimits {
        max_keyframe_interval: u32::MAX,
        max_bitrate_kbps: 800_000,
        holds_peak_bitrate: true,
        ..controls.limits
    };
    controls
}

/// A backend with no constant bitrate.
fn variable_only() -> EncoderControls {
    let mut controls = software();
    controls.descriptor.rate_control_modes =
        vec![RateControlModeKind::Vbr, RateControlModeKind::Cq];
    controls
}

fn encoder(controls: EncoderControls, frame_rate: FrameRate) -> OutputEncoder {
    OutputEncoder {
        controls,
        frame_rate,
    }
}

fn base(controls: &EncoderControls, rate: FrameRate) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: controls.descriptor.supported_video_codecs[0],
        input_pixel_format: controls.descriptor.supported_pixel_formats[0],
        width: 1920,
        height: 1080,
        frame_rate: rate,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantQuality { quality: 23 },
        gop: GopConfig {
            keyframe_interval_frames: 60,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::UltraFast,
        latency: LatencyMode::LowLatency,
    }
}

fn saved(rate_control: RateControlModeKind) -> OutputVideoSettings {
    OutputVideoSettings {
        rate_control,
        bitrate_kbps: 8_000,
        peak_kbps: 12_000,
        quality: 28,
        keyframe_seconds: 3,
        b_frames: 2,
        low_latency: false,
        preset: QualityPreset::HighQuality,
    }
}

const STREAM: ProgramRate = ProgramRate::Stream { max_kbps: None };

fn capped(max: u32) -> ProgramRate {
    ProgramRate::Stream {
        max_kbps: Some(max),
    }
}

#[test]
fn a_recording_takes_the_picked_rate_control_as_it_is() {
    for kind in [
        RateControlModeKind::Cbr,
        RateControlModeKind::Vbr,
        RateControlModeKind::Cq,
        RateControlModeKind::Cqp,
    ] {
        let settings = saved(kind);
        assert_eq!(
            rate_control_for(&settings, &software(), ProgramRate::Recording),
            settings.rate_control_mode(),
            "{kind:?}"
        );
    }
}

#[test]
fn a_stream_holds_a_bitrate_to_its_destinations_limit() {
    let cbr = saved(RateControlModeKind::Cbr);
    assert_eq!(
        rate_control_for(&cbr, &hardware(), STREAM),
        RateControlMode::ConstantBitrate {
            bitrate_kbps: 8_000,
            buffer_ms: CBR_BUFFER_MS
        },
        "no documented limit: as picked"
    );
    assert_eq!(
        rate_control_for(&cbr, &hardware(), capped(6_000)),
        RateControlMode::ConstantBitrate {
            bitrate_kbps: 6_000,
            buffer_ms: CBR_BUFFER_MS
        }
    );
    assert_eq!(
        rate_control_for(&cbr, &hardware(), capped(10_000)),
        RateControlMode::ConstantBitrate {
            bitrate_kbps: 8_000,
            buffer_ms: CBR_BUFFER_MS
        },
        "a limit above the pick changes nothing"
    );
    let vbr = saved(RateControlModeKind::Vbr);
    assert_eq!(
        rate_control_for(&vbr, &hardware(), STREAM),
        RateControlMode::VariableBitrate {
            average_kbps: 8_000,
            max_kbps: 12_000
        }
    );
    assert_eq!(
        rate_control_for(&vbr, &hardware(), capped(10_000)),
        RateControlMode::VariableBitrate {
            average_kbps: 8_000,
            max_kbps: 10_000
        },
        "the peak is held to the limit"
    );
    assert_eq!(
        rate_control_for(&vbr, &hardware(), capped(6_000)),
        RateControlMode::VariableBitrate {
            average_kbps: 6_000,
            max_kbps: 6_000
        },
        "the average never passes the peak"
    );
}

#[test]
fn a_stream_of_a_quality_mode_runs_at_the_saved_bitrate() {
    for kind in [RateControlModeKind::Cq, RateControlModeKind::Cqp] {
        let settings = saved(kind);
        assert_eq!(
            rate_control_for(&settings, &software(), capped(6_000)),
            RateControlMode::ConstantBitrate {
                bitrate_kbps: 6_000,
                buffer_ms: CBR_BUFFER_MS
            },
            "{kind:?}"
        );
        assert_eq!(
            rate_control_for(&settings, &variable_only(), STREAM),
            RateControlMode::VariableBitrate {
                average_kbps: 8_000,
                max_kbps: 8_000
            },
            "{kind:?} without a constant bitrate"
        );
    }
}

#[test]
fn the_fit_names_every_field_it_changed() {
    let rate = FrameRate::FPS_30;
    let on_software = encoder(software(), rate);
    // Kept on NVENC: two B-frames, a constant QP NVENC lacks but rav1e has.
    let (fitted, changed) = on_software.fitted(saved(RateControlModeKind::Cqp));
    assert_eq!(fitted.b_frames, 0);
    assert_eq!(fitted.rate_control, RateControlModeKind::Cqp);
    assert_eq!(changed, vec![OutputField::BFrames]);

    let on_hardware = encoder(hardware(), rate);
    let (fitted, changed) = on_hardware.fitted(saved(RateControlModeKind::Cqp));
    assert_eq!(fitted.rate_control, RateControlModeKind::Cbr, "no QP there");
    assert_eq!(changed, vec![OutputField::RateControl]);

    let far = OutputVideoSettings {
        bitrate_kbps: 900_000,
        peak_kbps: 900_000,
        keyframe_seconds: 60,
        ..saved(RateControlModeKind::Vbr)
    };
    // rav1e keeps at most 1000 frames between keyframes: 33 s at 30 fps.
    let (fitted, changed) = on_software.fitted(far);
    assert_eq!(fitted.bitrate_kbps, 100_000);
    assert_eq!(fitted.keyframe_seconds, 33);
    assert_eq!(
        changed,
        vec![
            OutputField::Bitrate,
            OutputField::Peak,
            OutputField::KeyframeInterval,
            OutputField::BFrames
        ]
    );

    let taken = OutputVideoSettings {
        b_frames: 0,
        ..saved(RateControlModeKind::Vbr)
    };
    assert_eq!(on_software.fitted(taken), (taken, Vec::new()));
}

#[test]
fn the_config_carries_every_picked_setting_into_the_encoder() {
    let rate = FrameRate {
        num: 30_000,
        den: 1_001,
    };
    let on_hardware = encoder(hardware(), rate);
    let base = base(&on_hardware.controls, rate);
    let (settings, _) = on_hardware.fitted(saved(RateControlModeKind::Vbr));
    let config = on_hardware.config(&settings, &base, capped(10_000));
    assert_eq!(
        config.rate_control,
        RateControlMode::VariableBitrate {
            average_kbps: 8_000,
            max_kbps: 10_000
        }
    );
    // 3 s at 29.97 fps, rounded up.
    assert_eq!(config.gop.keyframe_interval_frames, 90);
    assert_eq!(config.gop.max_b_frames, 2);
    assert_eq!(config.preset, QualityPreset::HighQuality);
    assert_eq!(config.latency, LatencyMode::Balanced);
    // The picture is the base's.
    assert_eq!(
        (config.codec, config.width, config.height, config.frame_rate),
        (base.codec, base.width, base.height, base.frame_rate)
    );
    assert_eq!(config.color_space, base.color_space);
    assert_eq!(config.input_pixel_format, base.input_pixel_format);
}

#[test]
fn every_fitted_setting_opens_on_its_encoder_for_every_output() {
    let mut cases = 0;
    for controls in [software(), hardware(), variable_only()] {
        for rate in [FrameRate::FPS_30, FrameRate::FPS_60, FrameRate::FILM] {
            let on = encoder(controls.clone(), rate);
            let base = base(&controls, rate);
            for kind in [
                RateControlModeKind::Cbr,
                RateControlModeKind::Vbr,
                RateControlModeKind::Cq,
                RateControlModeKind::Cqp,
            ] {
                for preset in PRESETS {
                    for low_latency in [false, true] {
                        let kept = OutputVideoSettings {
                            preset,
                            low_latency,
                            b_frames: 4,
                            keyframe_seconds: 60,
                            ..saved(kind)
                        };
                        let (settings, _) = on.fitted(kept);
                        for output in [
                            ProgramRate::Recording,
                            STREAM,
                            capped(2_500),
                            capped(u32::MAX),
                        ] {
                            let config = on.config(&settings, &base, output);
                            assert_eq!(
                                on.refusals(&config),
                                Vec::new(),
                                "{kind:?} {preset:?} {output:?} at {rate:?}"
                            );
                            cases += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 3 * 3 * 4 * 5 * 2 * 4);
}

#[test]
fn a_setting_the_encoder_lacks_is_refused_by_name() {
    let rate = FrameRate::FPS_30;
    let on_software = encoder(software(), rate);
    let software_base = base(&on_software.controls, rate);
    // Not fitted: settings kept on NVENC as they were.
    let config = on_software.config(
        &saved(RateControlModeKind::Vbr),
        &software_base,
        ProgramRate::Recording,
    );
    let refusals = on_software.refusals(&config);
    assert_eq!(refusals, vec![SettingRefusal::BFrames { asked: 2 }]);
    let sentence = refusals[0].to_string();
    assert!(sentence.contains("B-frames"), "{sentence}");

    let on_hardware = encoder(hardware(), rate);
    let hardware_base = base(&on_hardware.controls, rate);
    let config = on_hardware.config(
        &saved(RateControlModeKind::Cqp),
        &hardware_base,
        ProgramRate::Recording,
    );
    assert!(matches!(
        on_hardware.refusals(&config).as_slice(),
        [SettingRefusal::RateControl {
            asked: RateControlModeKind::Cqp,
            ..
        }]
    ));
}

#[test]
fn the_sources_name_an_encoder_or_none() {
    assert!(NoOutputEncoder.output_encoder().is_none());
    let named = encoder(software(), FrameRate::FPS_30);
    let source: &dyn OutputEncoderSource = &named;
    let found = source.output_encoder().unwrap();
    assert_eq!(found.frame_rate, FrameRate::FPS_30);
    assert_eq!(found.controls.descriptor.id, named.controls.descriptor.id);
}
