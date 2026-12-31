//! Malformed and randomized plugin input (`docs/security/fuzzing.md`):
//! the package manifest and the framed messages a plugin process writes
//! to the host over its standard output (ADR-0215), which the host must
//! treat as hostile.
//!
//! The seeds are the manifests of ADR-0064 and streams of every message
//! of protocol 1, written with this crate's own frame writer. Half of
//! the stream mutations change the JSON of one frame and write its
//! length again, so they reach the message decoder rather than stopping
//! at a broken length. Each input must be read or refused without a
//! panic or a hang, and a frame never makes the reader hold more than a
//! few times [`MAX_FRAME_BYTES`], or 32 times when it is full of the small
//! objects of a list.

#[path = "../../../tests/fuzz/alloc.rs"]
mod alloc;
#[path = "../../../tests/fuzz/harness.rs"]
mod harness;
#[path = "../../../tests/fuzz/json.rs"]
mod json;

use std::io::Cursor;

use harness::Rng;
use openrecord_domain::plugin::PluginVersion;
use openrecord_plugins::manifest::{decode, MAX_MANIFEST_BYTES};
use openrecord_plugins::protocol::media::{StreamAudio, StreamVideo};
use openrecord_plugins::protocol::{
    read_frame, write_frame, Call, HostMessage, OfferedAction, Outcome, Playing, PluginMessage,
    Refusal, MAX_FRAME_BYTES, PROTOCOL_VERSION,
};
use openrecord_plugins::registry::RegistryIndex;
use openrecord_plugins::signature::{Signed, SigningKey};
use openrecord_plugins::trust::{Registry, TrustStore};

#[global_allocator]
static ALLOCATOR: alloc::Counting = alloc::Counting;

const ITERATIONS: usize = 4000;

const HASH: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

fn manifests() -> Vec<Vec<u8>> {
    let component = serde_json::json!({
        "format": "openrecord.plugin",
        "version": 1,
        "id": "org.example.chat-filter",
        "name": "Chat filter",
        "plugin_version": "1.2.0",
        "publisher": "Example",
        "license": "MIT",
        "kind": "component",
        "host_api": "0.1.0",
        "capabilities": ["read-chat", {"storage": {"quota_bytes": 1_048_576}}],
        "limits": {"memory_bytes": 67_108_864, "call_budget_ms": 50},
        "entry": {"any": "plugin.wasm"},
        "files": [{"path": "plugin.wasm", "size": 412_345, "sha256": HASH}]
    });
    let media = serde_json::json!({
        "format": "openrecord.plugin",
        "version": 1,
        "id": "org.example.denoise",
        "name": "Denoise",
        "plugin_version": "0.3.1",
        "publisher": "Example",
        "license": "Apache-2.0",
        "kind": "media-process",
        "host_api": "0.1.0",
        "capabilities": ["audio-effect"],
        "entry": {
            "windows-x86_64": "bin/denoise.exe",
            "linux-x86_64": "bin/denoise"
        },
        "files": [
            {"path": "bin/denoise.exe", "size": 1, "sha256": HASH},
            {"path": "bin/denoise", "size": 2, "sha256": HASH},
            {"path": "LICENSE", "size": 3, "sha256": HASH}
        ]
    });
    [component, media]
        .iter()
        .map(|value| serde_json::to_vec(value).unwrap())
        .collect()
}

#[test]
fn fuzz_plugin_manifests() {
    let seeds = manifests();
    for seed in &seeds {
        decode(seed).unwrap();
    }
    json::check("plugin manifest", seeds, ITERATIONS, |input| {
        alloc::bounded("manifest", 16 * MAX_MANIFEST_BYTES, || {
            let _ = decode(input);
        });
    });
}

fn plugin_stream() -> Vec<u8> {
    let messages = [
        PluginMessage::Welcome {
            protocol: PROTOCOL_VERSION,
            plugin_id: "org.example.tone".into(),
            plugin_version: "1.0.0".into(),
        },
        PluginMessage::Pong { seq: 7 },
        PluginMessage::Request {
            id: 1,
            call: Call::Notify { text: "hi".into() },
        },
        PluginMessage::Request {
            id: 2,
            call: Call::Store {
                key: "a.b".into(),
                value: "c".into(),
            },
        },
        PluginMessage::Log {
            text: "line".into(),
        },
        PluginMessage::Request {
            id: 3,
            call: Call::ShowText { text: "a".into() },
        },
        PluginMessage::VideoFrame {
            seq: 1,
            width: 64,
            height: 36,
            bytes: 9216,
        },
        PluginMessage::NoFrame { seq: 2 },
        PluginMessage::AudioBlock { seq: 3, bytes: 8 },
        PluginMessage::FilteredFrame { seq: 5, bytes: 16 },
        PluginMessage::SoundBlock {
            seq: 4,
            sample_rate: 48_000,
            channels: 2,
            bytes: 7_680,
        },
        PluginMessage::Request {
            id: 4,
            call: Call::OfferActions {
                actions: vec![OfferedAction {
                    id: "start".into(),
                    label: [("en".into(), "Start".into())].into(),
                }],
            },
        },
        PluginMessage::Goodbye {},
    ];
    let mut bytes = Vec::new();
    for message in &messages {
        write_frame(&mut bytes, message).unwrap();
    }
    bytes
}

fn host_stream() -> Vec<u8> {
    let messages = [
        HostMessage::Hello {
            protocol: PROTOCOL_VERSION,
            host_api: "0.1.0".into(),
            plugin_id: "org.example.tone".into(),
            granted: vec!["notify".into(), "storage".into()],
        },
        HostMessage::Ping { seq: 7 },
        HostMessage::Reply {
            id: 3,
            outcome: Outcome::Done,
        },
        HostMessage::Reply {
            id: 4,
            outcome: Outcome::Refused(Refusal::OverQuota),
        },
        HostMessage::DrawFrame {
            seq: 1,
            time_us: 5,
            picture: None,
        },
        HostMessage::ProcessAudio {
            seq: 2,
            sample_rate: 48_000,
            channels: 2,
            instance: Some(1),
            bytes: 8,
        },
        HostMessage::EndAudio { instance: 1 },
        HostMessage::FilterFrame {
            seq: 3,
            instance: 1,
            time_us: 5,
            width: 2,
            height: 2,
            bytes: 16,
        },
        HostMessage::EndFilter { instance: 1 },
        HostMessage::EndPicture { picture: 2 },
        HostMessage::StreamStart {
            video: StreamVideo {
                codec: "h264".into(),
                width: 1920,
                height: 1080,
                fps_num: 60,
                fps_den: 1,
                framing: "annex-b".into(),
                config: "0164".into(),
            },
            audio: vec![StreamAudio {
                codec: "aac".into(),
                sample_rate: 48_000,
                channels: 2,
                config: "1190".into(),
            }],
        },
        HostMessage::Packet {
            audio_track: Some(0),
            pts_us: 1,
            dts_us: 0,
            keyframe: true,
            bytes: 9,
        },
        HostMessage::StreamEnd {},
        HostMessage::NowPlaying {
            playing: Some(Playing {
                player: "Player".into(),
                title: "Title".into(),
                artist: "Artist".into(),
                album: String::new(),
                playing: true,
                position_ms: 5,
                duration_ms: 9,
                at_us: 7,
            }),
            art_bytes: 12,
        },
        HostMessage::Action {
            action: "start".into(),
        },
        HostMessage::Scenes {
            active: Some("Game".into()),
            names: vec!["Game".into(), "Pause".into()],
        },
        HostMessage::Shutdown {},
    ];
    let mut bytes = Vec::new();
    for message in &messages {
        write_frame(&mut bytes, message).unwrap();
    }
    bytes
}

/// The frames of `stream`: each body, as far as the lengths hold.
fn frames(stream: &[u8]) -> Vec<Vec<u8>> {
    let mut bodies = Vec::new();
    let mut at = 0;
    while let Some(header) = stream.get(at..at + 4) {
        let len = u32::from_le_bytes(header.try_into().unwrap()) as usize;
        let Some(body) = stream.get(at + 4..at + 4 + len) else {
            break;
        };
        bodies.push(body.to_vec());
        at += 4 + len;
    }
    bodies
}

/// `stream` with the JSON of one frame mutated and its length written
/// again.
fn mutate_frame(rng: &mut Rng, stream: &[u8]) -> Vec<u8> {
    let mut bodies = frames(stream);
    if bodies.is_empty() {
        return harness::mutate(rng, stream);
    }
    let at = rng.below(bodies.len());
    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bodies[at]) {
        bodies[at] = json::mutate(rng, &value);
    }
    let mut out = Vec::new();
    for body in bodies {
        out.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
        out.extend_from_slice(&body);
    }
    out
}

/// Reads every frame of `input` as `M`, as the host's reader thread
/// does, until the stream ends or a frame is refused.
fn read_all<M: serde::de::DeserializeOwned>(input: &[u8]) -> Vec<M> {
    let mut cursor = Cursor::new(input);
    let mut read = Vec::new();
    while let Ok(Some(message)) = read_frame::<_, M>(&mut cursor) {
        read.push(message);
    }
    read
}

#[test]
fn fuzz_plugin_messages_read_by_the_host() {
    let seed = plugin_stream();
    assert_eq!(read_all::<PluginMessage>(&seed).len(), 13);
    harness::check_with(
        "plugin messages",
        vec![seed],
        harness::MAX_TRUNCATIONS,
        ITERATIONS,
        |rng, stream| {
            if rng.chance(50) {
                mutate_frame(rng, stream)
            } else {
                harness::mutate(rng, stream)
            }
        },
        |input| {
            // A frame full of offered actions or settings takes more as
            // values than as text, but no more than this.
            alloc::bounded("plugin frames", 32 * MAX_FRAME_BYTES, || {
                for message in read_all::<PluginMessage>(input) {
                    if let PluginMessage::Request { call, .. } = message {
                        let _ = call.is_well_formed();
                    }
                }
            });
        },
    );
}

#[test]
fn fuzz_host_messages_read_by_a_plugin() {
    let seed = host_stream();
    assert_eq!(read_all::<HostMessage>(&seed).len(), 17);
    harness::check_with(
        "host messages",
        vec![seed],
        harness::MAX_TRUNCATIONS,
        ITERATIONS,
        |rng, stream| {
            if rng.chance(50) {
                mutate_frame(rng, stream)
            } else {
                harness::mutate(rng, stream)
            }
        },
        |input| {
            // A frame full of repeated audio tracks takes more as values
            // than as text, but no more than this.
            alloc::bounded("host frames", 32 * MAX_FRAME_BYTES, || {
                for message in read_all::<HostMessage>(input) {
                    let _ = message.payload_bytes();
                }
            });
        },
    );
}

/// A frame that announces 4 GiB is refused from its header.
#[test]
fn a_frame_announcing_more_than_the_limit_is_refused_from_its_header() {
    let input = [0xFF, 0xFF, 0xFF, 0xFF, b'{'];
    alloc::bounded("a lying frame", 1024, || {
        assert!(read_frame::<_, PluginMessage>(&mut Cursor::new(&input[..])).is_err());
    });
}

/// A registry's index as its own key signs it, so that every case is read
/// past the signature: what a registry, or whoever took its key, can send.
#[test]
fn fuzz_a_signed_registry_index() {
    const NOW: u64 = 1_800_000_000;
    let key = SigningKey::from_seed(&[1; 32]);
    let trust = TrustStore::new(
        Some(Registry {
            url: "https://plugins.example.org/".into(),
            keys: vec![key.public_key()],
        }),
        Vec::new(),
    )
    .expect("a trust store");
    let digest = "a".repeat(64);
    let publisher = SigningKey::from_seed(&[2; 32]).public_key().to_hex();
    let index = serde_json::json!({
        "format": "openrecord.plugin-index", "version": 1, "sequence": 5, "expires": NOW + 60,
        "plugins": [
            {"id": "org.example.notes", "publisher_key": publisher, "name": "Notes",
             "publisher": "Example", "summary": "Shows notes.", "category": "widget",
             "versions": [{"version": "1.0.0", "manifest_sha256": digest, "revoked": true},
                          {"version": "1.1.0", "manifest_sha256": digest}]},
            {"id": "org.example.other", "publisher_key": publisher, "revoked": true,
             "versions": []}
        ]
    });
    let index = serde_json::to_vec(&index).expect("an index");
    let read = move |bytes: &[u8]| {
        let signature = key.sign(Signed::Index, bytes).encode();
        RegistryIndex::verify(bytes, &signature, &trust, NOW, None)
    };
    assert_eq!(read(&index).expect("the seed").plugins().len(), 2);
    json::check(
        "registry index",
        vec![index],
        ITERATIONS / 4,
        move |input| {
            if let Ok(index) = read(input) {
                assert!(index.expires() > NOW);
                for (plugin, listing) in index.browsed() {
                    let _ = index.is_revoked(&plugin.id, PluginVersion::new(1, 0, 0));
                    assert!(!listing.name.chars().any(char::is_control));
                }
            }
        },
    );
}
