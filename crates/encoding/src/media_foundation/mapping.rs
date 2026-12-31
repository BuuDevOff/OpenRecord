//! The encoder port's settings as Media Foundation `ICodecAPI` values
//! (ADR-0062 section 7, ADR-0237).
//!
//! Pure, so the mapping is tested on every platform. Values follow
//! `codecapi.h`: `eAVEncCommonRateControlMode` (CBR 0, PeakConstrainedVBR
//! 1, Quality 3), `CODECAPI_AVEncCommonQuality` and
//! `CODECAPI_AVEncCommonQualityVsSpeed` from 0 to 100 (higher is better),
//! bitrates and the buffer size in bits per second and bits.

use openrecord_application::ports::encoding::{
    LatencyMode, QualityPreset, RateControlMode, VideoCodec, VideoEncoderConfig,
};

/// An `ICodecAPI` property this backend sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CodecProperty {
    /// `CODECAPI_AVEncCommonRateControlMode` (`VT_UI4`).
    RateControlMode,
    /// `CODECAPI_AVEncCommonMeanBitRate` (`VT_UI4`, bit/s).
    MeanBitRate,
    /// `CODECAPI_AVEncCommonMaxBitRate` (`VT_UI4`, bit/s).
    MaxBitRate,
    /// `CODECAPI_AVEncCommonBufferSize` (`VT_UI4`, bits).
    BufferSize,
    /// `CODECAPI_AVEncCommonQuality` (`VT_UI4`, 0 to 100).
    Quality,
    /// `CODECAPI_AVEncVideoEncodeQP` (`VT_UI8`).
    EncodeQp,
    /// `CODECAPI_AVEncCommonQualityVsSpeed` (`VT_UI4`, 0 to 100).
    QualityVsSpeed,
    /// `CODECAPI_AVEncMPVGOPSize` (`VT_UI4`, frames).
    GopSize,
    /// `CODECAPI_AVEncMPVDefaultBPictureCount` (`VT_UI4`).
    BPictureCount,
    /// `CODECAPI_AVLowLatencyMode` (`VT_BOOL`).
    LowLatency,
}

/// A value of an `ICodecAPI` property.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CodecValue {
    /// `VT_UI4`.
    U32(u32),
    /// `VT_UI8`.
    U64(u64),
    /// `VT_BOOL`.
    Bool(bool),
}

/// One property to set, and whether the session fails without it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CodecSetting {
    /// The property.
    pub property: CodecProperty,
    /// Its value.
    pub value: CodecValue,
    /// `true`: an MFT that does not support the property cannot honour
    /// the config, and the open fails naming it. `false`: a hint (the
    /// quality-versus-speed trade-off) an MFT may ignore.
    pub required: bool,
}

/// `eAVEncCommonRateControlMode_CBR`.
pub const RATE_CBR: u32 = 0;
/// `eAVEncCommonRateControlMode_PeakConstrainedVBR`.
pub const RATE_PEAK_CONSTRAINED_VBR: u32 = 1;
/// `eAVEncCommonRateControlMode_Quality`.
pub const RATE_QUALITY: u32 = 3;

/// `eAVEncH264VProfile_High`, the profile NVENC also uses (ADR-0018).
pub const H264_PROFILE_HIGH: u32 = 100;
/// `eAVEncH265VProfile_Main_420_8`.
pub const HEVC_PROFILE_MAIN: u32 = 1;
/// `eAVEncVP9VProfile_420_8`.
pub const VP9_PROFILE_0: u32 = 1;

/// What a session asks of the MFT: its `ICodecAPI` settings, in the order
/// they are set, and the media type fields that depend on the config.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodePlan {
    /// The settings, set before the media types.
    pub settings: Vec<CodecSetting>,
    /// `MF_MT_AVG_BITRATE` of the output type, which the Microsoft H.264
    /// encoder requires: the target, or for the quality modes a nominal
    /// 0.1 bit per pixel that the rate control does not follow.
    pub average_bitrate: u32,
    /// `MF_MT_MPEG2_PROFILE` of the output type; `None` for VP8, which
    /// has no profile there.
    pub profile: Option<u32>,
    /// B-frames asked of the MFT, which delay the decoding times.
    pub b_frames: u32,
    /// Whether `CODECAPI_AVLowLatencyMode` is on.
    pub low_latency: bool,
}

fn required(property: CodecProperty, value: u32) -> CodecSetting {
    CodecSetting {
        property,
        value: CodecValue::U32(value),
        required: true,
    }
}

/// Kilobits per second as bits per second, saturated.
#[must_use]
pub const fn bits_per_second(kbps: u32) -> u32 {
    kbps.saturating_mul(1_000)
}

/// The port's constant quality, 0 (best) to 51, as
/// `CODECAPI_AVEncCommonQuality`, 100 (best) to 0, rounded.
#[must_use]
pub const fn common_quality(quality: u8) -> u32 {
    let quality = if quality > 51 { 51 } else { quality as u32 };
    100 - (quality * 100 + 25) / 51
}

/// `CODECAPI_AVEncCommonQualityVsSpeed` for a preset: 0 is fastest.
#[must_use]
pub const fn quality_vs_speed(preset: QualityPreset) -> u32 {
    match preset {
        QualityPreset::UltraFast => 0,
        QualityPreset::Fast => 33,
        QualityPreset::Balanced => 50,
        QualityPreset::HighQuality => 75,
        QualityPreset::Placebo => 100,
    }
}

/// The GOP size: the port's interval, with `0` (every frame a keyframe,
/// ADR-0097) as a GOP of one picture.
#[must_use]
pub const fn gop_size(keyframe_interval_frames: u32) -> u32 {
    if keyframe_interval_frames == 0 {
        1
    } else {
        keyframe_interval_frames
    }
}

/// The nominal average bitrate of the quality modes: 0.1 bit per pixel,
/// at least 100 kbit/s.
fn nominal_bitrate(config: &VideoEncoderConfig) -> u32 {
    let num = u64::from(config.frame_rate.num.max(1));
    let den = u64::from(config.frame_rate.den.max(1));
    let bits = u64::from(config.width) * u64::from(config.height) * num / den / 10;
    u32::try_from(bits.max(100_000)).unwrap_or(u32::MAX)
}

/// The plan of a config the settings check accepted.
///
/// - `ZeroLatency`, and `LowLatency` without B-frames, turn
///   `CODECAPI_AVLowLatencyMode` on (each input gives one output, no
///   reordering). `LowLatency` with B-frames keeps them and turns it off.
/// - Constant quality sets the Quality mode with
///   `CODECAPI_AVEncCommonQuality`; a constant QP sets the Quality mode
///   with `CODECAPI_AVEncVideoEncodeQP`, the QP in its low 16 bits (the
///   default QP of every frame type).
/// - Scene-cut detection has no `ICodecAPI` property common to the MFTs
///   and is left to each MFT.
#[must_use]
pub fn plan(config: &VideoEncoderConfig) -> EncodePlan {
    let mut settings = Vec::with_capacity(9);
    let average_bitrate = match config.rate_control {
        RateControlMode::ConstantBitrate {
            bitrate_kbps,
            buffer_ms,
        } => {
            let bitrate = bits_per_second(bitrate_kbps);
            let buffer = u64::from(bitrate) * u64::from(buffer_ms) / 1_000;
            settings.push(required(CodecProperty::RateControlMode, RATE_CBR));
            settings.push(required(CodecProperty::MeanBitRate, bitrate));
            settings.push(required(
                CodecProperty::BufferSize,
                u32::try_from(buffer).unwrap_or(u32::MAX),
            ));
            bitrate
        }
        RateControlMode::VariableBitrate {
            average_kbps,
            max_kbps,
        } => {
            let average = bits_per_second(average_kbps);
            settings.push(required(
                CodecProperty::RateControlMode,
                RATE_PEAK_CONSTRAINED_VBR,
            ));
            settings.push(required(CodecProperty::MeanBitRate, average));
            settings.push(required(
                CodecProperty::MaxBitRate,
                bits_per_second(max_kbps),
            ));
            average
        }
        RateControlMode::ConstantQuality { quality } => {
            settings.push(required(CodecProperty::RateControlMode, RATE_QUALITY));
            settings.push(required(CodecProperty::Quality, common_quality(quality)));
            nominal_bitrate(config)
        }
        RateControlMode::ConstantQuantization { qp } => {
            settings.push(required(CodecProperty::RateControlMode, RATE_QUALITY));
            settings.push(CodecSetting {
                property: CodecProperty::EncodeQp,
                value: CodecValue::U64(u64::from(qp.min(51))),
                required: true,
            });
            nominal_bitrate(config)
        }
    };
    settings.push(CodecSetting {
        property: CodecProperty::QualityVsSpeed,
        value: CodecValue::U32(quality_vs_speed(config.preset)),
        required: false,
    });
    settings.push(required(
        CodecProperty::GopSize,
        gop_size(config.gop.keyframe_interval_frames),
    ));
    let b_frames = match config.latency {
        LatencyMode::ZeroLatency => 0,
        LatencyMode::LowLatency | LatencyMode::Balanced | LatencyMode::HighQuality => {
            u32::from(config.gop.max_b_frames)
        }
    };
    // The property is optional for hardware MFTs: it is needed only for
    // the B-frames asked for.
    if b_frames > 0 {
        settings.push(required(CodecProperty::BPictureCount, b_frames));
    }
    let low_latency = match config.latency {
        LatencyMode::ZeroLatency => true,
        LatencyMode::LowLatency => b_frames == 0,
        LatencyMode::Balanced | LatencyMode::HighQuality => false,
    };
    // Both hints: Windows does not ask a card's encoder for the low latency
    // mode (ADR-0436).
    let mut hint = |property, value| {
        settings.push(CodecSetting {
            property,
            value,
            required: false,
        });
    };
    if low_latency {
        hint(CodecProperty::LowLatency, CodecValue::Bool(true));
    }
    // Said in every latency mode: outside the low latency one, Microsoft's
    // H.264 encoder adds B-frames of its own, shown before the decoding
    // times counted without them.
    if b_frames == 0 {
        hint(CodecProperty::BPictureCount, CodecValue::U32(0));
    }
    EncodePlan {
        settings,
        average_bitrate,
        profile: match config.codec {
            VideoCodec::Hevc => Some(HEVC_PROFILE_MAIN),
            VideoCodec::Vp9 => Some(VP9_PROFILE_0),
            VideoCodec::H264 => Some(H264_PROFILE_HIGH),
            VideoCodec::Av1 | VideoCodec::Vp8 => None,
        },
        b_frames,
        low_latency,
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::encoding::GopConfig;
    use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat};

    use super::*;

    fn config(rate_control: RateControlMode, latency: LatencyMode, b: u8) -> VideoEncoderConfig {
        VideoEncoderConfig {
            codec: VideoCodec::H264,
            input_pixel_format: PixelFormat::Nv12,
            width: 1920,
            height: 1080,
            frame_rate: FrameRate::FPS_60,
            color_space: ColorSpace::BT709_SDR,
            rate_control,
            gop: GopConfig {
                keyframe_interval_frames: 120,
                max_b_frames: b,
                scene_cut_detection: false,
            },
            preset: QualityPreset::Balanced,
            latency,
        }
    }

    fn value(plan: &EncodePlan, property: CodecProperty) -> Option<CodecValue> {
        plan.settings
            .iter()
            .find(|setting| setting.property == property)
            .map(|setting| setting.value)
    }

    const CBR: RateControlMode = RateControlMode::ConstantBitrate {
        bitrate_kbps: 6_000,
        buffer_ms: 2_000,
    };

    #[test]
    fn cbr_sets_the_mode_the_mean_and_the_buffer_in_bits() {
        let plan = plan(&config(CBR, LatencyMode::LowLatency, 0));
        assert_eq!(
            value(&plan, CodecProperty::RateControlMode),
            Some(CodecValue::U32(RATE_CBR))
        );
        assert_eq!(
            value(&plan, CodecProperty::MeanBitRate),
            Some(CodecValue::U32(6_000_000))
        );
        assert_eq!(
            value(&plan, CodecProperty::BufferSize),
            Some(CodecValue::U32(12_000_000))
        );
        assert_eq!(value(&plan, CodecProperty::MaxBitRate), None);
        assert_eq!(plan.average_bitrate, 6_000_000);
        assert_eq!(
            value(&plan, CodecProperty::GopSize),
            Some(CodecValue::U32(120))
        );
        assert_eq!(plan.profile, Some(H264_PROFILE_HIGH));
        assert!(plan.low_latency);
        assert_eq!(
            value(&plan, CodecProperty::BPictureCount),
            Some(CodecValue::U32(0))
        );
    }

    #[test]
    fn vbr_sets_a_peak_constrained_mean_and_peak() {
        let vbr = RateControlMode::VariableBitrate {
            average_kbps: 8_000,
            max_kbps: 12_000,
        };
        let plan = plan(&config(vbr, LatencyMode::Balanced, 2));
        assert_eq!(
            value(&plan, CodecProperty::RateControlMode),
            Some(CodecValue::U32(RATE_PEAK_CONSTRAINED_VBR))
        );
        assert_eq!(
            value(&plan, CodecProperty::MeanBitRate),
            Some(CodecValue::U32(8_000_000))
        );
        assert_eq!(
            value(&plan, CodecProperty::MaxBitRate),
            Some(CodecValue::U32(12_000_000))
        );
        assert_eq!(
            value(&plan, CodecProperty::BPictureCount),
            Some(CodecValue::U32(2))
        );
        assert_eq!(plan.b_frames, 2);
        assert!(!plan.low_latency);
        assert_eq!(value(&plan, CodecProperty::LowLatency), None);
    }

    #[test]
    fn quality_modes_set_the_quality_mode_and_a_nominal_bitrate() {
        let cq = plan(&config(
            RateControlMode::ConstantQuality { quality: 23 },
            LatencyMode::HighQuality,
            0,
        ));
        assert_eq!(
            value(&cq, CodecProperty::RateControlMode),
            Some(CodecValue::U32(RATE_QUALITY))
        );
        assert_eq!(
            value(&cq, CodecProperty::Quality),
            Some(CodecValue::U32(55))
        );
        // 1920 x 1080 x 60 / 10.
        assert_eq!(cq.average_bitrate, 12_441_600);

        let qp = plan(&config(
            RateControlMode::ConstantQuantization { qp: 30 },
            LatencyMode::Balanced,
            0,
        ));
        assert_eq!(
            value(&qp, CodecProperty::EncodeQp),
            Some(CodecValue::U64(30))
        );
        assert_eq!(value(&qp, CodecProperty::Quality), None);
    }

    #[test]
    fn the_quality_scale_is_inverted_and_clamped() {
        assert_eq!(common_quality(0), 100);
        assert_eq!(common_quality(51), 0);
        assert_eq!(common_quality(200), 0);
        let mut previous = 101;
        for quality in 0..=51 {
            let mapped = common_quality(quality);
            assert!(mapped < previous, "{quality} -> {mapped}");
            previous = mapped;
        }
    }

    #[test]
    fn latency_decides_low_latency_mode_and_b_frames() {
        let zero = plan(&config(CBR, LatencyMode::ZeroLatency, 3));
        assert_eq!(zero.b_frames, 0, "zero latency never reorders");
        assert_eq!(
            value(&zero, CodecProperty::LowLatency),
            Some(CodecValue::Bool(true))
        );
        let low_with_b = plan(&config(CBR, LatencyMode::LowLatency, 1));
        assert_eq!(low_with_b.b_frames, 1);
        assert!(!low_with_b.low_latency, "B-frames win over low latency");
        let balanced = plan(&config(CBR, LatencyMode::Balanced, 0));
        assert!(!balanced.low_latency);
        assert_eq!(value(&balanced, CodecProperty::LowLatency), None);
        assert_eq!(
            value(&balanced, CodecProperty::BPictureCount),
            Some(CodecValue::U32(0)),
            "no B-frames of the encoder's own"
        );
    }

    #[test]
    fn presets_gop_and_profile_map_to_their_scales() {
        assert_eq!(quality_vs_speed(QualityPreset::UltraFast), 0);
        assert_eq!(quality_vs_speed(QualityPreset::Placebo), 100);
        assert_eq!(gop_size(0), 1, "every frame a keyframe");
        assert_eq!(gop_size(60), 60);
        let mut hevc = config(CBR, LatencyMode::LowLatency, 0);
        hevc.codec = VideoCodec::Hevc;
        let mut vpx = hevc.clone();
        vpx.codec = VideoCodec::Vp9;
        assert_eq!(super::plan(&vpx).profile, Some(VP9_PROFILE_0));
        vpx.codec = VideoCodec::Vp8;
        assert_eq!(super::plan(&vpx).profile, None);
        let plan = plan(&hevc);
        assert_eq!(plan.profile, Some(HEVC_PROFILE_MAIN));
        let speed = plan
            .settings
            .iter()
            .find(|setting| setting.property == CodecProperty::QualityVsSpeed)
            .unwrap();
        assert!(!speed.required, "a hint");
        let hints = [
            CodecProperty::QualityVsSpeed,
            CodecProperty::LowLatency,
            CodecProperty::BPictureCount,
        ];
        for setting in &plan.settings {
            assert_eq!(setting.required, !hints.contains(&setting.property));
        }
        let b_frames = super::plan(&config(CBR, LatencyMode::Balanced, 2));
        assert!(b_frames
            .settings
            .iter()
            .any(|setting| setting.property == CodecProperty::BPictureCount && setting.required));
    }
}
