//! The host supervising the example plugin process over its standard
//! input and output (ADR-0215): handshake, heartbeats, gated calls,
//! quotas, and crash containment with restarts and a back-off.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_plugins::compatibility::{
    CompatibilityError, FILTER_HOST_API, MEDIA_HOST_API, SOUND_HOST_API,
};
use openrecord_plugins::gate::GateError;
use openrecord_plugins::lifecycle::{DisabledBy, Fault, PluginState, RestartPolicy};
use openrecord_plugins::media::{MediaError, Shown};
use openrecord_plugins::process::Launch;
use openrecord_plugins::protocol::{Call, Outcome};
use openrecord_plugins::quota::Quotas;
use openrecord_plugins::supervisor::{CallHandler, Supervisor, SupervisorError};

const EXAMPLE: &str = env!("CARGO_BIN_EXE_openrecord-plugin-example");

/// How long a test waits for a state before it fails.
const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Debug, Default)]
struct Recorder {
    calls: Vec<Call>,
    logs: Vec<String>,
    /// What the plugin's storage holds before it starts.
    stored: BTreeMap<String, u64>,
}

impl CallHandler for Recorder {
    fn call(&mut self, plugin: &PluginId, call: &Call) -> Outcome {
        assert_eq!(plugin.as_str(), "org.openrecord.example");
        self.calls.push(call.clone());
        Outcome::Done
    }

    fn log(&mut self, _plugin: &PluginId, text: &str) {
        self.logs.push(text.to_owned());
    }

    fn stored(&mut self, _plugin: &PluginId) -> BTreeMap<String, u64> {
        self.stored.clone()
    }
}

fn manifest(capabilities: &[Capability]) -> PluginManifest {
    PluginManifest {
        id: PluginId::parse("org.openrecord.example").unwrap(),
        name: "Example".into(),
        version: PluginVersion::new(1, 0, 0),
        publisher: "Open Record".into(),
        license: "MIT".into(),
        kind: PluginKind::MediaProcess,
        host_api: VersionRange::compatible_with(PluginVersion::new(0, 1, 0)),
        capabilities: capabilities.to_vec(),
        limits: PluginLimits::DEFAULT,
    }
}

fn launch(mode: &str) -> Launch {
    Launch {
        program: PathBuf::from(EXAMPLE),
        args: vec![mode.into()],
        working_dir: PathBuf::from(env!("CARGO_TARGET_TMPDIR")),
    }
}

/// Short heartbeats and restarts; the answer deadline stays the default
/// 2 seconds, so a busy machine does not fail a steady plugin.
fn quick(quotas: Quotas) -> Quotas {
    Quotas {
        heartbeat_every: Duration::from_millis(20),
        ..quotas
    }
}

fn quick_policy() -> RestartPolicy {
    RestartPolicy {
        backoff: vec![
            Duration::from_millis(20),
            Duration::from_millis(40),
            Duration::from_millis(60),
        ],
        window: Duration::from_secs(600),
        max_restarts: 3,
    }
}

fn supervisor(mode: &str, capabilities: &[Capability]) -> Supervisor {
    let supervisor = Supervisor::new(manifest(capabilities), capabilities, launch(mode)).unwrap();
    let quotas = quick(defaults(capabilities));
    supervisor.with_quotas(quotas).with_policy(quick_policy())
}

fn defaults(capabilities: &[Capability]) -> Quotas {
    let gate = openrecord_plugins::gate::CapabilityGate::new(&manifest(capabilities), capabilities)
        .unwrap();
    Quotas::for_gate(&gate)
}

/// Poll until `done` holds for the supervisor, and return every state
/// seen on the way.
fn poll_until(
    supervisor: &mut Supervisor,
    handler: &mut Recorder,
    done: impl Fn(&Supervisor) -> bool,
) -> Vec<PluginState> {
    let started = Instant::now();
    let mut seen = Vec::new();
    while !done(supervisor) {
        assert!(
            started.elapsed() < PATIENCE,
            "still {:?} after {PATIENCE:?}, saw {seen:?}",
            supervisor.state()
        );
        let state = supervisor.poll(handler);
        if seen.last() != Some(&state) {
            seen.push(state);
        }
        thread::sleep(Duration::from_millis(5));
    }
    seen
}

fn crashed_by(supervisor: &Supervisor) -> Option<Fault> {
    match supervisor.state() {
        PluginState::Crashed { fault, .. } => Some(fault),
        _ => None,
    }
}

#[test]
fn a_steady_plugin_runs_answers_heartbeats_and_has_its_calls_done() {
    let capabilities = [Capability::Notify, Capability::Storage { quota_bytes: 64 }];
    let mut supervisor = supervisor("steady", &capabilities);
    let mut recorder = Recorder::default();
    assert_eq!(supervisor.state(), PluginState::Installed);
    assert_eq!(supervisor.poll(&mut recorder), PluginState::Installed);

    supervisor.enable().unwrap();
    poll_until(&mut supervisor, &mut recorder, |supervisor| {
        let activity = supervisor.activity();
        activity.heartbeats >= 3 && activity.done == 2 && activity.logs_kept == 1
    });
    assert_eq!(supervisor.state(), PluginState::Running);
    assert_eq!(
        recorder.calls,
        [
            Call::Notify {
                text: "Example plugin started".into()
            },
            Call::Store {
                key: "greeting".into(),
                value: "hello".into()
            },
        ]
    );
    assert_eq!(recorder.logs, ["started"]);
    let activity = supervisor.activity();
    assert_eq!(
        (activity.starts, activity.faults, activity.refused),
        (1, 0, 0)
    );

    supervisor.disable().unwrap();
    assert_eq!(supervisor.state(), PluginState::Disabled(DisabledBy::User));
    assert_eq!(supervisor.activity().faults, 0, "a goodbye is not a fault");
    assert_eq!(
        supervisor.poll(&mut recorder),
        PluginState::Disabled(DisabledBy::User)
    );
}

#[test]
fn calls_without_their_capability_are_refused_and_the_plugin_keeps_running() {
    let mut supervisor = supervisor("steady", &[]);
    let mut recorder = Recorder::default();
    supervisor.enable().unwrap();
    poll_until(&mut supervisor, &mut recorder, |supervisor| {
        let activity = supervisor.activity();
        activity.refused == 2 && activity.heartbeats >= 2
    });
    assert_eq!(supervisor.state(), PluginState::Running);
    assert_eq!(recorder.calls, Vec::<Call>::new());
    assert_eq!(supervisor.activity().done, 0);
}

#[test]
fn a_store_beyond_the_storage_quota_is_refused() {
    let capabilities = [Capability::Notify, Capability::Storage { quota_bytes: 4 }];
    let mut supervisor = supervisor("steady", &capabilities);
    let mut recorder = Recorder::default();
    supervisor.enable().unwrap();
    poll_until(&mut supervisor, &mut recorder, |supervisor| {
        let activity = supervisor.activity();
        activity.done + activity.refused == 2
    });
    assert_eq!(
        recorder.calls,
        [Call::Notify {
            text: "Example plugin started".into()
        }]
    );
    assert_eq!(supervisor.activity().refused, 1);
    assert_eq!(supervisor.state(), PluginState::Running);
}

#[test]
fn what_an_earlier_run_stored_counts_against_the_quota() {
    let capabilities = [Capability::Storage { quota_bytes: 64 }];
    let mut supervisor = supervisor("steady", &capabilities);
    // The example stores 5 bytes: they do not fit beside the 60 kept.
    let mut recorder = Recorder {
        stored: BTreeMap::from([("log-1".to_owned(), 60)]),
        ..Recorder::default()
    };
    supervisor.enable().unwrap();
    poll_until(&mut supervisor, &mut recorder, |supervisor| {
        let activity = supervisor.activity();
        // The notification, not granted, and the store.
        activity.done + activity.refused == 2
    });
    assert_eq!(supervisor.activity().refused, 2);
    assert_eq!(recorder.calls, Vec::<Call>::new());
    assert_eq!(supervisor.state(), PluginState::Running);
}

#[test]
fn a_crashing_plugin_is_restarted_with_a_back_off_then_disabled() {
    let mut supervisor = supervisor("crash", &[]);
    let mut recorder = Recorder::default();
    supervisor.enable().unwrap();
    let seen = poll_until(&mut supervisor, &mut recorder, |supervisor| {
        matches!(supervisor.state(), PluginState::Disabled(_))
    });
    assert_eq!(
        supervisor.state(),
        PluginState::Disabled(DisabledBy::TooManyFaults)
    );
    let faults: Vec<u32> = seen
        .iter()
        .filter_map(|state| match state {
            PluginState::Crashed {
                fault: Fault::Exited,
                faults,
                ..
            } => Some(*faults),
            _ => None,
        })
        .collect();
    assert_eq!(faults, [1, 2, 3], "{seen:?}");
    let activity = supervisor.activity();
    assert_eq!(activity.starts, 4);
    assert_eq!(activity.faults, 4);
    assert_eq!(activity.last_fault, Some(Fault::Exited));

    // Quarantined: polling does not start it again; the user can.
    thread::sleep(Duration::from_millis(100));
    supervisor.poll(&mut recorder);
    assert_eq!(supervisor.activity().starts, 4);
    supervisor.enable().unwrap();
    poll_until(&mut supervisor, &mut recorder, |supervisor| {
        supervisor.activity().starts == 5 && crashed_by(supervisor).is_some()
    });
}

#[test]
fn a_plugin_that_stops_answering_heartbeats_is_stopped() {
    let mut supervisor = supervisor("hang", &[]);
    let mut recorder = Recorder::default();
    supervisor.enable().unwrap();
    let seen = poll_until(&mut supervisor, &mut recorder, |supervisor| {
        crashed_by(supervisor).is_some()
    });
    assert!(seen.contains(&PluginState::Running), "{seen:?}");
    assert_eq!(crashed_by(&supervisor), Some(Fault::Unresponsive));
}

#[test]
fn a_plugin_that_never_welcomes_is_stopped_at_the_handshake_deadline() {
    let capabilities: [Capability; 0] = [];
    let mut supervisor = Supervisor::new(manifest(&capabilities), &capabilities, launch("silent"))
        .unwrap()
        .with_quotas(Quotas {
            handshake_deadline: Duration::from_millis(300),
            ..quick(defaults(&capabilities))
        })
        .with_policy(quick_policy());
    let mut recorder = Recorder::default();
    supervisor.enable().unwrap();
    let seen = poll_until(&mut supervisor, &mut recorder, |supervisor| {
        crashed_by(supervisor).is_some()
    });
    assert!(!seen.contains(&PluginState::Running), "{seen:?}");
    assert_eq!(crashed_by(&supervisor), Some(Fault::Unresponsive));
}

#[test]
fn a_poll_never_waits_for_a_plugin_that_has_not_welcomed_yet() {
    let mut supervisor = Supervisor::new(manifest(&[]), &[], launch("silent"))
        .unwrap()
        .with_quotas(Quotas {
            handshake_deadline: Duration::from_secs(20),
            ..quick(defaults(&[]))
        })
        .with_policy(quick_policy());
    let mut recorder = Recorder::default();
    supervisor.enable().unwrap();
    // A poll that waited for the welcome would end at its deadline, with
    // the plugin stopped.
    assert_eq!(supervisor.poll(&mut recorder), PluginState::Enabled);
    assert_eq!(supervisor.poll(&mut recorder), PluginState::Enabled);
    assert_eq!(supervisor.activity().starts, 1, "started once");
    assert_eq!(supervisor.activity().faults, 0);
}

#[test]
fn a_frame_outside_the_protocol_stops_the_plugin() {
    let mut supervisor = supervisor("garbage", &[]);
    let mut recorder = Recorder::default();
    supervisor.enable().unwrap();
    poll_until(&mut supervisor, &mut recorder, |supervisor| {
        crashed_by(supervisor).is_some()
    });
    assert_eq!(crashed_by(&supervisor), Some(Fault::Protocol));
}

#[test]
fn a_plugin_that_says_it_failed_is_stopped_and_its_reason_kept() {
    let mut supervisor = supervisor("fail", &[]);
    let mut recorder = Recorder::default();
    supervisor.enable().unwrap();
    assert_eq!(supervisor.reason(), None);
    poll_until(&mut supervisor, &mut recorder, |supervisor| {
        crashed_by(supervisor).is_some()
    });
    assert_eq!(crashed_by(&supervisor), Some(Fault::Failed));
    assert_eq!(supervisor.reason(), Some("main.js:12: no luck"));
    // The next start forgets it.
    poll_until(&mut supervisor, &mut recorder, |supervisor| {
        supervisor.state() == PluginState::Enabled
    });
    assert_eq!(supervisor.reason(), None);
}

#[test]
fn a_welcome_with_another_protocol_or_identifier_fails_the_handshake() {
    for mode in ["wrong-protocol", "wrong-id"] {
        let mut supervisor = supervisor(mode, &[]);
        let mut recorder = Recorder::default();
        supervisor.enable().unwrap();
        let seen = poll_until(&mut supervisor, &mut recorder, |supervisor| {
            crashed_by(supervisor).is_some()
        });
        assert!(!seen.contains(&PluginState::Running), "{mode}: {seen:?}");
        assert_eq!(crashed_by(&supervisor), Some(Fault::Handshake), "{mode}");
    }
}

#[test]
fn a_plugin_flooding_the_host_goes_beyond_its_message_rate() {
    let capabilities: [Capability; 0] = [];
    let mut supervisor = Supervisor::new(manifest(&capabilities), &capabilities, launch("flood"))
        .unwrap()
        .with_quotas(Quotas {
            messages_per_second: 50,
            ..quick(defaults(&capabilities))
        })
        .with_policy(quick_policy());
    let mut recorder = Recorder::default();
    supervisor.enable().unwrap();
    poll_until(&mut supervisor, &mut recorder, |supervisor| {
        crashed_by(supervisor).is_some()
    });
    assert_eq!(crashed_by(&supervisor), Some(Fault::Quota));
    assert!(recorder.logs.len() <= 50, "{}", recorder.logs.len());
}

#[test]
fn a_program_that_cannot_start_is_a_spawn_fault() {
    let capabilities: [Capability; 0] = [];
    let missing = Launch {
        program: PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("no-such-plugin.exe"),
        ..launch("steady")
    };
    let mut supervisor = Supervisor::new(manifest(&capabilities), &capabilities, missing)
        .unwrap()
        .with_policy(quick_policy());
    let mut recorder = Recorder::default();
    supervisor.enable().unwrap();
    assert!(matches!(
        supervisor.poll(&mut recorder),
        PluginState::Crashed {
            fault: Fault::Spawn,
            faults: 1,
            ..
        }
    ));
}

#[test]
fn plugins_this_build_cannot_run_or_were_not_granted_are_refused() {
    let newer = PluginManifest {
        host_api: VersionRange::compatible_with(PluginVersion::new(0, 2, 0)),
        ..manifest(&[])
    };
    assert!(matches!(
        Supervisor::new(newer, &[], launch("steady")).unwrap_err(),
        SupervisorError::Incompatible(CompatibilityError::HostTooOld { .. })
    ));
    assert_eq!(
        Supervisor::new(manifest(&[Capability::Notify]), &[], launch("steady")).unwrap_err(),
        SupervisorError::Gate(GateError::NotGranted)
    );
}

/// A supervisor of the example that holds `video-source`, built for a
/// host API with pictures when `media` says so.
fn drawing(mode: &str, media: bool) -> Supervisor {
    let capabilities = [Capability::VideoSource];
    let mut manifest = manifest(&capabilities);
    if media {
        manifest.host_api = VersionRange::compatible_with(MEDIA_HOST_API);
    }
    Supervisor::new(manifest, &capabilities, launch(mode))
        .unwrap()
        .with_quotas(quick(defaults(&capabilities)))
        .with_policy(quick_policy())
}

#[test]
fn a_picture_is_drawn_only_when_asked_and_goes_when_the_plugin_stops() {
    let mut supervisor = drawing("steady", true);
    let media = supervisor.media().clone();
    let mut recorder = Recorder::default();
    assert_eq!(
        media.want_picture(Duration::ZERO),
        Err(MediaError::NotRunning)
    );
    supervisor.enable().unwrap();
    poll_until(&mut supervisor, &mut recorder, |supervisor| {
        supervisor.activity().heartbeats >= 2
    });
    let (started, Shown::Nothing) = media.shown() else {
        panic!("a picture nobody asked for");
    };

    media.want_picture(Duration::from_secs(1)).unwrap();
    poll_until(&mut supervisor, &mut recorder, |_| {
        media.revision() == started + 1
    });
    let (_, Shown::Picture(picture)) = media.shown() else {
        panic!("no picture");
    };
    assert_eq!(picture.size(), (2, 2));
    assert_eq!(supervisor.activity().faults, 0);

    supervisor.disable().unwrap();
    assert!(matches!(media.shown().1, Shown::Nothing));
    assert!(!media.is_running());
}

#[test]
fn a_plugin_built_before_media_is_never_asked_for_a_picture() {
    let mut supervisor = drawing("steady", false);
    let media = supervisor.media().clone();
    let mut recorder = Recorder::default();
    supervisor.enable().unwrap();
    poll_until(&mut supervisor, &mut recorder, |supervisor| {
        supervisor.activity().heartbeats >= 2
    });
    assert_eq!(
        media.want_picture(Duration::ZERO),
        Err(MediaError::NotTaken)
    );
    assert_eq!(supervisor.activity().faults, 0);
}

#[test]
fn a_picture_unasked_or_of_the_wrong_size_stops_the_plugin() {
    for mode in ["unasked", "wrong-size"] {
        let mut supervisor = drawing(mode, true);
        let media = supervisor.media().clone();
        let mut recorder = Recorder::default();
        supervisor.enable().unwrap();
        let started = Instant::now();
        while crashed_by(&supervisor).is_none() {
            assert!(started.elapsed() < PATIENCE, "{mode}");
            supervisor.poll(&mut recorder);
            if mode == "wrong-size" {
                let _ = media.want_picture(Duration::ZERO);
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(crashed_by(&supervisor), Some(Fault::Protocol), "{mode}");
        assert!(matches!(media.shown().1, Shown::Nothing), "{mode}");
    }
}

#[test]
fn a_plugin_that_answers_heartbeats_but_never_draws_is_unresponsive() {
    let mut supervisor = drawing("undrawn", true);
    let media = supervisor.media().clone();
    let mut recorder = Recorder::default();
    supervisor.enable().unwrap();
    poll_until(&mut supervisor, &mut recorder, |supervisor| {
        let _ = media.want_picture(Duration::ZERO);
        crashed_by(supervisor) == Some(Fault::Unresponsive)
    });
    assert!(supervisor.activity().heartbeats > 2);
}

/// A program that filters pictures (ADR-0451), in `mode`.
fn filtering(mode: &str) -> Supervisor {
    let capabilities = [Capability::VideoFilter];
    let mut manifest = manifest(&capabilities);
    manifest.host_api = VersionRange::compatible_with(FILTER_HOST_API);
    Supervisor::new(manifest, &capabilities, launch(mode))
        .unwrap()
        .with_quotas(quick(defaults(&capabilities)))
        .with_policy(quick_policy())
}

#[test]
fn a_program_that_never_gives_a_picture_back_is_stopped_and_the_wait_ends() {
    let mut supervisor = filtering("undrawn");
    let media = supervisor.media().clone();
    let mut recorder = Recorder::default();
    supervisor.enable().unwrap();
    poll_until(&mut supervisor, &mut recorder, |_| {
        media.filtering().is_some()
    });
    let waiting = thread::spawn(move || {
        let long = Duration::from_secs(60);
        media.filter_picture(1, (2, 2), vec![9; 16], Duration::ZERO, long)
    });
    poll_until(&mut supervisor, &mut recorder, |supervisor| {
        crashed_by(supervisor) == Some(Fault::Unresponsive)
    });
    assert_eq!(waiting.join().unwrap(), Err(MediaError::NotRunning));
}

/// A program that holds `audio-source`, built for `host_api`.
fn sounding(host_api: PluginVersion) -> Supervisor {
    let capabilities = [Capability::AudioSource];
    let mut manifest = manifest(&capabilities);
    manifest.host_api = VersionRange::compatible_with(host_api);
    Supervisor::new(manifest, &capabilities, launch("steady"))
        .unwrap()
        .with_quotas(quick(defaults(&capabilities)))
        .with_policy(quick_policy())
}

/// The sound of a program crosses its pipes, block after block (ADR-0342).
#[test]
fn a_program_gives_the_sound_it_is_asked_for_and_none_once_it_stopped() {
    let mut supervisor = sounding(SOUND_HOST_API);
    let media = supervisor.media().clone();
    let mut recorder = Recorder::default();
    supervisor.enable().unwrap();
    poll_until(&mut supervisor, &mut recorder, |supervisor| {
        supervisor.activity().heartbeats >= 1
    });
    let asked = [(); 4].map(|()| media.want_sound(20).unwrap());
    for number in asked {
        let sound = Cell::new(None);
        poll_until(&mut supervisor, &mut recorder, |_| {
            let came = media.take_sound(number).unwrap();
            let done = came.is_some();
            sound.set(came);
            done
        });
        let sound = sound.take().unwrap();
        assert_eq!((sound.sample_rate, sound.channels), (8_000, 1));
        assert_eq!(sound.samples, [0.5; 160]);
    }
    assert_eq!(supervisor.activity().faults, 0);

    supervisor.disable().unwrap();
    assert_eq!(media.want_sound(20), Err(MediaError::NotRunning));
}

#[test]
fn a_program_built_before_sound_is_never_asked_for_it() {
    let mut supervisor = sounding(MEDIA_HOST_API);
    let media = supervisor.media().clone();
    let mut recorder = Recorder::default();
    supervisor.enable().unwrap();
    poll_until(&mut supervisor, &mut recorder, |supervisor| {
        supervisor.activity().heartbeats >= 2
    });
    assert_eq!(media.want_sound(20), Err(MediaError::NotTaken));
    assert_eq!(supervisor.activity().faults, 0);
}
