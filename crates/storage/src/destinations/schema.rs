//! On-disk format of the destination list, version 1 (ADR-0014).
//!
//! ```json
//! {
//!   "format": "openrecord.destinations",
//!   "version": 1,
//!   "profile": "3f9c0a7d12b4e8a1",
//!   "destinations": [
//!     {
//!       "id": 1,
//!       "platform": "twitch",
//!       "channel": "nova_plays",
//!       "protocol": "rtmps",
//!       "ingest_url": null,
//!       "enabled": true
//!     }
//!   ]
//! }
//! ```
//!
//! The file never holds a secret. Unknown fields are ignored when reading,
//! and are lost when the file is written again: any change that adds a
//! field must therefore raise `version`, so that an older build refuses the
//! file instead of silently dropping the field. These types are private so
//! that the domain types stay free of serde.

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::{Destination, Protocol};
use serde::{Deserialize, Serialize};

/// Value of the `format` field.
pub(super) const FORMAT: &str = "openrecord.destinations";

/// The version this build reads and writes.
pub(super) const VERSION: u64 = 1;

/// The contents of a valid file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Contents {
    /// Namespace of this profile's secrets in the credential store.
    pub(super) profile: String,
    /// The destinations, in the user's order.
    pub(super) destinations: Vec<Destination>,
}

/// Why a file could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DecodeError {
    /// Not a destination list this build understands.
    Corrupt,
    /// Written by a newer build, in this format version.
    Newer(u64),
}

/// The fields read first, to decide how to read the rest.
#[derive(Deserialize)]
struct Envelope {
    format: String,
    version: u64,
}

#[derive(Serialize, Deserialize)]
struct FileV1 {
    format: String,
    version: u64,
    profile: String,
    destinations: Vec<DestinationV1>,
}

#[derive(Serialize, Deserialize)]
struct DestinationV1 {
    id: u64,
    platform: String,
    channel: String,
    protocol: String,
    ingest_url: Option<String>,
    enabled: bool,
}

/// Parse a destination list.
pub(super) fn decode(bytes: &[u8]) -> Result<Contents, DecodeError> {
    let envelope: Envelope = serde_json::from_slice(bytes).map_err(|_| DecodeError::Corrupt)?;
    if envelope.format != FORMAT {
        return Err(DecodeError::Corrupt);
    }
    match envelope.version {
        VERSION => {}
        newer if newer > VERSION => return Err(DecodeError::Newer(newer)),
        _ => return Err(DecodeError::Corrupt),
    }
    let file: FileV1 = serde_json::from_slice(bytes).map_err(|_| DecodeError::Corrupt)?;
    if !is_profile_id(&file.profile) {
        return Err(DecodeError::Corrupt);
    }
    let mut destinations: Vec<Destination> = Vec::with_capacity(file.destinations.len());
    for entry in file.destinations {
        if destinations.iter().any(|d| d.id.get() == entry.id) || !is_platform_id(&entry.platform) {
            return Err(DecodeError::Corrupt);
        }
        let protocol = parse_protocol(&entry.protocol).ok_or(DecodeError::Corrupt)?;
        destinations.push(Destination {
            id: DestinationId::from_raw(entry.id),
            platform: PlatformId::new(entry.platform),
            channel: entry.channel,
            protocol,
            ingest_url: entry.ingest_url,
            enabled: entry.enabled,
        });
    }
    Ok(Contents {
        profile: file.profile,
        destinations,
    })
}

/// Serialise a destination list: pretty-printed, with a final newline.
pub(super) fn encode(profile: &str, destinations: &[Destination]) -> serde_json::Result<Vec<u8>> {
    let file = FileV1 {
        format: FORMAT.to_owned(),
        version: VERSION,
        profile: profile.to_owned(),
        destinations: destinations
            .iter()
            .map(|d| DestinationV1 {
                id: d.id.get(),
                platform: d.platform.as_str().to_owned(),
                channel: d.channel.clone(),
                protocol: protocol_tag(d.protocol).to_owned(),
                ingest_url: d.ingest_url.clone(),
                enabled: d.enabled,
            })
            .collect(),
    };
    let mut bytes = serde_json::to_vec_pretty(&file)?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Whether `id` is a profile identifier: 16 lower-case hex digits.
pub(super) fn is_profile_id(id: &str) -> bool {
    id.len() == 16 && id.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

/// Whether `id` is a well-formed catalog identifier (it may name a
/// platform this build does not know).
fn is_platform_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn protocol_tag(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Rtmp => "rtmp",
        Protocol::Rtmps => "rtmps",
        Protocol::Srt => "srt",
        Protocol::Whip => "whip",
    }
}

fn parse_protocol(tag: &str) -> Option<Protocol> {
    Protocol::ALL
        .into_iter()
        .find(|protocol| protocol_tag(*protocol) == tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Destination> {
        vec![
            Destination {
                id: DestinationId::from_raw(1),
                platform: PlatformId::new("twitch"),
                channel: "nova_plays".into(),
                protocol: Protocol::Rtmps,
                ingest_url: None,
                enabled: true,
            },
            Destination {
                id: DestinationId::from_raw(5),
                platform: PlatformId::new("custom"),
                channel: "Local \"quoted\" é".into(),
                protocol: Protocol::Whip,
                ingest_url: Some("http://localhost:8080/whip".into()),
                enabled: false,
            },
        ]
    }

    #[test]
    fn encode_then_decode_round_trips() {
        let bytes = encode("0123456789abcdef", &sample()).unwrap();
        assert_eq!(bytes.last(), Some(&b'\n'));
        let contents = decode(&bytes).unwrap();
        assert_eq!(contents.profile, "0123456789abcdef");
        assert_eq!(contents.destinations, sample());
    }

    #[test]
    fn every_protocol_has_a_distinct_tag() {
        for protocol in Protocol::ALL {
            assert_eq!(parse_protocol(protocol_tag(protocol)), Some(protocol));
        }
        assert_eq!(parse_protocol("https"), None);
        assert_eq!(parse_protocol("RTMP"), None);
    }

    fn file(body: &str) -> Vec<u8> {
        format!(
            "{{\"format\":\"openrecord.destinations\",\"version\":1,\"profile\":\"0123456789abcdef\",\"destinations\":[{body}]}}"
        )
        .into_bytes()
    }

    const ENTRY: &str = "{\"id\":1,\"platform\":\"twitch\",\"channel\":\"c\",\"protocol\":\"rtmps\",\"ingest_url\":null,\"enabled\":true}";

    #[test]
    fn unknown_fields_are_ignored() {
        let body = ENTRY.replace("\"enabled\"", "\"colour\":\"red\",\"enabled\"");
        assert_eq!(decode(&file(&body)).unwrap().destinations.len(), 1);
    }

    #[test]
    fn malformed_files_are_corrupt() {
        let duplicate = format!("{ENTRY},{ENTRY}");
        let bad_protocol = ENTRY.replace("rtmps", "carrier-pigeon");
        let bad_platform = ENTRY.replace("twitch", "Twitch!");
        let empty_platform = ENTRY.replace("twitch", "");
        let missing_field = ENTRY.replace(",\"enabled\":true", "");
        for bytes in [
            b"".to_vec(),
            b"not json".to_vec(),
            b"[]".to_vec(),
            b"{\"format\":\"something.else\",\"version\":1}".to_vec(),
            b"{\"format\":\"openrecord.destinations\",\"version\":0}".to_vec(),
            b"{\"format\":\"openrecord.destinations\",\"version\":\"1\"}".to_vec(),
            b"{\"format\":\"openrecord.destinations\",\"version\":1}".to_vec(),
            file(&duplicate),
            file(&bad_protocol),
            file(&bad_platform),
            file(&empty_platform),
            file(&missing_field),
            file(ENTRY).replace_profile("ABCDEF0123456789"),
            file(ENTRY).replace_profile("0123"),
        ] {
            assert_eq!(
                decode(&bytes),
                Err(DecodeError::Corrupt),
                "{}",
                String::from_utf8_lossy(&bytes)
            );
        }
    }

    trait ReplaceProfile {
        fn replace_profile(self, profile: &str) -> Vec<u8>;
    }

    impl ReplaceProfile for Vec<u8> {
        fn replace_profile(self, profile: &str) -> Vec<u8> {
            String::from_utf8(self)
                .unwrap()
                .replace("0123456789abcdef", profile)
                .into_bytes()
        }
    }

    #[test]
    fn newer_versions_are_reported_with_their_number() {
        let bytes = b"{\"format\":\"openrecord.destinations\",\"version\":2,\"profile\":7}";
        assert_eq!(decode(bytes), Err(DecodeError::Newer(2)));
    }

    #[test]
    fn profile_ids_are_sixteen_lower_case_hex_digits() {
        assert!(is_profile_id("0123456789abcdef"));
        assert!(!is_profile_id("0123456789abcde"));
        assert!(!is_profile_id("0123456789abcdeg"));
        assert!(!is_profile_id("0123456789ABCDEF"));
    }
}
