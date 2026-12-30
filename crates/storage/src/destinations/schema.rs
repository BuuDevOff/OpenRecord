//! On-disk format of the destination list, versions 1 to 4 (ADR-0014,
//! ADR-0178, ADR-0190, ADR-0452).
//!
//! ```json
//! {
//!   "format": "openrecord.destinations",
//!   "version": 3,
//!   "profile": "3f9c0a7d12b4e8a1",
//!   "destinations": [
//!     {
//!       "id": 1,
//!       "platform": "twitch",
//!       "channel": "nova_plays",
//!       "protocol": "rtmps",
//!       "ingest_url": null,
//!       "enabled": true,
//!       "stream": {
//!         "canvas": 2,
//!         "codec": "h264",
//!         "video_kbps": 4500,
//!         "frame_rate": 30,
//!         "audio_kbps": 160,
//!         "audio_channels": 2
//!       },
//!       "metadata": {
//!         "title": "Speedrun night",
//!         "category": "509658"
//!       }
//!     }
//!   ]
//! }
//! ```
//!
//! Version 2 adds `stream`, the destination's stream profile (ADR-0178):
//! `null` in `canvas`, `codec`, `video_kbps` or `frame_rate` leaves that
//! choice automatic, and a destination without `stream` has every choice
//! automatic. A file is written in version 1 while no destination has a
//! profile, so a build that reads only version 1 still opens it; once
//! one has, it is written in version 2, which such a build refuses
//! rather than dropping the profiles. A `stream` this build cannot read
//! (an unknown codec, a missing field) leaves its destination automatic
//! instead of setting the whole list aside.
//!
//! Version 3 adds `metadata`, the destination's stream title and category
//! (ADR-0190). The file is written in the lowest version that holds what
//! it carries: 1 without profiles or metadata, 2 with profiles only, 3
//! once a destination has metadata, so that a build reading up to version
//! 2 refuses the file rather than dropping the titles. A `metadata` this
//! build cannot read (a title too long, a missing field) leaves its
//! destination without one.
//!
//! Version 4 adds the protocol `plugin`, whose `ingest_url` is `plugin://`
//! and the identifier of the plugin (ADR-0452). It is written once a
//! destination is one, so that an older build says the file is newer
//! instead of reading it as damaged.
//!
//! The file never holds a secret. Unknown fields are ignored when reading,
//! and are lost when the file is written again: any change that adds a
//! field must therefore raise `version`, so that an older build refuses the
//! file instead of silently dropping the field. These types are private so
//! that the domain types stay free of serde.

use openrecord_application::ports::live::upload::RELAY_DESTINATION;
use openrecord_domain::ids::{CanvasId, DestinationId};
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::metadata::StreamMetadata;
use openrecord_domain::stream::profile::{
    AudioChannels, AudioProfile, CanvasChoice, DestinationProfile, StreamCodec,
};
use openrecord_domain::stream::{Destination, Protocol};
use serde::{Deserialize, Serialize};

/// Value of the `format` field.
pub(super) const FORMAT: &str = "openrecord.destinations";

/// The newest version this build reads and writes.
pub(super) const VERSION: u64 = 4;

/// The version written while no destination has a stream profile or
/// metadata.
const VERSION_WITHOUT_PROFILES: u64 = 1;

/// The version written while destinations have profiles but none has
/// metadata; the first that reads `stream`.
const VERSION_WITH_PROFILES: u64 = 2;

/// The version written once a destination has metadata; the first that
/// reads `metadata`.
const VERSION_WITH_METADATA: u64 = 3;

/// A destination, with the stream profile and the metadata saved with it.
pub(super) type Record = (
    Destination,
    Option<DestinationProfile>,
    Option<StreamMetadata>,
);

/// The contents of a valid file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Contents {
    /// Namespace of this profile's secrets in the credential store.
    pub(super) profile: String,
    /// The destinations, in the user's order, with their profiles.
    pub(super) destinations: Vec<Record>,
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
struct FileV2 {
    format: String,
    version: u64,
    profile: String,
    destinations: Vec<DestinationV2>,
}

#[derive(Serialize, Deserialize)]
struct DestinationV2 {
    id: u64,
    platform: String,
    channel: String,
    protocol: String,
    ingest_url: Option<String>,
    enabled: bool,
    /// Read loosely: see [`parse_stream`]. Never written in version 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stream: Option<serde_json::Value>,
    /// Read loosely: see [`parse_metadata`]. Written from version 3 on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    metadata: Option<serde_json::Value>,
}

#[derive(Serialize, Deserialize)]
struct MetadataV3 {
    title: String,
    category: String,
}

#[derive(Serialize, Deserialize)]
struct StreamV2 {
    canvas: Option<u64>,
    codec: Option<String>,
    video_kbps: Option<u32>,
    frame_rate: Option<u32>,
    audio_kbps: u32,
    audio_channels: u8,
}

/// Parse a destination list.
pub(super) fn decode(bytes: &[u8]) -> Result<Contents, DecodeError> {
    let envelope: Envelope = serde_json::from_slice(bytes).map_err(|_| DecodeError::Corrupt)?;
    if envelope.format != FORMAT {
        return Err(DecodeError::Corrupt);
    }
    let version = envelope.version;
    match version {
        VERSION_WITHOUT_PROFILES..=VERSION => {}
        newer if newer > VERSION => return Err(DecodeError::Newer(newer)),
        _ => return Err(DecodeError::Corrupt),
    }
    let file: FileV2 = serde_json::from_slice(bytes).map_err(|_| DecodeError::Corrupt)?;
    if !is_profile_id(&file.profile) {
        return Err(DecodeError::Corrupt);
    }
    let mut destinations: Vec<Record> = Vec::with_capacity(file.destinations.len());
    for entry in file.destinations {
        // No destination is ever saved under 0: the relay's key is kept
        // there (ADR-0179), and would be sent to the server of this one.
        if entry.id == RELAY_DESTINATION.get()
            || destinations.iter().any(|(d, _, _)| d.id.get() == entry.id)
            || !is_platform_id(&entry.platform)
        {
            return Err(DecodeError::Corrupt);
        }
        let protocol = parse_protocol(&entry.protocol)
            .filter(|protocol| *protocol != Protocol::Plugin || version >= VERSION)
            .ok_or(DecodeError::Corrupt)?;
        // Version 1 has no profiles: a `stream` there is an unknown field.
        let profile = entry
            .stream
            .filter(|_| version >= VERSION_WITH_PROFILES)
            .and_then(parse_stream);
        // Before version 3, `metadata` is an unknown field.
        let metadata = entry
            .metadata
            .filter(|_| version >= VERSION_WITH_METADATA)
            .and_then(parse_metadata);
        destinations.push((
            Destination {
                id: DestinationId::from_raw(entry.id),
                platform: PlatformId::new(entry.platform),
                channel: entry.channel,
                protocol,
                ingest_url: entry.ingest_url,
                enabled: entry.enabled,
            },
            profile,
            metadata,
        ));
    }
    Ok(Contents {
        profile: file.profile,
        destinations,
    })
}

/// Serialise a destination list: pretty-printed, with a final newline,
/// in the lowest version that holds what it carries.
pub(super) fn encode(profile: &str, destinations: &[Record]) -> serde_json::Result<Vec<u8>> {
    let profiles = destinations.iter().any(|(_, profile, _)| profile.is_some());
    let metadata = destinations
        .iter()
        .any(|(_, _, metadata)| metadata.is_some());
    let plugins = destinations
        .iter()
        .any(|(d, _, _)| d.protocol == Protocol::Plugin);
    let file = FileV2 {
        format: FORMAT.to_owned(),
        version: if plugins {
            VERSION
        } else if metadata {
            VERSION_WITH_METADATA
        } else if profiles {
            VERSION_WITH_PROFILES
        } else {
            VERSION_WITHOUT_PROFILES
        },
        profile: profile.to_owned(),
        destinations: destinations
            .iter()
            .map(|(d, profile, metadata)| {
                Ok(DestinationV2 {
                    id: d.id.get(),
                    platform: d.platform.as_str().to_owned(),
                    channel: d.channel.clone(),
                    protocol: protocol_tag(d.protocol).to_owned(),
                    ingest_url: d.ingest_url.clone(),
                    enabled: d.enabled,
                    stream: profile
                        .as_ref()
                        .map(|profile| serde_json::to_value(stream_of(profile)))
                        .transpose()?,
                    metadata: metadata
                        .as_ref()
                        .map(|metadata| {
                            serde_json::to_value(MetadataV3 {
                                title: metadata.title().to_owned(),
                                category: metadata.category().to_owned(),
                            })
                        })
                        .transpose()?,
                })
            })
            .collect::<serde_json::Result<_>>()?,
    };
    let mut bytes = serde_json::to_vec_pretty(&file)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn stream_of(profile: &DestinationProfile) -> StreamV2 {
    StreamV2 {
        canvas: match profile.canvas {
            CanvasChoice::Automatic => None,
            CanvasChoice::Canvas(id) => Some(id.get()),
        },
        codec: profile.codec.map(|codec| codec_tag(codec).to_owned()),
        video_kbps: profile.video_kbps,
        frame_rate: profile.frame_rate,
        audio_kbps: profile.audio.bitrate_kbps,
        audio_channels: profile.audio.channels.count(),
    }
}

/// The profile in `value`, or `None` when it is not one this build reads.
/// The values are checked when the profile is used, not here.
fn parse_stream(value: serde_json::Value) -> Option<DestinationProfile> {
    let stream: StreamV2 = serde_json::from_value(value).ok()?;
    let canvas = match stream.canvas {
        None => CanvasChoice::Automatic,
        Some(0) => return None,
        Some(id) => CanvasChoice::Canvas(CanvasId::from_raw(id)),
    };
    let codec = match stream.codec.as_deref() {
        None => None,
        Some(tag) => Some(parse_codec(tag)?),
    };
    let channels = AudioChannels::ALL
        .into_iter()
        .find(|channels| channels.count() == stream.audio_channels)?;
    Some(DestinationProfile {
        canvas,
        codec,
        video_kbps: stream.video_kbps,
        frame_rate: stream.frame_rate,
        audio: AudioProfile {
            bitrate_kbps: stream.audio_kbps,
            channels,
        },
    })
}

/// The metadata in `value`, or `None` when it is not metadata this build
/// reads or its values are out of bounds.
fn parse_metadata(value: serde_json::Value) -> Option<StreamMetadata> {
    let metadata: MetadataV3 = serde_json::from_value(value).ok()?;
    StreamMetadata::new(&metadata.title, &metadata.category).ok()
}

fn codec_tag(codec: StreamCodec) -> &'static str {
    match codec {
        StreamCodec::H264 => "h264",
        StreamCodec::Hevc => "hevc",
        StreamCodec::Av1 => "av1",
    }
}

fn parse_codec(tag: &str) -> Option<StreamCodec> {
    StreamCodec::ALL
        .into_iter()
        .find(|codec| codec_tag(*codec) == tag)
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
        Protocol::Plugin => "plugin",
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

    fn records(destinations: Vec<Destination>) -> Vec<Record> {
        destinations.into_iter().map(|d| (d, None, None)).collect()
    }

    #[test]
    fn encode_then_decode_round_trips() {
        let bytes = encode("0123456789abcdef", &records(sample())).unwrap();
        assert_eq!(bytes.last(), Some(&b'\n'));
        let contents = decode(&bytes).unwrap();
        assert_eq!(contents.profile, "0123456789abcdef");
        assert_eq!(contents.destinations, records(sample()));
    }

    fn version_of(bytes: &[u8]) -> u64 {
        serde_json::from_slice::<serde_json::Value>(bytes).unwrap()["version"]
            .as_u64()
            .unwrap()
    }

    #[test]
    fn a_list_without_profiles_is_written_in_version_1_without_stream() {
        let bytes = encode("0123456789abcdef", &records(sample())).unwrap();
        assert_eq!(version_of(&bytes), 1);
        assert!(!String::from_utf8(bytes).unwrap().contains("stream"));
    }

    #[test]
    fn profiles_round_trip_in_version_2() {
        let custom = DestinationProfile {
            canvas: CanvasChoice::Canvas(CanvasId::from_raw(2)),
            codec: Some(StreamCodec::Av1),
            video_kbps: Some(4500),
            frame_rate: Some(30),
            audio: AudioProfile {
                bitrate_kbps: 128,
                channels: AudioChannels::Mono,
            },
        };
        let automatic_audio = DestinationProfile {
            audio: AudioProfile {
                bitrate_kbps: 320,
                channels: AudioChannels::Stereo,
            },
            ..DestinationProfile::default()
        };
        let mut list = records(sample());
        list[0].1 = Some(automatic_audio);
        list[1].1 = Some(custom);
        let bytes = encode("0123456789abcdef", &list).unwrap();
        assert_eq!(version_of(&bytes), 2);
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            value["destinations"][1]["stream"],
            serde_json::json!({
                "canvas": 2,
                "codec": "av1",
                "video_kbps": 4500,
                "frame_rate": 30,
                "audio_kbps": 128,
                "audio_channels": 1
            })
        );
        assert_eq!(
            value["destinations"][0]["stream"]["canvas"],
            serde_json::Value::Null
        );
        assert_eq!(decode(&bytes).unwrap().destinations, list);
        for codec in StreamCodec::ALL {
            assert_eq!(parse_codec(codec_tag(codec)), Some(codec));
        }
    }

    #[test]
    fn a_stream_this_build_cannot_read_leaves_its_destination_automatic() {
        let stream = "\"stream\":{\"canvas\":null,\"codec\":null,\"video_kbps\":null,\"frame_rate\":null,\"audio_kbps\":160,\"audio_channels\":2}";
        let good = ENTRY.replace("\"enabled\"", &format!("{stream},\"enabled\""));
        let v2 = |body: &str| {
            String::from_utf8(file(body))
                .unwrap()
                .replace("\"version\":1", "\"version\":2")
                .into_bytes()
        };
        let read = decode(&v2(&good)).unwrap();
        assert_eq!(read.destinations[0].1, Some(DestinationProfile::default()));
        for broken in [
            good.replace("\"codec\":null", "\"codec\":\"vvc\""),
            good.replace("\"canvas\":null", "\"canvas\":0"),
            good.replace("\"audio_channels\":2", "\"audio_channels\":6"),
            good.replace(",\"audio_kbps\":160", ""),
            good.replace(stream, "\"stream\":\"fast\""),
        ] {
            let read = decode(&v2(&broken)).unwrap();
            assert_eq!(read.destinations.len(), 1, "{broken}");
            assert_eq!(read.destinations[0].1, None, "{broken}");
        }
        // In version 1, `stream` is an unknown field and is not read.
        let read = decode(&file(&good)).unwrap();
        assert_eq!(read.destinations[0].1, None);
    }

    #[test]
    fn metadata_round_trips_in_version_3_with_or_without_profiles() {
        let mut list = records(sample());
        list[1].2 = Some(StreamMetadata::new("\"Night\" run \\ 配信", "509658").unwrap());
        let bytes = encode("0123456789abcdef", &list).unwrap();
        assert_eq!(version_of(&bytes), 3);
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            value["destinations"][1]["metadata"],
            serde_json::json!({ "title": "\"Night\" run \\ 配信", "category": "509658" })
        );
        assert!(value["destinations"][0].get("metadata").is_none());
        assert!(value["destinations"][1].get("stream").is_none());
        assert_eq!(decode(&bytes).unwrap().destinations, list);

        list[0].1 = Some(DestinationProfile::default());
        let bytes = encode("0123456789abcdef", &list).unwrap();
        assert_eq!(version_of(&bytes), 3);
        assert_eq!(decode(&bytes).unwrap().destinations, list);

        // Without metadata, profiles alone stay in version 2.
        list[1].2 = None;
        let bytes = encode("0123456789abcdef", &list).unwrap();
        assert_eq!(version_of(&bytes), 2);
        assert_eq!(decode(&bytes).unwrap().destinations, list);
    }

    #[test]
    fn a_plugin_round_trips_in_version_4_and_is_no_destination_before() {
        let mut list = records(sample());
        list[1].0.platform = PlatformId::new("plugin");
        list[1].0.protocol = Protocol::Plugin;
        list[1].0.ingest_url = Some("plugin://org.example.relay".into());
        let bytes = encode("0123456789abcdef", &list).unwrap();
        assert_eq!(version_of(&bytes), 4);
        assert_eq!(decode(&bytes).unwrap().destinations, list);
        list[0].1 = Some(DestinationProfile::default());
        list[0].2 = Some(StreamMetadata::new("Night run", "509658").unwrap());
        let bytes = encode("0123456789abcdef", &list).unwrap();
        assert_eq!(version_of(&bytes), 4);
        assert_eq!(decode(&bytes).unwrap().destinations, list);

        let older = String::from_utf8(bytes)
            .unwrap()
            .replace("\"version\": 4", "\"version\": 3");
        assert_eq!(decode(older.as_bytes()), Err(DecodeError::Corrupt));
    }

    #[test]
    fn metadata_this_build_cannot_read_is_dropped_alone() {
        let metadata = "\"metadata\":{\"title\":\"Hello\",\"category\":\"33\"}";
        let good = ENTRY.replace("\"enabled\"", &format!("{metadata},\"enabled\""));
        let in_version = |body: &str, version: u64| {
            String::from_utf8(file(body))
                .unwrap()
                .replace("\"version\":1", &format!("\"version\":{version}"))
                .into_bytes()
        };
        let read = decode(&in_version(&good, 3)).unwrap();
        assert_eq!(
            read.destinations[0].2,
            Some(StreamMetadata::new("Hello", "33").unwrap())
        );
        let long = "x".repeat(openrecord_domain::stream::metadata::TITLE_MAX_CHARS + 1);
        for broken in [
            good.replace("Hello", &long),
            good.replace("Hello", "two\\nlines"),
            good.replace("\"33\"", "33"),
            good.replace(",\"category\":\"33\"", ""),
            good.replace(metadata, "\"metadata\":[]"),
        ] {
            let read = decode(&in_version(&broken, 3)).unwrap();
            assert_eq!(read.destinations.len(), 1, "{broken}");
            assert_eq!(read.destinations[0].2, None, "{broken}");
        }
        // In versions 1 and 2, `metadata` is an unknown field.
        for version in [1, 2] {
            let read = decode(&in_version(&good, version)).unwrap();
            assert_eq!(read.destinations[0].2, None, "version {version}");
        }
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
        let v2 = String::from_utf8(file(&body))
            .unwrap()
            .replace("\"version\":1", "\"version\":2");
        assert_eq!(decode(v2.as_bytes()).unwrap().destinations.len(), 1);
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
        let bytes = b"{\"format\":\"openrecord.destinations\",\"version\":5,\"profile\":7}";
        assert_eq!(decode(bytes), Err(DecodeError::Newer(5)));
    }

    #[test]
    fn profile_ids_are_sixteen_lower_case_hex_digits() {
        assert!(is_profile_id("0123456789abcdef"));
        assert!(!is_profile_id("0123456789abcde"));
        assert!(!is_profile_id("0123456789abcdeg"));
        assert!(!is_profile_id("0123456789ABCDEF"));
    }
}
