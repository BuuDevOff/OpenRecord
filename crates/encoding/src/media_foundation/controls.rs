//! What Settings > Output offers on the Media Foundation backends
//! (ADR-0245, ADR-0263). Pure, so it is tested on every platform.

use openrecord_application::ports::encoding::BackendDescriptor;
use openrecord_application::services::encoder_settings::output::{EncoderControls, PRESETS};

use super::choice::limits;
use super::mapping::quality_vs_speed;

/// The most B-frames the page offers where a Media Foundation backend
/// reorders frames: the two the `mf_video_software` tests ask of the
/// Microsoft H.264 encoder and decode in presentation order. The hardware
/// backend's descriptor reorders none, so it offers none.
pub const MF_MAX_B_FRAMES: u8 = 2;

/// The controls of the Media Foundation backend `descriptor` describes:
/// its descriptor, the bounds every MFT here takes, [`MF_MAX_B_FRAMES`]
/// when it reorders frames, and each preset as the
/// `CODECAPI_AVEncCommonQualityVsSpeed` value it sets.
#[must_use]
pub fn controls(descriptor: BackendDescriptor) -> EncoderControls {
    EncoderControls {
        descriptor,
        limits: limits(),
        max_b_frames: MF_MAX_B_FRAMES,
        presets: PRESETS.map(|preset| {
            (
                preset,
                format!("quality vs speed {}", quality_vs_speed(preset)),
            )
        }),
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::encoding::{
        GopConfig, LatencyMode, QualityPreset, RateControlMode, RateControlModeKind, VideoCodec,
        VideoEncoderConfig,
    };
    use openrecord_application::services::encoder_settings::output::{
        OutputEncoder, OutputForm, OutputVideoSettings,
    };
    use openrecord_application::services::encoder_settings::{
        check_video_settings, SettingRefusal,
    };
    use openrecord_application::services::program_output::ProgramRate;
    use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat};

    use super::*;
    use crate::media_foundation::choice::{hardware_descriptor, software_descriptor, MftEntry};
    use crate::media_foundation::mapping::{
        common_quality, plan, CodecProperty, CodecValue, EncodePlan, RATE_CBR,
        RATE_PEAK_CONSTRAINED_VBR, RATE_QUALITY,
    };
    use crate::media_foundation::{MS_H264_ENCODER_CLSID, VENDOR_INTEL};

    fn entries() -> Vec<MftEntry> {
        vec![
            MftEntry {
                codec: VideoCodec::H264,
                clsid: MS_H264_ENCODER_CLSID,
                name: "Microsoft H.264 encoder".into(),
                hardware: false,
                asynchronous: false,
                vendor_id: None,
            },
            MftEntry {
                codec: VideoCodec::H264,
                clsid: 0x1234,
                name: "Vendor H.264 encoder".into(),
                hardware: true,
                asynchronous: true,
                vendor_id: Some(VENDOR_INTEL),
            },
        ]
    }

    fn software() -> EncoderControls {
        controls(software_descriptor(&entries(), true).unwrap())
    }

    fn hardware() -> EncoderControls {
        controls(hardware_descriptor(&entries(), None).unwrap())
    }

    fn base(rate: FrameRate) -> VideoEncoderConfig {
        VideoEncoderConfig {
            codec: VideoCodec::H264,
            input_pixel_format: PixelFormat::Nv12,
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
            preset: QualityPreset::Balanced,
            latency: LatencyMode::LowLatency,
        }
    }

    fn property(plan: &EncodePlan, property: CodecProperty) -> Option<CodecValue> {
        plan.settings
            .iter()
            .find(|setting| setting.property == property)
            .map(|setting| setting.value)
    }

    #[test]
    fn the_controls_offer_b_frames_only_where_frames_are_reordered() {
        assert_eq!(software().b_frames(), MF_MAX_B_FRAMES);
        assert_eq!(hardware().b_frames(), 0);
        assert_eq!(
            software().preset_parameters(QualityPreset::UltraFast),
            "quality vs speed 0"
        );
        assert_eq!(
            hardware().preset_parameters(QualityPreset::Placebo),
            "quality vs speed 100"
        );
        assert_eq!(
            software().rate_controls(),
            vec![
                RateControlModeKind::Cbr,
                RateControlModeKind::Vbr,
                RateControlModeKind::Cq,
                RateControlModeKind::Cqp
            ]
        );
    }

    /// Every setting the Output form passes on a Media Foundation
    /// backend opens through the backend's check and reaches the
    /// `ICodecAPI` values its builder sets.
    #[test]
    fn the_output_forms_settings_reach_the_codec_api_values() {
        let mut cases = 0;
        for controls in [software(), hardware()] {
            for rate in [FrameRate::FPS_30, FrameRate::FPS_60] {
                let encoder = OutputEncoder {
                    controls: controls.clone(),
                    frame_rate: rate,
                };
                let default = encoder.settings_or_default(None);
                for kind in controls.rate_controls() {
                    for preset in PRESETS {
                        for low_latency in [false, true] {
                            for b_frames in 0..=controls.b_frames() {
                                let mut form = OutputForm::from_settings(&default);
                                form.rate_control = kind;
                                form.preset = preset;
                                form.low_latency = low_latency;
                                form.bitrate = "8000".into();
                                form.peak = "12000".into();
                                form.quality = "30".into();
                                form.keyframe_seconds = "4".into();
                                form.b_frames = b_frames.to_string();
                                let settings = encoder.check(&form, &default).unwrap();
                                let config =
                                    encoder.config(&settings, &base(rate), ProgramRate::Recording);
                                check_video_settings(&controls.descriptor, &limits(), &config)
                                    .unwrap();
                                let plan = plan(&config);
                                let mode = match kind {
                                    RateControlModeKind::Cbr => RATE_CBR,
                                    RateControlModeKind::Vbr => RATE_PEAK_CONSTRAINED_VBR,
                                    RateControlModeKind::Cq | RateControlModeKind::Cqp => {
                                        RATE_QUALITY
                                    }
                                };
                                assert_eq!(
                                    property(&plan, CodecProperty::RateControlMode),
                                    Some(CodecValue::U32(mode))
                                );
                                assert_eq!(
                                    property(&plan, CodecProperty::GopSize),
                                    Some(CodecValue::U32(4 * rate.num))
                                );
                                assert_eq!(
                                    property(&plan, CodecProperty::QualityVsSpeed),
                                    Some(CodecValue::U32(quality_vs_speed(preset)))
                                );
                                assert_eq!(plan.b_frames, u32::from(b_frames));
                                assert_eq!(plan.low_latency, low_latency && b_frames == 0);
                                match kind {
                                    RateControlModeKind::Vbr => assert_eq!(
                                        property(&plan, CodecProperty::MaxBitRate),
                                        Some(CodecValue::U32(12_000_000))
                                    ),
                                    RateControlModeKind::Cbr => assert_eq!(
                                        property(&plan, CodecProperty::MeanBitRate),
                                        Some(CodecValue::U32(8_000_000))
                                    ),
                                    RateControlModeKind::Cqp => assert_eq!(
                                        property(&plan, CodecProperty::EncodeQp),
                                        Some(CodecValue::U64(30))
                                    ),
                                    RateControlModeKind::Cq => assert_eq!(
                                        property(&plan, CodecProperty::Quality),
                                        Some(CodecValue::U32(common_quality(30)))
                                    ),
                                }
                                cases += 1;
                            }
                        }
                    }
                }
            }
        }
        // Software: 4 rate controls x 5 presets x 2 latencies x 3 B-frame
        // counts; hardware: the same with no B-frames; at two rates.
        assert_eq!(cases, 2 * (4 * 5 * 2 * 3 + 4 * 5 * 2));
    }

    #[test]
    fn a_stream_on_media_foundation_holds_its_destinations_limit() {
        let encoder = OutputEncoder {
            controls: hardware(),
            frame_rate: FrameRate::FPS_30,
        };
        let settings = OutputVideoSettings {
            rate_control: RateControlModeKind::Cq,
            ..encoder.settings_or_default(None)
        };
        let config = encoder.config(
            &settings,
            &base(FrameRate::FPS_30),
            ProgramRate::Stream {
                max_kbps: Some(4_500),
            },
        );
        let plan = plan(&config);
        assert_eq!(
            property(&plan, CodecProperty::RateControlMode),
            Some(CodecValue::U32(RATE_CBR))
        );
        assert_eq!(
            property(&plan, CodecProperty::MeanBitRate),
            Some(CodecValue::U32(4_500_000))
        );
    }

    #[test]
    fn b_frames_kept_for_another_encoder_are_refused_by_name_on_hardware() {
        let encoder = OutputEncoder {
            controls: hardware(),
            frame_rate: FrameRate::FPS_30,
        };
        let kept = OutputVideoSettings {
            b_frames: 2,
            ..encoder.settings_or_default(None)
        };
        let config = encoder.config(&kept, &base(FrameRate::FPS_30), ProgramRate::Recording);
        assert_eq!(
            encoder.refusals(&config),
            vec![SettingRefusal::BFrames { asked: 2 }]
        );
        let error = check_video_settings(&hardware().descriptor, &limits(), &config)
            .unwrap_err()
            .to_string();
        assert!(error.contains("B-frames"), "{error}");
        // Fitted first, as the app does, they open.
        let (fitted, _) = encoder.fitted(kept);
        let config = encoder.config(&fitted, &base(FrameRate::FPS_30), ProgramRate::Recording);
        assert_eq!(encoder.refusals(&config), Vec::new());
    }
}
