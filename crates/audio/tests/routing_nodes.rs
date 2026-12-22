//! Sidechain and conditional nodes of the routing document (TASK.md
//! 6.1x, ADR-0200, ADR-0323), from the routing service to what a track
//! carries: a voice lowers the music it keys, and a gate opens and closes
//! with the application's state. Fake devices only.

mod support;

use std::sync::Arc;

use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::audio_engine::{AudioEnginePort, NodeKey};
use openrecord_application::services::audio_plan::node_key;
use openrecord_application::services::audio_routing::{AudioRoutingService, EditOutcome};
use openrecord_domain::audio_routing::node_editor::edit::sidechain_command;
use openrecord_domain::audio_routing::{
    ChannelLayout, CompressorSettings, DeviceRef, Effect, EffectChain, InputKind, NodeRef,
    ProcessorKind, RoutingCommand, RoutingCondition, Strip, TapPoint,
};
use support::rig::Rig;

/// The largest sample of `node` in the last block.
fn peak(rig: &Rig, node: NodeKey) -> f32 {
    rig.output(node)
        .iter()
        .flatten()
        .fold(0.0, |peak, sample| peak.max(sample.abs()))
}

/// Edit the draft with `build`, which must be applied.
fn edit(
    routing: &AudioRoutingService,
    build: impl FnOnce(&mut openrecord_domain::audio_routing::RoutingDocument) -> RoutingCommand,
) {
    let outcome = routing.edit_with(|draft| Some(build(draft)));
    assert_eq!(outcome.expect("the edit"), EditOutcome::Applied);
}

fn service(rig: &Rig) -> AudioRoutingService {
    let routing = AudioRoutingService::open(
        Arc::new(InMemoryAudioRoutingRepository::default()),
        Arc::new(UnavailablePresetCodec),
    )
    .expect("the routing opens");
    let engine: Arc<dyn AudioEnginePort> = Arc::clone(&rig.engine) as _;
    routing.attach_engine(engine).expect("the engine takes it");
    routing
}

fn playback(id: &str) -> InputKind {
    InputKind::Loopback(DeviceRef {
        endpoint_id: id.to_owned(),
        name_hint: None,
        stable_id: None,
    })
}

#[test]
fn a_voice_connected_to_a_sidechain_input_lowers_the_music_it_keys() {
    let mut rig = Rig::new(&[("music", 440.0, 0.5), ("voice", 1000.0, 0.5)]);
    let routing = service(&rig);
    // Desktop Audio, on the default device, is the music.
    let music = NodeRef::Input(routing.draft().inputs[0].id);
    edit(&routing, |draft| {
        draft.add_input_command("Voice", playback("voice"))
    });
    let voice = NodeRef::Input(routing.draft().inputs[1].id);
    edit(&routing, |draft| {
        let kind = ProcessorKind::Sidechain { target: None };
        draft.add_processor_command("Key", ChannelLayout::Stereo, kind)
    });
    let id = routing.draft().processors[0].id;
    let key = NodeRef::Processor(id);
    // Above its own level: the music alone never opens the compressor.
    let settings = CompressorSettings {
        threshold_db: -3.0,
        ratio: 20.0,
        ..CompressorSettings::default()
    };
    edit(&routing, |_| RoutingCommand::SetEffectChain {
        node: music,
        chain: EffectChain::of(&[Effect::Compressor(settings)]),
    });
    edit(&routing, |draft| {
        sidechain_command(draft, id, Some(music)).expect("it can key the music")
    });
    edit(&routing, |draft| {
        draft.connect_command(voice, key, TapPoint::PostFader)
    });
    // The voice is silent: its strip is muted.
    let strip = Strip {
        muted: true,
        ..Strip::default()
    };
    routing.set_strip(voice, strip, None).expect("muted");
    rig.run(100);
    let alone = peak(&rig, node_key(music));
    assert!((alone - 0.5).abs() < 0.02, "the music plays: {alone}");

    // It speaks, 18 dB over: the music goes down, and up again after it.
    let strip = Strip {
        gain: 8.0,
        ..Strip::default()
    };
    routing.set_strip(voice, strip, None).expect("heard");
    rig.run(200);
    let under = peak(&rig, node_key(music));
    assert!(under < alone / 2.0, "{alone} under a voice: {under}");
    let strip = Strip {
        muted: true,
        ..Strip::default()
    };
    routing.set_strip(voice, strip, None).expect("muted again");
    rig.run(400);
    let after = peak(&rig, node_key(music));
    assert!((after - alone).abs() < 0.02, "{alone} after it: {after}");
}

#[test]
fn a_conditional_node_lets_its_input_through_while_the_condition_holds() {
    let mut rig = Rig::new(&[("desktop", 440.0, 0.5)]);
    let routing = service(&rig);
    let desktop = NodeRef::Input(routing.draft().inputs[0].id);
    let track = NodeRef::Track(routing.draft().tracks[1].id);
    edit(&routing, |draft| {
        let kind = ProcessorKind::Conditional {
            condition: RoutingCondition::Live,
            pass_when: false,
        };
        draft.add_processor_command("Except while live", ChannelLayout::Stereo, kind)
    });
    let gate = NodeRef::Processor(routing.draft().processors[0].id);
    for (from, to) in [(desktop, gate), (gate, track)] {
        edit(&routing, |draft| {
            draft.connect_command(from, to, TapPoint::PostFader)
        });
    }
    rig.warm_up();
    assert!(peak(&rig, node_key(track)) > 0.4);
    let generation = rig.engine.metrics().graph.generation_applied;

    rig.engine.set_condition(RoutingCondition::Live, true);
    rig.run(3);
    assert!(peak(&rig, node_key(track)) < f32::EPSILON);
    // Another condition is not its own.
    rig.engine.set_condition(RoutingCondition::Recording, true);
    rig.run(3);
    assert!(peak(&rig, node_key(track)) < f32::EPSILON);
    rig.engine.set_condition(RoutingCondition::Live, false);
    rig.run(3);
    assert!(peak(&rig, node_key(track)) > 0.4);
    // The graph was never swapped for it.
    assert_eq!(
        rig.engine.metrics().graph.generation_applied,
        generation,
        "a condition moves a gain"
    );
}
