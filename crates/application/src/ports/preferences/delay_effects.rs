//! What Instant Delay plays while the delayed content does not, and how it
//! moves inside that content (`TASK.md` 17.7a to 17.7d, ADR-0301): the
//! filler, replays of what the viewers saw, skips over marked spans, slow
//! motion and the speed of a gradual catch-up.
//!
//! The profile ([`DelayProfile`]) bounds the work: Competitive plays only
//! stored packets as they are, Balanced adds chosen content encoded before
//! it is needed, Cinematic may decode and encode again while live.
//! [`DelayEffectsPreferences::within`] is the choice under a profile, so
//! every reader agrees; the choice itself is kept for when the profile
//! changes back.

use std::path::PathBuf;

use openrecord_domain::ids::SceneId;

use super::DelayProfile;
use crate::ports::scenes::CollectionKey;
use crate::services::delay_cinema::Speed;

/// What plays while a delay builds.
#[derive(Clone, PartialEq, Eq, Hash, Default)]
pub enum DelayFiller {
    /// Content the viewers saw already, again.
    #[default]
    Replay,
    /// A picture or a video of the user's, from this file.
    Media(PathBuf),
    /// A scene, a "be right back" one for instance, drawn without its
    /// captures and cameras.
    Scene {
        /// The scene.
        scene: SceneId,
        /// The collection it is one of, `None` when that is not one of a
        /// library. The same number is another scene in another
        /// collection (ADR-0129), which must not play here: it leaves
        /// without delay.
        collection: Option<CollectionKey>,
    },
}

impl std::fmt::Debug for DelayFiller {
    // The path is user data: left out.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Replay => f.write_str("Replay"),
            Self::Media(_) => f.write_str("Media"),
            Self::Scene { scene, .. } => f.debug_tuple("Scene").field(scene).finish(),
        }
    }
}

/// The most often a moment may be replayed.
pub const MAX_REPLAYS: u8 = 10;
/// The slowest slow motion, in hundredths of the content's own speed.
pub const MIN_SLOW_MOTION: u16 = 25;
/// The fastest slow motion.
pub const MAX_SLOW_MOTION: u16 = 90;
/// The slowest catch-up.
pub const MIN_CATCH_UP: u16 = 105;
/// The fastest catch-up.
pub const MAX_CATCH_UP: u16 = 200;

/// The effects the user chose; see the module documentation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[allow(clippy::struct_excessive_bools)] // the user's own switches, each apart
pub struct DelayEffectsPreferences {
    /// What plays while a delay builds.
    pub filler: DelayFiller,
    /// Choose the moments replayed (Smart Flashback) rather than the last
    /// ones.
    pub smart_replays: bool,
    /// Replay only what the viewers saw.
    pub broadcast_only: bool,
    /// How often a moment may be replayed; 0 for never.
    pub max_replays: u8,
    /// Draw the REPLAY sign on replayed pictures.
    pub replay_sign: bool,
    /// Speed of the replays, in hundredths; `None` for their own.
    pub slow_motion: Option<u16>,
    /// Speed of a gradual catch-up, in hundredths; `None` drops the end of
    /// each group of pictures instead.
    pub catch_up: Option<u16>,
    /// Jump over the spans marked to be skipped while catching up.
    pub skip_marked: bool,
}

impl DelayEffectsPreferences {
    /// The last moments again, never more than what the viewers saw, twice
    /// at most, with no sign and no change of speed; marked spans are
    /// skipped.
    pub const DEFAULT: Self = Self {
        filler: DelayFiller::Replay,
        smart_replays: true,
        broadcast_only: true,
        max_replays: 2,
        replay_sign: false,
        slow_motion: None,
        catch_up: None,
        skip_marked: true,
    };

    /// Whether every value is within its bounds and the media's path, if
    /// any, is a full one.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let speed = |value: Option<u16>, low, high| value.is_none_or(|v| (low..=high).contains(&v));
        let media = match &self.filler {
            DelayFiller::Media(path) => path.is_absolute(),
            DelayFiller::Replay | DelayFiller::Scene { .. } => true,
        };
        media
            && self.max_replays <= MAX_REPLAYS
            && speed(self.slow_motion, MIN_SLOW_MOTION, MAX_SLOW_MOTION)
            && speed(self.catch_up, MIN_CATCH_UP, MAX_CATCH_UP)
    }

    /// The effects `profile` allows of these.
    #[must_use]
    pub fn within(&self, profile: DelayProfile) -> Self {
        let mut allowed = self.clone();
        if !profile.allows_clips() {
            allowed.filler = DelayFiller::Replay;
            allowed.smart_replays = false;
        }
        if !profile.allows_composition() {
            allowed.replay_sign = false;
            allowed.slow_motion = None;
            allowed.catch_up = None;
        }
        allowed
    }

    /// The speed replays are played at; `None` for stored packets as they
    /// are.
    #[must_use]
    pub fn replay_speed(&self) -> Option<Speed> {
        self.slow_motion
            .and_then(Speed::from_percent)
            .or_else(|| self.replay_sign.then_some(Speed::NORMAL))
    }

    /// The speed of a gradual catch-up; `None` for dropping packets.
    #[must_use]
    pub fn catch_up_speed(&self) -> Option<Speed> {
        self.catch_up.and_then(Speed::from_percent)
    }
}

impl Default for DelayEffectsPreferences {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn everything() -> DelayEffectsPreferences {
        DelayEffectsPreferences {
            filler: DelayFiller::Scene {
                scene: SceneId::from_raw(4),
                collection: None,
            },
            replay_sign: true,
            slow_motion: Some(50),
            catch_up: Some(125),
            ..DelayEffectsPreferences::DEFAULT
        }
    }

    #[test]
    fn a_profile_keeps_only_the_work_it_allows() {
        let chosen = everything();
        let competitive = chosen.within(DelayProfile::Competitive);
        assert_eq!(competitive.filler, DelayFiller::Replay);
        assert!(!competitive.smart_replays);
        assert_eq!(competitive.replay_speed(), None);
        assert_eq!(competitive.catch_up_speed(), None);
        assert!(competitive.skip_marked, "a skip costs nothing");
        let balanced = chosen.within(DelayProfile::Balanced);
        assert_eq!(balanced.filler, chosen.filler);
        assert!(balanced.smart_replays);
        assert_eq!(balanced.replay_speed(), None);
        assert_eq!(balanced.catch_up_speed(), None);
        let cinematic = chosen.within(DelayProfile::Cinematic);
        assert_eq!(cinematic, chosen);
        assert_eq!(cinematic.replay_speed(), Speed::from_percent(50));
        assert_eq!(cinematic.catch_up_speed(), Speed::from_percent(125));
        let sign = DelayEffectsPreferences {
            slow_motion: None,
            ..chosen
        };
        assert_eq!(sign.replay_speed(), Some(Speed::NORMAL));
    }

    #[test]
    fn values_out_of_bounds_and_relative_paths_are_not_valid() {
        assert!(DelayEffectsPreferences::DEFAULT.is_valid());
        assert!(everything().is_valid());
        for change in [
            |p: &mut DelayEffectsPreferences| p.slow_motion = Some(MIN_SLOW_MOTION - 1),
            |p: &mut DelayEffectsPreferences| p.slow_motion = Some(MAX_SLOW_MOTION + 1),
            |p: &mut DelayEffectsPreferences| p.catch_up = Some(MIN_CATCH_UP - 1),
            |p: &mut DelayEffectsPreferences| p.catch_up = Some(MAX_CATCH_UP + 1),
            |p: &mut DelayEffectsPreferences| p.max_replays = MAX_REPLAYS + 1,
            |p: &mut DelayEffectsPreferences| p.filler = DelayFiller::Media("brb.mp4".into()),
        ] {
            let mut changed = everything();
            change(&mut changed);
            assert!(!changed.is_valid(), "{changed:?}");
        }
    }

    #[test]
    fn the_path_of_the_media_never_reaches_a_log() {
        let filler = DelayFiller::Media("C:/Users/someone/brb.mp4".into());
        assert_eq!(format!("{filler:?}"), "Media");
    }
}
