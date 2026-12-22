//! A synthetic platform catalog for tests: 30 made-up platforms and the
//! custom server, so search, filters and the Accounts list can be tested
//! at the size the real catalog is expected to reach. Every name is
//! obviously fake and every address ends in `.invalid` (RFC 2606).
//!
//! Debug builds also offer it on screen, for layout checks
//! (`OPENRECORD_UI_DEMO=catalog`, see `debug_start.rs`).

use openrecord_domain::platform::AuthMethod::{OAuth, OAuthOrStreamKey, StreamKey};
use openrecord_domain::platform::PlatformCategory::{
    Gaming, Professional, Regional, SelfHosted, Social, Video,
};
use openrecord_domain::platform::{
    AuthMethod, IngestEndpoint, Orientation, PlatformCategory, PlatformInfo, CUSTOM,
};
use openrecord_domain::stream::Protocol;

const fn endpoint(protocol: Protocol, url: &'static str, region: &'static str) -> IngestEndpoint {
    IngestEndpoint {
        protocol,
        url,
        region,
    }
}

/// RTMPS first, a second RTMPS region, then RTMP.
const RTMPS_FIRST: &[IngestEndpoint] = &[
    endpoint(
        Protocol::Rtmps,
        "rtmps://live.example.invalid/app",
        "Global",
    ),
    endpoint(
        Protocol::Rtmps,
        "rtmps://eu.live.example.invalid/app",
        "EU West",
    ),
    endpoint(Protocol::Rtmp, "rtmp://live.example.invalid/app", "Global"),
];
/// One RTMP server.
const RTMP_ONLY: &[IngestEndpoint] = &[endpoint(
    Protocol::Rtmp,
    "rtmp://ingest.example.invalid/live",
    "Global",
)];
/// The platform gives every account its own server.
const PER_ACCOUNT: &[IngestEndpoint] = &[endpoint(Protocol::Rtmps, "", "Your account")];
/// SRT first, then RTMPS.
const SRT_AND_RTMPS: &[IngestEndpoint] = &[
    endpoint(Protocol::Srt, "srt://srt.example.invalid:9000", "Global"),
    endpoint(
        Protocol::Rtmps,
        "rtmps://rtmps.example.invalid/live",
        "Global",
    ),
];
/// One WHIP endpoint.
const WHIP_ONLY: &[IngestEndpoint] = &[endpoint(
    Protocol::Whip,
    "https://whip.example.invalid/endpoint",
    "Global",
)];
/// No documented endpoint: the platform hands them out after sign-in.
const NONE: &[IngestEndpoint] = &[];

const fn platform(
    id: &'static str,
    name: &'static str,
    category: PlatformCategory,
    auth: AuthMethod,
    ingest: &'static [IngestEndpoint],
) -> PlatformInfo {
    PlatformInfo {
        id,
        name,
        brand_rgb: 0x0064_6478,
        category,
        auth,
        ingest,
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "",
        rtmp_audio_tracks: 1,
        docs_url: "https://docs.example.invalid/streaming",
    }
}

/// 30 synthetic platforms, then the custom server, last as in the real
/// catalog.
pub(crate) static CATALOG: &[PlatformInfo] = &[
    platform(
        "test-01",
        "Test Platform 01",
        Gaming,
        StreamKey,
        RTMPS_FIRST,
    ),
    platform(
        "test-02",
        "Test Platform 02",
        Gaming,
        OAuthOrStreamKey,
        RTMPS_FIRST,
    ),
    platform(
        "test-arena",
        "Live Test Arena",
        Gaming,
        StreamKey,
        RTMP_ONLY,
    ),
    platform("test-04", "Test Platform 04", Gaming, OAuth, NONE),
    platform(
        "test-05",
        "Testalive Platform",
        Gaming,
        StreamKey,
        RTMPS_FIRST,
    ),
    platform(
        "test-06",
        "Test Platform 06",
        Gaming,
        StreamKey,
        SRT_AND_RTMPS,
    ),
    platform(
        "live-relay-test",
        "Test Platform 07",
        Gaming,
        StreamKey,
        RTMPS_FIRST,
    ),
    platform(
        "test-08",
        "Test Platform 08",
        Gaming,
        StreamKey,
        PER_ACCOUNT,
    ),
    platform(
        "test-emission",
        "Émission Live Test",
        Social,
        OAuthOrStreamKey,
        RTMPS_FIRST,
    ),
    platform("test-10", "Test Platform 10", Social, OAuth, NONE),
    platform(
        "test-11",
        "Test Platform 11",
        Social,
        StreamKey,
        RTMPS_FIRST,
    ),
    platform(
        "test-12",
        "Test Platform 12",
        Social,
        OAuthOrStreamKey,
        PER_ACCOUNT,
    ),
    platform("test-13", "Test Platform 13", Social, StreamKey, RTMP_ONLY),
    platform("test-14", "Test Platform 14", Social, OAuth, NONE),
    platform("test-15", "Test Platform 15", Video, StreamKey, RTMPS_FIRST),
    platform(
        "test-16",
        "Test Platform 16",
        Video,
        OAuthOrStreamKey,
        RTMPS_FIRST,
    ),
    platform(
        "test-17",
        "Test Platform 17",
        Video,
        StreamKey,
        SRT_AND_RTMPS,
    ),
    platform("test-18", "Test Platform 18", Video, StreamKey, WHIP_ONLY),
    platform("test-19", "Test Platform 19", Video, StreamKey, RTMP_ONLY),
    platform(
        "test-20",
        "Test Platform 20",
        Regional,
        StreamKey,
        RTMPS_FIRST,
    ),
    platform(
        "test-21",
        "Test Platform 21",
        Regional,
        OAuthOrStreamKey,
        RTMPS_FIRST,
    ),
    platform(
        "test-22",
        "Test Platform 22",
        Regional,
        StreamKey,
        PER_ACCOUNT,
    ),
    platform("test-23", "Test Platform 23", Regional, OAuth, NONE),
    platform(
        "test-24",
        "Test Platform 24",
        Regional,
        StreamKey,
        RTMP_ONLY,
    ),
    platform(
        "test-25",
        "Test Platform 25",
        Professional,
        StreamKey,
        WHIP_ONLY,
    ),
    platform(
        "test-26",
        "Test Platform 26",
        Professional,
        OAuthOrStreamKey,
        SRT_AND_RTMPS,
    ),
    platform(
        "test-27",
        "Test Platform 27",
        Professional,
        StreamKey,
        PER_ACCOUNT,
    ),
    platform(
        "test-28",
        "Test Platform 28",
        Professional,
        StreamKey,
        RTMPS_FIRST,
    ),
    platform(
        "test-29",
        "Test Platform 29",
        SelfHosted,
        StreamKey,
        SRT_AND_RTMPS,
    ),
    platform(
        "test-30",
        "Test Platform 30",
        SelfHosted,
        StreamKey,
        RTMP_ONLY,
    ),
    CUSTOM,
];

/// The synthetic entry `id`.
#[cfg(test)]
pub(crate) fn entry(id: &str) -> &'static PlatformInfo {
    CATALOG
        .iter()
        .find(|platform| platform.id == id)
        .unwrap_or_else(|| panic!("no synthetic platform {id}"))
}

#[test]
fn the_synthetic_catalog_has_thirty_platforms_and_custom_last() {
    use openrecord_domain::platform::CUSTOM_ID;
    use std::collections::HashSet;

    assert_eq!(CATALOG.len(), 31);
    assert_eq!(CATALOG.last().map(|p| p.id), Some(CUSTOM_ID));
    let ids: HashSet<&str> = CATALOG.iter().map(|p| p.id).collect();
    assert_eq!(ids.len(), CATALOG.len());
    for auth in [StreamKey, OAuth, OAuthOrStreamKey] {
        assert!(CATALOG.iter().any(|p| p.auth == auth));
    }
    for category in [Gaming, Social, Video, Regional, Professional, SelfHosted] {
        assert!(CATALOG.iter().any(|p| p.category == category));
    }
}
