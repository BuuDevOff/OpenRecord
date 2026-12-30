//! What each destination streams (TASK.md 9.4b, ADR-0178): the canvas it
//! takes, its video codec, bitrate and frame rate, and its audio.
//!
//! A [`DestinationProfile`] is saved with its destination. Every field
//! may be left automatic: the canvas then follows the platform's
//! orientation (the Mobile canvas for a vertical platform, the PC canvas
//! otherwise), the codec is the one the program encodes, the bitrate is
//! the platform's documented maximum and the frame rate the canvas's,
//! lowered to the platform's documented maximum.
//!
//! [`DestinationProfile::resolve`] checks a profile against the platform
//! catalog ([`crate::platform`]) and the canvas set, and says what it
//! comes to. A choice the catalog rules out is refused with a
//! [`ProfileError`]; a choice the catalog only does not document (a
//! vertical canvas on a platform that documents landscape video, a canvas
//! larger than the documented frame) is kept with a [`ProfileNote`]. The
//! encoder's own limits are checked by the application, which knows the
//! encoders of this computer.

use std::fmt;

use openrecord_media_core::FrameRate;
use thiserror::Error;

use crate::canvas::{CanvasMode, CanvasSet, CanvasSettings, ConfiguredCanvas, Size};
use crate::ids::CanvasId;
use crate::platform::{Orientation, PlatformInfo};
use crate::stream::Protocol;

/// Lowest video bitrate a destination may ask for, in kbit/s.
pub const MIN_VIDEO_KBPS: u32 = 250;

/// Highest video bitrate a destination may ask for, in kbit/s; the
/// catalog documents no platform above it.
pub const MAX_VIDEO_KBPS: u32 = 200_000;

/// Highest whole frame rate a destination may ask for.
pub const MAX_STREAM_FPS: u32 = 240;

/// The AAC bitrates a destination's audio may use, in kbit/s.
pub const AUDIO_BITRATES_KBPS: [u32; 7] = [64, 96, 128, 160, 192, 256, 320];

/// The audio bitrate of a new destination, in kbit/s: the rate of a
/// stream-only mix (ADR-0136).
pub const DEFAULT_AUDIO_KBPS: u32 = 160;

/// Which canvas a destination takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CanvasChoice {
    /// The canvas the platform's orientation calls for: see
    /// [`automatic_canvas`].
    #[default]
    Automatic,
    /// This canvas of the set.
    Canvas(CanvasId),
}

/// A video codec a destination may ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StreamCodec {
    /// H.264 / AVC.
    H264,
    /// H.265 / HEVC, over Enhanced RTMP.
    Hevc,
    /// AV1, over Enhanced RTMP.
    Av1,
}

impl StreamCodec {
    /// Every codec, in the order the UI lists them.
    pub const ALL: [Self; 3] = [Self::H264, Self::Hevc, Self::Av1];

    /// The codec's name as the user reads it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::Hevc => "HEVC",
            Self::Av1 => "AV1",
        }
    }
}

impl fmt::Display for StreamCodec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Whether `platform` takes video in `codec`, as the catalog documents it:
/// the platforms that name a codec name H.264 and no platform names
/// another (ADR-0014), so H.264 goes everywhere and another codec only to
/// a custom server, whose owner decides what it takes, and to a plugin,
/// which is told the codec.
#[must_use]
pub fn platform_takes_codec(platform: &PlatformInfo, codec: StreamCodec) -> bool {
    codec == StreamCodec::H264 || platform.is_custom() || platform.is_plugin()
}

/// Whether a stream over `protocol` carries video in `codec`, as the
/// streaming adapters do (ADR-0312): RTMP and RTMPS every one, SRT no AV1,
/// WHIP H.264 only, and a plugin every one.
#[must_use]
pub const fn protocol_carries_codec(protocol: Protocol, codec: StreamCodec) -> bool {
    match protocol {
        Protocol::Rtmp | Protocol::Rtmps | Protocol::Plugin => true,
        Protocol::Srt => !matches!(codec, StreamCodec::Av1),
        Protocol::Whip => matches!(codec, StreamCodec::H264),
    }
}

/// Channels of a destination's audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioChannels {
    /// One channel.
    Mono,
    /// Two channels.
    Stereo,
}

impl AudioChannels {
    /// Both layouts, in the order the UI lists them.
    pub const ALL: [Self; 2] = [Self::Stereo, Self::Mono];

    /// The number of channels.
    #[must_use]
    pub const fn count(self) -> u8 {
        match self {
            Self::Mono => 1,
            Self::Stereo => 2,
        }
    }

    /// The layout's name as the user reads it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Mono => "Mono",
            Self::Stereo => "Stereo",
        }
    }
}

/// The audio a destination streams: AAC at 48 kHz.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AudioProfile {
    /// Bitrate, one of [`AUDIO_BITRATES_KBPS`].
    pub bitrate_kbps: u32,
    /// Channels.
    pub channels: AudioChannels,
}

impl Default for AudioProfile {
    fn default() -> Self {
        Self {
            bitrate_kbps: DEFAULT_AUDIO_KBPS,
            channels: AudioChannels::Stereo,
        }
    }
}

/// What a destination streams. [`Default`] leaves every choice automatic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct DestinationProfile {
    /// The canvas it takes.
    pub canvas: CanvasChoice,
    /// The video codec; `None` takes the one the program encodes.
    pub codec: Option<StreamCodec>,
    /// The video bitrate in kbit/s; `None` takes the platform's
    /// documented maximum, or the program's own rate when the platform
    /// documents none.
    pub video_kbps: Option<u32>,
    /// A whole frame rate; `None` takes the canvas's, lowered to the
    /// platform's documented maximum.
    pub frame_rate: Option<u32>,
    /// The audio.
    pub audio: AudioProfile,
}

/// Why a profile was refused. The messages name no channel, URL or key.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProfileError {
    /// The chosen canvas is not in the set.
    #[error("the chosen canvas no longer exists; pick another one")]
    CanvasMissing(CanvasId),
    /// The chosen canvas is turned off.
    #[error("the canvas {name} is turned off; turn it on in Settings > Video or pick another one")]
    CanvasOff {
        /// The canvas.
        canvas: CanvasId,
        /// Its name.
        name: String,
    },
    /// The platform does not take the codec.
    #[error("{platform} takes H.264 only; {codec} goes to a custom server only")]
    CodecRefused {
        /// The platform's name.
        platform: &'static str,
        /// The refused codec.
        codec: StreamCodec,
    },
    /// The video bitrate is outside what any destination may ask for.
    #[error("the video bitrate must be from {MIN_VIDEO_KBPS} to {MAX_VIDEO_KBPS} kbit/s")]
    VideoBitrateOutOfRange(u32),
    /// The video bitrate is above the platform's documented maximum.
    #[error("{platform} takes at most {max_kbps} kbit/s of video")]
    VideoBitrateAbovePlatform {
        /// The platform's name.
        platform: &'static str,
        /// The asked bitrate.
        kbps: u32,
        /// The documented maximum.
        max_kbps: u32,
    },
    /// The frame rate is zero or above [`MAX_STREAM_FPS`].
    #[error("the frame rate must be from 1 to {MAX_STREAM_FPS} frames per second")]
    FrameRateOutOfRange(u32),
    /// The frame rate is above the platform's documented maximum.
    #[error("{platform} takes at most {max_fps} frames per second")]
    FrameRateAbovePlatform {
        /// The platform's name.
        platform: &'static str,
        /// The asked rate.
        fps: u32,
        /// The documented maximum.
        max_fps: u32,
    },
    /// The frame rate is above the canvas's: the stream cannot have
    /// frames the canvas never draws.
    #[error(
        "the canvas {name} draws {canvas_fps} frames per second; pick that rate or a lower one"
    )]
    FrameRateAboveCanvas {
        /// The canvas's name.
        name: String,
        /// The asked rate.
        fps: u32,
        /// The canvas's rate, rounded down to whole frames.
        canvas_fps: u32,
    },
    /// The audio bitrate is not one of [`AUDIO_BITRATES_KBPS`].
    #[error("the audio bitrate must be one of 64, 96, 128, 160, 192, 256 or 320 kbit/s")]
    AudioBitrateRefused(u32),
}

/// Something the catalog does not document about a profile, which does
/// not stop it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileNote {
    /// A vertical canvas to a platform that documents landscape video
    /// only.
    VerticalNotDocumented {
        /// The platform's name.
        platform: &'static str,
    },
    /// The canvas is larger than the frame the platform documents.
    LargerThanDocumented {
        /// The platform's name.
        platform: &'static str,
        /// The documented frame, as the catalog prints it.
        documented: Size,
        /// The canvas's size.
        canvas: Size,
    },
    /// The canvas's frame rate is above the platform's documented maximum,
    /// so the automatic rate is lowered to it.
    FrameRateLowered {
        /// The platform's name.
        platform: &'static str,
        /// The rate streamed.
        fps: u32,
    },
}

impl fmt::Display for ProfileNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::VerticalNotDocumented { platform } => {
                write!(f, "{platform} documents landscape video only")
            }
            Self::LargerThanDocumented {
                platform,
                documented,
                canvas,
            } => write!(
                f,
                "{platform} documents up to {}x{}; this canvas is {}x{}",
                documented.width, documented.height, canvas.width, canvas.height
            ),
            Self::FrameRateLowered { platform, fps } => {
                write!(
                    f,
                    "{platform} takes at most {fps} frames per second, so {fps} are streamed"
                )
            }
        }
    }
}

/// What a profile comes to on one platform and canvas set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedProfile {
    /// The canvas streamed.
    pub canvas: CanvasId,
    /// Its settings.
    pub canvas_settings: CanvasSettings,
    /// The codec asked for; `None` takes the program's.
    pub codec: Option<StreamCodec>,
    /// The video bitrate in kbit/s; `None` when neither the profile nor
    /// the platform names one.
    pub video_kbps: Option<u32>,
    /// The frame rate streamed.
    pub frame_rate: FrameRate,
    /// The audio.
    pub audio: AudioProfile,
    /// What the catalog does not document about it.
    pub notes: Vec<ProfileNote>,
}

/// Whether `platform` is vertical first: it documents portrait video
/// only, or both orientations with a portrait frame as its limit
/// (Instagram's 720x1280).
#[must_use]
pub fn is_vertical_platform(platform: &PlatformInfo) -> bool {
    match platform.orientation {
        Orientation::Portrait => true,
        Orientation::Landscape => false,
        Orientation::Both => platform
            .limits
            .is_some_and(|limits| limits.max_height > limits.max_width),
    }
}

/// The canvas a destination of `platform` takes when its choice is
/// [`CanvasChoice::Automatic`]: for a vertical platform
/// ([`is_vertical_platform`]) the first enabled Mobile canvas, otherwise
/// the first enabled PC canvas; failing that, the first enabled canvas.
/// A set always has one enabled canvas.
#[must_use]
pub fn automatic_canvas(platform: &PlatformInfo, canvases: &CanvasSet) -> CanvasId {
    let wanted = if is_vertical_platform(platform) {
        CanvasMode::Mobile
    } else {
        CanvasMode::Pc
    };
    canvases
        .enabled()
        .find(|canvas| canvas.settings().mode == wanted)
        .or_else(|| canvases.enabled().next())
        .or_else(|| canvases.canvases().first())
        .map_or(CanvasId::from_raw(1), ConfiguredCanvas::id)
}

/// Whole frames per second of `rate`, rounded down.
fn whole_fps(rate: FrameRate) -> u32 {
    rate.num.checked_div(rate.den).unwrap_or(0)
}

impl DestinationProfile {
    /// Check the rules of the profile that need no canvas set, against
    /// `platform`, in order:
    ///
    /// - a codec must be one the platform takes ([`platform_takes_codec`]);
    /// - a video bitrate must be from [`MIN_VIDEO_KBPS`] to
    ///   [`MAX_VIDEO_KBPS`] and at most the platform's documented maximum;
    /// - a frame rate must be from 1 to [`MAX_STREAM_FPS`] and at most the
    ///   platform's documented maximum;
    /// - the audio bitrate must be one of [`AUDIO_BITRATES_KBPS`].
    ///
    /// # Errors
    ///
    /// The first rule broken, as a [`ProfileError`].
    pub fn check_for_platform(&self, platform: &PlatformInfo) -> Result<(), ProfileError> {
        if let Some(codec) = self.codec {
            if !platform_takes_codec(platform, codec) {
                return Err(ProfileError::CodecRefused {
                    platform: platform.name,
                    codec,
                });
            }
        }
        if let Some(kbps) = self.video_kbps {
            check_video_kbps(platform, kbps)?;
        }
        if let Some(fps) = self.frame_rate {
            if fps == 0 || fps > MAX_STREAM_FPS {
                return Err(ProfileError::FrameRateOutOfRange(fps));
            }
            if let Some(limits) = platform.limits.filter(|limits| fps > limits.max_fps) {
                return Err(ProfileError::FrameRateAbovePlatform {
                    platform: platform.name,
                    fps,
                    max_fps: limits.max_fps,
                });
            }
        }
        if !AUDIO_BITRATES_KBPS.contains(&self.audio.bitrate_kbps) {
            return Err(ProfileError::AudioBitrateRefused(self.audio.bitrate_kbps));
        }
        Ok(())
    }

    /// Check the profile against `platform` and `canvases`, and say what
    /// it comes to: the chosen canvas must be in the set and turned on,
    /// the rules of [`Self::check_for_platform`] must hold, and a frame
    /// rate must be at most the canvas's.
    ///
    /// # Errors
    ///
    /// The first rule broken, as a [`ProfileError`].
    pub fn resolve(
        &self,
        platform: &PlatformInfo,
        canvases: &CanvasSet,
    ) -> Result<ResolvedProfile, ProfileError> {
        let canvas_id = match self.canvas {
            CanvasChoice::Automatic => automatic_canvas(platform, canvases),
            CanvasChoice::Canvas(id) => id,
        };
        let canvas = canvases
            .get(canvas_id)
            .ok_or(ProfileError::CanvasMissing(canvas_id))?;
        if !canvas.enabled() {
            return Err(ProfileError::CanvasOff {
                canvas: canvas_id,
                name: canvas.name().to_owned(),
            });
        }
        let settings = canvas.settings();
        self.check_for_platform(platform)?;
        let limits = platform.limits;
        let mut notes = Vec::new();
        let frame_rate = self.frame_rate_on(platform, canvas, &mut notes)?;
        note_frame(platform, settings.size, &mut notes);
        Ok(ResolvedProfile {
            canvas: canvas_id,
            canvas_settings: settings,
            codec: self.codec,
            video_kbps: self
                .video_kbps
                .or_else(|| limits.map(|limits| limits.max_video_kbps)),
            frame_rate,
            audio: self.audio,
            notes,
        })
    }

    /// The frame rate streamed from `canvas` to `platform`, once
    /// [`Self::check_for_platform`] passed.
    fn frame_rate_on(
        &self,
        platform: &PlatformInfo,
        canvas: &ConfiguredCanvas,
        notes: &mut Vec<ProfileNote>,
    ) -> Result<FrameRate, ProfileError> {
        let canvas_rate = canvas.settings().frame_rate;
        let max_fps = platform.limits.map(|limits| limits.max_fps);
        let Some(fps) = self.frame_rate else {
            return Ok(
                match max_fps.filter(|&max| canvas_rate.exceeds(FrameRate { num: max, den: 1 })) {
                    Some(max) => {
                        notes.push(ProfileNote::FrameRateLowered {
                            platform: platform.name,
                            fps: max,
                        });
                        FrameRate { num: max, den: 1 }
                    }
                    None => canvas_rate,
                },
            );
        };
        let canvas_fps = whole_fps(canvas_rate);
        if fps > canvas_fps {
            return Err(ProfileError::FrameRateAboveCanvas {
                name: canvas.name().to_owned(),
                fps,
                canvas_fps,
            });
        }
        Ok(FrameRate { num: fps, den: 1 })
    }
}

/// Check a video bitrate against the bounds and `platform`'s maximum.
fn check_video_kbps(platform: &PlatformInfo, kbps: u32) -> Result<(), ProfileError> {
    if !(MIN_VIDEO_KBPS..=MAX_VIDEO_KBPS).contains(&kbps) {
        return Err(ProfileError::VideoBitrateOutOfRange(kbps));
    }
    match platform.limits {
        Some(limits) if kbps > limits.max_video_kbps => {
            Err(ProfileError::VideoBitrateAbovePlatform {
                platform: platform.name,
                kbps,
                max_kbps: limits.max_video_kbps,
            })
        }
        _ => Ok(()),
    }
}

/// Note what `platform` does not document about a canvas of `size`: a
/// vertical frame on a landscape platform, a frame larger than the
/// documented one turned either way.
fn note_frame(platform: &PlatformInfo, size: Size, notes: &mut Vec<ProfileNote>) {
    if platform.orientation == Orientation::Landscape && size.height > size.width {
        notes.push(ProfileNote::VerticalNotDocumented {
            platform: platform.name,
        });
    }
    if let Some(limits) = platform.limits {
        let documented = Size::new(limits.max_width, limits.max_height);
        let long = |s: Size| s.width.max(s.height);
        let short = |s: Size| s.width.min(s.height);
        if long(size) > long(documented) || short(size) > short(documented) {
            notes.push(ProfileNote::LargerThanDocumented {
                platform: platform.name,
                documented,
                canvas: size,
            });
        }
    }
}

#[cfg(test)]
mod tests;
