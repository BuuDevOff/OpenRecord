//! The encoder port's settings as VideoToolbox properties (ADR-0386).
//!
//! Pure, so the mapping is tested on every platform.

use openrecord_application::ports::encoding::{
    LatencyMode, QualityPreset, RateControlMode, VideoCodec, VideoEncoderConfig,
};

use super::choice::VtRates;

/// The rate properties of a session.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VtRate {
    /// `ConstantBitRate`, in bits per second. The encoder fills up small
    /// pictures to hold it.
    Constant(i32),
    /// `AverageBitRate`, and `DataRateLimits` of one ceiling.
    Average {
        /// Bits per second in the long run.
        average: i32,
        /// The most bytes in any `window` seconds.
        limit_bytes: i64,
        /// The length the ceiling holds over, in seconds.
        window: f64,
    },
    /// `Quality`, 0 (worst) to 1.
    Quality(f64),
    /// `MinAllowedFrameQP` and `MaxAllowedFrameQP`, both this.
    FrameQp(i32),
}

/// The H.264 High profile levels a session is opened with, from the
/// lowest: name, macroblocks per second, macroblocks per picture, and
/// kilobits per second in the High profile (H.264 tables A-1 and A-2).
const H264_LEVELS: [(H264Level, u64, u64, u32); 5] = [
    (H264Level::L41, 245_760, 8_192, 62_500),
    (H264Level::L42, 522_240, 8_704, 62_500),
    (H264Level::L50, 589_824, 22_080, 168_750),
    (H264Level::L51, 983_040, 36_864, 300_000),
    (H264Level::L52, 2_073_600, 36_864, 300_000),
];

/// The level of an H.264 stream. Left to itself, VideoToolbox picks one
/// from the bitrate too, and a recording and the stream that shares its
/// encoder would not have the same parameter sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum H264Level {
    /// Level 4.1, for all that fits it: 1920 x 1080 at 30, at up to
    /// 62.5 Mbit/s.
    L41,
    /// Level 4.2: 1920 x 1080 at 60.
    L42,
    /// Level 5.0.
    L50,
    /// Level 5.1: 2560 x 1440 at 60.
    L51,
    /// Level 5.2: 3840 x 2160 at 60.
    L52,
    /// Past level 5.2: the encoder's choice.
    Auto,
}

/// What a session asks of VideoToolbox.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VtPlan {
    /// The rate properties.
    pub rate: VtRate,
    /// The level of an H.264 stream; VideoToolbox names none for HEVC.
    pub level: H264Level,
    /// The least `general_level_idc` an HEVC stream says ([`hevc_level`]).
    pub hevc_level: u8,
    /// `MaxKeyFrameInterval`, in frames.
    pub keyframe_interval: i32,
    /// `RealTime`: pictures come as they are shown.
    pub real_time: bool,
    /// `PrioritizeEncodingSpeedOverQuality`.
    pub speed_over_quality: bool,
}

/// Kilobits per second as bits per second, saturated.
#[must_use]
pub fn bits_per_second(kbps: u32) -> i32 {
    i32::try_from(u64::from(kbps) * 1_000).unwrap_or(i32::MAX)
}

/// The port's constant quality, 0 (best) to 51, as `Quality`, 1 (best) to
/// 0.
#[must_use]
pub fn quality(quality: u8) -> f64 {
    1.0 - f64::from(quality.min(51)) / 51.0
}

/// Whether `preset` puts speed before quality, the only trade-off
/// VideoToolbox has.
#[must_use]
pub const fn speed_over_quality(preset: QualityPreset) -> bool {
    matches!(preset, QualityPreset::UltraFast | QualityPreset::Fast)
}

/// `bitrate` held over `window_ms`.
fn ceiling(bitrate: u32, window_ms: u32) -> (i64, f64) {
    let window_ms = window_ms.max(1);
    let bytes = i64::from(bitrate) * i64::from(window_ms) / 8;
    (bytes.max(1), f64::from(window_ms) / 1_000.0)
}

/// The rate properties of `mode` on an encoder that supports `rates`: a
/// constant bitrate through `ConstantBitRate` where there is one, and as
/// an average that is also its own ceiling elsewhere; a constant quality
/// as the same QP held by every picture where the encoder can. Its own
/// `Quality` gives HEVC streams other picture parameter sets than a
/// bitrate does, so a recording could not share its encoder with a stream.
#[must_use]
pub fn rate(mode: RateControlMode, rates: VtRates) -> VtRate {
    match mode {
        RateControlMode::ConstantBitrate { bitrate_kbps, .. } if rates.constant_bitrate => {
            VtRate::Constant(bits_per_second(bitrate_kbps))
        }
        RateControlMode::ConstantBitrate {
            bitrate_kbps,
            buffer_ms,
        } => {
            let (limit_bytes, window) = ceiling(bitrate_kbps, buffer_ms);
            VtRate::Average {
                average: bits_per_second(bitrate_kbps),
                limit_bytes,
                window,
            }
        }
        RateControlMode::VariableBitrate {
            average_kbps,
            max_kbps,
        } => {
            let (limit_bytes, window) = ceiling(max_kbps, 1_000);
            VtRate::Average {
                average: bits_per_second(average_kbps),
                limit_bytes,
                window,
            }
        }
        RateControlMode::ConstantQuality { quality } if rates.frame_qp => {
            VtRate::FrameQp(i32::from(quality.min(51)))
        }
        RateControlMode::ConstantQuality { quality: value } => VtRate::Quality(quality(value)),
        RateControlMode::ConstantQuantization { qp } => VtRate::FrameQp(i32::from(qp.min(51))),
    }
}

/// The lowest level of [`H264Level`] that holds the pictures of `config`
/// and its bitrate.
#[must_use]
pub fn h264_level(config: &VideoEncoderConfig) -> H264Level {
    let across = u64::from(config.width.div_ceil(16));
    let down = u64::from(config.height.div_ceil(16));
    let picture = across * down;
    let num = u64::from(config.frame_rate.num.max(1));
    let den = u64::from(config.frame_rate.den.max(1));
    let second = (picture * num).div_ceil(den);
    let kbps = match config.rate_control {
        RateControlMode::ConstantBitrate { bitrate_kbps, .. } => bitrate_kbps,
        RateControlMode::VariableBitrate { max_kbps, .. } => max_kbps,
        RateControlMode::ConstantQuality { .. } | RateControlMode::ConstantQuantization { .. } => 0,
    };
    H264_LEVELS
        .into_iter()
        .find(|&(_, per_second, per_picture, most)| {
            second <= per_second
                && picture <= per_picture
                && across * across <= 8 * per_picture
                && down * down <= 8 * per_picture
                && kbps <= most
        })
        .map_or(H264Level::Auto, |(level, ..)| level)
}

/// The HEVC levels from 4.1: `general_level_idc`, luma samples per picture
/// and per second (H.265 tables A.8 and A.9). Level 5 holds larger
/// pictures than 2560 x 1440, but the encoder says 5.1 for those at a held
/// QP and 5 at a bitrate: they start at 5.1.
const HEVC_LEVELS: [(u8, u64, u64); 4] = [
    (123, 2_228_224, 133_693_440),
    (150, 3_686_400, 267_386_880),
    (153, 8_912_896, 534_773_760),
    (156, 8_912_896, 1_069_547_520),
];

/// The least level an HEVC stream of `config` says: the lowest from 4.1
/// that holds its pictures, 0 past level 5.2. VideoToolbox names no HEVC
/// level and picks one from the bitrate, so without this a recording and
/// the stream that shares its encoder would not say the same.
#[must_use]
pub fn hevc_level(config: &VideoEncoderConfig) -> u8 {
    let picture = u64::from(config.width) * u64::from(config.height);
    let num = u64::from(config.frame_rate.num.max(1));
    let den = u64::from(config.frame_rate.den.max(1));
    let second = (picture * num).div_ceil(den);
    HEVC_LEVELS
        .into_iter()
        .find(|&(_, per_picture, per_second)| picture <= per_picture && second <= per_second)
        .map_or(0, |(level, ..)| level)
}

/// The plan of a config the settings check accepted, on an encoder that
/// supports `rates`.
#[must_use]
pub fn plan(config: &VideoEncoderConfig, rates: VtRates) -> VtPlan {
    VtPlan {
        rate: rate(config.rate_control, rates),
        level: match config.codec {
            VideoCodec::H264 => h264_level(config),
            _ => H264Level::Auto,
        },
        hevc_level: match config.codec {
            VideoCodec::Hevc => hevc_level(config),
            _ => 0,
        },
        keyframe_interval: i32::try_from(config.gop.keyframe_interval_frames.max(1))
            .unwrap_or(i32::MAX),
        real_time: matches!(
            config.latency,
            LatencyMode::ZeroLatency | LatencyMode::LowLatency
        ),
        speed_over_quality: speed_over_quality(config.preset),
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::encoding::GopConfig;
    use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat};

    use super::*;

    const EVERY: VtRates = VtRates {
        bitrate: true,
        constant_bitrate: true,
        quality: true,
        frame_qp: true,
    };
    const WITHOUT_QP: VtRates = VtRates {
        frame_qp: false,
        ..EVERY
    };
    const BITRATE: VtRates = VtRates {
        bitrate: true,
        constant_bitrate: false,
        quality: false,
        frame_qp: false,
    };

    fn config(width: u32, height: u32, fps: u32, kbps: u32) -> VideoEncoderConfig {
        VideoEncoderConfig {
            codec: VideoCodec::H264,
            input_pixel_format: PixelFormat::Nv12,
            width,
            height,
            frame_rate: FrameRate { num: fps, den: 1 },
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantBitrate {
                bitrate_kbps: kbps,
                buffer_ms: 1_000,
            },
            gop: GopConfig {
                keyframe_interval_frames: 0,
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: QualityPreset::Balanced,
            latency: LatencyMode::LowLatency,
        }
    }

    #[test]
    fn each_rate_control_sets_its_properties() {
        let cbr = RateControlMode::ConstantBitrate {
            bitrate_kbps: 6_000,
            buffer_ms: 500,
        };
        assert_eq!(rate(cbr, EVERY), VtRate::Constant(6_000_000));
        assert_eq!(
            rate(cbr, BITRATE),
            VtRate::Average {
                average: 6_000_000,
                limit_bytes: 375_000,
                window: 0.5
            }
        );
        let vbr = RateControlMode::VariableBitrate {
            average_kbps: 1_000,
            max_kbps: 2_000,
        };
        assert_eq!(
            rate(vbr, EVERY),
            VtRate::Average {
                average: 1_000_000,
                limit_bytes: 250_000,
                window: 1.0
            }
        );
        assert_eq!(
            rate(RateControlMode::ConstantQuality { quality: 23 }, EVERY),
            VtRate::FrameQp(23)
        );
        assert_eq!(
            rate(RateControlMode::ConstantQuality { quality: 0 }, WITHOUT_QP),
            VtRate::Quality(1.0)
        );
        assert_eq!(
            rate(RateControlMode::ConstantQuality { quality: 51 }, WITHOUT_QP),
            VtRate::Quality(0.0)
        );
        assert_eq!(
            rate(RateControlMode::ConstantQuantization { qp: 30 }, EVERY),
            VtRate::FrameQp(30)
        );
        assert_eq!(bits_per_second(u32::MAX), i32::MAX);
    }

    #[test]
    fn the_level_follows_the_picture_and_the_bitrate() {
        for (width, height, fps, kbps, level) in [
            (320, 240, 30, 400, H264Level::L41),
            (1280, 720, 60, 6_000, H264Level::L41),
            (1920, 1080, 30, 60_000, H264Level::L41),
            (1920, 1080, 30, 80_000, H264Level::L50),
            (1920, 1080, 60, 6_000, H264Level::L42),
            (1080, 1920, 60, 6_000, H264Level::L42),
            (2560, 1440, 60, 20_000, H264Level::L51),
            (3840, 2160, 60, 40_000, H264Level::L52),
            (4096, 4096, 30, 40_000, H264Level::Auto),
            (3840, 2160, 120, 40_000, H264Level::Auto),
        ] {
            assert_eq!(
                h264_level(&config(width, height, fps, kbps)),
                level,
                "{width}x{height} at {fps}, {kbps} kbit/s"
            );
        }
    }

    #[test]
    fn the_hevc_level_follows_the_picture() {
        for (width, height, fps, level) in [
            (1280, 720, 30, 123),
            (1920, 1080, 60, 123),
            (1080, 1920, 60, 123),
            (2560, 1440, 60, 150),
            (3840, 2160, 30, 153),
            (3840, 2160, 60, 153),
            (3840, 2160, 120, 156),
            (4096, 4096, 30, 0),
        ] {
            assert_eq!(hevc_level(&config(width, height, fps, 6_000)), level);
        }
    }

    #[test]
    fn a_stream_and_a_recording_at_constant_quality_share_their_level() {
        for (width, height, fps) in [(1280, 720, 30), (1920, 1080, 60), (2560, 1440, 60)] {
            let stream = config(width, height, fps, 8_000);
            let mut recording = stream.clone();
            recording.rate_control = RateControlMode::ConstantQuality { quality: 20 };
            assert_eq!(h264_level(&stream), h264_level(&recording));
        }
    }

    #[test]
    fn the_plan_carries_the_interval_the_latency_and_the_preset() {
        let mut wanted = config(1920, 1080, 60, 6_000);
        let first = plan(&wanted, EVERY);
        assert_eq!(first.hevc_level, 0);
        assert_eq!(first.keyframe_interval, 1, "0 is every frame a keyframe");
        assert!(first.real_time);
        assert!(!first.speed_over_quality);
        wanted.gop.keyframe_interval_frames = 120;
        wanted.latency = LatencyMode::HighQuality;
        wanted.preset = QualityPreset::Fast;
        wanted.codec = VideoCodec::Hevc;
        let second = plan(&wanted, EVERY);
        assert_eq!(second.keyframe_interval, 120);
        assert!(!second.real_time);
        assert!(second.speed_over_quality);
        assert_eq!(second.level, H264Level::Auto);
        assert_eq!(second.hevc_level, 123);
    }
}
