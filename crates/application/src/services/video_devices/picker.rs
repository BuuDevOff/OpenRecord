//! What a video device source's settings offer (ADR-0164).
//!
//! A webcam lists dozens of modes: every size at several frame rates, often
//! twice (raw and Motion JPEG). The user chooses a size and a frame rate;
//! the pixel format is left to [`negotiate_mode`], which prefers formats the
//! GPU converts cheaply. So the menu offers:
//!
//! - **Automatic**, which is [`ModeRequest::default`] (near 1920×1080 at
//!   near 30 frames per second), and
//! - one [`ModeChoice`] per distinct size and frame rate the device offers
//!   in a format Open Record reads, largest first ([`mode_choices`]).
//!
//! [`resolve_mode`] gives the mode a choice runs in. A choice the device no
//! longer offers (another device was plugged in its place, or its driver
//! changed) is never refused: the closest mode is used and flagged, so the
//! settings can say so.

use openrecord_domain::source::VideoModeChoice;
use openrecord_media_core::FrameRate;

use crate::ports::video_devices::VideoDeviceMode;

use super::negotiation::{
    negotiate_mode, rate_text, FormatRequest, ModeRequest, NegotiatedMode, NegotiationError,
    NegotiationPriority, RateRequest, SizeRequest,
};

/// A size and frame rate the user chose for a video device. The pixel
/// format is negotiated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ModeChoice {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Frame rate.
    pub frame_rate: FrameRate,
}

impl ModeChoice {
    /// The size and frame rate of `mode`.
    #[must_use]
    pub const fn of(mode: &VideoDeviceMode) -> Self {
        Self {
            width: mode.width,
            height: mode.height,
            frame_rate: mode.frame_rate,
        }
    }

    /// The request that negotiates this choice: near its size, near its
    /// frame rate, the best format, size first. Near rather than exact, so
    /// that a device without the choice still opens in the closest mode.
    #[must_use]
    pub const fn request(self) -> ModeRequest {
        ModeRequest {
            size: SizeRequest::Near {
                width: self.width,
                height: self.height,
            },
            frame_rate: RateRequest::Near(self.frame_rate),
            format: FormatRequest::Best,
            priority: NegotiationPriority::Size,
        }
    }

    /// The choice as the settings show it: "1920×1080, 30 fps",
    /// "1920×1080, 29.97 fps".
    #[must_use]
    pub fn label(self) -> String {
        format!(
            "{}×{}, {} fps",
            self.width,
            self.height,
            rate_text(self.frame_rate)
        )
    }

    /// Whether `other` is the same size and frame rate, the rate compared
    /// as a fraction.
    #[must_use]
    pub fn same_as(self, other: Self) -> bool {
        self.width == other.width
            && self.height == other.height
            && same_rate(self.frame_rate, other.frame_rate)
    }

    /// Whether `mode` has this size and this frame rate, the rate compared
    /// as a fraction (60/2 is 30/1).
    #[must_use]
    pub fn is_met_by(self, mode: &VideoDeviceMode) -> bool {
        mode.width == self.width
            && mode.height == self.height
            && same_rate(mode.frame_rate, self.frame_rate)
    }
}

impl From<VideoModeChoice> for ModeChoice {
    fn from(choice: VideoModeChoice) -> Self {
        Self {
            width: choice.width,
            height: choice.height,
            frame_rate: choice.frame_rate,
        }
    }
}

impl From<ModeChoice> for VideoModeChoice {
    fn from(choice: ModeChoice) -> Self {
        Self {
            width: choice.width,
            height: choice.height,
            frame_rate: choice.frame_rate,
        }
    }
}

/// The request for `choice`, or the default request for Automatic.
#[must_use]
pub fn request_for(choice: Option<ModeChoice>) -> ModeRequest {
    choice.map_or_else(ModeRequest::default, ModeChoice::request)
}

/// The mode a choice runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ResolvedMode {
    /// The negotiated mode.
    pub negotiated: NegotiatedMode,
    /// False when a choice was made and the device does not offer it: the
    /// mode is then the closest one, and the settings say so.
    pub choice_offered: bool,
}

impl ResolvedMode {
    /// The mode.
    #[must_use]
    pub const fn mode(&self) -> VideoDeviceMode {
        self.negotiated.mode
    }
}

/// The mode `choice` (Automatic when `None`) runs in among `modes`.
///
/// # Errors
///
/// [`negotiate_mode`]'s refusal: the device lists no mode, or none in a
/// format Open Record reads.
pub fn resolve_mode(
    modes: &[VideoDeviceMode],
    choice: Option<ModeChoice>,
) -> Result<ResolvedMode, NegotiationError> {
    let negotiated = negotiate_mode(modes, &request_for(choice))?;
    let choice_offered = choice.is_none_or(|wanted| wanted.is_met_by(&negotiated.mode));
    Ok(ResolvedMode {
        negotiated,
        choice_offered,
    })
}

/// One choice per distinct size and frame rate among `modes` that
/// [`negotiate_mode`] could pick with the best format: valid modes in a
/// format with a [`preference_rank`]. Largest area first, then the wider,
/// then the faster; equal rates written differently (60/2 and 30/1) count
/// once, as the device first lists them.
///
/// [`preference_rank`]: crate::ports::video_devices::DevicePixelFormat::preference_rank
#[must_use]
pub fn mode_choices(modes: &[VideoDeviceMode]) -> Vec<ModeChoice> {
    let mut choices: Vec<ModeChoice> = Vec::new();
    for mode in modes {
        if !mode.is_valid() || mode.format.preference_rank().is_none() {
            continue;
        }
        if !choices.iter().any(|known| known.is_met_by(mode)) {
            choices.push(ModeChoice::of(mode));
        }
    }
    // A stable sort keeps the device's order among equal choices.
    choices.sort_by(|a, b| {
        let area = |c: &ModeChoice| u64::from(c.width) * u64::from(c.height);
        area(b)
            .cmp(&area(a))
            .then(b.width.cmp(&a.width))
            .then_with(|| rate_order(b.frame_rate, a.frame_rate))
    });
    choices
}

/// Whether two valid rates are the same fraction.
fn same_rate(a: FrameRate, b: FrameRate) -> bool {
    a.is_valid() && b.is_valid() && rate_order(a, b) == std::cmp::Ordering::Equal
}

/// `a` against `b`, compared exactly as fractions with non-zero
/// denominators.
fn rate_order(a: FrameRate, b: FrameRate) -> std::cmp::Ordering {
    (u64::from(a.num) * u64::from(b.den)).cmp(&(u64::from(b.num) * u64::from(a.den)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::video_devices::DevicePixelFormat::{self, Mjpeg, Nv12, Other, Yuy2, H264};

    fn mode(
        width: u32,
        height: u32,
        num: u32,
        den: u32,
        format: DevicePixelFormat,
    ) -> VideoDeviceMode {
        VideoDeviceMode {
            width,
            height,
            frame_rate: FrameRate { num, den },
            format,
        }
    }

    fn choice(width: u32, height: u32, num: u32, den: u32) -> ModeChoice {
        ModeChoice {
            width,
            height,
            frame_rate: FrameRate { num, den },
        }
    }

    /// A webcam as Media Foundation lists it: raw formats at low rates for
    /// large sizes, Motion JPEG at full rate, and an H.264 stream.
    fn webcam() -> Vec<VideoDeviceMode> {
        vec![
            mode(640, 480, 30, 1, Yuy2),
            mode(1920, 1080, 5, 1, Yuy2),
            mode(1280, 720, 10, 1, Yuy2),
            mode(1920, 1080, 30, 1, Mjpeg),
            mode(1920, 1080, 60, 2, Nv12),
            mode(1280, 720, 30, 1, Mjpeg),
            mode(1280, 720, 60, 1, Mjpeg),
            mode(3840, 2160, 30, 1, H264),
            mode(0, 0, 30, 1, Nv12),
            mode(800, 600, 30, 0, Nv12),
        ]
    }

    #[test]
    fn choices_are_distinct_sizes_and_rates_largest_and_fastest_first() {
        assert_eq!(
            mode_choices(&webcam()),
            vec![
                choice(1920, 1080, 30, 1),
                choice(1920, 1080, 5, 1),
                choice(1280, 720, 60, 1),
                choice(1280, 720, 30, 1),
                choice(1280, 720, 10, 1),
                choice(640, 480, 30, 1),
            ]
        );
    }

    #[test]
    fn unreadable_formats_and_invalid_modes_offer_no_choice() {
        let modes = [
            mode(3840, 2160, 30, 1, H264),
            mode(1280, 720, 30, 1, Other(0x3231_5659)),
            mode(0, 720, 30, 1, Nv12),
            mode(1280, 720, 30, 0, Nv12),
        ];
        assert_eq!(mode_choices(&modes), Vec::new());
        assert_eq!(mode_choices(&[]), Vec::new());
    }

    #[test]
    fn a_wider_mode_of_the_same_area_comes_first() {
        let modes = [mode(1000, 1000, 30, 1, Nv12), mode(2000, 500, 30, 1, Nv12)];
        assert_eq!(
            mode_choices(&modes),
            vec![choice(2000, 500, 30, 1), choice(1000, 1000, 30, 1)]
        );
    }

    #[test]
    fn automatic_is_the_default_request() {
        assert_eq!(request_for(None), ModeRequest::default());
        let resolved = resolve_mode(&webcam(), None).unwrap();
        // The rate is ranked before the format: 1080p30 in Motion JPEG or
        // NV12, not 1080p5 in YUY2; NV12 wins the tie on format.
        assert_eq!(resolved.mode(), mode(1920, 1080, 60, 2, Nv12));
        assert!(resolved.choice_offered);
    }

    #[test]
    fn a_choice_resolves_to_its_best_format() {
        let resolved = resolve_mode(&webcam(), Some(choice(1280, 720, 30, 1))).unwrap();
        assert_eq!(resolved.mode(), mode(1280, 720, 30, 1, Mjpeg));
        assert!(resolved.choice_offered);
        assert!(resolved.negotiated.is_exact());
    }

    #[test]
    fn every_listed_choice_is_offered() {
        let modes = webcam();
        for listed in mode_choices(&modes) {
            let resolved = resolve_mode(&modes, Some(listed)).unwrap();
            assert!(resolved.choice_offered, "{listed:?}");
            assert!(listed.is_met_by(&resolved.mode()), "{listed:?}");
        }
    }

    #[test]
    fn a_choice_no_longer_offered_falls_back_to_the_closest_mode() {
        let modes = [mode(1280, 720, 30, 1, Nv12), mode(640, 480, 30, 1, Nv12)];
        let resolved = resolve_mode(&modes, Some(choice(1920, 1080, 60, 1))).unwrap();
        assert_eq!(resolved.mode(), mode(1280, 720, 30, 1, Nv12));
        assert!(!resolved.choice_offered);
    }

    #[test]
    fn a_device_without_readable_modes_is_refused() {
        assert_eq!(
            resolve_mode(&[], Some(choice(1280, 720, 30, 1))),
            Err(NegotiationError::NoModes)
        );
        assert_eq!(
            resolve_mode(&[mode(1920, 1080, 30, 1, H264)], None),
            Err(NegotiationError::NoReadableFormat)
        );
    }

    #[test]
    fn labels_give_the_size_and_the_rate() {
        assert_eq!(choice(1920, 1080, 30, 1).label(), "1920×1080, 30 fps");
        assert_eq!(
            choice(1920, 1080, 30_000, 1_001).label(),
            "1920×1080, 29.97 fps"
        );
        assert_eq!(choice(640, 480, 15, 2).label(), "640×480, 7.5 fps");
    }

    #[test]
    fn rates_are_compared_as_fractions() {
        let ntsc = choice(1920, 1080, 30_000, 1_001);
        assert!(ntsc.is_met_by(&mode(1920, 1080, 60_000, 2_002, Nv12)));
        assert!(!ntsc.is_met_by(&mode(1920, 1080, 30, 1, Nv12)));
        assert!(!choice(1920, 1080, 30, 0).is_met_by(&mode(1920, 1080, 30, 0, Nv12)));
    }

    #[test]
    fn choices_compare_their_rates_as_fractions() {
        assert!(choice(1280, 720, 60, 2).same_as(choice(1280, 720, 30, 1)));
        assert!(!choice(1280, 720, 30, 1).same_as(choice(1280, 720, 60, 1)));
        assert!(!choice(1280, 720, 30, 1).same_as(choice(1920, 1080, 30, 1)));
    }
}
