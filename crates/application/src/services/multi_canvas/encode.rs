//! Which encode of its canvas each destination streams (TASK.md 9.4b,
//! ADR-0321).
//!
//! Every canvas has one encoder, shared by the destinations whose profile
//! leaves its choices automatic and, with NVENC, by the recording. A
//! destination whose profile asks for something that encoder does not
//! make gets a pipeline of the same canvas with an encoder of its own
//! ([`StreamEncode`]): another codec, a lower frame rate, another audio
//! bitrate or channels, or a video bitrate the shared encoder does not
//! run at. Destinations asking for the same share that pipeline.

use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::ids::CanvasId;
use openrecord_domain::platform::{self, PlatformId};
use openrecord_domain::stream::profile::{AudioProfile, DestinationProfile};
use openrecord_media_core::FrameRate;

use crate::ports::encoding::VideoCodec;
use crate::services::destinations::video_codec;

/// What an encode of its own differs by from the canvas's shared one.
/// [`Default`] differs by nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct StreamEncode {
    /// Another codec than the canvas encoder's.
    pub codec: Option<VideoCodec>,
    /// The video bitrate chosen, in kbit/s; `None`: as the shared encoder
    /// would choose it.
    pub video_kbps: Option<u32>,
    /// A lower frame rate than the canvas's.
    pub frame_rate: Option<FrameRate>,
    /// Another bitrate or channel layout than the default's; `None` keeps
    /// what the routing gives each mix.
    pub audio: Option<AudioProfile>,
}

impl StreamEncode {
    /// Whether nothing is asked for.
    #[must_use]
    pub fn is_shared(&self) -> bool {
        *self == Self::default()
    }

    /// The bitrate, when it alone is asked for.
    fn only_bitrate(&self) -> Option<u32> {
        let alone = Self {
            video_kbps: self.video_kbps,
            ..Self::default()
        };
        self.video_kbps.filter(|_| *self == alone)
    }

    /// What `profile` asks for on `canvas` of `set`, whose encoder makes
    /// the first of `codecs` and an encode of its own any of them. A codec
    /// no encoder here makes is not asked for: the destination then fails
    /// alone on the shared encoder, whose codec it refuses. A rate the
    /// platform documents as too fast is lowered to its maximum.
    #[must_use]
    pub fn asked(
        profile: &DestinationProfile,
        platform: Option<&PlatformId>,
        set: &CanvasSet,
        canvas: CanvasId,
        codecs: &[VideoCodec],
    ) -> Self {
        let codec = profile
            .codec
            .map(video_codec)
            .filter(|codec| codecs.first() != Some(codec) && codecs.contains(codec));
        let fps = profile.frame_rate.or_else(|| {
            let platform = platform.and_then(platform::find)?;
            platform.limits.map(|limits| limits.max_fps)
        });
        let canvas_rate = set.get(canvas).map(|canvas| canvas.settings().frame_rate);
        let frame_rate = fps
            .map(|num| FrameRate { num, den: 1 })
            .filter(|rate| rate.is_valid())
            .filter(|rate| canvas_rate.is_some_and(|canvas| canvas.exceeds(*rate)));
        Self {
            codec,
            video_kbps: profile.video_kbps,
            frame_rate,
            audio: Some(profile.audio).filter(|audio| *audio != AudioProfile::default()),
        }
    }
}

/// What one destination of a canvas asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Asking {
    pub(super) encode: StreamEncode,
    /// The bitrate its platform documents, for one that asks for none.
    pub(super) cap_kbps: Option<u32>,
}

/// The encode each of `asking`, the destinations of one canvas, streams,
/// in order: `None` for the canvas's shared encoder, which streams at
/// `shared_kbps` at most when that is known.
///
/// The shared encoder takes the destinations that ask for nothing, and
/// one that asks for the bitrate it then runs at. With none of them it
/// takes the first bitrate asked for that it can run at, so that one
/// channel with a bitrate needs no second encoder.
pub(super) fn sessions(asking: &[Asking], shared_kbps: Option<u32>) -> Vec<Option<StreamEncode>> {
    let automatic: Vec<&Asking> = asking
        .iter()
        .filter(|asking| asking.encode.is_shared())
        .collect();
    let runs_at = if automatic.is_empty() {
        asking
            .iter()
            .filter_map(|asking| asking.encode.only_bitrate())
            .find(|kbps| shared_kbps.is_none_or(|most| *kbps <= most))
    } else {
        automatic
            .iter()
            .filter_map(|asking| asking.cap_kbps)
            .chain(shared_kbps)
            .min()
    };
    asking
        .iter()
        .map(|asking| {
            let encode = asking.encode;
            let shared =
                encode.is_shared() || (runs_at.is_some() && encode.only_bitrate() == runs_at);
            (!shared).then_some(encode)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use openrecord_domain::stream::profile::{AudioChannels, StreamCodec};

    use super::*;

    const NVENC: [VideoCodec; 3] = [VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Av1];

    fn asked(profile: DestinationProfile, platform: &str) -> StreamEncode {
        let set = CanvasSet::standard();
        let platform = PlatformId::new(platform);
        StreamEncode::asked(
            &profile,
            Some(&platform),
            &set,
            set.canvases()[0].id(),
            &NVENC,
        )
    }

    #[test]
    fn an_automatic_profile_asks_for_nothing_the_canvas_does_not_make() {
        let automatic = DestinationProfile::default();
        assert!(asked(automatic, "custom").is_shared());
        assert!(asked(automatic, "twitch").is_shared());
        // The canvas's own codec and rate, asked for by name.
        let same = DestinationProfile {
            codec: Some(StreamCodec::H264),
            frame_rate: Some(60),
            ..automatic
        };
        assert!(asked(same, "custom").is_shared());
        // A platform that documents 30 frames per second gets 30.
        assert_eq!(
            asked(automatic, "linkedin").frame_rate,
            Some(FrameRate::FPS_30)
        );
    }

    #[test]
    fn every_choice_is_asked_for() {
        let audio = AudioProfile {
            bitrate_kbps: 96,
            channels: AudioChannels::Mono,
        };
        let profile = DestinationProfile {
            codec: Some(StreamCodec::Av1),
            video_kbps: Some(2_500),
            frame_rate: Some(24),
            audio,
            ..DestinationProfile::default()
        };
        assert_eq!(
            asked(profile, "custom"),
            StreamEncode {
                codec: Some(VideoCodec::Av1),
                video_kbps: Some(2_500),
                frame_rate: Some(FrameRate { num: 24, den: 1 }),
                audio: Some(audio),
            }
        );
        // A codec nothing here makes stays with the shared encoder, which
        // refuses the destination alone.
        let set = CanvasSet::standard();
        let hevc = DestinationProfile {
            codec: Some(StreamCodec::Hevc),
            ..DestinationProfile::default()
        };
        let canvas = set.canvases()[0].id();
        let software = StreamEncode::asked(&hevc, None, &set, canvas, &[VideoCodec::Av1]);
        assert!(software.is_shared());
    }

    fn asking(encode: StreamEncode, cap_kbps: Option<u32>) -> Asking {
        Asking { encode, cap_kbps }
    }

    fn at(kbps: u32) -> StreamEncode {
        StreamEncode {
            video_kbps: Some(kbps),
            ..StreamEncode::default()
        }
    }

    #[test]
    fn a_chosen_bitrate_shares_the_encoder_that_runs_at_it() {
        let shared = StreamEncode::default();
        // Alone: the shared encoder runs at it, unless it cannot.
        let one = [asking(at(4_000), Some(4_000))];
        assert_eq!(sessions(&one, Some(6_000)), [None]);
        assert_eq!(sessions(&one, None), [None]);
        assert_eq!(sessions(&one, Some(3_000)), [Some(at(4_000))]);
        // Two bitrates: two encoders.
        let two = [
            asking(at(4_000), Some(4_000)),
            asking(at(2_500), Some(2_500)),
            asking(at(4_000), Some(4_000)),
        ];
        assert_eq!(sessions(&two, Some(6_000)), [None, Some(at(2_500)), None]);
        // Beside automatic ones, which hold the shared encoder at the
        // lowest bitrate their platforms document.
        let mixed = [
            asking(shared, Some(6_000)),
            asking(shared, Some(4_500)),
            asking(at(4_500), Some(4_500)),
            asking(at(2_000), Some(2_000)),
        ];
        assert_eq!(
            sessions(&mixed, Some(6_000)),
            [None, None, None, Some(at(2_000))]
        );
    }

    #[test]
    fn anything_but_a_bitrate_always_gets_an_encode_of_its_own() {
        let slow = StreamEncode {
            frame_rate: Some(FrameRate::FPS_30),
            ..at(4_000)
        };
        assert_eq!(
            sessions(&[asking(slow, Some(4_000))], Some(6_000)),
            [Some(slow)]
        );
    }
}
