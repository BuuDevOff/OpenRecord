//! Pixel formats, sample formats and channel layouts.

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

/// Standard channel layouts used by [`crate::AudioFrame`].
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
}
