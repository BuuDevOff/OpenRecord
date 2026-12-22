//! Whether a platform lets the user stream elsewhere at the same time
//! (TASK.md section 9, ADR-0190).
//!
//! Some platforms' terms forbid streaming to another service while live
//! on them. Open Record refuses such a start ([`check`]), and notes the
//! platforms whose terms it does not know when more than one destination
//! goes live.
//!
//! Like the rest of the catalog ([`crate::platform`]), nothing here may
//! be guessed: a platform is [`SimultaneousStreams::Alone`] or
//! [`SimultaneousStreams::Allowed`] only once an official page saying so
//! has been read and cited in [`DOCUMENTED`]. None of the pages the
//! catalog cites (read on 2026-12-12) says anything about streaming
//! elsewhere at the same time, so every platform is
//! [`SimultaneousStreams::NotDocumented`] until the owner reads the
//! platforms' terms; the custom server is the user's own and has no terms
//! to follow.

use std::fmt;

use crate::platform::{self, PlatformId};

/// What a platform's terms say about streaming elsewhere at the same
/// time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimultaneousStreams {
    /// No page read says either way.
    NotDocumented,
    /// An official page allows it, or the server is the user's own.
    Allowed,
    /// An official page forbids streaming anywhere else while live on
    /// this platform.
    Alone,
}

/// Platforms whose terms an official page states, with that page. Empty:
/// see the module documentation. An entry is added only with its source.
pub const DOCUMENTED: &[(&str, SimultaneousStreams, &str)] = &[];

/// What the terms of `platform` say, as far as Open Record knows them.
#[must_use]
pub fn simultaneous_streams(platform: &PlatformId) -> SimultaneousStreams {
    if platform.as_str() == platform::CUSTOM_ID {
        return SimultaneousStreams::Allowed;
    }
    DOCUMENTED
        .iter()
        .find(|(id, _, _)| *id == platform.as_str())
        .map_or(SimultaneousStreams::NotDocumented, |(_, policy, _)| *policy)
}

/// A start refused because a platform must be streamed to alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamAlone {
    /// The platform whose terms forbid streaming elsewhere at once.
    pub platform: PlatformId,
}

impl fmt::Display for StreamAlone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} does not allow streaming anywhere else at the same time: turn off the other channels.",
            display_name(&self.platform)
        )
    }
}

impl std::error::Error for StreamAlone {}

/// The catalog's name of `platform`, or its identifier when it is not in
/// the catalog.
#[must_use]
pub fn display_name(platform: &PlatformId) -> String {
    platform::find(platform).map_or_else(|| platform.to_string(), |info| info.name.to_owned())
}

/// Check the platforms of the destinations that go live together, one
/// entry per destination, against `policy` (normally
/// [`simultaneous_streams`]).
///
/// One destination alone is never refused. With more, the first platform
/// that must be streamed to alone refuses the start; otherwise the
/// platforms whose terms are not documented are returned, each once and
/// in order, so the caller can say that their terms were not checked.
///
/// # Errors
///
/// [`StreamAlone`] naming the first such platform.
pub fn check(
    platforms: &[PlatformId],
    policy: impl Fn(&PlatformId) -> SimultaneousStreams,
) -> Result<Vec<PlatformId>, StreamAlone> {
    if platforms.len() < 2 {
        return Ok(Vec::new());
    }
    let mut not_documented: Vec<PlatformId> = Vec::new();
    for platform in platforms {
        match policy(platform) {
            SimultaneousStreams::Alone => {
                return Err(StreamAlone {
                    platform: platform.clone(),
                })
            }
            SimultaneousStreams::NotDocumented if !not_documented.contains(platform) => {
                not_documented.push(platform.clone());
            }
            SimultaneousStreams::NotDocumented | SimultaneousStreams::Allowed => {}
        }
    }
    Ok(not_documented)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::PLATFORMS;

    fn ids(names: &[&str]) -> Vec<PlatformId> {
        names.iter().map(|name| PlatformId::new(*name)).collect()
    }

    /// Twitch alone, Kick allowed, the rest not documented: a stand-in
    /// for terms an owner has read, never the real catalog.
    fn sample(platform: &PlatformId) -> SimultaneousStreams {
        match platform.as_str() {
            "twitch" => SimultaneousStreams::Alone,
            "kick" | "custom" => SimultaneousStreams::Allowed,
            _ => SimultaneousStreams::NotDocumented,
        }
    }

    #[test]
    fn no_platform_is_marked_without_a_source() {
        assert_eq!(DOCUMENTED.len(), 0, "every entry needs its source page");
        for info in PLATFORMS {
            let expected = if info.is_custom() {
                SimultaneousStreams::Allowed
            } else {
                SimultaneousStreams::NotDocumented
            };
            assert_eq!(
                simultaneous_streams(&info.platform_id()),
                expected,
                "{}",
                info.id
            );
        }
        assert_eq!(
            simultaneous_streams(&PlatformId::custom()),
            SimultaneousStreams::Allowed
        );
    }

    #[test]
    fn a_platform_streamed_alone_refuses_any_company() {
        assert_eq!(check(&ids(&["twitch"]), sample), Ok(Vec::new()));
        let refused = check(&ids(&["kick", "twitch"]), sample).unwrap_err();
        assert_eq!(refused.platform, PlatformId::new("twitch"));
        assert_eq!(
            refused.to_string(),
            "Twitch does not allow streaming anywhere else at the same time: turn off the other channels."
        );
        // Two channels of that platform are two streams as well.
        assert!(check(&ids(&["twitch", "twitch"]), sample).is_err());
    }

    #[test]
    fn undocumented_terms_are_listed_once_in_order() {
        assert_eq!(
            check(&ids(&["youtube", "kick", "tiktok", "youtube"]), sample),
            Ok(ids(&["youtube", "tiktok"]))
        );
        assert_eq!(check(&ids(&["kick", "custom"]), sample), Ok(Vec::new()));
        // One destination alone has nothing to compare with.
        assert_eq!(check(&ids(&["youtube"]), sample), Ok(Vec::new()));
    }

    #[test]
    fn the_shipped_policy_refuses_nothing_and_names_every_real_platform() {
        assert_eq!(
            check(&ids(&["twitch", "youtube", "custom"]), simultaneous_streams),
            Ok(ids(&["twitch", "youtube"]))
        );
    }

    #[test]
    fn an_unknown_platform_is_named_by_its_identifier() {
        let refused = StreamAlone {
            platform: PlatformId::new("gone-platform"),
        };
        assert!(refused
            .to_string()
            .starts_with("gone-platform does not allow"));
    }
}
