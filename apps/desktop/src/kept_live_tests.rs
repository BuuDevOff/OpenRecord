//! Which sources the app keeps live past Instant Delay, and that the
//! engine's mixes are split only while a program uses them.

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::in_memory::{
    InMemoryAudioRoutingRepository, InMemoryCredentialStore, InMemoryDestinationRepository,
    InMemoryPreferencesStore, UnavailablePresetCodec,
};
use openrecord_application::ports::audio::{AudioFlow, NoRealtimeThreads};
use openrecord_application::ports::audio_engine::TapConfig;
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::encoding::BackendId;
use openrecord_application::ports::preferences::{
    DelayLivePreferences, DelayPolicyPreferences, DelayPreferences, DelayProfile, PreferencesStore,
};
use openrecord_application::services::audio_plan::live_split::{delayed_tap, live_tap};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::delay_live_audio::KeptLive;
use openrecord_application::services::destinations::DestinationService;
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend};
use openrecord_audio::AudioEngineConfig;
use openrecord_domain::audio_routing::{InputKind, MixRef, NodeRef, TapPoint};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_domain::stream::{Destination, Protocol};

use openrecord_media_core::SystemMediaClock;

use super::KeptSources;
use crate::opus_outputs::OpusOutputs;
use crate::sound::{AppAudio, AudioEncoders, EngineParts};

const ON: DestinationId = DestinationId::from_raw(1);
const OFF: DestinationId = DestinationId::from_raw(2);

/// A routing that streams its Master bus with a microphone in it, two
/// channels of which one is enabled, a delay of 30 s and the microphone
/// kept live behind an answered warning.
fn app() -> (
    Arc<InMemoryPreferencesStore>,
    Arc<AudioRoutingService>,
    KeptSources,
) {
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(UnavailablePresetCodec),
        )
        .unwrap(),
    );
    let add = routing
        .draft()
        .add_input_command("Headset", InputKind::DefaultCapture);
    routing.edit(&add).unwrap();
    let mic = routing.document().inputs.last().unwrap().id;
    let master = routing.document().master().unwrap().id;
    routing
        .edit_with(|draft| {
            Some(draft.connect_command(
                NodeRef::Input(mic),
                NodeRef::Bus(master),
                TapPoint::PostFader,
            ))
        })
        .unwrap();
    assert_eq!(
        routing.document().routes.streaming,
        Some(MixRef::Bus(master)),
        "the default routing streams the Master bus"
    );

    let destinations = Arc::new(InMemoryDestinationRepository::default());
    for (id, enabled) in [(ON, true), (OFF, false)] {
        destinations
            .upsert(Destination {
                id,
                platform: PlatformId::new("custom"),
                channel: format!("channel {}", id.get()),
                protocol: Protocol::Rtmp,
                ingest_url: Some("rtmp://127.0.0.1/live".into()),
                enabled,
            })
            .unwrap();
    }
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences
        .save_delay_preferences(&DelayPreferences {
            target: StreamDelay::from_seconds(30).unwrap(),
            ..DelayPreferences::DEFAULT
        })
        .unwrap();
    profile(&preferences, DelayProfile::Balanced);
    let mut live = DelayLivePreferences {
        kept: vec![KeptLive::Input(mic)],
        ..DelayLivePreferences::default()
    };
    let document = routing.document();
    live.warned = live.choice().warning(&document).unwrap().listed(&document);
    preferences.save_delay_live(&live).unwrap();
    let kept = KeptSources::new(Arc::clone(&preferences) as _, destinations as _);
    (preferences, routing, kept)
}

fn profile(preferences: &InMemoryPreferencesStore, profile: DelayProfile) {
    preferences
        .save_delay_policy(DelayPolicyPreferences {
            profile,
            ..DelayPolicyPreferences::DEFAULT
        })
        .unwrap();
}

#[test]
fn the_enabled_delayed_channels_keep_the_chosen_source_and_nothing_else_does() {
    let (preferences, routing, kept) = app();
    let document = routing.document();
    let splits = kept.splits(&document);
    assert_eq!(splits.len(), 1);
    assert_eq!(splits[0].0, ON);

    // The Competitive profile, no delay, or an answer taken back: every
    // source is delayed.
    profile(&preferences, DelayProfile::Competitive);
    assert_eq!(kept.splits(&document).len(), 0);
    profile(&preferences, DelayProfile::Balanced);
    preferences
        .save_delay_preferences(&DelayPreferences::DEFAULT)
        .unwrap();
    assert_eq!(kept.splits(&document).len(), 0);
    preferences
        .save_delay_preferences(&DelayPreferences {
            target: StreamDelay::MAX,
            ..DelayPreferences::DEFAULT
        })
        .unwrap();
    assert_eq!(kept.splits(&document).len(), 1);
    let mut live = preferences.delay_live().unwrap().unwrap();
    live.warned.clear();
    preferences.save_delay_live(&live).unwrap();
    assert_eq!(kept.splits(&document).len(), 0);
}

#[test]
fn the_mixes_are_split_while_a_program_holds_them() {
    let (_, routing, kept) = app();
    let splits = kept.splits(&routing.document());
    let first = kept.split(&routing, &splits).expect("split");
    let second = kept.split(&routing, &splits).expect("shared");
    assert!(Arc::ptr_eq(&first, &second), "one split for every canvas");
    assert_eq!(routing.kept_live().len(), 1);
    drop(first);
    assert_eq!(routing.kept_live().len(), 1, "a canvas still uses it");
    drop(second);
    assert_eq!(routing.kept_live(), []);
}

const WAIT: Duration = Duration::from_secs(10);

/// The app's sound over the real engine on fake devices, with `routing`:
/// no device of the machine is opened, and no encoder.
fn sound(routing: &Arc<AudioRoutingService>) -> AppAudio {
    let devices = FakeDeviceBackend::new();
    for (name, flow) in [
        ("speakers", AudioFlow::Render),
        ("headset", AudioFlow::Capture),
    ] {
        devices.add_endpoint(name, name, flow, default_format(48_000, 2));
    }
    AppAudio::start(
        EngineParts {
            config: AudioEngineConfig::default(),
            devices: Arc::new(devices),
            realtime: Arc::new(NoRealtimeThreads),
            clock: Arc::new(SystemMediaClock::new()),
        },
        Some(Arc::clone(routing)),
        AudioEncoders {
            aac: Some(BackendId::new("test.aac")),
            ..AudioEncoders::platform()
        },
    )
}

#[test]
fn the_sound_of_a_program_carries_the_delayed_part_and_its_engine_the_live_one() {
    let (preferences, routing, kept) = app();
    let audio = sound(&routing);
    // Nothing is kept live before the composition root gives the choice.
    let program = audio.program_audio(WAIT).expect("the program's sound");
    assert_eq!(program.kept.len(), 0);
    let whole = program.audio.plan.tracks.len();
    drop(program);
    audio.keep_sources_live(Arc::new(kept));

    let program = audio.program_audio(WAIT).expect("the program's sound");
    let [mix] = &program.kept[..] else {
        panic!("one channel keeps a source live: {:?}", program.kept);
    };
    assert_eq!(mix.destination, ON);
    let routed = program.routed.as_ref().expect("a routed stream");
    assert_eq!(routed.delayed_part(ON), Some(mix.entry));
    assert_eq!(routed.delayed_part(OFF), None);
    let tracks = &program.audio.plan.tracks;
    assert_eq!(tracks.len(), whole + 1, "one track more");
    let track = routed.plan_track(mix.entry).expect("a track of the plan");
    assert_eq!(tracks[track].tap, delayed_tap(ON));
    // A channel that streams live publishes its whole mix as before.
    let [entry, ..] = *routed.selection(ON) else {
        panic!("a mix");
    };
    assert_ne!(entry, mix.entry);
    // The engine that runs makes both parts.
    for tap in [delayed_tap(ON), live_tap(ON)] {
        mix.engine
            .open_tap(tap, TapConfig::default())
            .unwrap_or_else(|error| panic!("{tap}: {error}"));
    }
    drop(program);
    assert_eq!(routing.kept_live(), [], "whole again with the program");

    profile(&preferences, DelayProfile::Competitive);
    let program = audio.program_audio(WAIT).expect("the program's sound");
    assert_eq!(program.kept.len(), 0, "never in Competitive");
    assert_eq!(program.audio.plan.tracks.len(), whole);
    drop(program);
    assert!(audio.stop());
}

#[test]
fn a_channel_streamed_in_opus_delays_every_source() {
    let (_, routing, kept) = app();
    let whip = Arc::new(InMemoryDestinationRepository::default());
    whip.upsert(Destination {
        id: ON,
        platform: PlatformId::new("custom"),
        channel: "whip".into(),
        protocol: Protocol::Whip,
        ingest_url: Some("https://127.0.0.1/whip".into()),
        enabled: true,
    })
    .unwrap();
    let whip = Arc::new(DestinationService::new(
        whip,
        Arc::new(InMemoryCredentialStore::default()),
    ));
    let audio = sound(&routing).with_opus(OpusOutputs::new(whip));
    audio.keep_sources_live(Arc::new(kept));
    let program = audio.program_audio(WAIT).expect("the program's sound");
    assert_eq!(program.kept.len(), 0);
    let routed = program.routed.as_ref().expect("a routed stream");
    assert_eq!(routed.delayed_part(ON), None);
    assert_eq!(routing.kept_live(), []);
    drop(program);
    assert!(audio.stop());
}
