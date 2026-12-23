//! Tests of the plan of sources kept live.

use std::collections::BTreeSet;

use openrecord_domain::audio_routing::{
    default_document, BusId, BusKind, ChannelLayout, CustomMixEntry, DestinationMix, InputId,
    InputKind, MixRef, NodeRef, RoutingCommand, RoutingDocument, TapPoint,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::StreamDelay;

use super::plan::{DelayProfile, DestinationAudio, KeptLive, LiveChoice, LiveRefusal, LiveScope};

const TWITCH: DestinationId = DestinationId::from_raw(1);
const YOUTUBE: DestinationId = DestinationId::from_raw(2);
const PRIVATE: DestinationId = DestinationId::from_raw(3);

struct Routing {
    document: RoutingDocument,
    desktop: InputId,
    mic: InputId,
    music: InputId,
    master: BusId,
    voice: BusId,
}

fn apply(document: &mut RoutingDocument, command: &RoutingCommand) {
    command.apply(document).unwrap();
}

/// Desktop audio and a microphone into Master (the microphone through a
/// Voice submix), Master streamed; music on its own, routed nowhere.
fn routing() -> Routing {
    let mut document = default_document();
    let desktop = document.inputs[0].id;
    let master = document.buses[0].id;
    let command = document.add_input_command("Microphone", InputKind::DefaultCapture);
    apply(&mut document, &command);
    let mic = document.inputs.last().unwrap().id;
    let command = document.add_input_command(
        "Music",
        InputKind::MediaFile {
            path: "music.wav".into(),
            looping: true,
        },
    );
    apply(&mut document, &command);
    let music = document.inputs.last().unwrap().id;
    let command = document.add_bus_command("Voice", BusKind::Submix, ChannelLayout::Stereo);
    apply(&mut document, &command);
    let voice = document.buses.last().unwrap().id;
    for (from, to) in [
        (NodeRef::Input(mic), NodeRef::Bus(voice)),
        (NodeRef::Bus(voice), NodeRef::Bus(master)),
    ] {
        let command = document.connect_command(from, to, TapPoint::PostFader);
        apply(&mut document, &command);
    }
    Routing {
        document,
        desktop,
        mic,
        music,
        master,
        voice,
    }
}

fn delay(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).unwrap()
}

fn destinations() -> Vec<(DestinationId, StreamDelay)> {
    vec![
        (TWITCH, delay(120)),
        (YOUTUBE, delay(90)),
        (PRIVATE, StreamDelay::OFF),
    ]
}

fn keep(kept: Vec<KeptLive>) -> LiveChoice {
    LiveChoice {
        kept,
        scope: LiveScope::Every,
    }
}

#[test]
fn a_microphone_kept_live_splits_every_delayed_destination() {
    let r = routing();
    let choice = keep(vec![KeptLive::Input(r.mic)]);
    let warning = choice.warning(&r.document).unwrap();
    assert_eq!(warning.inputs(), &BTreeSet::from([r.mic]));
    assert_eq!(warning.microphones(), &BTreeSet::from([r.mic]));
    let acknowledged = warning.acknowledge();
    let plan = choice
        .resolve(
            &r.document,
            DelayProfile::Balanced,
            Some(&acknowledged),
            &destinations(),
        )
        .unwrap();
    for destination in [TWITCH, YOUTUBE] {
        let Some(DestinationAudio::Split(split)) = plan.audio_of(destination) else {
            panic!("{destination:?} is split");
        };
        assert_eq!(split.live_inputs(), &BTreeSet::from([r.mic]));
        assert_eq!(split.permit.destination(), destination);
        assert_eq!(split.mix, DestinationMix::Follow(MixRef::Bus(r.master)));
    }
    // At 0 everything is live already.
    assert_eq!(plan.audio_of(PRIVATE), Some(&DestinationAudio::NotDelayed));
    assert_eq!(plan.live_inputs(), BTreeSet::from([r.mic]));
}

#[test]
fn the_competitive_profile_keeps_everything_delayed() {
    let r = routing();
    let choice = keep(vec![KeptLive::Input(r.mic)]);
    let acknowledged = choice.warning(&r.document).unwrap().acknowledge();
    assert_eq!(
        choice.resolve(
            &r.document,
            DelayProfile::Competitive,
            Some(&acknowledged),
            &destinations()
        ),
        Err(LiveRefusal::CompetitiveProfile)
    );
    for profile in [DelayProfile::Balanced, DelayProfile::Cinematic] {
        assert!(choice
            .resolve(&r.document, profile, Some(&acknowledged), &destinations())
            .is_ok());
    }
    // Keeping nothing live is no exception: it resolves in every profile.
    let plan = keep(Vec::new())
        .resolve(
            &r.document,
            DelayProfile::Competitive,
            None,
            &destinations(),
        )
        .unwrap();
    assert_eq!(plan.audio_of(TWITCH), Some(&DestinationAudio::AllDelayed));
    assert_eq!(plan.audio_of(PRIVATE), Some(&DestinationAudio::NotDelayed));
    assert!(plan.live_inputs().is_empty());
}

#[test]
fn nothing_is_kept_live_without_the_warning_acknowledged() {
    let r = routing();
    let choice = keep(vec![KeptLive::Input(r.mic)]);
    assert_eq!(
        choice.resolve(&r.document, DelayProfile::Balanced, None, &destinations()),
        Err(LiveRefusal::NotAcknowledged)
    );
    // A warning acknowledged for another choice does not do.
    let other = keep(vec![KeptLive::Input(r.desktop)])
        .warning(&r.document)
        .unwrap()
        .acknowledge();
    assert_eq!(
        choice.resolve(
            &r.document,
            DelayProfile::Balanced,
            Some(&other),
            &destinations()
        ),
        Err(LiveRefusal::WarningOutdated)
    );
}

#[test]
fn a_bus_kept_live_keeps_every_input_reaching_it_and_a_new_one_needs_a_new_warning() {
    let mut r = routing();
    let choice = keep(vec![KeptLive::Bus(r.voice)]);
    let warning = choice.warning(&r.document).unwrap();
    assert_eq!(warning.inputs(), &BTreeSet::from([r.mic]));
    let acknowledged = warning.acknowledge();
    // A second microphone joins the Voice bus after the warning.
    let command = r
        .document
        .add_input_command("Guest", InputKind::DefaultCapture);
    apply(&mut r.document, &command);
    let guest = r.document.inputs.last().unwrap().id;
    let command = r.document.connect_command(
        NodeRef::Input(guest),
        NodeRef::Bus(r.voice),
        TapPoint::PreFader,
    );
    apply(&mut r.document, &command);
    assert_eq!(
        choice.resolve(
            &r.document,
            DelayProfile::Balanced,
            Some(&acknowledged),
            &destinations()
        ),
        Err(LiveRefusal::WarningOutdated)
    );
    let warning = choice.warning(&r.document).unwrap();
    assert_eq!(warning.inputs(), &BTreeSet::from([r.mic, guest]));
    assert_eq!(warning.microphones(), &BTreeSet::from([r.mic, guest]));
    let plan = choice
        .resolve(
            &r.document,
            DelayProfile::Balanced,
            Some(&warning.acknowledge()),
            &destinations(),
        )
        .unwrap();
    let Some(DestinationAudio::Split(split)) = plan.audio_of(TWITCH) else {
        panic!("Twitch is split");
    };
    assert_eq!(split.live_inputs(), &BTreeSet::from([r.mic, guest]));
}

#[test]
fn keeping_a_source_live_never_adds_it_to_a_destination() {
    let mut r = routing();
    // YouTube has its own mix: desktop audio only.
    r.document.routes.destination_mixes.push((
        YOUTUBE,
        DestinationMix::Custom(vec![CustomMixEntry {
            input: r.desktop,
            gain: 1.0,
            muted: false,
            tap: TapPoint::PostFader,
        }]),
    ));
    // Music is kept live, but no mix carries it.
    let choice = keep(vec![KeptLive::Input(r.mic), KeptLive::Input(r.music)]);
    let warning = choice.warning(&r.document).unwrap();
    assert_eq!(warning.inputs(), &BTreeSet::from([r.mic, r.music]));
    assert_eq!(warning.microphones(), &BTreeSet::from([r.mic]));
    let plan = choice
        .resolve(
            &r.document,
            DelayProfile::Cinematic,
            Some(&warning.acknowledge()),
            &destinations(),
        )
        .unwrap();
    let Some(DestinationAudio::Split(split)) = plan.audio_of(TWITCH) else {
        panic!("Twitch is split");
    };
    assert_eq!(split.live_inputs(), &BTreeSet::from([r.mic]));
    // YouTube carries neither the microphone nor the music.
    assert_eq!(plan.audio_of(YOUTUBE), Some(&DestinationAudio::AllDelayed));
    assert_eq!(plan.live_inputs(), BTreeSet::from([r.mic]));
}

#[test]
fn a_muted_route_still_counts_as_carried() {
    let mut r = routing();
    for connection in &mut r.document.connections {
        if connection.from == NodeRef::Input(r.mic) {
            connection.muted = true;
        }
    }
    let choice = keep(vec![KeptLive::Input(r.mic)]);
    let warning = choice.warning(&r.document).unwrap();
    let plan = choice
        .resolve(
            &r.document,
            DelayProfile::Balanced,
            Some(&warning.acknowledge()),
            &destinations(),
        )
        .unwrap();
    // Unmuted while live, the microphone must not land in the delayed
    // part: it is split out already.
    assert!(matches!(
        plan.audio_of(TWITCH),
        Some(DestinationAudio::Split(_))
    ));
}

#[test]
fn only_the_destinations_in_scope_keep_sources_live() {
    let r = routing();
    let choice = LiveChoice {
        kept: vec![KeptLive::Input(r.mic)],
        scope: LiveScope::Only(vec![YOUTUBE, PRIVATE]),
    };
    let warning = choice.warning(&r.document).unwrap();
    let plan = choice
        .resolve(
            &r.document,
            DelayProfile::Balanced,
            Some(&warning.acknowledge()),
            &destinations(),
        )
        .unwrap();
    assert_eq!(plan.audio_of(TWITCH), Some(&DestinationAudio::AllDelayed));
    assert!(matches!(
        plan.audio_of(YOUTUBE),
        Some(DestinationAudio::Split(_))
    ));
    assert_eq!(plan.audio_of(PRIVATE), Some(&DestinationAudio::NotDelayed));
}

#[test]
fn a_destination_without_any_mix_keeps_everything_delayed() {
    let mut r = routing();
    r.document.routes.streaming = None;
    let choice = keep(vec![KeptLive::Input(r.mic)]);
    let warning = choice.warning(&r.document).unwrap();
    let plan = choice
        .resolve(
            &r.document,
            DelayProfile::Balanced,
            Some(&warning.acknowledge()),
            &destinations(),
        )
        .unwrap();
    assert_eq!(plan.audio_of(TWITCH), Some(&DestinationAudio::AllDelayed));
}

#[test]
fn unknown_sources_are_refused() {
    let r = routing();
    let unknown_input = InputId::from_raw(9_999);
    let unknown_bus = BusId::from_raw(9_998);
    assert_eq!(
        keep(vec![KeptLive::Input(unknown_input)]).warning(&r.document),
        Err(LiveRefusal::UnknownInput(unknown_input))
    );
    assert_eq!(
        keep(vec![KeptLive::Bus(unknown_bus)]).resolve(
            &r.document,
            DelayProfile::Balanced,
            None,
            &destinations()
        ),
        Err(LiveRefusal::UnknownBus(unknown_bus))
    );
}

#[test]
fn an_answer_kept_in_the_preferences_holds_for_the_same_inputs_and_names_only() {
    use crate::ports::preferences::DelayLivePreferences;

    let routing = routing();
    let delayed = [(TWITCH, StreamDelay::from_seconds(60).unwrap())];
    let mut saved = DelayLivePreferences {
        kept: vec![KeptLive::Bus(routing.voice)],
        ..DelayLivePreferences::default()
    };
    let resolve = |saved: &DelayLivePreferences, document: &RoutingDocument, profile| {
        LiveChoice::resolve_saved(saved, document, profile, &delayed).map(|plan| plan.live_inputs())
    };
    let document = &routing.document;
    assert_eq!(
        resolve(&saved, document, DelayProfile::Balanced),
        Err(LiveRefusal::NotAcknowledged)
    );
    let warning = saved.choice().warning(document).unwrap();
    saved.warned = warning.listed(document);
    assert_eq!(saved.warned.len(), 1);
    assert_eq!(saved.warned[0].name, "Microphone");
    assert_eq!(
        resolve(&saved, document, DelayProfile::Balanced),
        Ok(BTreeSet::from([routing.mic]))
    );
    assert_eq!(
        resolve(&saved, document, DelayProfile::Competitive),
        Err(LiveRefusal::CompetitiveProfile)
    );

    // The same identifier is another input now: asked again.
    let mut other = document.clone();
    let mic = other
        .inputs
        .iter_mut()
        .find(|input| input.id == routing.mic)
        .unwrap();
    mic.name = "Voice chat".into();
    assert_eq!(
        resolve(&saved, &other, DelayProfile::Balanced),
        Err(LiveRefusal::WarningOutdated)
    );
    // The bus gained an input: asked again.
    let mut grown = document.clone();
    let command = grown.connect_command(
        NodeRef::Input(routing.music),
        NodeRef::Bus(routing.voice),
        TapPoint::PostFader,
    );
    apply(&mut grown, &command);
    assert_eq!(
        resolve(&saved, &grown, DelayProfile::Balanced),
        Err(LiveRefusal::WarningOutdated)
    );
    // Nothing kept: nothing to answer, in any profile.
    assert_eq!(
        resolve(
            &DelayLivePreferences::default(),
            document,
            DelayProfile::Competitive
        ),
        Ok(BTreeSet::new())
    );
}
