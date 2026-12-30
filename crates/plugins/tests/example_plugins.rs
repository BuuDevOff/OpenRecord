//! The plugin templates of `docs/guide/plugin-sdk.md` (`TASK.md` 12.5),
//! end to end: each is built from `templates/plugins`, packaged and signed
//! as its author would,
//! reviewed, installed and enabled by the package host, and run under its
//! supervisor while the test uses it as Open Record does (ADR-0306): it
//! asks the source for pictures, reads the widget's text, has the effect
//! process sound, the filter a picture, and hands the destination a stream.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use openrecord_application::ports::plugin_host::{PluginHostPort, PluginStatus, SignatureState};
use openrecord_domain::plugin::{Capability, PluginId};
use openrecord_media_core::{Timestamp, VideoFrame};
use openrecord_plugins::host::{HostConfig, PackageHost};
use openrecord_plugins::manifest::Target;
use openrecord_plugins::media::{PluginMedia, Shown};
use openrecord_plugins::pack::pack;
use openrecord_plugins::protocol::media::{StreamAudio, StreamVideo};
use openrecord_plugins::protocol::{Call, Outcome};
use openrecord_plugins::signature::{PublicKey, SigningKey};
use openrecord_plugins::supervisor::CallHandler;
use openrecord_plugins::trust::{Publisher, TrustStore};

/// How long a test waits for the plugin's calls before it fails.
const PATIENCE: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
struct Recorder {
    calls: Vec<Call>,
}

impl CallHandler for Recorder {
    fn call(&mut self, _plugin: &PluginId, call: &Call) -> Outcome {
        self.calls.push(call.clone());
        Outcome::Done
    }

    fn log(&mut self, _plugin: &PluginId, _text: &str) {}
}

impl Recorder {
    fn stored(&self, wanted: &str) -> Option<&str> {
        self.calls.iter().rev().find_map(|call| match call {
            Call::Store { key, value } if key == wanted => Some(value.as_str()),
            _ => None,
        })
    }

    fn notified(&self, wanted: &str) -> bool {
        self.calls
            .iter()
            .any(|call| matches!(call, Call::Notify { text } if text == wanted))
    }
}

fn publisher() -> SigningKey {
    SigningKey::from_seed(&[42; 32])
}

/// A fresh folder for one example under the test target's folder.
fn folder(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("example-plugins")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

/// The description of a template, `templates/plugins/<name>/plugin.json`.
fn description(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../templates/plugins")
        .join(name)
        .join("plugin.json")
}

/// Trust what `key` signs for the examples' identifiers.
fn trusting(key: PublicKey) -> TrustStore {
    TrustStore::new(
        None,
        vec![Publisher {
            name: "Open Record examples".into(),
            key,
            id_prefix: Some("org.openrecord.example.".into()),
        }],
    )
    .unwrap()
}

/// Package the template `name`, built as `program`, and sign it, then
/// review, install and enable it, and poll it, handing `use_it` the
/// plugin's media and its data folder each time it runs, until it is done.
fn run_example(
    name: &str,
    program: &str,
    mut use_it: impl FnMut(&Recorder, &PluginMedia, &Path) -> bool,
) -> Recorder {
    let root = folder(name);
    let package = pack(
        &description(name),
        &[(Target::current().unwrap(), PathBuf::from(program))],
        &root.join("package"),
        &publisher(),
    )
    .unwrap();
    let host = PackageHost::open(HostConfig::new(
        root.join("data"),
        trusting(publisher().public_key()),
    ))
    .unwrap();
    let review = host.review(&package).unwrap();
    assert_eq!(review.signature, SignatureState::TrustedKey);
    let plugin_id = review.manifest.id.clone();
    let capabilities = review.manifest.capabilities.clone();
    let installed = host.install(review, &capabilities).unwrap();
    assert_eq!(installed.status, PluginStatus::Disabled);
    host.set_enabled(&plugin_id, true).unwrap();

    let media = host.media(&plugin_id);
    let data = host.data_folder(&plugin_id);
    let mut recorder = Recorder::default();
    let deadline = Instant::now() + PATIENCE;
    loop {
        host.poll(&mut recorder);
        let status = host.installed().unwrap()[0].status;
        // A heartbeat missed on a loaded machine is a fault the host
        // recovers from by a restart; four in a row would quarantine it.
        assert_ne!(status, PluginStatus::Quarantined, "{name}");
        if status == PluginStatus::Running && use_it(&recorder, &media, &data) {
            break;
        }
        assert!(Instant::now() < deadline, "{name}: {:?}", recorder.calls);
        std::thread::sleep(Duration::from_millis(10));
    }
    host.set_enabled(&plugin_id, false).unwrap();
    assert_eq!(host.installed().unwrap()[0].status, PluginStatus::Disabled);
    assert!(matches!(media.shown().1, Shown::Nothing), "{name}");
    host.uninstall(&plugin_id, true).unwrap();
    assert_eq!(host.installed().unwrap(), []);
    let _ = std::fs::remove_dir_all(&root);
    recorder
}

/// The first column of the white bar in a picture of the source example.
fn bar(picture: &VideoFrame) -> usize {
    let VideoFrame::Cpu {
        data,
        width,
        height,
        ..
    } = picture
    else {
        panic!("a picture in memory");
    };
    assert_eq!((*width, *height), (64, 36));
    let (rows, _) = data.as_chunks::<{ 64 * 4 }>();
    assert!(rows.iter().all(|row| *row == rows[0]));
    assert!(data.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255));
    rows[0]
        .as_chunks::<4>()
        .0
        .iter()
        .position(|pixel| pixel[0] == 255)
        .expect("a bar")
}

#[test]
fn the_source_example_draws_the_picture_of_the_time_asked_for() {
    let times = [Duration::ZERO, Duration::from_millis(500)];
    let mut bars = Vec::new();
    let mut asked = None;
    let recorder = run_example(
        "source",
        env!("CARGO_BIN_EXE_openrecord-plugin-example-source"),
        |recorder, media, _| {
            if let (revision, Shown::Picture(picture)) = media.shown() {
                if asked.is_some_and(|before| revision > before) {
                    bars.push(bar(&picture));
                    asked = None;
                }
            }
            if asked.is_none() && bars.len() < times.len() {
                let before = media.revision();
                if media.want_picture(times[bars.len()]).is_ok() {
                    asked = Some(before);
                }
            }
            bars.len() == times.len() && recorder.notified("Test pattern ready")
        },
    );
    // 60 pixels a second: 30 pixels on after half a second.
    assert_eq!(bars, [0, 30]);
    assert!(recorder.notified("Test pattern ready"));
}

#[test]
fn the_audio_effect_example_halves_the_level() {
    let dry: Vec<f32> = (0..960_u16)
        .map(|n| (std::f32::consts::TAU * 1_000.0 * f32::from(n / 2) / 48_000.0).sin())
        .collect();
    let mut wet = Vec::new();
    run_example(
        "audio-effect",
        env!("CARGO_BIN_EXE_openrecord-plugin-example-audio-effect"),
        |_, media, _| {
            let mut block = dry.clone();
            // The time a loaded machine may take, not the time of a block.
            let done = media.process_audio(0, 48_000, 2, &mut block, Duration::from_secs(1));
            wet = block;
            done.is_ok()
        },
    );
    assert_eq!(wet.len(), dry.len());
    for (wet, dry) in wet.iter().zip(&dry) {
        assert!((wet - dry * 0.5).abs() < f32::EPSILON, "{wet} of {dry}");
    }
}

#[test]
fn the_video_filter_example_gives_the_picture_back_in_gray() {
    // Red, green, blue and a half transparent white.
    let colours = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 255, 128],
    ];
    let mut gray = Vec::new();
    run_example(
        "video-filter",
        env!("CARGO_BIN_EXE_openrecord-plugin-example-video-filter"),
        |_, media, _| {
            let (picture, patience) = (colours.concat(), Duration::from_secs(1));
            let filtered = media.filter_picture(0, (2, 2), picture, Duration::ZERO, patience);
            gray = filtered.unwrap_or_default();
            !gray.is_empty()
        },
    );
    let wanted = [
        [53, 53, 53, 255],
        [182, 182, 182, 255],
        [18, 18, 18, 255],
        [255, 255, 255, 128],
    ];
    assert_eq!(gray, wanted.concat());
}

#[test]
fn the_widget_example_shows_its_count_of_heartbeats() {
    let mut shown = Vec::new();
    run_example(
        "widget",
        env!("CARGO_BIN_EXE_openrecord-plugin-example-widget"),
        |_, media, _| {
            // Asked for a picture as any source, it answers that it has
            // none before its first text.
            let _ = media.want_picture(Duration::ZERO);
            if let Shown::Text(text) = media.shown().1 {
                if shown.last() != Some(&text) {
                    shown.push(text);
                }
            }
            shown.last().is_some_and(|text| **text == *"Ticks: 3")
        },
    );
    for text in &shown {
        assert!(text.starts_with("Ticks: "), "{text}");
    }
}

fn packet(data: &[u8], at_ms: i64, is_video: bool) -> EncodedPacket {
    EncodedPacket {
        video_codec: is_video.then_some(VideoCodec::H264),
        framing: PacketFraming::AnnexB,
        data: data.to_vec().into(),
        pts: Timestamp::from_nanos(at_ms * 1_000_000),
        dts: Timestamp::from_nanos(at_ms * 1_000_000),
        is_keyframe: at_ms == 0,
    }
}

#[test]
fn the_destination_example_receives_the_stream_it_is_handed() {
    let video = [vec![1_u8; 100_000], vec![2; 5], vec![3; 70_000]];
    let mut handed = false;
    let mut written = Vec::new();
    let recorder = run_example(
        "destination",
        env!("CARGO_BIN_EXE_openrecord-plugin-example-destination"),
        |recorder, media, data| {
            if !handed {
                let described = media.start_stream(
                    StreamVideo {
                        codec: "h264".into(),
                        width: 1920,
                        height: 1080,
                        fps_num: 60,
                        fps_den: 1,
                        framing: "annex-b".into(),
                        config: String::new(),
                    },
                    vec![StreamAudio {
                        codec: "aac".into(),
                        sample_rate: 48_000,
                        channels: 2,
                        config: "1190".into(),
                    }],
                );
                if described.is_err() {
                    return false;
                }
                for (at, data) in (0..).zip(&video) {
                    media
                        .send_packet(packet(data, at * 16, true), None)
                        .unwrap();
                }
                media
                    .send_packet(packet(&[9; 300], 0, false), Some(0))
                    .unwrap();
                media.end_stream();
                handed = true;
            }
            written = std::fs::read(data.join("stream.bin")).unwrap_or_default();
            recorder.stored("audio-packets").is_some()
        },
    );
    assert_eq!(recorder.stored("video-packets"), Some("3"));
    assert_eq!(recorder.stored("audio-packets"), Some("1"));
    assert!(written == video.concat(), "{} bytes", written.len());
}

/// Run the packaging tool with `args`, and return what it said.
fn tool(args: &[&str]) -> Result<String, String> {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_openrecord-plugin-pack"))
        .args(args)
        .output()
        .unwrap();
    let said = |bytes| String::from_utf8(bytes).unwrap().trim().to_owned();
    if output.status.success() {
        Ok(said(output.stdout))
    } else {
        Err(said(output.stderr))
    }
}

/// Each template becomes a repository of its own.
#[test]
fn every_template_keeps_the_signing_key_out_of_git() {
    let mut checked = 0;
    let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/plugins")];
    while let Some(folder) = folders.pop() {
        if folder.join("plugin.json").exists() {
            let ignored = std::fs::read_to_string(folder.join(".gitignore")).unwrap_or_default();
            assert!(ignored.lines().any(|line| line == "*.seed"), "{folder:?}");
            checked += 1;
            continue;
        }
        let inside = std::fs::read_dir(folder).unwrap();
        folders.extend(
            inside
                .map(|entry| entry.unwrap().path())
                .filter(|path| path.is_dir()),
        );
    }
    assert!(checked >= 17, "{checked} templates");
}

#[test]
fn the_packaging_tool_makes_a_key_and_a_package_the_host_accepts() {
    let root = folder("tool");
    let at = |name: &str| root.join(name).to_str().unwrap().to_owned();
    let (seed, package) = (at("publisher.seed"), at("package"));
    let said = tool(&["new-key", &seed]).unwrap();
    let key = PublicKey::from_hex(said.strip_prefix("public key: ").unwrap()).unwrap();
    // A key is never written over another.
    tool(&["new-key", &seed]).unwrap_err();

    let description = description("destination");
    let program = env!("CARGO_BIN_EXE_openrecord-plugin-example-destination");
    let here = Target::current().unwrap();
    let pack = [
        "pack",
        description.to_str().unwrap(),
        &seed,
        &package,
        &format!("{here}={program}"),
    ];
    tool(&pack).unwrap();
    tool(&pack).unwrap_err();
    assert!(tool(&["pack"]).unwrap_err().starts_with("usage:"));

    let host = PackageHost::open(HostConfig::new(root.join("data"), trusting(key))).unwrap();
    let review = host.review(Path::new(&package)).unwrap();
    assert_eq!(review.signature, SignatureState::TrustedKey);
    assert_eq!(
        review.manifest.capabilities,
        [
            Capability::StreamOutput,
            Capability::Storage { quota_bytes: 4096 }
        ]
    );
    let _ = std::fs::remove_dir_all(&root);
}
