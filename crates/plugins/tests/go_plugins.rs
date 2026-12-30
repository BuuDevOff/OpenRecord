//! The Go kit (`sdk/go`) and its templates (`templates/plugins/go`), end to
//! end: each program is built with `go build`, packaged and signed as its
//! author would, then reviewed, installed, enabled and run by the package
//! host, which uses it as Open Record does.
//!
//! Without the `go` command the tests say so and check nothing, unless
//! `OPENRECORD_REQUIRE_GO` is `1`, as in CI. Nothing is downloaded.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use openrecord_application::ports::plugin_host::{PluginHostPort, PluginStatus, SignatureState};
use openrecord_domain::plugin::PluginId;
use openrecord_media_core::{Timestamp, VideoFrame};
use openrecord_plugins::host::{HostConfig, PackageHost};
use openrecord_plugins::manifest::Target;
use openrecord_plugins::media::{PluginMedia, Shown};
use openrecord_plugins::pack::pack;
use openrecord_plugins::protocol::media::StreamVideo;
use openrecord_plugins::protocol::settings::{Audience, OnAir};
use openrecord_plugins::protocol::{Call, Outcome};
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::supervisor::CallHandler;
use openrecord_plugins::trust::{Publisher, TrustStore};

/// How long a test waits for the plugin before it fails.
const PATIENCE: Duration = Duration::from_secs(60);

/// What a plugin asked for.
#[derive(Debug, Default)]
struct Recorder {
    calls: Vec<Call>,
    lines: Vec<String>,
}

impl CallHandler for Recorder {
    fn call(&mut self, _plugin: &PluginId, call: &Call) -> Outcome {
        self.calls.push(call.clone());
        Outcome::Done
    }

    fn log(&mut self, _plugin: &PluginId, text: &str) {
        self.lines.push(text.to_owned());
    }
}

impl Recorder {
    fn stored(&self, wanted: &str) -> Option<&str> {
        self.calls.iter().rev().find_map(|call| match call {
            Call::Store { key, value } if key == wanted => Some(value.as_str()),
            _ => None,
        })
    }
}

/// The files of `fixtures/go-plugin` in its data folder; none of a template.
struct Left {
    stream: Option<Vec<u8>>,
    stopped: Option<String>,
}

fn templates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/plugins/go")
}

/// The program of the Go module in `source`, built into `root`; `None`
/// without the `go` command, where the test may be skipped.
fn build(source: &Path, root: &Path) -> Option<PathBuf> {
    let program = root.join(format!("plugin{}", std::env::consts::EXE_SUFFIX));
    let built = Command::new("go")
        .args(["build", "-trimpath", "-buildvcs=false", "-o"])
        .arg(&program)
        .arg(".")
        .current_dir(source)
        .env("CGO_ENABLED", "0")
        // Neither a module nor another toolchain is downloaded.
        .env("GOPROXY", "off")
        .env("GOTOOLCHAIN", "local")
        .env("GOWORK", "off")
        .env_remove("GOOS")
        .env_remove("GOARCH")
        .env_remove("GOFLAGS")
        .output();
    let built = match built {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            assert!(
                std::env::var("OPENRECORD_REQUIRE_GO").as_deref() != Ok("1"),
                "OPENRECORD_REQUIRE_GO is 1 and there is no `go` command"
            );
            eprintln!("skipped: the Go plugins need the `go` command, https://go.dev/dl/");
            return None;
        }
        built => built.unwrap(),
    };
    assert!(
        built.status.success(),
        "go build in {}: {}",
        source.display(),
        String::from_utf8_lossy(&built.stderr)
    );
    Some(program)
}

/// Build, package, sign, install and enable the Go plugin in `source`, then
/// poll it, handing `use_it` its media each time it runs, until it is done.
/// What the plugin asked for and what it left, once it stopped; `None`
/// when there is no Go to build it.
fn run(
    name: &str,
    source: &Path,
    mut use_it: impl FnMut(&Recorder, &PluginMedia) -> bool,
) -> Option<(Recorder, Left)> {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("go-plugins")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let Some(program) = build(source, &root) else {
        let _ = std::fs::remove_dir_all(&root);
        return None;
    };

    let key = SigningKey::from_seed(&[42; 32]);
    let package = pack(
        &source.join("plugin.json"),
        &[(Target::current().unwrap(), program)],
        &root.join("package"),
        &key,
    )
    .unwrap();
    let trust = TrustStore::new(
        None,
        vec![Publisher {
            name: "Open Record examples".into(),
            key: key.public_key(),
            id_prefix: Some("org.openrecord.example.".into()),
        }],
    )
    .unwrap();
    let config = HostConfig::new(root.join("data"), trust);
    // Confined as in the app; the other systems have no launcher of their own.
    #[cfg(windows)]
    let config = config.with_launcher(std::sync::Arc::new(
        openrecord_platform::SystemPluginLauncher,
    ));
    let host = PackageHost::open(config).unwrap();
    let review = host.review(&package).unwrap();
    assert_eq!(review.signature, SignatureState::TrustedKey);
    let plugin_id = review.manifest.id.clone();
    let capabilities = review.manifest.capabilities.clone();
    host.install(review, &capabilities).unwrap();
    host.set_enabled(&plugin_id, true).unwrap();

    let media = host.media(&plugin_id);
    let data = host.data_folder(&plugin_id);
    let mut recorder = Recorder::default();
    let deadline = Instant::now() + PATIENCE;
    loop {
        host.poll(&mut recorder);
        let status = host.installed().unwrap()[0].status;
        assert_ne!(status, PluginStatus::Quarantined, "{name}");
        if status == PluginStatus::Running && use_it(&recorder, &media) {
            break;
        }
        assert!(Instant::now() < deadline, "{name}: {recorder:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
    host.set_enabled(&plugin_id, false).unwrap();
    assert_eq!(host.installed().unwrap()[0].status, PluginStatus::Disabled);
    assert!(matches!(media.shown().1, Shown::Nothing), "{name}");
    let left = Left {
        stream: std::fs::read(data.join("stream.bin")).ok(),
        stopped: std::fs::read_to_string(data.join("stopped")).ok(),
    };
    host.uninstall(&plugin_id, true).unwrap();
    let _ = std::fs::remove_dir_all(&root);
    Some((recorder, left))
}

#[test]
fn the_go_widget_shows_its_count_of_ticks() {
    let mut shown = Vec::new();
    let ran = run("widget", &templates().join("widget"), |_, media| {
        let _ = media.want_picture(Duration::ZERO);
        if let Shown::Text(text) = media.shown().1 {
            if shown.last() != Some(&text) {
                shown.push(text);
            }
        }
        shown.last().is_some_and(|text| **text == *"Ticks: 3")
    });
    if ran.is_some() {
        assert!(shown.iter().all(|text| text.starts_with("Ticks: ")));
    }
}

#[test]
fn the_go_audio_effect_halves_the_level() {
    let dry: Vec<f32> = (0..960_u16)
        .map(|n| (std::f32::consts::TAU * 1_000.0 * f32::from(n / 2) / 48_000.0).sin())
        .collect();
    let mut wet = Vec::new();
    let ran = run(
        "audio-effect",
        &templates().join("audio-effect"),
        |_, media| {
            let mut block = dry.clone();
            // The time a loaded machine may take, not the time of a block.
            let done = media.process_audio(3, 48_000, 2, &mut block, Duration::from_secs(1));
            wet = block;
            done.is_ok()
        },
    );
    if ran.is_some() {
        let halved: Vec<f32> = dry.iter().map(|sample| sample * 0.5).collect();
        assert_eq!(wet, halved);
    }
}

#[test]
fn the_go_video_filter_gives_the_picture_back_in_gray() {
    // Red, green, blue, a half transparent white, and what a pipe in text
    // mode would change.
    let colours = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 255, 128],
        [0x0A, 0x0A, 0x0A, 0x0D],
        [0x1A, 0x1A, 0x1A, 0x0A],
    ];
    let gray = [
        [53, 53, 53, 255],
        [182, 182, 182, 255],
        [18, 18, 18, 255],
        [255, 255, 255, 128],
        [0x0A, 0x0A, 0x0A, 0x0D],
        [0x1A, 0x1A, 0x1A, 0x0A],
    ];
    // The largest picture there is, several times: the memory of the plugin
    // has to hold them.
    let pixels = 1920 * 1080 / colours.len();
    let mut filtered = Vec::new();
    let mut done = 0;
    let ran = run(
        "video-filter",
        &templates().join("video-filter"),
        |_, media| {
            let picture = colours.concat().repeat(pixels);
            let patience = Duration::from_secs(1);
            let answer = media.filter_picture(0, (1920, 1080), picture, Duration::ZERO, patience);
            if let Ok(picture) = answer {
                filtered = picture;
                done += 1;
            }
            done == 10
        },
    );
    if ran.is_some() {
        assert!(
            filtered == gray.concat().repeat(pixels),
            "not the picture in gray"
        );
    }
}

/// Everything else the kit does, with the plugin of
/// `fixtures/go-plugin`.
#[test]
fn a_go_plugin_draws_sounds_receives_and_stops_in_order() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/go-plugin");
    let video = [vec![0x0A_u8; 100_000], vec![0x1A, 0x0D], vec![3; 70_000]];
    let twitch = BTreeMap::from([("platform".to_owned(), "twitch".to_owned())]);
    let (mut picture, mut sound, mut asked, mut streamed) = (None, None, None, false);
    let (mut offered, mut drawn) = (Vec::new(), false);
    let ran = run("everything", &source, |recorder, media| {
        if media.offered().is_empty() {
            return false;
        }
        offered = media.offered().iter().map(|one| one.key.clone()).collect();
        if picture.is_none() {
            let _ = media.want_picture(Duration::ZERO);
            if let Shown::Picture(drawn) = media.shown().1 {
                picture = Some(drawn);
            }
            return false;
        }
        if sound.is_none() {
            asked = asked.or_else(|| media.want_sound(20).ok());
            sound = asked.and_then(|asked| media.take_sound(asked).ok().flatten());
            return false;
        }
        if !streamed {
            media.tell_viewers(&[Audience {
                platform: "twitch".into(),
                state: OnAir::Live,
                viewers: Some(12),
            }]);
            stream(media, &video);
            streamed = true;
        }
        // Asked once, so that the plugin is stopped with nothing left to do.
        if !drawn {
            let picture = media.picture(&twitch);
            drawn = media.want_picture_in(picture, Duration::ZERO).is_ok();
        }
        recorder.stored("packets").is_some() && recorder.stored("drawn-for").is_some()
    });
    let Some((recorder, left)) = ran else {
        return;
    };
    assert_eq!(offered, ["name", "platform"]);
    let Some(VideoFrame::Cpu {
        data: pixels,
        width: 320,
        height: 180,
        ..
    }) = picture
    else {
        panic!("a picture of 320 x 180");
    };
    let awkward = [0x0A, 0x0D, 0x1A, 0x00, 0x0D, 0x0A, 0xFF, 0x1A];
    assert!(pixels
        .as_chunks::<8>()
        .0
        .iter()
        .all(|eight| *eight == awkward));
    let sound = sound.unwrap();
    assert_eq!((sound.sample_rate, sound.channels), (48_000, 2));
    assert_eq!(sound.samples.len(), 1_920);
    assert_eq!(sound.samples[..3], [0.0, 0.125, 0.25]);
    assert!(recorder
        .calls
        .iter()
        .any(|call| matches!(call, Call::Notify { text } if text == "Go is ready")));
    assert_eq!(recorder.stored("viewers"), Some("[{twitch live 12}]"));
    assert_eq!(recorder.stored("packets"), Some("3"));
    assert_eq!(recorder.stored("drawn-for"), Some("twitch"));
    assert_eq!(recorder.lines, Vec::<String>::new());
    let written = left.stream.unwrap();
    assert!(written == video.concat(), "{} bytes", written.len());
    // Written by its Stop: asked to stop, it was not only killed.
    assert_eq!(left.stopped.as_deref(), Some("in order"));
}

/// Hand `packets` over as a whole stream.
fn stream(media: &PluginMedia, packets: &[Vec<u8>]) {
    let video = StreamVideo {
        codec: "h264".into(),
        width: 1920,
        height: 1080,
        fps_num: 60,
        fps_den: 1,
        framing: "annex-b".into(),
        config: String::new(),
    };
    media.start_stream(video, Vec::new()).unwrap();
    for (at, data) in (0..).zip(packets) {
        let time = Timestamp::from_nanos(at * 16_000_000);
        let packet = EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::AnnexB,
            data: data.clone().into(),
            pts: time,
            dts: time,
            is_keyframe: at == 0,
        };
        media.send_packet(packet, None).unwrap();
    }
    media.end_stream();
}
