//! The mapping of the port's `VideoEncoderConfig` to NVENC settings
//! (ADR-0018), independent of the driver's structures so it can be tested
//! everywhere.

use openrecord_application::ports::encoding::{
    LatencyMode, QualityPreset, RateControlMode, VideoCodec, VideoEncoderConfig,
};
use openrecord_media_core::{ColorRange, FrameRate, PixelFormat};

use openrecord_application::ports::encoding::EncoderError;

/// The codecs this backend encodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Codec {
    /// H.264, High profile.
    H264,
    /// HEVC, Main profile.
    Hevc,
    /// AV1, Main profile (ADR-0360).
    Av1,
}

impl Codec {
    /// The port's identifier of the codec.
    #[must_use]
    pub fn video_codec(self) -> VideoCodec {
        match self {
            Self::H264 => VideoCodec::H264,
            Self::Hevc => VideoCodec::Hevc,
            Self::Av1 => VideoCodec::Av1,
        }
    }
}

/// NVENC tuning information: what the preset is tuned for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tuning {
    /// Recording, archiving and transcoding.
    HighQuality,
    /// Streaming and video calls.
    LowLatency,
    /// Strictly bandwidth-constrained real time.
    UltraLowLatency,
}

/// NVENC rate control and its targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateControl {
    /// Constant bitrate.
    Cbr {
        /// Target, bits per second.
        bitrate: u32,
        /// VBV buffer size and initial delay, bits.
        vbv_bits: u32,
    },
    /// Variable bitrate.
    Vbr {
        /// Average, bits per second.
        average: u32,
        /// Peak, bits per second.
        max: u32,
    },
    /// Variable bitrate driven by a quality target (CQ), with no bitrate
    /// target.
    ConstantQuality {
        /// 1 (best) to 51, or to 63 for AV1.
        target: u8,
    },
    /// One quantization parameter for every picture type.
    ConstantQp {
        /// 0 to 51, or to 255 for AV1.
        qp: u8,
    },
}

/// Colour description written into the stream's VUI, as ITU-T H.273
/// codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Vui {
    /// `colour_primaries`.
    pub primaries: u8,
    /// `transfer_characteristics`.
    pub transfer: u8,
    /// `matrix_coefficients`.
    pub matrix: u8,
    /// `video_full_range_flag`.
    pub full_range: bool,
}

/// Adaptive quantization: how NVENC moves bits within a picture
/// (spatial) and across pictures (temporal).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Aq {
    /// `enableAQ`, at the strength the driver picks.
    pub spatial: bool,
    /// `enableTemporalAQ`.
    pub temporal: bool,
}

/// Everything the session needs to configure NVENC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Settings {
    /// Codec and profile.
    pub codec: Codec,
    /// Encoded width in pixels.
    pub width: u32,
    /// Encoded height in pixels.
    pub height: u32,
    /// Frame rate.
    pub frame_rate: FrameRate,
    /// NVENC preset P1 (fastest) to P7 (best).
    pub preset: u8,
    /// Tuning information.
    pub tuning: Tuning,
    /// Rate control.
    pub rate_control: RateControl,
    /// Frames from one IDR picture to the next (`gopLength`, `idrPeriod`).
    pub gop_length: u32,
    /// Consecutive B-frames; `frameIntervalP` is this plus one.
    pub b_frames: u8,
    /// Adaptive quantization.
    pub aq: Aq,
    /// Colour description.
    pub vui: Vui,
}

impl Settings {
    /// `frameIntervalP`: the distance from one reference picture to the
    /// next.
    #[must_use]
    pub fn frame_interval_p(&self) -> u32 {
        u32::from(self.b_frames) + 1
    }
}

/// What the driver reports for one codec (`nvEncGetEncodeCaps`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Caps {
    /// `NV_ENC_CAPS_WIDTH_MIN`.
    pub min_width: u32,
    /// `NV_ENC_CAPS_HEIGHT_MIN`.
    pub min_height: u32,
    /// `NV_ENC_CAPS_WIDTH_MAX`.
    pub max_width: u32,
    /// `NV_ENC_CAPS_HEIGHT_MAX`.
    pub max_height: u32,
    /// `NV_ENC_CAPS_NUM_MAX_BFRAMES`.
    pub max_b_frames: u32,
    /// `NV_ENC_CAPS_SUPPORT_10BIT_ENCODE`.
    pub ten_bit: bool,
    /// `NV_ENC_CAPS_SUPPORT_TEMPORAL_AQ`.
    pub temporal_aq: bool,
    /// `NV_ENC_CAPS_SUPPORT_LOOKAHEAD`.
    pub lookahead: bool,
}

/// The NVENC preset (P1 to P7) of `preset`.
pub(crate) fn preset_number(preset: QualityPreset) -> u8 {
    match preset {
        QualityPreset::UltraFast => 1,
        QualityPreset::Fast => 3,
        QualityPreset::Balanced => 4,
        QualityPreset::HighQuality => 6,
        QualityPreset::Placebo => 7,
    }
}

fn tuning(latency: LatencyMode) -> Tuning {
    match latency {
        LatencyMode::ZeroLatency => Tuning::UltraLowLatency,
        LatencyMode::LowLatency => Tuning::LowLatency,
        LatencyMode::Balanced | LatencyMode::HighQuality => Tuning::HighQuality,
    }
}

/// Adaptive quantization for `tuning` and `rate_control`. Spatial AQ moves
/// bits towards flat areas, where blocking shows first, under every rate
/// control but a fixed QP, which it would override. Temporal AQ moves
/// bits towards what later pictures reference; it is asked for only when
/// tuned for quality with a variable rate, since under a strict CBR the
/// rate controller cannot follow it.
fn aq(tuning: Tuning, rate_control: RateControl) -> Aq {
    Aq {
        spatial: !matches!(rate_control, RateControl::ConstantQp { .. }),
        temporal: tuning == Tuning::HighQuality
            && matches!(
                rate_control,
                RateControl::Vbr { .. } | RateControl::ConstantQuality { .. }
            ),
    }
}

fn kbps_to_bps(kbps: u32) -> u32 {
    kbps.saturating_mul(1_000)
}

/// The port's quality, 0 to 51 for every codec, on the scale NVENC gives
/// `codec`: 0 to 63 for AV1.
fn quality_target(quality: u8, codec: Codec) -> u8 {
    match codec {
        Codec::H264 | Codec::Hevc => quality,
        Codec::Av1 => u8::try_from((u16::from(quality) * 63 + 25) / 51).unwrap_or(63),
    }
}

/// The port's quantization parameter, 0 to 51, on `codec`'s own scale:
/// AV1's quantizer index runs from 0 to 255, as for rav1e.
fn quantizer(qp: u8, codec: Codec) -> u8 {
    match codec {
        Codec::H264 | Codec::Hevc => qp,
        Codec::Av1 => qp.saturating_mul(5),
    }
}

fn rate_control(mode: RateControlMode, codec: Codec) -> Result<RateControl, EncoderError> {
    let reject = |reason: &str| Err(EncoderError::UnsupportedConfig(reason.into()));
    match mode {
        RateControlMode::ConstantBitrate {
            bitrate_kbps,
            buffer_ms,
        } => {
            if bitrate_kbps == 0 || buffer_ms == 0 {
                return reject("constant bitrate needs a non-zero bitrate and buffer");
            }
            let bits = u64::from(bitrate_kbps) * u64::from(buffer_ms);
            Ok(RateControl::Cbr {
                bitrate: kbps_to_bps(bitrate_kbps),
                vbv_bits: u32::try_from(bits).unwrap_or(u32::MAX),
            })
        }
        RateControlMode::VariableBitrate {
            average_kbps,
            max_kbps,
        } => {
            if average_kbps == 0 || max_kbps < average_kbps {
                return reject("variable bitrate needs 0 < average <= maximum");
            }
            Ok(RateControl::Vbr {
                average: kbps_to_bps(average_kbps),
                max: kbps_to_bps(max_kbps),
            })
        }
        RateControlMode::ConstantQuality { quality } => {
            if quality > 51 {
                return reject("constant quality runs from 0 to 51");
            }
            // A target of 0 may mean "automatic" to the driver. That is
            // recalled from NVIDIA's header, not stated by either FFI
            // source of ADR-0018 (neither documents `targetQuality`), so
            // the best quality asked for is 1, which never depends on it.
            Ok(RateControl::ConstantQuality {
                target: quality_target(quality, codec).max(1),
            })
        }
        RateControlMode::ConstantQuantization { qp } => {
            if qp > 51 {
                return reject("the quantization parameter runs from 0 to 51");
            }
            Ok(RateControl::ConstantQp {
                qp: quantizer(qp, codec),
            })
        }
    }
}

/// The NVENC settings for `config`, or why NVENC cannot honour it. What
/// depends on the GPU is checked later by [`check_caps`].
pub fn settings(config: &VideoEncoderConfig) -> Result<Settings, EncoderError> {
    let reject = |reason: String| Err(EncoderError::UnsupportedConfig(reason));
    let codec = match config.codec {
        VideoCodec::H264 => Codec::H264,
        VideoCodec::Hevc => Codec::Hevc,
        VideoCodec::Av1 => Codec::Av1,
        other => {
            return reject(format!(
                "NVENC encodes H.264, HEVC and AV1 here, not {other:?}"
            ))
        }
    };
    if config.input_pixel_format != PixelFormat::Nv12 {
        return reject(format!(
            "NVENC reads NV12 textures here, not {:?}",
            config.input_pixel_format
        ));
    }
    if config.width == 0
        || config.height == 0
        || !config.width.is_multiple_of(2)
        || !config.height.is_multiple_of(2)
    {
        return reject(format!(
            "4:2:0 input needs a non-zero, even size, not {}x{}",
            config.width, config.height
        ));
    }
    if !config.frame_rate.is_valid() {
        return reject("frame rate must be a positive rational".into());
    }
    if config.latency == LatencyMode::ZeroLatency && config.gop.max_b_frames > 0 {
        return reject("zero latency allows no B-frames".into());
    }
    let space = config.color_space;
    let tuning = tuning(config.latency);
    let rate_control = rate_control(config.rate_control, codec)?;
    Ok(Settings {
        codec,
        width: config.width,
        height: config.height,
        frame_rate: config.frame_rate,
        preset: preset_number(config.preset),
        tuning,
        rate_control,
        gop_length: config.gop.keyframe_interval_frames.max(1),
        // An AV1 packet with B-frames holds pictures that are not shown;
        // how the driver stamps them was never seen, so none are asked
        // for. They only spend bits better.
        b_frames: if codec == Codec::Av1 {
            0
        } else {
            config.gop.max_b_frames
        },
        aq: aq(tuning, rate_control),
        vui: Vui {
            primaries: space.primaries.h273_code(),
            transfer: space.transfer.h273_code(),
            matrix: space.matrix.h273_code(),
            full_range: space.range == ColorRange::Full,
        },
    })
}

/// `settings` without the tools the GPU lacks. They only spend bits
/// better, so a GPU without them still encodes what was asked.
pub fn fit_caps(settings: Settings, caps: &Caps) -> Settings {
    Settings {
        aq: Aq {
            temporal: settings.aq.temporal && caps.temporal_aq,
            ..settings.aq
        },
        ..settings
    }
}

/// Check `settings` against what the GPU reports for its codec.
pub fn check_caps(settings: &Settings, caps: &Caps) -> Result<(), EncoderError> {
    if settings.width < caps.min_width
        || settings.height < caps.min_height
        || settings.width > caps.max_width
        || settings.height > caps.max_height
    {
        return Err(EncoderError::UnsupportedConfig(format!(
            "{}x{} is outside what this GPU encodes ({}x{} to {}x{})",
            settings.width,
            settings.height,
            caps.min_width,
            caps.min_height,
            caps.max_width,
            caps.max_height
        )));
    }
    if u32::from(settings.b_frames) > caps.max_b_frames {
        return Err(EncoderError::UnsupportedConfig(format!(
            "{} B-frames asked, this GPU allows {} for {:?}",
            settings.b_frames, caps.max_b_frames, settings.codec
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::encoding::GopConfig;
    use openrecord_media_core::{ColorPrimaries, ColorSpace, MatrixCoefficients, TransferFunction};

    use super::*;

    fn config() -> VideoEncoderConfig {
        VideoEncoderConfig {
            codec: VideoCodec::H264,
            input_pixel_format: PixelFormat::Nv12,
            width: 1920,
            height: 1080,
            frame_rate: FrameRate::FPS_60,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantBitrate {
                bitrate_kbps: 6_000,
                buffer_ms: 1_000,
            },
            gop: GopConfig::streaming_default(60),
            preset: QualityPreset::Balanced,
            latency: LatencyMode::LowLatency,
        }
    }

    const CAPS: Caps = Caps {
        min_width: 145,
        min_height: 49,
        max_width: 4096,
        max_height: 4096,
        max_b_frames: 4,
        ten_bit: true,
        temporal_aq: true,
        lookahead: true,
    };

    #[test]
    fn a_streaming_config_maps_to_low_latency_cbr() {
        let settings = settings(&config()).unwrap();
        assert_eq!(
            settings,
            Settings {
                codec: Codec::H264,
                width: 1920,
                height: 1080,
                frame_rate: FrameRate::FPS_60,
                preset: 4,
                tuning: Tuning::LowLatency,
                rate_control: RateControl::Cbr {
                    bitrate: 6_000_000,
                    vbv_bits: 6_000_000,
                },
                gop_length: 120,
                b_frames: 0,
                aq: Aq {
                    spatial: true,
                    temporal: false,
                },
                vui: Vui {
                    primaries: 1,
                    transfer: 1,
                    matrix: 1,
                    full_range: false,
                },
            }
        );
        assert_eq!(settings.frame_interval_p(), 1);
        assert!(check_caps(&settings, &CAPS).is_ok());
    }

    #[test]
    fn spatial_aq_follows_the_rate_control_and_temporal_aq_the_quality_tuning() {
        let cbr = RateControlMode::ConstantBitrate {
            bitrate_kbps: 6_000,
            buffer_ms: 1_000,
        };
        let vbr = RateControlMode::VariableBitrate {
            average_kbps: 8_000,
            max_kbps: 12_000,
        };
        let cq = RateControlMode::ConstantQuality { quality: 23 };
        let qp = RateControlMode::ConstantQuantization { qp: 30 };
        let cases = [
            (LatencyMode::HighQuality, cbr, true, false),
            (LatencyMode::HighQuality, vbr, true, true),
            (LatencyMode::Balanced, cq, true, true),
            (LatencyMode::HighQuality, qp, false, false),
            (LatencyMode::LowLatency, vbr, true, false),
            (LatencyMode::LowLatency, cbr, true, false),
            (LatencyMode::ZeroLatency, cq, true, false),
        ];
        for (latency, rate_control, spatial, temporal) in cases {
            let settings = settings(&VideoEncoderConfig {
                latency,
                rate_control,
                ..config()
            })
            .unwrap();
            assert_eq!(
                settings.aq,
                Aq { spatial, temporal },
                "{latency:?} {rate_control:?}"
            );
        }
    }

    #[test]
    fn a_gpu_without_temporal_aq_keeps_the_rest() {
        let wanted = settings(&VideoEncoderConfig {
            latency: LatencyMode::HighQuality,
            rate_control: RateControlMode::ConstantQuality { quality: 23 },
            ..config()
        })
        .unwrap();
        assert!(wanted.aq.temporal);
        let without = Caps {
            temporal_aq: false,
            ..CAPS
        };
        let fitted = fit_caps(wanted, &without);
        assert_eq!(
            fitted.aq,
            Aq {
                spatial: true,
                temporal: false
            }
        );
        assert_eq!(
            Settings {
                aq: wanted.aq,
                ..fitted
            },
            wanted
        );
        assert_eq!(fit_caps(wanted, &CAPS), wanted);
    }

    #[test]
    fn presets_latency_and_rate_control_follow_the_table() {
        let presets = [
            (QualityPreset::UltraFast, 1),
            (QualityPreset::Fast, 3),
            (QualityPreset::Balanced, 4),
            (QualityPreset::HighQuality, 6),
            (QualityPreset::Placebo, 7),
        ];
        for (preset, number) in presets {
            let settings = settings(&VideoEncoderConfig { preset, ..config() });
            assert_eq!(settings.unwrap().preset, number);
        }
        let tunings = [
            (LatencyMode::ZeroLatency, Tuning::UltraLowLatency),
            (LatencyMode::LowLatency, Tuning::LowLatency),
            (LatencyMode::Balanced, Tuning::HighQuality),
            (LatencyMode::HighQuality, Tuning::HighQuality),
        ];
        for (latency, expected) in tunings {
            let settings = settings(&VideoEncoderConfig {
                latency,
                ..config()
            });
            assert_eq!(settings.unwrap().tuning, expected);
        }
        let modes = [
            (
                RateControlMode::VariableBitrate {
                    average_kbps: 8_000,
                    max_kbps: 12_000,
                },
                RateControl::Vbr {
                    average: 8_000_000,
                    max: 12_000_000,
                },
            ),
            (
                RateControlMode::ConstantQuality { quality: 23 },
                RateControl::ConstantQuality { target: 23 },
            ),
            (
                RateControlMode::ConstantQuality { quality: 0 },
                RateControl::ConstantQuality { target: 1 },
            ),
            (
                RateControlMode::ConstantQuantization { qp: 30 },
                RateControl::ConstantQp { qp: 30 },
            ),
        ];
        for (mode, expected) in modes {
            let settings = settings(&VideoEncoderConfig {
                rate_control: mode,
                ..config()
            });
            assert_eq!(settings.unwrap().rate_control, expected);
        }
    }

    #[test]
    fn a_recording_config_keeps_b_frames_and_the_colour_description() {
        let settings = settings(&VideoEncoderConfig {
            codec: VideoCodec::Hevc,
            color_space: ColorSpace {
                primaries: ColorPrimaries::Bt601Ntsc,
                transfer: TransferFunction::Bt709,
                matrix: MatrixCoefficients::Bt601,
                range: ColorRange::Full,
            },
            gop: GopConfig {
                keyframe_interval_frames: 0,
                max_b_frames: 2,
                scene_cut_detection: false,
            },
            latency: LatencyMode::HighQuality,
            ..config()
        })
        .unwrap();
        assert_eq!(settings.codec, Codec::Hevc);
        assert_eq!(settings.b_frames, 2);
        assert_eq!(settings.frame_interval_p(), 3);
        assert_eq!(settings.gop_length, 1, "an interval of 0 means every frame");
        assert_eq!(
            settings.vui,
            Vui {
                primaries: 6,
                transfer: 1,
                matrix: 6,
                full_range: true,
            }
        );
        assert!(check_caps(&settings, &CAPS).is_ok());
        let no_b_frames = Caps {
            max_b_frames: 0,
            ..CAPS
        };
        assert!(matches!(
            check_caps(&settings, &no_b_frames),
            Err(EncoderError::UnsupportedConfig(_))
        ));
    }

    #[test]
    fn av1_takes_the_ports_scales_and_no_b_frames() {
        let av1 = |rate_control| {
            let mut wanted = config();
            wanted.codec = VideoCodec::Av1;
            wanted.latency = LatencyMode::HighQuality;
            wanted.gop.max_b_frames = 2;
            wanted.rate_control = rate_control;
            settings(&wanted)
        };
        for (quality, target) in [(0, 1), (23, 28), (51, 63)] {
            let found = av1(RateControlMode::ConstantQuality { quality }).unwrap();
            assert_eq!((found.codec, found.b_frames), (Codec::Av1, 0));
            assert_eq!(found.rate_control, RateControl::ConstantQuality { target });
        }
        for (qp, index) in [(0, 0), (30, 150), (51, 255)] {
            let found = av1(RateControlMode::ConstantQuantization { qp }).unwrap();
            assert_eq!(found.rate_control, RateControl::ConstantQp { qp: index });
        }
        assert!(av1(RateControlMode::ConstantQuality { quality: 52 }).is_err());
    }

    #[test]
    fn configs_nvenc_cannot_honour_are_rejected_with_a_reason() {
        let mut vp9 = config();
        vp9.codec = VideoCodec::Vp9;
        let mut i420 = config();
        i420.input_pixel_format = PixelFormat::I420;
        let mut odd = config();
        odd.width = 1919;
        let mut no_rate = config();
        no_rate.frame_rate = FrameRate { num: 0, den: 1 };
        let mut zero_latency_b = config();
        zero_latency_b.latency = LatencyMode::ZeroLatency;
        zero_latency_b.gop.max_b_frames = 1;
        let mut cbr_zero = config();
        cbr_zero.rate_control = RateControlMode::ConstantBitrate {
            bitrate_kbps: 0,
            buffer_ms: 1_000,
        };
        let mut vbr_inverted = config();
        vbr_inverted.rate_control = RateControlMode::VariableBitrate {
            average_kbps: 9_000,
            max_kbps: 8_000,
        };
        let mut qp_high = config();
        qp_high.rate_control = RateControlMode::ConstantQuantization { qp: 52 };
        let mut cq_high = config();
        cq_high.rate_control = RateControlMode::ConstantQuality { quality: 60 };
        for bad in [
            vp9,
            i420,
            odd,
            no_rate,
            zero_latency_b,
            cbr_zero,
            vbr_inverted,
            qp_high,
            cq_high,
        ] {
            assert!(
                matches!(settings(&bad), Err(EncoderError::UnsupportedConfig(_))),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn sizes_outside_the_caps_are_rejected() {
        let small = settings(&VideoEncoderConfig {
            width: 128,
            height: 72,
            ..config()
        })
        .unwrap();
        assert!(matches!(
            check_caps(&small, &CAPS),
            Err(EncoderError::UnsupportedConfig(message)) if message.contains("145x49")
        ));
        let large = settings(&VideoEncoderConfig {
            width: 7680,
            height: 4320,
            ..config()
        })
        .unwrap();
        assert!(check_caps(&large, &CAPS).is_err());
    }
}
