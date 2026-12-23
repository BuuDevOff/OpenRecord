//! The split of a destination's mix, on the plan: which nodes are copied,
//! what each part hears and what stays as it was.

use openrecord_domain::audio_routing::{
    default_document, validate, ChannelLayout as Layout, Effect, EffectChain, EffectKind,
    InputKind, MixRef, NodeRef, RoutingDocument,
};

use super::*;
use crate::ports::audio_engine::SourceKey;
use crate::services::audio_plan::{build_plan, mix_tap, node_key};

/// The node of input `id`.
fn source(id: InputId) -> NodeKey {
    NodeKey::Input(SourceKey(id.get()))
}

const TWITCH: DestinationId = DestinationId::from_raw(1);
const OTHER: DestinationId = DestinationId::from_raw(2);

/// Desktop audio and a microphone into the Master bus, which is streamed;
/// the microphone also alone on a "Voice" bus into the Master.
fn document() -> (RoutingDocument, InputId, InputId) {
    let mut document = default_document();
    let command = document.add_input_command("Mic", InputKind::DefaultCapture);
    command.apply(&mut document).unwrap();
    let command = document.add_bus_command("Voice", BusKind::Submix, Layout::Stereo);
    command.apply(&mut document).unwrap();
    let (desktop, mic) = (document.inputs[0].id, document.inputs[1].id);
    let master = document.master().unwrap().id;
    let voice = document.buses.last().unwrap().id;
    for (from, to) in [
        (NodeRef::Input(mic), NodeRef::Bus(voice)),
        (NodeRef::Bus(voice), NodeRef::Bus(master)),
    ] {
        let command = document.connect_command(from, to, TapPoint::PostFader);
        command.apply(&mut document).unwrap();
    }
    document.effects.insert(
        NodeRef::Bus(voice),
        EffectChain::of(&[Effect::default_of(EffectKind::Gate)]),
    );
    document.routes.streaming = Some(MixRef::Bus(master));
    (document, desktop, mic)
}

fn plan_of(document: &RoutingDocument) -> MixPlan {
    build_plan(&validate(document).unwrap())
}

fn streaming(document: &RoutingDocument) -> Option<NodeKey> {
    document.routes.streaming.map(|mix| match mix_tap(mix) {
        TapId::Bus(id) => NodeKey::Bus(id),
        TapId::Track(id) => NodeKey::Track(id),
        other => panic!("{other:?}"),
    })
}

/// The inputs `tap` hears in `plan`.
fn inputs_of(plan: &MixPlan, tap: TapId) -> BTreeSet<InputId> {
    let graph = plan.graph.as_ref().unwrap();
    let node = graph.tap_node(tap).expect("the tap's node").key;
    heard(&[node], &feeds(graph))
        .into_iter()
        .filter_map(input_of)
        .collect()
}

#[test]
fn a_destination_on_the_streaming_mix_gets_its_two_parts_and_the_mix_stays() {
    let (document, desktop, mic) = document();
    let mut plan = plan_of(&document);
    let before = plan.clone();
    split(
        &mut plan,
        &[KeptByDestination {
            destination: TWITCH,
            follows: streaming(&document),
            inputs: BTreeSet::from([mic]),
        }],
    );
    plan.validate().expect("the split plan is valid");
    assert_eq!(
        inputs_of(&plan, delayed_tap(TWITCH)),
        BTreeSet::from([desktop])
    );
    assert_eq!(inputs_of(&plan, live_tap(TWITCH)), BTreeSet::from([mic]));

    // Every node and connection of the routing is as it was: the
    // recording and the other destinations hear what they heard.
    let (old, new) = (before.graph.unwrap(), plan.graph.unwrap());
    assert!(old.nodes.iter().all(|node| new.nodes.contains(node)));
    assert!(old
        .connections
        .iter()
        .all(|connection| new.connections.contains(connection)));
    // The gate of the voice bus works on each part.
    let gates = plan
        .effects
        .unwrap()
        .into_iter()
        .filter(|chain| matches!(chain.key, NodeKey::Bus(_)))
        .count();
    assert_eq!(gates, 3, "the original and one per part");
    assert_eq!(
        new.nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Bus(BusKind::Master))
            .count(),
        1
    );
}

#[test]
fn a_custom_mix_is_split_between_its_entries() {
    use openrecord_domain::audio_routing::{CustomMixEntry, DestinationMix};

    let (mut document, desktop, mic) = document();
    let entry = |input, gain, muted| CustomMixEntry {
        input,
        gain,
        muted,
        tap: TapPoint::PreFader,
    };
    document.routes.destination_mixes = vec![(
        TWITCH,
        DestinationMix::Custom(vec![entry(desktop, 0.9, false), entry(mic, 0.5, true)]),
    )];
    let mut plan = plan_of(&document);
    let before = inputs_of(&plan, TapId::Destination(TWITCH));
    let nodes = plan.graph.as_ref().unwrap().nodes.len();
    split(
        &mut plan,
        &[KeptByDestination {
            destination: TWITCH,
            follows: None,
            inputs: BTreeSet::from([mic]),
        }],
    );
    plan.validate().unwrap();
    let graph = plan.graph.as_ref().unwrap();
    assert_eq!(graph.nodes.len(), nodes + 2, "no bus on the way: no copy");
    let into = |tap: TapId| {
        let key = graph.tap_node(tap).unwrap().key;
        graph
            .connections
            .iter()
            .filter(|c| c.to == key)
            .map(|c| (c.from, c.gain, c.muted, c.tap))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        into(delayed_tap(TWITCH)),
        [(source(desktop), 0.9, false, TapPoint::PreFader)]
    );
    // Its own mix is still whole, for a stream without a delay.
    assert_eq!(inputs_of(&plan, TapId::Destination(TWITCH)), before);
    // Its gain and its mute go with it.
    assert_eq!(
        into(live_tap(TWITCH)),
        [(source(mic), 0.5, true, TapPoint::PreFader)]
    );
}

#[test]
fn two_destinations_keep_different_inputs_live_over_one_mix() {
    let (document, desktop, mic) = document();
    let mut plan = plan_of(&document);
    let follows = streaming(&document);
    let kept = |destination, input| KeptByDestination {
        destination,
        follows,
        inputs: BTreeSet::from([input]),
    };
    split(&mut plan, &[kept(TWITCH, mic), kept(OTHER, desktop)]);
    plan.validate().expect("no key is given twice");
    assert_eq!(
        inputs_of(&plan, delayed_tap(TWITCH)),
        BTreeSet::from([desktop])
    );
    assert_eq!(inputs_of(&plan, live_tap(TWITCH)), BTreeSet::from([mic]));
    assert_eq!(inputs_of(&plan, delayed_tap(OTHER)), BTreeSet::from([mic]));
    assert_eq!(inputs_of(&plan, live_tap(OTHER)), BTreeSet::from([desktop]));
}

#[test]
fn nothing_is_split_where_nothing_kept_is_heard() {
    let (document, _, _) = document();
    let mut plan = plan_of(&document);
    split(
        &mut plan,
        &[
            // An input the routing does not have.
            KeptByDestination {
                destination: TWITCH,
                follows: streaming(&document),
                inputs: BTreeSet::from([InputId::from_raw(99)]),
            },
            // No mix of its own and none to follow.
            KeptByDestination {
                destination: OTHER,
                follows: None,
                inputs: BTreeSet::from([InputId::from_raw(1)]),
            },
        ],
    );
    plan.validate().unwrap();
    // The delayed part of the first is its whole mix: nothing is lost, and
    // nothing is heard live.
    assert_eq!(inputs_of(&plan, delayed_tap(TWITCH)).len(), 2);
    assert_eq!(inputs_of(&plan, live_tap(TWITCH)), BTreeSet::new());
    let graph = plan.graph.as_ref().unwrap();
    assert!(graph.tap_node(delayed_tap(OTHER)).is_none());
}

#[test]
fn a_delayed_source_never_keys_the_live_part() {
    let (document, desktop, mic) = document();
    let master = document.master().unwrap().id;
    // The desktop keys the voice bus's compressor.
    let voice = document
        .buses
        .iter()
        .find(|bus| bus.id != master)
        .unwrap()
        .id;
    let mut plan = plan_of(&document);
    let key = NodeKey::Processor(ProcessorId::from_raw(7));
    let graph = plan.graph.as_mut().unwrap();
    graph.nodes.push(NodePlan {
        key,
        kind: NodeKind::Sidechain {
            target: NodeKey::Bus(voice),
        },
        layout: ChannelLayout::Stereo,
        gain: 1.0,
        muted: false,
        pan: 0.0,
    });
    for input in [desktop, mic] {
        graph.connections.push(ConnectionPlan {
            from: node_key(NodeRef::Input(input)),
            to: key,
            tap: TapPoint::PostFader,
            gain: 1.0,
            muted: false,
            map: None,
        });
    }
    split(
        &mut plan,
        &[KeptByDestination {
            destination: TWITCH,
            follows: streaming(&document),
            inputs: BTreeSet::from([mic]),
        }],
    );
    plan.validate().expect("the copies of the key are valid");
    let graph = plan.graph.as_ref().unwrap();
    let keyed_by = |part| {
        let key = copy_key(key, part, 0);
        graph
            .connections
            .iter()
            .filter(|c| c.to == key)
            .map(|c| c.from)
            .collect::<Vec<_>>()
    };
    assert_eq!(keyed_by(Part::Live), [source(mic)]);
    assert_eq!(keyed_by(Part::Delayed), [source(desktop), source(mic)]);
}
