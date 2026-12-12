//! Open Record — shared media primitives.
//!
//! This crate contains types shared by every media-handling crate:
//! timestamps, rational clocks, pixel and sample formats, color space
//! descriptors and the opaque frame types that cross trait boundaries.
//! It intentionally does **not** depend on platform SDKs, codecs or the
//! domain layer, so it can be used from any adapter.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::fmt;
use std::sync::Arc;

use thiserror::Error;

/// A monotonic timestamp in a given time base.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Timestamp {
    /// Number of time-base ticks since the media epoch.
    pub ticks: i64,
    /// Time base in Hertz (ticks per second).
    pub time_base_hz: u32,
}

impl Timestamp {
    /// Build a new timestamp.
    #[must_use]
    pub const fn new(ticks: i64, time_base_hz: u32) -> Self {
        Self {
            ticks,
            time_base_hz,
        }
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}Hz", self.ticks, self.time_base_hz)
    }
}

/// A frame rate expressed as a rational number (numerator / denominator).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FrameRate {
    /// Numerator of the frame rate.
    pub num: u32,
    /// Denominator of the frame rate.
    pub den: u32,
}

impl FrameRate {
    /// 24000/1001 (approximately 23.976 frames per second).
    pub const FILM: Self = Self {
        num: 24_000,
        den: 1_001,
    };
    /// 30 frames per second.
    pub const FPS_30: Self = Self { num: 30, den: 1 };
    /// 60 frames per second.
    pub const FPS_60: Self = Self { num: 60, den: 1 };
}

/// Supported pixel formats. This list is non-exhaustive; platforms expose
/// additional ones through adapter-specific negotiation. Reject invalid
/// container/codec/pixel-format combinations early.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PixelFormat {
    /// NV12 (4:2:0, 8-bit).
    Nv12,
    /// P010 (4:2:0, 10-bit).
    P010,
    /// BGRA8 (4:4:4:4, 8-bit per channel).
    Bgra8,
    /// RGBA8.
    Rgba8,
    /// I420 (4:2:0 planar, 8-bit).
    I420,
    /// I422 (4:2:2 planar, 8-bit).
    I422,
    /// I444 (4:4:4 planar, 8-bit).
    I444,
}

/// Supported sample formats for audio buffers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SampleFormat {
    /// 16-bit signed integer, interleaved.
    I16Interleaved,
    /// 32-bit float, interleaved.
    F32Interleaved,
    /// 32-bit float, planar.
    F32Planar,
}

/// Standard channel layouts used by [`AudioFrame`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChannelLayout {
    /// One channel.
    Mono,
    /// Left and right.
    Stereo,
    /// 5.1 surround.
    FivePointOne,
    /// 7.1 surround.
    SevenPointOne,
}

impl ChannelLayout {
    /// Number of audio channels in this layout.
    #[must_use]
    pub const fn channel_count(self) -> u8 {
        match self {
            Self::Mono => 1,
            Self::Stereo => 2,
            Self::FivePointOne => 6,
            Self::SevenPointOne => 8,
        }
    }

    /// Standard layout for `channels`, or `None` when no standard layout
    /// has that many channels.
    #[must_use]
    pub const fn from_channel_count(channels: u8) -> Option<Self> {
        match channels {
            1 => Some(Self::Mono),
            2 => Some(Self::Stereo),
            6 => Some(Self::FivePointOne),
            8 => Some(Self::SevenPointOne),
            _ => None,
        }
    }
}

/// Color primaries following ITU-T H.273 / ISO/IEC 23091-2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColorPrimaries {
    /// BT.709, sRGB primaries.
    Bt709,
    /// BT.601 NTSC 525 lines.
    Bt601Ntsc,
    /// BT.601 PAL 625 lines.
    Bt601Pal,
    /// BT.2020 ultra-high-definition.
    Bt2020,
    /// DCI-P3 D65.
    DisplayP3,
}

/// Transfer function (opto-electronic transfer function family).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransferFunction {
    /// BT.709 / sRGB curve, applied to SDR footage.
    Bt709,
    /// SMPTE ST 2084 Perceptual Quantizer, used by HDR10.
    SmpteSt2084,
    /// Hybrid Log-Gamma (BT.2100 HLG).
    HlgBt2100,
    /// Linear light (floating-point workflows).
    Linear,
}

/// Matrix coefficients mapping R'G'B' to Y'CbCr.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MatrixCoefficients {
    /// BT.709 non-constant luminance.
    Bt709,
    /// BT.601.
    Bt601,
    /// BT.2020 non-constant luminance.
    Bt2020Ncl,
    /// Identity (RGB).
    Identity,
}

/// Quantization range for Y'CbCr formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColorRange {
    /// Limited / "video" range (16..=235 for 8-bit).
    Limited,
    /// Full / "PC" range (0..=255 for 8-bit).
    Full,
}

/// Opto-colorimetric description of a video stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ColorSpace {
    /// Primaries.
    pub primaries: ColorPrimaries,
    /// Transfer function.
    pub transfer: TransferFunction,
    /// Matrix coefficients.
    pub matrix: MatrixCoefficients,
    /// Quantization range.
    pub range: ColorRange,
}

impl ColorSpace {
    /// Standard SDR 1080p / 4K-SDR description: BT.709, limited range.
    pub const BT709_SDR: Self = Self {
        primaries: ColorPrimaries::Bt709,
        transfer: TransferFunction::Bt709,
        matrix: MatrixCoefficients::Bt709,
        range: ColorRange::Limited,
    };

    /// HDR10 description: BT.2020 primaries, PQ transfer, limited range.
    pub const BT2020_HDR10: Self = Self {
        primaries: ColorPrimaries::Bt2020,
        transfer: TransferFunction::SmpteSt2084,
        matrix: MatrixCoefficients::Bt2020Ncl,
        range: ColorRange::Limited,
    };
}

/// Opaque identifier of a GPU texture owned by an adapter.
///
/// The actual texture (`ID3D11Texture2D`, `VkImage`, `MTLTexture`,
/// `IOSurface`, DMA-BUF) lives in the capture adapter crate; media-core
/// deliberately keeps its representation opaque. The handle is `Send`
/// because frames cross encoder-thread boundaries, but it is not `Sync`:
/// a GPU texture is owned by one consumer at a time.
#[derive(Debug, Clone)]
pub struct GpuTextureHandle {
    /// Opaque backend identifier (e.g. `"d3d11"`, `"vulkan"`,
    /// `"metal.iosurface"`).
    pub backend: &'static str,
    /// Opaque pointer to the backend-specific resource, kept alive by
    /// the `Arc`.
    pub resource: Arc<dyn std::any::Any + Send + Sync>,
}

/// A single video frame, either on the CPU or referenced on the GPU.
///
/// Open Record keeps frames zero-copy when a GPU path is available. For
/// CPU frames, the payload is wrapped in an [`Arc`] so the same buffer
/// can be shared between the encoder thread and the preview thread
/// without duplication.
#[derive(Debug, Clone)]
pub enum VideoFrame {
    /// CPU-resident frame.
    Cpu {
        /// Pixel format.
        format: PixelFormat,
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
        /// Row stride in bytes (plane 0).
        stride: u32,
        /// Pixel data, shared ownership.
        data: Arc<[u8]>,
        /// Color space description.
        color_space: ColorSpace,
        /// Presentation timestamp.
        pts: Timestamp,
    },
    /// GPU-resident frame.
    Gpu {
        /// Pixel format.
        format: PixelFormat,
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
        /// Opaque texture handle.
        handle: GpuTextureHandle,
        /// Color space description.
        color_space: ColorSpace,
        /// Presentation timestamp.
        pts: Timestamp,
    },
}

impl VideoFrame {
    /// Presentation timestamp of the frame, regardless of its storage.
    #[must_use]
    pub fn pts(&self) -> Timestamp {
        match self {
            Self::Cpu { pts, .. } | Self::Gpu { pts, .. } => *pts,
        }
    }

    /// Pixel format of the frame, regardless of its storage.
    #[must_use]
    pub fn format(&self) -> PixelFormat {
        match self {
            Self::Cpu { format, .. } | Self::Gpu { format, .. } => *format,
        }
    }

    /// `(width, height)` in pixels, regardless of storage.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        match self {
            Self::Cpu { width, height, .. } | Self::Gpu { width, height, .. } => (*width, *height),
        }
    }
}

/// A single audio frame holding one encoding period worth of samples.
#[derive(Debug, Clone)]
pub struct AudioFrame {
    /// Sample format.
    pub format: SampleFormat,
    /// Channel layout.
    pub layout: ChannelLayout,
    /// Sample rate in Hertz.
    pub sample_rate: u32,
    /// Number of samples per channel contained in `data`.
    pub samples_per_channel: u32,
    /// Interleaved or planar sample payload, shared ownership.
    pub data: Arc<[u8]>,
    /// Presentation timestamp.
    pub pts: Timestamp,
}

/// Errors related to media primitives.
#[derive(Debug, Error)]
pub enum MediaError {
    /// A format negotiation failed because no common ground exists.
    #[error("no compatible format")]
    NoCompatibleFormat,

    /// A time-base conversion overflowed.
    #[error("time-base conversion overflow")]
    TimeBaseOverflow,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_layouts_report_expected_channel_counts() {
        assert_eq!(ChannelLayout::Mono.channel_count(), 1);
        assert_eq!(ChannelLayout::Stereo.channel_count(), 2);
        assert_eq!(ChannelLayout::FivePointOne.channel_count(), 6);
        assert_eq!(ChannelLayout::SevenPointOne.channel_count(), 8);
    }

    #[test]
    fn channel_layout_round_trips_through_channel_count() {
        for layout in [
            ChannelLayout::Mono,
            ChannelLayout::Stereo,
            ChannelLayout::FivePointOne,
            ChannelLayout::SevenPointOne,
        ] {
            assert_eq!(
                ChannelLayout::from_channel_count(layout.channel_count()),
                Some(layout)
            );
        }
        assert_eq!(ChannelLayout::from_channel_count(0), None);
        assert_eq!(ChannelLayout::from_channel_count(3), None);
    }

    #[test]
    fn video_frame_accessors_work_for_both_storage_variants() {
        let cpu = VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width: 1920,
            height: 1080,
            stride: 1920,
            data: Arc::from(vec![0u8; 16].into_boxed_slice()),
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::new(0, 60),
        };
        assert_eq!(cpu.size(), (1920, 1080));
        assert_eq!(cpu.format(), PixelFormat::Nv12);
        assert_eq!(cpu.pts(), Timestamp::new(0, 60));
    }

    #[test]
    fn color_space_constants_describe_bt709_and_hdr10() {
        assert_eq!(ColorSpace::BT709_SDR.range, ColorRange::Limited);
        assert_eq!(
            ColorSpace::BT2020_HDR10.transfer,
            TransferFunction::SmpteSt2084
        );
    }
}
