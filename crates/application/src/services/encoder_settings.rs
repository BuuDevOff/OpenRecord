//! Video encoder settings checked against what one backend can honour
//! (`TASK.md` 7.3, ADR-0097).
//!
//! [`BackendDescriptor::accepts_video_config`] answers yes or no. This
//! module names every setting a backend refuses and why, so a backend can
//! refuse with a sentence and a settings page can point at the field to
//! change. The descriptor states the capability matrix; [`EncoderLimits`]
//! adds the bounds a backend has beyond it (smallest picture, longest
//! GOP, highest bitrate, whether a VBR peak is held).
//!
//! Conventions shared with the NVENC mapping: a keyframe interval of `0`
//! means every frame is a keyframe; constant quality and the quantization
//! parameter run from 0 to 51; a variable bitrate needs
//! `0 < average <= maximum`; zero latency allows no B-frames.

use std::fmt;

use openrecord_media_core::{FrameRate, PixelFormat};

use crate::ports::encoding::{
    BackendDescriptor, BackendId, EncoderError, LatencyMode, RateControlMode, RateControlModeKind,
    VideoCodec, VideoEncoderConfig,
};

pub mod encoder_choice;
pub mod output;
pub mod output_plan;
pub mod program_facts;

/// Highest constant-quality value: the H.264 CRF scale the port follows.
pub const MAX_QUALITY: u8 = 51;

/// Highest quantization parameter.
pub const MAX_QP: u8 = 51;

/// Bounds of one backend beyond its [`BackendDescriptor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EncoderLimits {
    /// Smallest encoded width in pixels.
    pub min_width: u32,
    /// Smallest encoded height in pixels.
    pub min_height: u32,
    /// Longest keyframe interval in frames.
    pub max_keyframe_interval: u32,
    /// Highest bitrate in kilobits per second, average or peak.
    pub max_bitrate_kbps: u32,
    /// Whether the backend holds the peak of a variable bitrate. When it
    /// does not, the peak is still checked (`average <= maximum`) but the
    /// backend follows only the average.
    pub holds_peak_bitrate: bool,
}

impl EncoderLimits {
    /// No bound beyond the descriptor.
    pub const NONE: Self = Self {
        min_width: 1,
        min_height: 1,
        max_keyframe_interval: u32::MAX,
        max_bitrate_kbps: u32::MAX,
        holds_peak_bitrate: true,
    };
}

impl Default for EncoderLimits {
    fn default() -> Self {
        Self::NONE
    }
}

/// One setting a backend refuses, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingRefusal {
    /// The backend does not encode this codec.
    Codec {
        /// Codec asked for.
        asked: VideoCodec,
        /// Codecs the backend encodes.
        offered: Vec<VideoCodec>,
    },
    /// The backend does not read this pixel format.
    PixelFormat {
        /// Format asked for.
        asked: PixelFormat,
        /// Formats the backend reads.
        offered: Vec<PixelFormat>,
    },
    /// Width or height is zero, or odd where the chroma is subsampled.
    Size {
        /// Width asked for.
        width: u32,
        /// Height asked for.
        height: u32,
        /// What the format needs.
        need: &'static str,
    },
    /// The picture is smaller than the backend encodes.
    SizeTooSmall {
        /// Width asked for.
        width: u32,
        /// Height asked for.
        height: u32,
        /// Smallest width.
        min_width: u32,
        /// Smallest height.
        min_height: u32,
    },
    /// The picture is larger than the backend encodes.
    SizeTooLarge {
        /// Width asked for.
        width: u32,
        /// Height asked for.
        height: u32,
        /// Largest width.
        max_width: u32,
        /// Largest height.
        max_height: u32,
    },
    /// The frame rate is not a positive rational.
    FrameRate,
    /// The frame rate is above the backend's maximum.
    FrameRateTooHigh {
        /// Rate asked for.
        asked: FrameRate,
        /// Highest rate.
        max: FrameRate,
    },
    /// The backend does not offer this rate control.
    RateControl {
        /// Mode asked for.
        asked: RateControlModeKind,
        /// Modes the backend offers.
        offered: Vec<RateControlModeKind>,
    },
    /// A bitrate or a buffer of zero.
    ZeroBitrate,
    /// A bitrate above what the backend takes.
    BitrateTooHigh {
        /// Bitrate asked for, in kbit/s.
        kbps: u32,
        /// Highest bitrate, in kbit/s.
        max_kbps: u32,
    },
    /// A variable bitrate whose peak is below its average.
    PeakBelowAverage {
        /// Average asked for, in kbit/s.
        average_kbps: u32,
        /// Peak asked for, in kbit/s.
        max_kbps: u32,
    },
    /// A constant quality above [`MAX_QUALITY`].
    Quality {
        /// Value asked for.
        asked: u8,
    },
    /// A quantization parameter above [`MAX_QP`].
    Qp {
        /// Value asked for.
        asked: u8,
    },
    /// B-frames on a backend without frame reordering.
    BFrames {
        /// B-frames asked for.
        asked: u8,
    },
    /// B-frames with [`LatencyMode::ZeroLatency`].
    BFramesAtZeroLatency {
        /// B-frames asked for.
        asked: u8,
    },
    /// A keyframe interval longer than the backend takes.
    KeyframeInterval {
        /// Interval asked for, in frames.
        asked: u32,
        /// Longest interval, in frames.
        max: u32,
    },
}

/// A short English name of a rate-control mode, for refusal sentences.
#[must_use]
pub const fn rate_control_name(kind: RateControlModeKind) -> &'static str {
    match kind {
        RateControlModeKind::Cbr => "constant bitrate",
        RateControlModeKind::Vbr => "variable bitrate",
        RateControlModeKind::Cq => "constant quality",
        RateControlModeKind::Cqp => "constant QP",
    }
}

fn list<T: fmt::Debug>(items: &[T]) -> String {
    items
        .iter()
        .map(|item| format!("{item:?}"))
        .collect::<Vec<_>>()
        .join(", ")
}

impl fmt::Display for SettingRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Codec { asked, offered } => {
                write!(
                    f,
                    "{asked:?} is not encoded here (offered: {})",
                    list(offered)
                )
            }
            Self::PixelFormat { asked, offered } => {
                write!(
                    f,
                    "{asked:?} input is not read here (offered: {})",
                    list(offered)
                )
            }
            Self::Size {
                width,
                height,
                need,
            } => write!(f, "{width}x{height} is not a valid size: {need}"),
            Self::SizeTooSmall {
                width,
                height,
                min_width,
                min_height,
            } => write!(
                f,
                "{width}x{height} is below the smallest size, {min_width}x{min_height}"
            ),
            Self::SizeTooLarge {
                width,
                height,
                max_width,
                max_height,
            } => write!(
                f,
                "{width}x{height} is above the largest size, {max_width}x{max_height}"
            ),
            Self::FrameRate => f.write_str("the frame rate must be a positive rational"),
            Self::FrameRateTooHigh { asked, max } => write!(
                f,
                "{}/{} fps is above the highest frame rate, {}/{} fps",
                asked.num, asked.den, max.num, max.den
            ),
            Self::RateControl { asked, offered } => {
                let offered: Vec<&str> = offered
                    .iter()
                    .map(|kind| rate_control_name(*kind))
                    .collect();
                write!(
                    f,
                    "{} is not offered (offered: {})",
                    rate_control_name(*asked),
                    offered.join(", ")
                )
            }
            Self::ZeroBitrate => f.write_str("the bitrate and the buffer must not be zero"),
            Self::BitrateTooHigh { kbps, max_kbps } => write!(
                f,
                "{kbps} kbit/s is above the highest bitrate, {max_kbps} kbit/s"
            ),
            Self::PeakBelowAverage {
                average_kbps,
                max_kbps,
            } => write!(
                f,
                "the peak, {max_kbps} kbit/s, is below the average, {average_kbps} kbit/s"
            ),
            Self::Quality { asked } => {
                write!(f, "constant quality {asked} is outside 0 to {MAX_QUALITY}")
            }
            Self::Qp { asked } => write!(f, "QP {asked} is outside 0 to {MAX_QP}"),
            Self::BFrames { asked } => write!(
                f,
                "{asked} B-frames asked, but frames are not reordered here; set max_b_frames to 0"
            ),
            Self::BFramesAtZeroLatency { asked } => {
                write!(f, "{asked} B-frames asked, but zero latency allows none")
            }
            Self::KeyframeInterval { asked, max } => write!(
                f,
                "a keyframe every {asked} frames is above the longest interval, {max} frames"
            ),
        }
    }
}

/// What `format` needs of a picture size, or `None` when any size works.
const fn size_need(format: PixelFormat) -> Option<&'static str> {
    match format {
        PixelFormat::Nv12 | PixelFormat::P010 | PixelFormat::I420 => {
            Some("4:2:0 input needs a non-zero, even width and height")
        }
        PixelFormat::I422 => Some("4:2:2 input needs a non-zero height and a non-zero, even width"),
        PixelFormat::Bgra8 | PixelFormat::Rgba8 | PixelFormat::I444 => None,
    }
}

fn size_refusals(
    descriptor: &BackendDescriptor,
    limits: &EncoderLimits,
    config: &VideoEncoderConfig,
    out: &mut Vec<SettingRefusal>,
) {
    let (width, height) = (config.width, config.height);
    let even = match config.input_pixel_format {
        PixelFormat::Nv12 | PixelFormat::P010 | PixelFormat::I420 => {
            width.is_multiple_of(2) && height.is_multiple_of(2)
        }
        PixelFormat::I422 => width.is_multiple_of(2),
        PixelFormat::Bgra8 | PixelFormat::Rgba8 | PixelFormat::I444 => true,
    };
    if width == 0 || height == 0 || !even {
        out.push(SettingRefusal::Size {
            width,
            height,
            need: size_need(config.input_pixel_format).unwrap_or("a non-zero width and height"),
        });
        return;
    }
    if width < limits.min_width || height < limits.min_height {
        out.push(SettingRefusal::SizeTooSmall {
            width,
            height,
            min_width: limits.min_width,
            min_height: limits.min_height,
        });
    }
    if width > descriptor.max_width || height > descriptor.max_height {
        out.push(SettingRefusal::SizeTooLarge {
            width,
            height,
            max_width: descriptor.max_width,
            max_height: descriptor.max_height,
        });
    }
}

fn rate_refusals(limits: &EncoderLimits, mode: RateControlMode, out: &mut Vec<SettingRefusal>) {
    let bitrate = |kbps: u32, out: &mut Vec<SettingRefusal>| {
        if kbps > limits.max_bitrate_kbps {
            out.push(SettingRefusal::BitrateTooHigh {
                kbps,
                max_kbps: limits.max_bitrate_kbps,
            });
        }
    };
    match mode {
        RateControlMode::ConstantBitrate {
            bitrate_kbps,
            buffer_ms,
        } => {
            if bitrate_kbps == 0 || buffer_ms == 0 {
                out.push(SettingRefusal::ZeroBitrate);
            }
            bitrate(bitrate_kbps, out);
        }
        RateControlMode::VariableBitrate {
            average_kbps,
            max_kbps,
        } => {
            if average_kbps == 0 {
                out.push(SettingRefusal::ZeroBitrate);
            }
            if max_kbps < average_kbps {
                out.push(SettingRefusal::PeakBelowAverage {
                    average_kbps,
                    max_kbps,
                });
            }
            bitrate(average_kbps.max(max_kbps), out);
        }
        RateControlMode::ConstantQuality { quality } => {
            if quality > MAX_QUALITY {
                out.push(SettingRefusal::Quality { asked: quality });
            }
        }
        RateControlMode::ConstantQuantization { qp } => {
            if qp > MAX_QP {
                out.push(SettingRefusal::Qp { asked: qp });
            }
        }
    }
}

/// Every setting of `config` that the backend described by `descriptor`
/// and `limits` refuses, in the order of the config's fields. Empty when
/// the backend can be opened for `config`, as far as its matrix tells:
/// a backend may still fail at open time for reasons it only learns then
/// (GPU generation, driver).
#[must_use]
pub fn video_setting_refusals(
    descriptor: &BackendDescriptor,
    limits: &EncoderLimits,
    config: &VideoEncoderConfig,
) -> Vec<SettingRefusal> {
    let mut out = Vec::new();
    if !descriptor.supports_video_codec(config.codec) {
        out.push(SettingRefusal::Codec {
            asked: config.codec,
            offered: descriptor.supported_video_codecs.clone(),
        });
    }
    if !descriptor
        .supported_pixel_formats
        .contains(&config.input_pixel_format)
    {
        out.push(SettingRefusal::PixelFormat {
            asked: config.input_pixel_format,
            offered: descriptor.supported_pixel_formats.clone(),
        });
    }
    size_refusals(descriptor, limits, config, &mut out);
    if config.frame_rate.is_valid() {
        let max = FrameRate {
            num: descriptor.max_fps_num,
            den: descriptor.max_fps_den,
        };
        if max.is_valid() && config.frame_rate.exceeds(max) {
            out.push(SettingRefusal::FrameRateTooHigh {
                asked: config.frame_rate,
                max,
            });
        }
    } else {
        out.push(SettingRefusal::FrameRate);
    }
    let kind = config.rate_control.kind();
    if descriptor.supports_rate_control(kind) {
        rate_refusals(limits, config.rate_control, &mut out);
    } else {
        out.push(SettingRefusal::RateControl {
            asked: kind,
            offered: descriptor.rate_control_modes.clone(),
        });
    }
    let gop = config.gop;
    if gop.keyframe_interval_frames > limits.max_keyframe_interval {
        out.push(SettingRefusal::KeyframeInterval {
            asked: gop.keyframe_interval_frames,
            max: limits.max_keyframe_interval,
        });
    }
    if gop.max_b_frames > 0 {
        if !descriptor.supports_b_frames {
            out.push(SettingRefusal::BFrames {
                asked: gop.max_b_frames,
            });
        } else if config.latency == LatencyMode::ZeroLatency {
            out.push(SettingRefusal::BFramesAtZeroLatency {
                asked: gop.max_b_frames,
            });
        }
    }
    out
}

/// The refusal a backend returns for `refusals`: one sentence naming the
/// backend and every refused setting.
#[must_use]
pub fn refusal_error(backend: &BackendId, refusals: &[SettingRefusal]) -> EncoderError {
    let reasons: Vec<String> = refusals.iter().map(ToString::to_string).collect();
    EncoderError::UnsupportedConfig(format!("{backend} refuses: {}", reasons.join("; ")))
}

/// Check `config` against the backend described by `descriptor` and
/// `limits`.
///
/// # Errors
///
/// [`EncoderError::UnsupportedConfig`] naming every refused setting.
pub fn check_video_settings(
    descriptor: &BackendDescriptor,
    limits: &EncoderLimits,
    config: &VideoEncoderConfig,
) -> Result<(), EncoderError> {
    let refusals = video_setting_refusals(descriptor, limits, config);
    if refusals.is_empty() {
        Ok(())
    } else {
        Err(refusal_error(&descriptor.id, &refusals))
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::ColorSpace;

    use super::*;
    use crate::ports::encoding::{BackendKind, GopConfig, QualityPreset};

    fn descriptor() -> BackendDescriptor {
        BackendDescriptor {
            id: BackendId::new("software.test"),
            display_name: "test".into(),
            kind: BackendKind::Software,
            supported_video_codecs: vec![VideoCodec::Av1],
            supported_audio_codecs: vec![],
            supported_pixel_formats: vec![PixelFormat::I420, PixelFormat::Nv12],
            rate_control_modes: vec![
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
        }
    }

    const LIMITS: EncoderLimits = EncoderLimits {
        min_width: 16,
        min_height: 16,
        max_keyframe_interval: 1_000,
        max_bitrate_kbps: 100_000,
        holds_peak_bitrate: false,
    };

    fn config() -> VideoEncoderConfig {
        VideoEncoderConfig {
            codec: VideoCodec::Av1,
            input_pixel_format: PixelFormat::I420,
            width: 1280,
            height: 720,
            frame_rate: FrameRate::FPS_60,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::VariableBitrate {
                average_kbps: 4_000,
                max_kbps: 6_000,
            },
            gop: GopConfig::streaming_default(60),
            preset: QualityPreset::Balanced,
            latency: LatencyMode::LowLatency,
        }
    }

    fn refusals(config: &VideoEncoderConfig) -> Vec<SettingRefusal> {
        video_setting_refusals(&descriptor(), &LIMITS, config)
    }

    #[test]
    fn a_config_inside_the_matrix_and_the_limits_passes() {
        assert_eq!(refusals(&config()), vec![]);
        for rate_control in [
            RateControlMode::ConstantQuality { quality: 0 },
            RateControlMode::ConstantQuality { quality: 51 },
            RateControlMode::ConstantQuantization { qp: 51 },
            RateControlMode::VariableBitrate {
                average_kbps: 100_000,
                max_kbps: 100_000,
            },
        ] {
            let config = VideoEncoderConfig {
                rate_control,
                ..config()
            };
            assert!(
                check_video_settings(&descriptor(), &LIMITS, &config).is_ok(),
                "{rate_control:?}"
            );
        }
    }

    #[test]
    fn a_keyframe_interval_of_zero_means_every_frame_and_passes() {
        let mut every_frame = config();
        every_frame.gop.keyframe_interval_frames = 0;
        assert_eq!(refusals(&every_frame), vec![]);
    }

    fn assert_each_refused(cases: Vec<(VideoEncoderConfig, SettingRefusal)>) {
        for (config, expected) in cases {
            assert_eq!(refusals(&config), vec![expected.clone()], "{expected}");
        }
    }

    #[test]
    fn each_refused_picture_setting_is_named() {
        assert_each_refused(vec![
            (
                VideoEncoderConfig {
                    codec: VideoCodec::H264,
                    ..config()
                },
                SettingRefusal::Codec {
                    asked: VideoCodec::H264,
                    offered: vec![VideoCodec::Av1],
                },
            ),
            (
                VideoEncoderConfig {
                    input_pixel_format: PixelFormat::Bgra8,
                    ..config()
                },
                SettingRefusal::PixelFormat {
                    asked: PixelFormat::Bgra8,
                    offered: vec![PixelFormat::I420, PixelFormat::Nv12],
                },
            ),
            (
                VideoEncoderConfig {
                    width: 1281,
                    ..config()
                },
                SettingRefusal::Size {
                    width: 1281,
                    height: 720,
                    need: "4:2:0 input needs a non-zero, even width and height",
                },
            ),
            (
                VideoEncoderConfig {
                    width: 8,
                    height: 8,
                    ..config()
                },
                SettingRefusal::SizeTooSmall {
                    width: 8,
                    height: 8,
                    min_width: 16,
                    min_height: 16,
                },
            ),
            (
                VideoEncoderConfig {
                    width: 8192,
                    ..config()
                },
                SettingRefusal::SizeTooLarge {
                    width: 8192,
                    height: 720,
                    max_width: 7680,
                    max_height: 4320,
                },
            ),
            (
                VideoEncoderConfig {
                    frame_rate: FrameRate { num: 30, den: 0 },
                    ..config()
                },
                SettingRefusal::FrameRate,
            ),
            (
                VideoEncoderConfig {
                    frame_rate: FrameRate { num: 480, den: 1 },
                    ..config()
                },
                SettingRefusal::FrameRateTooHigh {
                    asked: FrameRate { num: 480, den: 1 },
                    max: FrameRate { num: 240, den: 1 },
                },
            ),
        ]);
    }

    #[test]
    fn each_refused_rate_and_gop_setting_is_named() {
        assert_each_refused(vec![
            (
                VideoEncoderConfig {
                    rate_control: RateControlMode::ConstantBitrate {
                        bitrate_kbps: 4_000,
                        buffer_ms: 1_000,
                    },
                    ..config()
                },
                SettingRefusal::RateControl {
                    asked: RateControlModeKind::Cbr,
                    offered: descriptor().rate_control_modes,
                },
            ),
            (
                VideoEncoderConfig {
                    rate_control: RateControlMode::VariableBitrate {
                        average_kbps: 4_000,
                        max_kbps: 3_000,
                    },
                    ..config()
                },
                SettingRefusal::PeakBelowAverage {
                    average_kbps: 4_000,
                    max_kbps: 3_000,
                },
            ),
            (
                VideoEncoderConfig {
                    rate_control: RateControlMode::VariableBitrate {
                        average_kbps: 4_000,
                        max_kbps: 200_000,
                    },
                    ..config()
                },
                SettingRefusal::BitrateTooHigh {
                    kbps: 200_000,
                    max_kbps: 100_000,
                },
            ),
            (
                VideoEncoderConfig {
                    rate_control: RateControlMode::ConstantQuality { quality: 52 },
                    ..config()
                },
                SettingRefusal::Quality { asked: 52 },
            ),
            (
                VideoEncoderConfig {
                    rate_control: RateControlMode::ConstantQuantization { qp: 60 },
                    ..config()
                },
                SettingRefusal::Qp { asked: 60 },
            ),
            (
                VideoEncoderConfig {
                    gop: GopConfig {
                        keyframe_interval_frames: 1_001,
                        ..GopConfig::streaming_default(60)
                    },
                    ..config()
                },
                SettingRefusal::KeyframeInterval {
                    asked: 1_001,
                    max: 1_000,
                },
            ),
            (
                VideoEncoderConfig {
                    gop: GopConfig {
                        max_b_frames: 2,
                        ..GopConfig::streaming_default(60)
                    },
                    ..config()
                },
                SettingRefusal::BFrames { asked: 2 },
            ),
        ]);
    }

    #[test]
    fn a_zero_average_is_refused_rather_than_read_as_no_rate_control() {
        let config = VideoEncoderConfig {
            rate_control: RateControlMode::VariableBitrate {
                average_kbps: 0,
                max_kbps: 0,
            },
            ..config()
        };
        assert_eq!(refusals(&config), vec![SettingRefusal::ZeroBitrate]);
    }

    #[test]
    fn zero_latency_refuses_b_frames_where_a_backend_reorders() {
        let mut reorders = descriptor();
        reorders.supports_b_frames = true;
        let mut config = VideoEncoderConfig {
            gop: GopConfig {
                max_b_frames: 2,
                ..GopConfig::streaming_default(60)
            },
            ..config()
        };
        assert_eq!(video_setting_refusals(&reorders, &LIMITS, &config), vec![]);
        config.latency = LatencyMode::ZeroLatency;
        assert_eq!(
            video_setting_refusals(&reorders, &LIMITS, &config),
            vec![SettingRefusal::BFramesAtZeroLatency { asked: 2 }]
        );
    }

    #[test]
    fn the_error_names_the_backend_and_every_refused_setting() {
        let config = VideoEncoderConfig {
            codec: VideoCodec::Hevc,
            rate_control: RateControlMode::ConstantQuality { quality: 99 },
            ..config()
        };
        let Err(EncoderError::UnsupportedConfig(message)) =
            check_video_settings(&descriptor(), &LIMITS, &config)
        else {
            panic!("the config should be refused");
        };
        assert_eq!(
            message,
            "software.test refuses: Hevc is not encoded here (offered: Av1); \
             constant quality 99 is outside 0 to 51"
        );
    }

    #[test]
    fn refusal_sentences_name_the_setting_to_change() {
        let cbr = SettingRefusal::RateControl {
            asked: RateControlModeKind::Cbr,
            offered: descriptor().rate_control_modes,
        };
        assert_eq!(
            cbr.to_string(),
            "constant bitrate is not offered (offered: variable bitrate, constant quality, constant QP)"
        );
        assert!(SettingRefusal::BFrames { asked: 2 }
            .to_string()
            .contains("max_b_frames to 0"));
    }
}
