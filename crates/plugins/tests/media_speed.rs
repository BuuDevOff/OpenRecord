//! How long a picture, a picture to filter and a block of sound take to
//! cross to a plugin process and back (ADR-0306, ADR-0451). Not a check: its numbers belong to the
//! machine it runs on, so it runs by hand only.
//!
//! ```sh
//! cargo test -p openrecord-plugins --test media_speed -- --ignored --nocapture
//! ```

use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_plugins::compatibility::HOST_API_VERSION;
use openrecord_plugins::process::Launch;
use openrecord_plugins::protocol::{Call, Outcome};
use openrecord_plugins::supervisor::{CallHandler, Supervisor};

const ROUNDS: usize = 200;

struct Nothing;

impl CallHandler for Nothing {
    fn call(&mut self, _plugin: &PluginId, _call: &Call) -> Outcome {
        Outcome::Done
    }

    fn log(&mut self, _plugin: &PluginId, _text: &str) {}
}

/// Run `program` until `rounds` returned, polling it as Open Record does.
fn with_plugin(
    id: &str,
    program: &str,
    args: &[&str],
    capability: Capability,
    rounds: impl FnOnce(&openrecord_plugins::media::PluginMedia) + Send + 'static,
) {
    let manifest = PluginManifest {
        id: PluginId::parse(id).unwrap(),
        name: "Speed".into(),
        version: PluginVersion::new(1, 0, 0),
        publisher: "Open Record".into(),
        license: "MIT".into(),
        kind: PluginKind::MediaProcess,
        host_api: VersionRange::compatible_with(HOST_API_VERSION),
        capabilities: vec![capability],
        limits: PluginLimits::DEFAULT,
    };
    let launch = Launch {
        program: PathBuf::from(program),
        args: args.iter().map(Into::into).collect(),
        working_dir: PathBuf::from(env!("CARGO_TARGET_TMPDIR")),
    };
    let mut supervisor = Supervisor::new(manifest, &[capability], launch).unwrap();
    supervisor.enable().unwrap();
    let media = supervisor.media().clone();
    let user = thread::spawn(move || {
        while !media.is_running() {
            thread::sleep(Duration::from_millis(1));
        }
        rounds(&media);
    });
    while !user.is_finished() {
        supervisor.poll(&mut Nothing);
        thread::sleep(Duration::from_millis(20));
    }
    user.join().unwrap();
    assert_eq!(supervisor.activity().faults, 0);
}

fn say(what: &str, mut times: Vec<Duration>) {
    times.sort();
    println!(
        "{what}: median {:?}, 99th percentile {:?}",
        times[times.len() / 2],
        times[times.len() * 99 / 100]
    );
}

#[test]
#[ignore = "measures this machine; run by hand"]
fn how_long_media_takes_to_a_plugin_and_back() {
    with_plugin(
        "org.openrecord.example",
        env!("CARGO_BIN_EXE_openrecord-plugin-example"),
        &["large"],
        Capability::VideoSource,
        |media| {
            let times = (0..ROUNDS)
                .map(|_| {
                    let (before, start) = (media.revision(), Instant::now());
                    media.want_picture(Duration::ZERO).unwrap();
                    while media.revision() == before {
                        thread::yield_now();
                    }
                    start.elapsed()
                })
                .collect();
            say("a picture of 1920 x 1080", times);
        },
    );
    // Handed back as it was: the way there and back alone.
    with_plugin(
        "org.openrecord.example",
        env!("CARGO_BIN_EXE_openrecord-plugin-example"),
        &["steady"],
        Capability::VideoFilter,
        |media| {
            for (width, height) in [(1280, 720), (1920, 1080)] {
                let rgba = vec![200; (width * height * 4) as usize];
                let times = (0..ROUNDS)
                    .map(|_| {
                        let handed = rgba.clone();
                        let (start, patience) = (Instant::now(), Duration::from_secs(2));
                        media
                            .filter_picture(0, (width, height), handed, Duration::ZERO, patience)
                            .unwrap();
                        start.elapsed()
                    })
                    .collect();
                say(&format!("a picture of {width} x {height} and back"), times);
            }
        },
    );
    with_plugin(
        "org.openrecord.example.gain",
        env!("CARGO_BIN_EXE_openrecord-plugin-example-audio-effect"),
        &[],
        Capability::AudioEffect,
        |media| {
            let mut block = vec![0.5; 960];
            let times = (0..ROUNDS)
                .map(|_| {
                    let start = Instant::now();
                    media
                        .process_audio(0, 48_000, 2, &mut block, Duration::from_secs(1))
                        .unwrap();
                    start.elapsed()
                })
                .collect();
            say("480 stereo samples", times);
        },
    );
}
