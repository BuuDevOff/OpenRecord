//! Streaming platform catalog (TASK.md section 9: destination registry and
//! provider capability matrix).
//!
//! A [`PlatformInfo`] describes what Open Record knows about one streaming
//! platform: how to reach its ingest, how the user authenticates, and the
//! limits the platform documents. Every entry must cite the official page
//! its data comes from ([`PlatformInfo::docs_url`]); nothing here may be
//! guessed. The catalog is data only: credentials and the user's own
//! destinations live elsewhere.

use std::fmt;

use crate::stream::Protocol;

/// Stable identifier of a platform in the catalog, such as `"twitch"`.
/// Lower-case ASCII, digits and `-` only; never shown to the user.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PlatformId(String);

impl PlatformId {
    /// The identifier `id`.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The identifier as a string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The identifier of the user-defined endpoint platform.
    #[must_use]
    pub fn custom() -> Self {
        Self::new(CUSTOM_ID)
    }
}

impl fmt::Display for PlatformId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Identifier of the user-defined endpoint entry.
pub const CUSTOM_ID: &str = "custom";

/// Neutral grey used as [`PlatformInfo::brand_rgb`] when no official brand
/// page states the platform's colour.
pub const UNBRANDED_RGB: u32 = 0x0064_6A73;

/// How the user proves to a platform that they may stream to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuthMethod {
    /// A stream key copied from the platform's dashboard.
    StreamKey,
    /// An OAuth sign-in; the platform hands out ingest details through its
    /// API.
    OAuth,
    /// Either of the above.
    OAuthOrStreamKey,
}

/// Broad family of a platform, used to group the catalog in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlatformCategory {
    /// Live streaming centred on games.
    Gaming,
    /// Social networks with a live feature.
    Social,
    /// General video platforms with live streaming.
    Video,
    /// Regional platforms (for example China, Korea, Russia).
    Regional,
    /// Business, events and professional broadcasting.
    Professional,
    /// Services the user hosts or configures themselves.
    SelfHosted,
}

/// Orientation a platform accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Orientation {
    /// 16:9 and other landscape frames.
    Landscape,
    /// 9:16 vertical frames.
    Portrait,
    /// Both.
    Both,
}

/// One documented ingest endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IngestEndpoint {
    /// Transport of the endpoint.
    pub protocol: Protocol,
    /// Server URL without the stream key. Empty when the platform gives
    /// every account its own server and the user must paste it.
    pub url: &'static str,
    /// Region or label shown next to the URL ("Global", "EU West").
    pub region: &'static str,
}

/// Limits a platform documents for its ingest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VideoLimits {
    /// Largest accepted frame width, in pixels.
    pub max_width: u32,
    /// Largest accepted frame height, in pixels.
    pub max_height: u32,
    /// Highest accepted frame rate.
    pub max_fps: u32,
    /// Highest recommended or accepted video bitrate, in kbit/s.
    pub max_video_kbps: u32,
}

/// What Open Record knows about one streaming platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlatformInfo {
    /// Stable identifier, see [`PlatformId`].
    pub id: &'static str,
    /// Display name, as the platform writes it.
    pub name: &'static str,
    /// Brand colour, 0xRRGGBB, used for the monogram shown when no logo
    /// asset is available.
    pub brand_rgb: u32,
    /// Family of the platform.
    pub category: PlatformCategory,
    /// How the user authenticates.
    pub auth: AuthMethod,
    /// Documented ingest endpoints, preferred first.
    pub ingest: &'static [IngestEndpoint],
    /// Documented limits, if the platform publishes them.
    pub limits: Option<VideoLimits>,
    /// Accepted orientation.
    pub orientation: Orientation,
    /// Eligibility rules and restrictions, in one sentence (for example
    /// "Requires 1,000 followers"). Empty if none are documented.
    pub restrictions: &'static str,
    /// Official page the ingest data and limits come from.
    pub docs_url: &'static str,
}

impl PlatformInfo {
    /// The platform's identifier.
    #[must_use]
    pub fn platform_id(&self) -> PlatformId {
        PlatformId::new(self.id)
    }

    /// Whether this is the user-defined endpoint entry.
    #[must_use]
    pub fn is_custom(&self) -> bool {
        self.id == CUSTOM_ID
    }

    /// Whether the platform documents an ingest over `protocol`, with a
    /// fixed server or with a server issued per account.
    #[must_use]
    pub fn supports(&self, protocol: Protocol) -> bool {
        self.endpoints(protocol).next().is_some()
    }

    /// The documented endpoints for `protocol`, preferred first.
    pub fn endpoints(&self, protocol: Protocol) -> impl Iterator<Item = &IngestEndpoint> {
        self.ingest
            .iter()
            .filter(move |endpoint| endpoint.protocol == protocol)
    }

    /// The first fixed server URL documented for `protocol`, or `None`
    /// when the platform documents none (the server is then issued per
    /// account, stream or event and the user must paste it).
    #[must_use]
    pub fn default_url(&self, protocol: Protocol) -> Option<&'static str> {
        self.ingest
            .iter()
            .find(|endpoint| endpoint.protocol == protocol && !endpoint.url.is_empty())
            .map(|endpoint| endpoint.url)
    }
}

/// The user-defined endpoint: any RTMP(S), SRT or WHIP server.
pub const CUSTOM: PlatformInfo = PlatformInfo {
    id: CUSTOM_ID,
    name: "Custom server",
    brand_rgb: 0x007C_3AED,
    category: PlatformCategory::SelfHosted,
    auth: AuthMethod::StreamKey,
    ingest: &[],
    limits: None,
    orientation: Orientation::Both,
    restrictions: "",
    docs_url: "",
};

/// The catalog, in display order. The custom endpoint is always last.
pub static PLATFORMS: &[PlatformInfo] = &[CUSTOM];

/// The catalog entry for `id`, if any.
#[must_use]
pub fn find(id: &PlatformId) -> Option<&'static PlatformInfo> {
    PLATFORMS.iter().find(|platform| platform.id == id.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_unique_and_well_formed() {
        let mut seen = std::collections::HashSet::new();
        for platform in PLATFORMS {
            assert!(seen.insert(platform.id), "duplicate id {}", platform.id);
            assert!(
                platform
                    .id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "malformed id {}",
                platform.id
            );
            assert_ne!(platform.name, "");
        }
    }

    #[test]
    fn the_custom_endpoint_is_last_and_findable() {
        assert_eq!(PLATFORMS.last().map(|p| p.id), Some(CUSTOM_ID));
        assert_eq!(
            find(&PlatformId::custom()).map(|p| p.name),
            Some("Custom server")
        );
        assert!(find(&PlatformId::new("no-such-platform")).is_none());
    }

    #[test]
    fn endpoint_helpers_tell_fixed_servers_from_per_account_ones() {
        const SAMPLE: PlatformInfo = PlatformInfo {
            id: "sample",
            name: "Sample",
            brand_rgb: UNBRANDED_RGB,
            category: PlatformCategory::Video,
            auth: AuthMethod::StreamKey,
            ingest: &[
                IngestEndpoint {
                    protocol: Protocol::Rtmps,
                    url: "",
                    region: "Per account",
                },
                IngestEndpoint {
                    protocol: Protocol::Rtmps,
                    url: "rtmps://ingest.example.test/live",
                    region: "Global",
                },
                IngestEndpoint {
                    protocol: Protocol::Srt,
                    url: "",
                    region: "Per stream",
                },
            ],
            limits: None,
            orientation: Orientation::Landscape,
            restrictions: "",
            docs_url: "https://example.test/docs",
        };
        assert!(SAMPLE.supports(Protocol::Rtmps));
        assert!(SAMPLE.supports(Protocol::Srt));
        assert!(!SAMPLE.supports(Protocol::Rtmp));
        assert!(!SAMPLE.supports(Protocol::Whip));
        assert_eq!(SAMPLE.endpoints(Protocol::Rtmps).count(), 2);
        assert_eq!(
            SAMPLE.default_url(Protocol::Rtmps),
            Some("rtmps://ingest.example.test/live")
        );
        assert_eq!(SAMPLE.default_url(Protocol::Srt), None);
        assert_eq!(SAMPLE.default_url(Protocol::Rtmp), None);
        assert!(!SAMPLE.is_custom());
        assert!(CUSTOM.is_custom());
    }

    #[test]
    fn every_listed_platform_cites_its_source() {
        for platform in PLATFORMS.iter().filter(|p| p.id != CUSTOM_ID) {
            assert!(
                platform.docs_url.starts_with("https://"),
                "{} has no official source",
                platform.id
            );
        }
    }
}
