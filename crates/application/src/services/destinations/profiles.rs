//! Stream profiles of the destinations (TASK.md 9.4b, ADR-0178).
//!
//! Each destination may keep a [`DestinationProfile`]: the canvas it
//! takes, its codec, video bitrate, frame rate and audio. The service
//! checks a profile against the platform catalog and the canvas set
//! ([`DestinationProfile::resolve`]) and, once the caller has handed it
//! the encoders of this computer ([`DestinationService::set_encoders`]),
//! against what one of them can make ([`check_encoders`]). The profile is
//! saved with its destination by the [`DestinationRepository`] and
//! forgotten with it.
//!
//! [`DestinationRepository`]: crate::ports::destinations::DestinationRepository

use std::fmt;

use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::{self, PlatformId};
use openrecord_domain::stream::profile::{DestinationProfile, ResolvedProfile, StreamCodec};
use openrecord_domain::stream::Destination;
use openrecord_media_core::FrameRate;

use super::{DestinationError, DestinationService, PublishTarget, ResolvedTarget};
use crate::ports::encoding::{BackendDescriptor, VideoCodec};
use crate::ports::streaming::{StreamFailure, StreamLayout};

#[cfg(test)]
mod tests;

/// The encoding port's codec for `codec`.
#[must_use]
pub const fn video_codec(codec: StreamCodec) -> VideoCodec {
    match codec {
        StreamCodec::H264 => VideoCodec::H264,
        StreamCodec::Hevc => VideoCodec::Hevc,
        StreamCodec::Av1 => VideoCodec::Av1,
    }
}

/// The stream codec of `codec`, or `None` for a codec no destination
/// streams (VP8, VP9).
#[must_use]
pub const fn stream_codec(codec: VideoCodec) -> Option<StreamCodec> {
    match codec {
        VideoCodec::H264 => Some(StreamCodec::H264),
        VideoCodec::Hevc => Some(StreamCodec::Hevc),
        VideoCodec::Av1 => Some(StreamCodec::Av1),
        VideoCodec::Vp8 | VideoCodec::Vp9 => None,
    }
}

/// Why no encoder of this computer can make what a profile asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncoderProblem {
    /// No encoder makes the codec; `None` when no encoder makes any codec
    /// a destination streams.
    NoCodec(Option<StreamCodec>),
    /// The encoders of the codec stop below the canvas's size.
    TooLarge {
        /// The codec, `None` for any.
        codec: Option<StreamCodec>,
        /// The canvas's width.
        width: u32,
        /// The canvas's height.
        height: u32,
    },
    /// The encoders of the codec that take the size stop below the frame
    /// rate.
    TooFast {
        /// The codec, `None` for any.
        codec: Option<StreamCodec>,
        /// The frame rate, rounded down to whole frames.
        fps: u32,
    },
}

impl fmt::Display for EncoderProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = |codec: &Option<StreamCodec>| codec.map_or("video", StreamCodec::name);
        match self {
            Self::NoCodec(None) => f.write_str("no encoder on this computer makes streaming video"),
            Self::NoCodec(Some(codec)) => {
                write!(f, "no encoder on this computer makes {codec}; pick another codec")
            }
            Self::TooLarge {
                codec,
                width,
                height,
            } => write!(
                f,
                "no {} encoder on this computer takes {width}x{height}; pick a smaller canvas",
                name(codec)
            ),
            Self::TooFast { codec, fps } => write!(
                f,
                "no {} encoder on this computer takes {fps} frames per second at this size; pick a lower rate",
                name(codec)
            ),
        }
    }
}

/// Whether one of `encoders` can make what `resolved` asks for: its codec
/// (any streamed codec when it takes the program's), at the canvas's size
/// and the frame rate streamed.
///
/// # Errors
///
/// What stops every encoder, codec first, then size, then frame rate.
pub fn check_encoders(
    resolved: &ResolvedProfile,
    encoders: &[BackendDescriptor],
) -> Result<(), EncoderProblem> {
    let codec = resolved.codec;
    let makes = |encoder: &&BackendDescriptor| match codec {
        Some(codec) => encoder.supports_video_codec(video_codec(codec)),
        None => StreamCodec::ALL
            .iter()
            .any(|&codec| encoder.supports_video_codec(video_codec(codec))),
    };
    let size = resolved.canvas_settings.size;
    let candidates: Vec<&BackendDescriptor> = encoders.iter().filter(makes).collect();
    if candidates.is_empty() {
        return Err(EncoderProblem::NoCodec(codec));
    }
    let sized: Vec<&BackendDescriptor> = candidates
        .into_iter()
        .filter(|encoder| size.width <= encoder.max_width && size.height <= encoder.max_height)
        .collect();
    if sized.is_empty() {
        return Err(EncoderProblem::TooLarge {
            codec,
            width: size.width,
            height: size.height,
        });
    }
    let rate = resolved.frame_rate;
    let fast_enough = sized.iter().any(|encoder| {
        let max = FrameRate {
            num: encoder.max_fps_num,
            den: encoder.max_fps_den,
        };
        !max.is_valid() || !rate.exceeds(max)
    });
    if fast_enough {
        Ok(())
    } else {
        Err(EncoderProblem::TooFast {
            codec,
            fps: rate.num.checked_div(rate.den).unwrap_or(0),
        })
    }
}

/// An enabled destination's platform and saved profile, for a stream
/// that is starting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnabledProfile {
    /// The destination.
    pub destination: DestinationId,
    /// Its platform.
    pub platform: PlatformId,
    /// Its profile; every choice automatic when none is saved.
    pub profile: DestinationProfile,
}

/// The saved profiles of the destinations of a stream that is starting,
/// as Go Live applies them on the program pipeline's one video encoder
/// (ADR-0178):
///
/// - a destination whose profile its platform no longer allows fails
///   alone, as one that is not configured ([`Self::check`]);
/// - the stream's bitrate is the lowest of the destinations' bitrates,
///   each the profile's or, when automatic, the platform's documented
///   maximum ([`Self::bitrate_cap`]);
/// - a destination whose profile names a codec other than the one the
///   pipeline encodes fails with [`StreamFailure::UnsupportedCodec`]
///   ([`Self::codec_gate`]).
///
/// A profile's canvas, frame rate and audio are not applied by it: the
/// pipeline encodes one canvas at one rate.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamProfiles {
    profiles: Vec<(DestinationId, DestinationProfile)>,
    /// The platform of each destination of a start, for one whose target
    /// did not resolve.
    platforms: Vec<(DestinationId, PlatformId)>,
}

impl StreamProfiles {
    /// The profiles of a stream's destinations, as
    /// [`DestinationService::enabled_profiles`] reads them.
    #[must_use]
    pub fn new(profiles: Vec<EnabledProfile>) -> Self {
        let mut all = Self::default();
        for enabled in profiles {
            all.profiles.push((enabled.destination, enabled.profile));
            all.platforms.push((enabled.destination, enabled.platform));
        }
        all
    }

    /// The profile of one destination, for a retry.
    #[must_use]
    pub fn one(destination: DestinationId, profile: DestinationProfile) -> Self {
        Self {
            profiles: vec![(destination, profile)],
            platforms: Vec::new(),
        }
    }

    /// The platform of `destination`, when it is one of the start's.
    #[must_use]
    pub fn platform_of(&self, destination: DestinationId) -> Option<&PlatformId> {
        self.platforms
            .iter()
            .find(|(owner, _)| *owner == destination)
            .map(|(_, platform)| platform)
    }

    /// The profile of `destination`, every choice automatic when it has
    /// none here.
    #[must_use]
    pub fn of(&self, destination: DestinationId) -> DestinationProfile {
        self.profiles
            .iter()
            .find(|(owner, _)| *owner == destination)
            .map_or_else(DestinationProfile::default, |(_, profile)| *profile)
    }

    /// `resolved`, where a destination whose profile its platform no
    /// longer allows fails with [`DestinationError::InvalidProfile`].
    #[must_use]
    pub fn check(&self, resolved: Vec<ResolvedTarget>) -> Vec<ResolvedTarget> {
        resolved
            .into_iter()
            .map(|(id, target)| {
                let target = target.and_then(|target| self.check_target(target));
                (id, target)
            })
            .collect()
    }

    /// `target`, or [`DestinationError::InvalidProfile`] when its profile
    /// is one its platform no longer allows.
    ///
    /// # Errors
    ///
    /// [`DestinationError::UnknownPlatform`] or
    /// [`DestinationError::InvalidProfile`].
    pub fn check_target(&self, target: PublishTarget) -> Result<PublishTarget, DestinationError> {
        let info = platform::find(&target.platform)
            .ok_or_else(|| DestinationError::UnknownPlatform(target.platform.clone()))?;
        self.of(target.destination)
            .check_for_platform(info)
            .map_err(DestinationError::InvalidProfile)?;
        Ok(target)
    }

    /// The lowest bitrate of the destinations of `resolved` that resolved:
    /// each its profile's or, when automatic, its platform's documented
    /// maximum. `None` when none names one.
    #[must_use]
    pub fn bitrate_cap(&self, resolved: &[ResolvedTarget]) -> Option<u32> {
        resolved
            .iter()
            .filter_map(|(_, target)| target.as_ref().ok())
            .filter_map(|target| {
                self.of(target.destination)
                    .video_kbps
                    .or_else(|| Some(platform::find(&target.platform)?.limits?.max_video_kbps))
            })
            .min()
    }

    /// Whether `target`'s profile takes the layout's video codec: any
    /// codec when automatic, its own otherwise.
    ///
    /// # Errors
    ///
    /// [`StreamFailure::UnsupportedCodec`] when the profile names another
    /// codec.
    pub fn codec_gate(
        &self,
        target: &PublishTarget,
        layout: &StreamLayout,
    ) -> Result<(), StreamFailure> {
        match self.of(target.destination).codec {
            Some(codec) if video_codec(codec) != layout.video.codec => {
                Err(StreamFailure::UnsupportedCodec)
            }
            _ => Ok(()),
        }
    }
}

/// What [`DestinationService::resolve_profiles`] returns per enabled
/// destination.
pub type ResolvedProfiles = Vec<(DestinationId, Result<ResolvedProfile, DestinationError>)>;

impl DestinationService {
    /// Hand the service the video encoders of this computer. Profiles
    /// saved or resolved from now on are checked against them; until
    /// then, only against the catalog and the canvas set.
    pub fn set_encoders(&self, encoders: Vec<BackendDescriptor>) {
        *self
            .encoders
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(encoders);
    }

    /// The encoders handed over by [`Self::set_encoders`], if any.
    #[must_use]
    pub fn encoders(&self) -> Option<Vec<BackendDescriptor>> {
        self.encoders
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The profile saved with destination `id`, every choice automatic
    /// when none is.
    ///
    /// # Errors
    ///
    /// [`DestinationError::NotFound`] for an unknown destination, or a
    /// storage failure.
    pub fn profile(&self, id: DestinationId) -> Result<DestinationProfile, DestinationError> {
        let _guard = self.lock();
        self.find(id)?;
        self.saved_profile(id)
    }

    fn saved_profile(&self, id: DestinationId) -> Result<DestinationProfile, DestinationError> {
        Ok(self
            .repository
            .profile(id)
            .map_err(DestinationError::Storage)?
            .unwrap_or_default())
    }

    /// What `profile` comes to for destination `id` on `canvases`,
    /// without saving it: see [`DestinationProfile::resolve`] and
    /// [`check_encoders`].
    ///
    /// # Errors
    ///
    /// [`DestinationError::InvalidProfile`] or
    /// [`DestinationError::EncoderRefused`] with the first rule broken,
    /// [`DestinationError::NotFound`], [`DestinationError::UnknownPlatform`]
    /// or a storage failure.
    pub fn check_profile(
        &self,
        id: DestinationId,
        profile: &DestinationProfile,
        canvases: &CanvasSet,
    ) -> Result<ResolvedProfile, DestinationError> {
        let destination = self.find(id)?;
        self.resolve_on(&destination, profile, canvases)
    }

    /// What `profile` comes to for a destination on `platform` that is
    /// not saved yet, as [`Self::check_profile`] says it: check a new
    /// destination's profile with it before adding the destination.
    ///
    /// # Errors
    ///
    /// [`DestinationError::UnknownPlatform`],
    /// [`DestinationError::InvalidProfile`] or
    /// [`DestinationError::EncoderRefused`].
    pub fn check_new_profile(
        &self,
        platform: &PlatformId,
        profile: &DestinationProfile,
        canvases: &CanvasSet,
    ) -> Result<ResolvedProfile, DestinationError> {
        self.resolve_for(platform, profile, canvases)
    }

    /// Check `profile` as [`Self::check_profile`] does and save it with
    /// destination `id`. A profile with every choice automatic is saved
    /// as no profile at all.
    ///
    /// # Errors
    ///
    /// As [`Self::check_profile`]; nothing is saved then.
    pub fn set_profile(
        &self,
        id: DestinationId,
        profile: &DestinationProfile,
        canvases: &CanvasSet,
    ) -> Result<ResolvedProfile, DestinationError> {
        let _guard = self.lock();
        let destination = self.find(id)?;
        let resolved = self.resolve_on(&destination, profile, canvases)?;
        let saved = (*profile != DestinationProfile::default()).then_some(*profile);
        self.repository
            .set_profile(id, saved)
            .map_err(DestinationError::Storage)?;
        Ok(resolved)
    }

    /// What the profile of every enabled destination comes to on
    /// `canvases`, in the user's order. One destination failing does not
    /// stop the others.
    ///
    /// # Errors
    ///
    /// A storage failure reading the list.
    pub fn resolve_profiles(
        &self,
        canvases: &CanvasSet,
    ) -> Result<ResolvedProfiles, DestinationError> {
        let _guard = self.lock();
        Ok(self
            .list()?
            .iter()
            .filter(|destination| destination.enabled)
            .map(|destination| {
                let resolved = self
                    .saved_profile(destination.id)
                    .and_then(|profile| self.resolve_on(destination, &profile, canvases));
                (destination.id, resolved)
            })
            .collect())
    }

    /// The platform and saved profile of every enabled destination, in
    /// the user's order, read under the service lock.
    ///
    /// # Errors
    ///
    /// A storage failure.
    pub fn enabled_profiles(&self) -> Result<Vec<EnabledProfile>, DestinationError> {
        let _guard = self.lock();
        self.list()?
            .into_iter()
            .filter(|destination| destination.enabled)
            .map(|destination| {
                Ok(EnabledProfile {
                    destination: destination.id,
                    profile: self.saved_profile(destination.id)?,
                    platform: destination.platform,
                })
            })
            .collect()
    }

    fn resolve_on(
        &self,
        destination: &Destination,
        profile: &DestinationProfile,
        canvases: &CanvasSet,
    ) -> Result<ResolvedProfile, DestinationError> {
        self.resolve_for(&destination.platform, profile, canvases)
    }

    fn resolve_for(
        &self,
        platform: &PlatformId,
        profile: &DestinationProfile,
        canvases: &CanvasSet,
    ) -> Result<ResolvedProfile, DestinationError> {
        let info = platform::find(platform)
            .ok_or_else(|| DestinationError::UnknownPlatform(platform.clone()))?;
        let resolved = profile
            .resolve(info, canvases)
            .map_err(DestinationError::InvalidProfile)?;
        if let Some(encoders) = self.encoders() {
            check_encoders(&resolved, &encoders).map_err(DestinationError::EncoderRefused)?;
        }
        Ok(resolved)
    }
}
