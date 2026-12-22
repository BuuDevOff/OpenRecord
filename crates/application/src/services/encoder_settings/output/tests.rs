use openrecord_media_core::{ColorSpace, PixelFormat};

use super::*;
use crate::ports::encoding::{BackendId, BackendKind, VideoCodec};
use crate::services::encoder_settings::video_setting_refusals;

/// A backend like rav1e: no B-frames, no peak held, every rate control.
fn software() -> EncoderControls {
    EncoderControls {
        descriptor: BackendDescriptor {
            id: BackendId::new("software.test"),
            display_name: "test".into(),
            kind: BackendKind::Software,
            supported_video_codecs: vec![VideoCodec::Av1],
            supported_audio_codecs: vec![],
            supported_pixel_formats: vec![PixelFormat::I420],
            rate_control_modes: vec![
                RateControlModeKind::Cqp,
                RateControlModeKind::Vbr,
                RateControlModeKind::Cbr,
                RateControlModeKind::Cq,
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
        // Ignored: the descriptor reorders no frame.
        max_b_frames: 4,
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
    controls.limits = EncoderLimits {
        max_keyframe_interval: u32::MAX,
        max_bitrate_kbps: 800_000,
        holds_peak_bitrate: true,
        ..controls.limits
    };
    controls
}

fn base(controls: &EncoderControls, rate: FrameRate) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: controls.descriptor.supported_video_codecs[0],
        input_pixel_format: controls.descriptor.supported_pixel_formats[0],
        width: 1280,
        height: 720,
        frame_rate: rate,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantQuality { quality: 30 },
        gop: GopConfig {
            keyframe_interval_frames: 1,
            max_b_frames: 0,
            scene_cut_detection: true,
        },
        preset: QualityPreset::UltraFast,
        latency: LatencyMode::ZeroLatency,
    }
}

fn form(controls: &EncoderControls) -> OutputForm {
    OutputForm::from_settings(&OutputVideoSettings::stream_default(controls))
}

fn check(
    controls: &EncoderControls,
    form: &OutputForm,
) -> Result<OutputVideoSettings, Vec<FieldProblem>> {
    form.check(
        controls,
        FrameRate::FPS_60,
        &OutputVideoSettings::stream_default(controls),
    )
}

fn problem(field: OutputField, issue: FieldIssue) -> FieldProblem {
    FieldProblem { field, issue }
}

#[test]
fn the_controls_offer_what_the_backend_takes() {
    let software = software();
    assert_eq!(
        software.rate_controls(),
        vec![
            RateControlModeKind::Cbr,
            RateControlModeKind::Vbr,
            RateControlModeKind::Cq,
            RateControlModeKind::Cqp,
        ]
    );
    assert_eq!(software.b_frames(), 0);
    assert_eq!(
        software.preset_parameters(QualityPreset::Fast),
        "speed Fast"
    );
    // 1000 frames at 60 fps: 16 whole seconds.
    assert_eq!(software.max_keyframe_seconds(FrameRate::FPS_60), 16);
    assert_eq!(
        software.max_keyframe_seconds(FrameRate { num: 1, den: 0 }),
        0
    );
    let hardware = hardware();
    assert_eq!(
        hardware.rate_controls(),
        vec![
            RateControlModeKind::Cbr,
            RateControlModeKind::Vbr,
            RateControlModeKind::Cq,
        ]
    );
    assert_eq!(hardware.b_frames(), 4);
    assert_eq!(
        hardware.max_keyframe_seconds(FrameRate::FPS_60),
        MAX_KEYFRAME_SECONDS
    );
}

#[test]
fn the_stream_default_is_a_constant_bitrate_where_offered() {
    let mut controls = software();
    let default = OutputVideoSettings::stream_default(&controls);
    assert_eq!(default.rate_control, RateControlModeKind::Cbr);
    assert_eq!(
        default.rate_control_mode(),
        RateControlMode::ConstantBitrate {
            bitrate_kbps: 6_000,
            buffer_ms: CBR_BUFFER_MS,
        }
    );
    assert_eq!(default.latency(), LatencyMode::LowLatency);
    controls.descriptor.rate_control_modes =
        vec![RateControlModeKind::Cq, RateControlModeKind::Vbr];
    controls.limits.max_bitrate_kbps = 2_500;
    let default = OutputVideoSettings::stream_default(&controls);
    assert_eq!(
        default.rate_control_mode(),
        RateControlMode::VariableBitrate {
            average_kbps: 2_500,
            max_kbps: 2_500,
        }
    );
}

#[test]
fn the_fields_of_saved_settings_give_them_back() {
    for controls in [software(), hardware()] {
        let saved = OutputVideoSettings {
            rate_control: RateControlModeKind::Vbr,
            bitrate_kbps: 4_000,
            peak_kbps: 9_000,
            quality: 19,
            keyframe_seconds: 4,
            b_frames: controls.b_frames(),
            low_latency: false,
            preset: QualityPreset::HighQuality,
        };
        let form = OutputForm::from_settings(&saved);
        assert_eq!(form.check(&controls, FrameRate::FPS_30, &saved), Ok(saved));
    }
}

/// A change to the typed fields.
type Edit = Box<dyn Fn(&mut OutputForm)>;

#[test]
fn each_field_problem_names_its_field() {
    let controls = software();
    let cases: Vec<(Edit, FieldProblem)> = vec![
        (
            Box::new(|form| form.bitrate = " ".into()),
            problem(OutputField::Bitrate, FieldIssue::Empty),
        ),
        (
            Box::new(|form| form.bitrate = "6k".into()),
            problem(OutputField::Bitrate, FieldIssue::NotANumber),
        ),
        (
            Box::new(|form| form.bitrate = "-5".into()),
            problem(OutputField::Bitrate, FieldIssue::NotANumber),
        ),
        (
            Box::new(|form| form.bitrate = "0".into()),
            problem(
                OutputField::Bitrate,
                FieldIssue::OutOfRange {
                    min: 1,
                    max: 100_000,
                },
            ),
        ),
        (
            Box::new(|form| form.bitrate = "99999999999".into()),
            problem(
                OutputField::Bitrate,
                FieldIssue::OutOfRange {
                    min: 1,
                    max: 100_000,
                },
            ),
        ),
        (
            Box::new(|form| {
                form.rate_control = RateControlModeKind::Vbr;
                form.bitrate = "6000".into();
                form.peak = "5000".into();
            }),
            problem(OutputField::Peak, FieldIssue::PeakBelowAverage),
        ),
        (
            Box::new(|form| {
                form.rate_control = RateControlModeKind::Cq;
                form.quality = "52".into();
            }),
            problem(
                OutputField::Quality,
                FieldIssue::OutOfRange { min: 0, max: 51 },
            ),
        ),
        (
            Box::new(|form| {
                form.rate_control = RateControlModeKind::Cqp;
                form.quality = "x".into();
            }),
            problem(OutputField::Quality, FieldIssue::NotANumber),
        ),
        (
            Box::new(|form| form.keyframe_seconds = "0".into()),
            problem(
                OutputField::KeyframeInterval,
                FieldIssue::OutOfRange { min: 1, max: 16 },
            ),
        ),
        (
            Box::new(|form| form.keyframe_seconds = "17".into()),
            problem(
                OutputField::KeyframeInterval,
                FieldIssue::OutOfRange { min: 1, max: 16 },
            ),
        ),
        (
            Box::new(|form| form.b_frames = "1".into()),
            problem(
                OutputField::BFrames,
                FieldIssue::OutOfRange { min: 0, max: 0 },
            ),
        ),
    ];
    for (edit, expected) in cases {
        let mut typed = form(&controls);
        edit(&mut typed);
        assert_eq!(check(&controls, &typed), Err(vec![expected]), "{expected}");
    }
}

#[test]
fn a_rate_control_the_backend_lacks_is_refused_first_with_the_other_problems() {
    let controls = hardware();
    let mut typed = form(&controls);
    typed.rate_control = RateControlModeKind::Cqp;
    typed.quality = "60".into();
    typed.b_frames = "5".into();
    assert_eq!(
        check(&controls, &typed),
        Err(vec![
            problem(OutputField::RateControl, FieldIssue::NotOffered),
            problem(
                OutputField::Quality,
                FieldIssue::OutOfRange { min: 0, max: 51 }
            ),
            problem(
                OutputField::BFrames,
                FieldIssue::OutOfRange { min: 0, max: 4 }
            ),
        ])
    );
}

#[test]
fn only_the_fields_of_the_picked_rate_control_are_checked() {
    let controls = software();
    let saved = OutputVideoSettings::stream_default(&controls);
    let mut typed = form(&controls);
    typed.rate_control = RateControlModeKind::Cq;
    typed.quality = "18".into();
    typed.bitrate = "60".into();
    typed.peak = "half-typed".into();
    let picked = check(&controls, &typed).expect("constant quality passes");
    assert_eq!(picked.quality, 18);
    assert_eq!(picked.bitrate_kbps, saved.bitrate_kbps);
    assert_eq!(picked.peak_kbps, saved.peak_kbps);
    typed.rate_control = RateControlModeKind::Cbr;
    typed.quality = String::new();
    let picked = check(&controls, &typed).expect("a constant bitrate passes");
    assert_eq!(picked.bitrate_kbps, 60);
    assert_eq!(picked.quality, saved.quality);
}

#[test]
fn apply_writes_every_setting_into_the_config() {
    let controls = hardware();
    let settings = OutputVideoSettings {
        rate_control: RateControlModeKind::Vbr,
        bitrate_kbps: 4_000,
        peak_kbps: 6_000,
        quality: 23,
        keyframe_seconds: 2,
        b_frames: 2,
        low_latency: false,
        preset: QualityPreset::HighQuality,
    };
    let ntsc = FrameRate {
        num: 30_000,
        den: 1_001,
    };
    let base = base(&controls, ntsc);
    let config = settings.apply(&base);
    assert_eq!(
        config.rate_control,
        RateControlMode::VariableBitrate {
            average_kbps: 4_000,
            max_kbps: 6_000,
        }
    );
    // 2 s at 29.97 fps is 59.94 frames, rounded up.
    assert_eq!(config.gop.keyframe_interval_frames, 60);
    assert_eq!(config.gop.max_b_frames, 2);
    assert!(config.gop.scene_cut_detection, "kept from the base");
    assert_eq!(config.preset, QualityPreset::HighQuality);
    assert_eq!(config.latency, LatencyMode::Balanced);
    assert_eq!(
        (config.codec, config.width, config.height, config.frame_rate),
        (base.codec, base.width, base.height, ntsc)
    );
    let quality = OutputVideoSettings {
        rate_control: RateControlModeKind::Cqp,
        quality: 30,
        low_latency: true,
        ..settings
    };
    assert_eq!(
        quality.rate_control_mode(),
        RateControlMode::ConstantQuantization { qp: 30 }
    );
    assert_eq!(quality.latency(), LatencyMode::LowLatency);
}

/// Every value a form check passes is one the backend's own check takes,
/// and every value just past a bound is stopped at the form.
#[test]
fn what_the_form_passes_the_backend_takes() {
    let rates = [
        FrameRate::FPS_30,
        FrameRate::FPS_60,
        FrameRate {
            num: 60_000,
            den: 1_001,
        },
    ];
    let mut checked = 0;
    for controls in [software(), hardware()] {
        for rate in rates {
            let base = base(&controls, rate);
            let saved = OutputVideoSettings::stream_default(&controls);
            let max_kbps = controls.max_bitrate_kbps().to_string();
            let max_seconds = controls.max_keyframe_seconds(rate).to_string();
            let max_b = controls.b_frames().to_string();
            for kind in controls.rate_controls() {
                for preset in PRESETS {
                    for low_latency in [true, false] {
                        for (bitrate, quality, seconds, b_frames) in [
                            ("1", "0", "1", "0"),
                            (
                                max_kbps.as_str(),
                                "51",
                                max_seconds.as_str(),
                                max_b.as_str(),
                            ),
                        ] {
                            let typed = OutputForm {
                                rate_control: kind,
                                preset,
                                low_latency,
                                bitrate: bitrate.into(),
                                peak: max_kbps.clone(),
                                quality: quality.into(),
                                keyframe_seconds: seconds.into(),
                                b_frames: b_frames.into(),
                            };
                            let settings = typed
                                .check(&controls, rate, &saved)
                                .unwrap_or_else(|problems| panic!("{typed:?}: {problems:?}"));
                            let config = settings.apply(&base);
                            assert_eq!(
                                video_setting_refusals(
                                    &controls.descriptor,
                                    &controls.limits,
                                    &config
                                ),
                                vec![],
                                "{settings:?}"
                            );
                            checked += 1;
                        }
                    }
                }
            }
            let mut past = form(&controls);
            past.keyframe_seconds = (controls.max_keyframe_seconds(rate) + 1).to_string();
            assert!(past.check(&controls, rate, &saved).is_err());
            let mut past = form(&controls);
            past.bitrate = (controls.max_bitrate_kbps() + 1).to_string();
            assert!(past.check(&controls, rate, &saved).is_err());
            let mut past = form(&controls);
            past.b_frames = (controls.b_frames() + 1).to_string();
            assert!(past.check(&controls, rate, &saved).is_err());
        }
    }
    // 4 + 3 rate controls, 5 presets, 2 latencies, 2 bounds, 3 rates.
    assert_eq!(checked, 7 * 5 * 2 * 2 * 3);
}

#[test]
fn problems_read_as_sentences_naming_the_field() {
    assert_eq!(
        problem(
            OutputField::KeyframeInterval,
            FieldIssue::OutOfRange { min: 1, max: 16 }
        )
        .to_string(),
        "the keyframe interval must be from 1 to 16"
    );
    assert_eq!(
        problem(OutputField::Peak, FieldIssue::PeakBelowAverage).to_string(),
        "the peak bitrate is below the average"
    );
    assert_eq!(
        problem(OutputField::RateControl, FieldIssue::NotOffered).to_string(),
        "this encoder does not offer that rate control"
    );
}

#[test]
fn kept_settings_hold_on_some_backend() {
    let default = OutputVideoSettings::stream_default(&software());
    assert!(default.is_valid());
    for broken in [
        OutputVideoSettings {
            bitrate_kbps: 0,
            ..default
        },
        OutputVideoSettings {
            peak_kbps: 0,
            ..default
        },
        OutputVideoSettings {
            quality: 52,
            ..default
        },
        OutputVideoSettings {
            keyframe_seconds: 0,
            ..default
        },
        OutputVideoSettings {
            keyframe_seconds: MAX_KEYFRAME_SECONDS + 1,
            ..default
        },
    ] {
        assert!(!broken.is_valid(), "{broken:?}");
    }
}

#[test]
fn the_output_encoder_shows_the_saved_settings_or_the_default() {
    let encoder = OutputEncoder {
        controls: hardware(),
        frame_rate: FrameRate::FPS_30,
    };
    let default = OutputVideoSettings::stream_default(&encoder.controls);
    assert_eq!(encoder.settings_or_default(None), default);
    let saved = OutputVideoSettings {
        keyframe_seconds: 60,
        ..default
    };
    assert_eq!(encoder.settings_or_default(Some(saved)), saved);
    // 60 s fits at 30 fps on this backend, and the check runs at its rate.
    assert_eq!(
        encoder.check(&OutputForm::from_settings(&saved), &default),
        Ok(saved)
    );
    let software = OutputEncoder {
        controls: software(),
        frame_rate: FrameRate::FPS_30,
    };
    assert_eq!(
        software.check(&OutputForm::from_settings(&saved), &default),
        Err(vec![problem(
            OutputField::KeyframeInterval,
            FieldIssue::OutOfRange { min: 1, max: 33 }
        )])
    );
}

#[test]
fn settings_saved_on_another_encoder_are_fitted_to_this_one() {
    // Saved on a GPU encoder: constant QP, 4 B-frames, a long GOP.
    let saved = OutputVideoSettings {
        rate_control: RateControlModeKind::Cqp,
        bitrate_kbps: 900_000,
        peak_kbps: 10,
        quality: 30,
        keyframe_seconds: 60,
        b_frames: 4,
        low_latency: false,
        preset: QualityPreset::Placebo,
    };
    let mut no_qp = software();
    no_qp.descriptor.rate_control_modes = vec![RateControlModeKind::Vbr, RateControlModeKind::Cq];
    let encoder = OutputEncoder {
        controls: no_qp,
        frame_rate: FrameRate::FPS_60,
    };
    let fitted = encoder.settings_or_default(Some(saved));
    assert_eq!(
        fitted,
        OutputVideoSettings {
            rate_control: RateControlModeKind::Vbr,
            bitrate_kbps: 100_000,
            peak_kbps: 100_000,
            quality: 30,
            keyframe_seconds: 16,
            b_frames: 0,
            low_latency: false,
            preset: QualityPreset::Placebo,
        }
    );
    assert_eq!(
        encoder.check(&OutputForm::from_settings(&fitted), &fitted),
        Ok(fitted)
    );
    // What the encoder takes stays as it was.
    let taken = OutputVideoSettings::stream_default(&encoder.controls);
    assert_eq!(taken.fit(&encoder.controls, FrameRate::FPS_60), taken);
}

/// Whatever was kept, once fitted, passes the form's check and the
/// backend's own.
#[test]
fn fitted_settings_always_pass_both_checks() {
    let rate = FrameRate::FPS_60;
    for controls in [software(), hardware()] {
        let base = base(&controls, rate);
        for rate_control in [
            RateControlModeKind::Cbr,
            RateControlModeKind::Vbr,
            RateControlModeKind::Cq,
            RateControlModeKind::Cqp,
        ] {
            for (bitrate_kbps, peak_kbps, quality, keyframe_seconds, b_frames) in [
                (1, 1, 0, 1, 0),
                (u32::MAX, 1, 51, MAX_KEYFRAME_SECONDS, u8::MAX),
                (5_000, 4_000, 23, 2, 2),
            ] {
                let kept = OutputVideoSettings {
                    rate_control,
                    bitrate_kbps,
                    peak_kbps,
                    quality,
                    keyframe_seconds,
                    b_frames,
                    low_latency: true,
                    preset: QualityPreset::Balanced,
                };
                let fitted = kept.fit(&controls, rate);
                assert_eq!(
                    OutputForm::from_settings(&fitted).check(&controls, rate, &fitted),
                    Ok(fitted),
                    "{kept:?}"
                );
                assert_eq!(
                    video_setting_refusals(
                        &controls.descriptor,
                        &controls.limits,
                        &fitted.apply(&base)
                    ),
                    vec![],
                    "{kept:?}"
                );
            }
        }
    }
}
