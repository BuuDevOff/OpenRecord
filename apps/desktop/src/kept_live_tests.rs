//! Which sources the app keeps live past Instant Delay, and that the
//! engine's mixes are split only while a program uses them.

use std::sync::Arc;

use openrecord_application::in_memory::{
    InMemoryAudioRoutingRepository, InMemoryDestinationRepository, InMemoryPreferencesStore,
    UnavailablePresetCodec,
};
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::preferences::{
    DelayLivePreferences, DelayPolicyPreferences, DelayPreferences, DelayProfile, PreferencesStore,
};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::delay_live_audio::KeptLive;
use openrecord_domain::audio_routing::{InputKind, MixRef, NodeRef, TapPoint};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_domain::stream::{Destination, Protocol};

use super::KeptSources;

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
