//! What Settings > Output offers on the VideoToolbox backends (ADR-0245,
//! ADR-0386). Pure, so it is tested on every platform.

use openrecord_application::ports::encoding::BackendDescriptor;
use openrecord_application::services::encoder_settings::output::{EncoderControls, PRESETS};

use super::choice::limits;
use super::mapping::speed_over_quality;

/// The controls of the VideoToolbox backend `descriptor` describes: its
/// descriptor, the bounds every encoder here takes, no B-frames, and each
/// preset as what it puts first.
#[must_use]
pub fn controls(descriptor: BackendDescriptor) -> EncoderControls {
    EncoderControls {
        descriptor,
        limits: limits(),
        max_b_frames: 0,
        presets: PRESETS.map(|preset| {
            let first = if speed_over_quality(preset) {
                "speed over quality"
            } else {
                "quality over speed"
            };
            (preset, first.to_owned())
        }),
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::encoding::{
        GopConfig, LatencyMode, QualityPreset, RateControlMode, RateControlModeKind, VideoCodec,
        VideoEncoderConfig,
    };
    use openrecord_application::services::encoder_settings::check_video_settings;
    use openrecord_application::services::encoder_settings::output::{OutputEncoder, OutputForm};
    use openrecord_application::services::program_output::ProgramRate;
    use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat};

    use super::*;
    use crate::video_toolbox::choice::tests::apple_silicon;
    use crate::video_toolbox::choice::{descriptor, entry_for};
    use crate::video_toolbox::mapping::{bits_per_second, plan, VtRate};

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

    /// Every setting the Output form passes on a VideoToolbox backend opens
    /// through the backend's check and reaches the properties it stands for.
    #[test]
    fn the_output_forms_settings_reach_the_properties() {
        let entries = apple_silicon();
        let mut cases = 0;
        for hardware in [true, false] {
            let controls = controls(descriptor(&entries, hardware).unwrap());
            assert_eq!(controls.b_frames(), 0);
            let rates = entry_for(&entries, VideoCodec::H264, hardware)
                .unwrap()
                .rates;
            for rate in [FrameRate::FPS_30, FrameRate::FPS_60] {
                let encoder = OutputEncoder {
                    controls: controls.clone(),
                    frame_rate: rate,
                };
                let default = encoder.settings_or_default(None);
                for kind in controls.rate_controls() {
                    for preset in PRESETS {
                        let mut form = OutputForm::from_settings(&default);
                        form.rate_control = kind;
                        form.preset = preset;
                        form.bitrate = "8000".into();
                        form.peak = "12000".into();
                        form.quality = "30".into();
                        form.keyframe_seconds = "4".into();
                        let settings = encoder.check(&form, &default).unwrap();
                        let config = encoder.config(&settings, &base(rate), ProgramRate::Recording);
                        check_video_settings(&controls.descriptor, &limits(), &config).unwrap();
                        let plan = plan(&config, rates);
                        assert_eq!(plan.keyframe_interval, (4 * rate.num).cast_signed());
                        match (kind, plan.rate) {
                            (RateControlModeKind::Cbr, VtRate::Constant(bits)) => {
                                assert!(hardware);
                                assert_eq!(bits, bits_per_second(8_000));
                            }
                            (RateControlModeKind::Cbr, VtRate::Average { average, .. }) => {
                                assert!(!hardware);
                                assert_eq!(average, bits_per_second(8_000));
                            }
                            (RateControlModeKind::Vbr, VtRate::Average { limit_bytes, .. }) => {
                                assert_eq!(limit_bytes, 1_500_000);
                            }
                            (RateControlModeKind::Cq, VtRate::FrameQp(value)) => {
                                assert_eq!(value, 30);
                            }
                            (RateControlModeKind::Cqp, VtRate::FrameQp(qp)) => assert_eq!(qp, 30),
                            other => panic!("{other:?}"),
                        }
                        cases += 1;
                    }
                }
            }
        }
        // Hardware: 4 rate controls x 5 presets; software: 2 x 5; two rates.
        assert_eq!(cases, 2 * (4 * 5 + 2 * 5));
    }

    /// The software encoder has no quality mode: the settings offered first
    /// are ones it takes.
    #[test]
    fn the_default_settings_open_on_both_backends() {
        let entries = apple_silicon();
        for hardware in [true, false] {
            let encoder = OutputEncoder {
                controls: controls(descriptor(&entries, hardware).unwrap()),
                frame_rate: FrameRate::FPS_60,
            };
            let settings = encoder.settings_or_default(None);
            let config =
                encoder.config(&settings, &base(FrameRate::FPS_60), ProgramRate::Recording);
            assert_eq!(encoder.refusals(&config), Vec::new());
        }
    }
}
