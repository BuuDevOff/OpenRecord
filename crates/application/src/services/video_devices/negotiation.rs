//! Choosing a video device mode for a request (ADR-0108).
//!
//! The rules, in order:
//!
//! 1. Modes with a zero size or an invalid frame rate are ignored.
//! 2. An exact format, then an exact size, then an exact frame rate filter
//!    the modes; the first filter that leaves nothing is the refusal.
//!    Without an exact format, formats with no
//!    [`preference_rank`](DevicePixelFormat::preference_rank) (H.264 from
//!    the device, unknown formats) are left out unless preferred by name.
//! 3. The modes left are ranked by size and frame rate, in the order the
//!    [`NegotiationPriority`] gives, then by format. Ties keep the
//!    device's order.
//!
//! A near size prefers modes that cover it (both sides at least as large),
//! then the same aspect ratio, then the smallest such mode; when no mode
//! covers it, the largest mode below. A near frame rate prefers rates that
//! reach it (0.2 % below still counts, so 29.97 reaches 30), the closest
//! first; when none does, the highest below.

use openrecord_media_core::FrameRate;
use thiserror::Error;

use crate::ports::video_devices::{DevicePixelFormat, VideoDeviceMode};

/// The size a caller asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SizeRequest {
    /// The largest size the device offers.
    Largest,
    /// The size closest to this one, preferring larger.
    Near {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },
    /// Exactly this size, or a refusal.
    Exact {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },
}

/// The frame rate a caller asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateRequest {
    /// The highest frame rate the device offers.
    Highest,
    /// The frame rate closest to this one, preferring rates that reach it.
    Near(FrameRate),
    /// Exactly this frame rate (as a fraction), or a refusal.
    Exact(FrameRate),
}

/// The pixel format a caller asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormatRequest {
    /// The best ranked format among the modes that fit.
    Best,
    /// This format when it ties with others on size and frame rate.
    Prefer(DevicePixelFormat),
    /// Only this format, or a refusal.
    Exact(DevicePixelFormat),
}

/// Which of size and frame rate wins when they pull apart (1080p at 30
/// against 720p at 60, say).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum NegotiationPriority {
    /// The size is chosen first, then the frame rate at that size.
    #[default]
    Size,
    /// The frame rate is chosen first, then the size at that rate.
    FrameRate,
}

/// What a caller wants from a video device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ModeRequest {
    /// Size.
    pub size: SizeRequest,
    /// Frame rate.
    pub frame_rate: RateRequest,
    /// Pixel format.
    pub format: FormatRequest,
    /// Which of size and frame rate wins.
    pub priority: NegotiationPriority,
}

impl Default for ModeRequest {
    /// Near 1920×1080 at near 30 frames per second, best format, size
    /// first.
    fn default() -> Self {
        Self {
            size: SizeRequest::Near {
                width: 1920,
                height: 1080,
            },
            frame_rate: RateRequest::Near(FrameRate::FPS_30),
            format: FormatRequest::Best,
            priority: NegotiationPriority::Size,
        }
    }
}

/// The mode chosen for a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NegotiatedMode {
    /// The mode.
    pub mode: VideoDeviceMode,
    /// Its position in the list it was chosen from.
    pub index: usize,
    /// Whether the size is the one asked for (always true for
    /// [`SizeRequest::Largest`]).
    pub size_matched: bool,
    /// Whether the frame rate is the one asked for, as a fraction (always
    /// true for [`RateRequest::Highest`]).
    pub rate_matched: bool,
    /// Whether the format is the one asked for (always true for
    /// [`FormatRequest::Best`]).
    pub format_matched: bool,
}

impl NegotiatedMode {
    /// Whether the mode is exactly what was asked for.
    #[must_use]
    pub const fn is_exact(&self) -> bool {
        self.size_matched && self.rate_matched && self.format_matched
    }
}

/// Why no mode fits a request. The messages are written for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum NegotiationError {
    /// The request asks for a width or height of zero.
    #[error("The requested size is empty.")]
    ZeroSize,
    /// The request asks for a frame rate with a zero term.
    #[error("The requested frame rate is not valid.")]
    InvalidFrameRate,
    /// The device lists no usable mode.
    #[error("The device lists no video modes.")]
    NoModes,
    /// The device offers only formats Open Record does not read.
    #[error("The device only offers formats Open Record cannot read.")]
    NoReadableFormat,
    /// The exact format asked for is not offered.
    #[error("The device does not offer the {0} format.")]
    FormatNotOffered(DevicePixelFormat),
    /// The exact size asked for is not offered in the formats left.
    #[error("The device does not offer {width}×{height}.")]
    SizeNotOffered {
        /// Width asked for.
        width: u32,
        /// Height asked for.
        height: u32,
    },
    /// The exact frame rate asked for is not offered by the modes left.
    #[error(
        "The device offers no mode at {} frames per second that fits the request.",
        rate_text(*.0)
    )]
    FrameRateNotOffered(FrameRate),
}

/// A frame rate as people write it: "30", "29.97".
pub(super) fn rate_text(rate: FrameRate) -> String {
    if rate.den == 1 {
        return rate.num.to_string();
    }
    let value = f64::from(rate.num) / f64::from(rate.den.max(1));
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Pick the mode of `modes` that best fits `request`.
///
/// # Errors
///
/// A [`NegotiationError`] naming the first thing that cannot be met: an
/// invalid request, no usable mode, no readable format, or the exact
/// format, size or frame rate asked for.
pub fn negotiate_mode(
    modes: &[VideoDeviceMode],
    request: &ModeRequest,
) -> Result<NegotiatedMode, NegotiationError> {
    check_request(request)?;
    let mut candidates: Vec<(usize, &VideoDeviceMode)> = modes
        .iter()
        .enumerate()
        .filter(|(_, mode)| mode.is_valid())
        .collect();
    if candidates.is_empty() {
        return Err(NegotiationError::NoModes);
    }

    match request.format {
        FormatRequest::Exact(format) => {
            candidates.retain(|(_, mode)| mode.format == format);
            if candidates.is_empty() {
                return Err(NegotiationError::FormatNotOffered(format));
            }
        }
        FormatRequest::Best | FormatRequest::Prefer(_) => {
            let preferred = match request.format {
                FormatRequest::Prefer(format) => Some(format),
                _ => None,
            };
            candidates.retain(|(_, mode)| {
                mode.format.preference_rank().is_some() || Some(mode.format) == preferred
            });
            if candidates.is_empty() {
                return Err(NegotiationError::NoReadableFormat);
            }
        }
    }

    if let SizeRequest::Exact { width, height } = request.size {
        candidates.retain(|(_, mode)| mode.width == width && mode.height == height);
        if candidates.is_empty() {
            return Err(NegotiationError::SizeNotOffered { width, height });
        }
    }

    if let RateRequest::Exact(rate) = request.frame_rate {
        candidates.retain(|(_, mode)| same_rate(mode.frame_rate, rate));
        if candidates.is_empty() {
            return Err(NegotiationError::FrameRateNotOffered(rate));
        }
    }

    let mut best: Option<((usize, &VideoDeviceMode), [i64; 7])> = None;
    for candidate in candidates {
        let key = rank(candidate.1, request);
        if best.as_ref().is_none_or(|(_, best_key)| key > *best_key) {
            best = Some((candidate, key));
        }
    }
    let ((index, mode), _) = best.ok_or(NegotiationError::NoModes)?;
    Ok(NegotiatedMode {
        mode: *mode,
        index,
        size_matched: match request.size {
            SizeRequest::Largest => true,
            SizeRequest::Near { width, height } | SizeRequest::Exact { width, height } => {
                mode.width == width && mode.height == height
            }
        },
        rate_matched: match request.frame_rate {
            RateRequest::Highest => true,
            RateRequest::Near(rate) | RateRequest::Exact(rate) => same_rate(mode.frame_rate, rate),
        },
        format_matched: match request.format {
            FormatRequest::Best => true,
            FormatRequest::Prefer(format) | FormatRequest::Exact(format) => mode.format == format,
        },
    })
}

fn check_request(request: &ModeRequest) -> Result<(), NegotiationError> {
    match request.size {
        SizeRequest::Near { width, height } | SizeRequest::Exact { width, height }
            if width == 0 || height == 0 =>
        {
            return Err(NegotiationError::ZeroSize);
        }
        _ => {}
    }
    match request.frame_rate {
        RateRequest::Near(rate) | RateRequest::Exact(rate) if !rate.is_valid() => {
            Err(NegotiationError::InvalidFrameRate)
        }
        _ => Ok(()),
    }
}

/// Whether two valid rates are the same fraction.
fn same_rate(a: FrameRate, b: FrameRate) -> bool {
    u64::from(a.num) * u64::from(b.den) == u64::from(b.num) * u64::from(a.den)
}

/// A valid rate in micro-hertz, enough to order camera rates.
fn micro_hz(rate: FrameRate) -> i64 {
    let value = u64::from(rate.num) * 1_000_000 / u64::from(rate.den.max(1));
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// Ordering key of a mode, greater is better.
fn rank(mode: &VideoDeviceMode, request: &ModeRequest) -> [i64; 7] {
    let [s0, s1, s2] = size_key(mode, request.size);
    let [r0, r1] = rate_key(mode, request.frame_rate);
    let [f0, f1] = format_key(mode, request.format);
    match request.priority {
        NegotiationPriority::Size => [s0, s1, s2, r0, r1, f0, f1],
        NegotiationPriority::FrameRate => [r0, r1, s0, s1, s2, f0, f1],
    }
}

fn size_key(mode: &VideoDeviceMode, size: SizeRequest) -> [i64; 3] {
    let area = i64::from(mode.width) * i64::from(mode.height);
    match size {
        SizeRequest::Largest => [0, 0, area],
        SizeRequest::Near { width, height } | SizeRequest::Exact { width, height } => {
            let covers = mode.width >= width && mode.height >= height;
            let closeness = if covers { -area } else { area };
            [
                i64::from(covers),
                i64::from(same_aspect(mode, width, height)),
                closeness,
            ]
        }
    }
}

/// Whether the mode's aspect ratio is within 1 % of `width:height`.
fn same_aspect(mode: &VideoDeviceMode, width: u32, height: u32) -> bool {
    let a = u64::from(mode.width) * u64::from(height);
    let b = u64::from(width) * u64::from(mode.height);
    a.abs_diff(b) * 100 <= a.max(b)
}

fn rate_key(mode: &VideoDeviceMode, rate: RateRequest) -> [i64; 2] {
    let offered = micro_hz(mode.frame_rate);
    match rate {
        RateRequest::Highest => [0, offered],
        RateRequest::Near(wanted) | RateRequest::Exact(wanted) => {
            let wanted = micro_hz(wanted);
            // 0.2 % below still reaches: 29.97 reaches 30.
            let reaches = offered.saturating_mul(1000) >= wanted.saturating_mul(998);
            if reaches {
                [1, -(offered - wanted).abs()]
            } else {
                [0, offered]
            }
        }
    }
}

fn format_key(mode: &VideoDeviceMode, format: FormatRequest) -> [i64; 2] {
    let rank = -i64::from(mode.format.preference_rank().unwrap_or(u8::MAX));
    match format {
        FormatRequest::Best | FormatRequest::Exact(_) => [0, rank],
        FormatRequest::Prefer(preferred) => [i64::from(mode.format == preferred), rank],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use DevicePixelFormat::{Mjpeg, Nv12, Other, Yuy2, H264};

    const NTSC_30: FrameRate = FrameRate {
        num: 30_000,
        den: 1_001,
    };

    fn mode(width: u32, height: u32, fps: u32, format: DevicePixelFormat) -> VideoDeviceMode {
        VideoDeviceMode {
            width,
            height,
            frame_rate: FrameRate { num: fps, den: 1 },
            format,
        }
    }

    /// The default request, to change one field of.
    fn default_request() -> ModeRequest {
        ModeRequest::default()
    }

    /// A typical USB webcam: raw modes are slow at large sizes, Motion
    /// JPEG is fast everywhere.
    fn webcam() -> Vec<VideoDeviceMode> {
        vec![
            mode(640, 480, 30, Yuy2),
            mode(1280, 720, 10, Yuy2),
            mode(1920, 1080, 5, Yuy2),
            mode(640, 480, 30, Mjpeg),
            mode(1280, 720, 30, Mjpeg),
            mode(1920, 1080, 30, Mjpeg),
        ]
    }

    fn near(width: u32, height: u32, fps: u32) -> ModeRequest {
        ModeRequest {
            size: SizeRequest::Near { width, height },
            frame_rate: RateRequest::Near(FrameRate { num: fps, den: 1 }),
            format: FormatRequest::Best,
            priority: NegotiationPriority::Size,
        }
    }

    #[test]
    fn the_default_request_takes_1080p30_from_a_webcam() {
        let chosen = negotiate_mode(&webcam(), &ModeRequest::default()).unwrap();
        assert_eq!(chosen.mode, mode(1920, 1080, 30, Mjpeg));
        assert_eq!(chosen.index, 5);
        assert!(chosen.is_exact());
    }

    #[test]
    fn a_raw_format_wins_a_tie_with_motion_jpeg() {
        let chosen = negotiate_mode(&webcam(), &near(640, 480, 30)).unwrap();
        assert_eq!(chosen.mode, mode(640, 480, 30, Yuy2));
    }

    #[test]
    fn a_preferred_format_wins_a_tie_only() {
        let mut request = near(640, 480, 30);
        request.format = FormatRequest::Prefer(Mjpeg);
        assert_eq!(
            negotiate_mode(&webcam(), &request).unwrap().mode,
            mode(640, 480, 30, Mjpeg)
        );
        // At 1080p only Motion JPEG reaches 30, so preferring YUY2 does
        // not drop the frame rate to 5.
        let mut request = near(1920, 1080, 30);
        request.format = FormatRequest::Prefer(Yuy2);
        let chosen = negotiate_mode(&webcam(), &request).unwrap();
        assert_eq!(chosen.mode, mode(1920, 1080, 30, Mjpeg));
        assert!(!chosen.format_matched);
    }

    #[test]
    fn an_exact_format_filters_before_ranking() {
        let mut request = near(1920, 1080, 30);
        request.format = FormatRequest::Exact(Yuy2);
        let chosen = negotiate_mode(&webcam(), &request).unwrap();
        assert_eq!(chosen.mode, mode(1920, 1080, 5, Yuy2));
        assert!(chosen.size_matched && chosen.format_matched);
        assert!(!chosen.rate_matched);
        assert!(!chosen.is_exact());
    }

    #[test]
    fn an_exact_format_that_is_missing_is_refused() {
        let mut request = default_request();
        request.format = FormatRequest::Exact(Nv12);
        assert_eq!(
            negotiate_mode(&webcam(), &request),
            Err(NegotiationError::FormatNotOffered(Nv12))
        );
    }

    #[test]
    fn a_size_between_modes_takes_the_smallest_that_covers_it() {
        let chosen = negotiate_mode(&webcam(), &near(1000, 600, 30)).unwrap();
        assert_eq!(chosen.mode, mode(1280, 720, 30, Mjpeg));
        assert!(!chosen.size_matched);
    }

    #[test]
    fn a_size_above_every_mode_takes_the_largest() {
        let chosen = negotiate_mode(&webcam(), &near(3840, 2160, 30)).unwrap();
        assert_eq!(chosen.mode, mode(1920, 1080, 30, Mjpeg));
    }

    #[test]
    fn the_same_aspect_ratio_wins_among_covering_sizes() {
        let modes = [mode(1440, 1080, 30, Nv12), mode(1920, 1080, 30, Nv12)];
        let chosen = negotiate_mode(&modes, &near(1280, 720, 30)).unwrap();
        assert_eq!(chosen.mode, mode(1920, 1080, 30, Nv12));
    }

    #[test]
    fn size_priority_keeps_the_size_and_rate_priority_keeps_the_rate() {
        let modes = [mode(1920, 1080, 30, Nv12), mode(1280, 720, 60, Nv12)];
        let mut request = near(1920, 1080, 60);
        assert_eq!(
            negotiate_mode(&modes, &request).unwrap().mode,
            mode(1920, 1080, 30, Nv12)
        );
        request.priority = NegotiationPriority::FrameRate;
        assert_eq!(
            negotiate_mode(&modes, &request).unwrap().mode,
            mode(1280, 720, 60, Nv12)
        );
    }

    #[test]
    fn a_near_rate_takes_the_closest_that_reaches_it() {
        let modes = [
            mode(1280, 720, 60, Nv12),
            mode(1280, 720, 30, Nv12),
            mode(1280, 720, 15, Nv12),
        ];
        let chosen = negotiate_mode(&modes, &near(1280, 720, 25)).unwrap();
        assert_eq!(chosen.mode.frame_rate, FrameRate::FPS_30);
        assert!(!chosen.rate_matched);
        // Above every rate: the highest.
        let chosen = negotiate_mode(&modes, &near(1280, 720, 120)).unwrap();
        assert_eq!(chosen.mode.frame_rate, FrameRate::FPS_60);
    }

    #[test]
    fn ntsc_29_97_reaches_30_but_30_is_closer() {
        let ntsc = VideoDeviceMode {
            frame_rate: NTSC_30,
            ..mode(1920, 1080, 0, Nv12)
        };
        let modes = [ntsc, mode(1920, 1080, 15, Nv12)];
        let chosen = negotiate_mode(&modes, &near(1920, 1080, 30)).unwrap();
        assert_eq!(chosen.mode.frame_rate, NTSC_30);
        assert!(!chosen.rate_matched);

        let modes = [ntsc, mode(1920, 1080, 30, Nv12), mode(1920, 1080, 60, Nv12)];
        let chosen = negotiate_mode(&modes, &near(1920, 1080, 30)).unwrap();
        assert_eq!(chosen.mode.frame_rate, FrameRate::FPS_30);
        assert!(chosen.rate_matched);
    }

    #[test]
    fn an_exact_rate_is_compared_as_a_fraction() {
        let modes = [mode(1920, 1080, 30, Nv12)];
        let mut request = default_request();
        request.frame_rate = RateRequest::Exact(NTSC_30);
        assert_eq!(
            negotiate_mode(&modes, &request),
            Err(NegotiationError::FrameRateNotOffered(NTSC_30))
        );
        request.frame_rate = RateRequest::Exact(FrameRate { num: 60, den: 2 });
        assert!(negotiate_mode(&modes, &request).unwrap().rate_matched);
    }

    #[test]
    fn an_exact_size_that_is_missing_is_refused() {
        let mut request = default_request();
        request.size = SizeRequest::Exact {
            width: 2560,
            height: 1440,
        };
        let error = negotiate_mode(&webcam(), &request).unwrap_err();
        assert_eq!(
            error,
            NegotiationError::SizeNotOffered {
                width: 2560,
                height: 1440
            }
        );
        assert_eq!(error.to_string(), "The device does not offer 2560×1440.");
    }

    #[test]
    fn largest_and_highest_take_the_top_mode() {
        let request = ModeRequest {
            size: SizeRequest::Largest,
            frame_rate: RateRequest::Highest,
            format: FormatRequest::Best,
            priority: NegotiationPriority::Size,
        };
        let modes = [
            mode(3840, 2160, 15, Nv12),
            mode(3840, 2160, 30, Mjpeg),
            mode(1920, 1080, 60, Nv12),
        ];
        let chosen = negotiate_mode(&modes, &request).unwrap();
        assert_eq!(chosen.mode, mode(3840, 2160, 30, Mjpeg));
        assert!(chosen.is_exact());
    }

    #[test]
    fn device_h264_and_unknown_formats_are_only_taken_by_name() {
        let modes = [mode(1920, 1080, 30, H264), mode(1920, 1080, 30, Other(42))];
        assert_eq!(
            negotiate_mode(&modes, &ModeRequest::default()),
            Err(NegotiationError::NoReadableFormat)
        );
        let mut request = default_request();
        request.format = FormatRequest::Prefer(H264);
        assert_eq!(negotiate_mode(&modes, &request).unwrap().index, 0);
        request.format = FormatRequest::Exact(Other(42));
        assert_eq!(negotiate_mode(&modes, &request).unwrap().index, 1);
    }

    #[test]
    fn empty_and_invalid_mode_lists_are_refused() {
        assert_eq!(
            negotiate_mode(&[], &ModeRequest::default()),
            Err(NegotiationError::NoModes)
        );
        let broken = [mode(0, 1080, 30, Nv12), mode(1920, 1080, 0, Nv12)];
        assert_eq!(
            negotiate_mode(&broken, &ModeRequest::default()),
            Err(NegotiationError::NoModes)
        );
    }

    #[test]
    fn invalid_requests_are_refused_before_looking_at_modes() {
        let mut request = default_request();
        request.size = SizeRequest::Near {
            width: 0,
            height: 720,
        };
        assert_eq!(
            negotiate_mode(&webcam(), &request),
            Err(NegotiationError::ZeroSize)
        );
        let mut request = default_request();
        request.frame_rate = RateRequest::Near(FrameRate { num: 30, den: 0 });
        assert_eq!(
            negotiate_mode(&[], &request),
            Err(NegotiationError::InvalidFrameRate)
        );
    }

    #[test]
    fn ties_keep_the_device_order() {
        let modes = [mode(1280, 720, 30, Nv12), mode(1280, 720, 30, Nv12)];
        assert_eq!(
            negotiate_mode(&modes, &near(1280, 720, 30)).unwrap().index,
            0
        );
    }

    #[test]
    fn refusals_read_as_sentences() {
        assert_eq!(
            NegotiationError::FrameRateNotOffered(NTSC_30).to_string(),
            "The device offers no mode at 29.97 frames per second that fits the request."
        );
        assert_eq!(
            NegotiationError::FormatNotOffered(Nv12).to_string(),
            "The device does not offer the NV12 format."
        );
        assert_eq!(rate_text(FrameRate { num: 25, den: 2 }), "12.5");
    }
}
