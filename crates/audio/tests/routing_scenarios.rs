//! Routing documents through the whole chain (ADR-0021): a domain
//! document, validated, turned into a plan by the application, rendered
//! by the engine. Pre- and post-fader sends, mute, solo, destination
//! mixes, channel conversions, disconnects and per-layout taps.

mod support;

use openrecord_application::ports::audio_engine::{
    AudioEnginePort, MixPlan, NodeKey, SourceKey, TapConfig, TapId,
};
use openrecord_application::services::audio_plan::{build_plan, node_key};
use openrecord_domain::audio_routing::{
    default_document, validate, BusKind, CustomMixEntry, DestinationMix, DeviceRef, InputKind,
    MixRef, NodeRef, RoutingCommand, RoutingDocument, Strip, TapPoint,
};
use openrecord_domain::ids::{AudioTrackId, DestinationId};
use openrecord_media_core::ChannelLayout;
use support::rig::Rig;

/// The default document plus a second input on endpoint `b`.
fn document() -> RoutingDocument {
    let mut document = default_document();
    let add = document.add_input_command(
        "Game",
        InputKind::Loopback(DeviceRef {
            endpoint_id: "b".into(),
            name_hint: None,
            stable_id: None,
        }),
    );
    add.apply(&mut document).unwrap();
    document
}

fn plan(document: &RoutingDocument) -> MixPlan {
    build_plan(&validate(document).unwrap())
}

fn rig() -> Rig {
    // "a" is the default output: Desktop Audio reads it.
    Rig::new(&[("a", 1000.0, 0.5), ("b", 440.0, 0.25)])
}

fn start(rig: &mut Rig, document: &RoutingDocument) {
    rig.engine.apply(plan(document)).unwrap();
    rig.warm_up();
}

fn apply(rig: &Rig, document: &RoutingDocument) {
    rig.engine.apply(plan(document)).unwrap();
}

fn connect(document: &mut RoutingDocument, from: NodeRef, to: NodeRef, tap: TapPoint) {
    let command = document.connect_command(from, to, tap);
    command.apply(document).unwrap();
}

fn input_block(rig: &Rig, key: SourceKey) -> Vec<Vec<f32>> {
    rig.driver.source_output(key).unwrap().to_vec()
}

fn silent(block: &[Vec<f32>]) -> bool {
    block.iter().flatten().all(|s| *s == 0.0)
}

#[test]
fn pre_fader_sends_ignore_the_fader_and_the_mute() {
    let mut document = document();
    let game = document.inputs[1].id;
    let (track2, track3) = (document.tracks[1].id, document.tracks[2].id);
    connect(
        &mut document,
        NodeRef::Input(game),
        NodeRef::Track(track2),
        TapPoint::PostFader,
    );
    connect(
        &mut document,
        NodeRef::Input(game),
        NodeRef::Track(track3),
        TapPoint::PreFader,
    );
    let mut rig = rig();
    start(&mut rig, &document);
    RoutingCommand::SetStrip {
        node: NodeRef::Input(game),
        strip: Strip {
            gain: 0.25,
            muted: true,
            solo: false,
            pan: 0.0,
        },
    }
    .apply(&mut document)
    .unwrap();
    apply(&rig, &document);
    rig.run(2);
    let key = SourceKey(game.get());
    assert!(silent(&rig.output(NodeKey::Track(track2))));
    assert_eq!(rig.output(NodeKey::Track(track3)), input_block(&rig, key));
}

#[test]
fn solo_changes_what_the_monitor_hears_and_nothing_recorded() {
    let mut document = document();
    let master = NodeRef::Bus(document.master().unwrap().id);
    let add = document.add_bus_command("Monitor", BusKind::Monitor, ChannelLayout::Stereo);
    add.apply(&mut document).unwrap();
    let monitor = document.buses[1].id;
    connect(
        &mut document,
        master,
        NodeRef::Bus(monitor),
        TapPoint::PostFader,
    );
    let game = document.inputs[1].id;
    let track2 = document.tracks[1].id;
    connect(
        &mut document,
        NodeRef::Input(game),
        NodeRef::Track(track2),
        TapPoint::PostFader,
    );
    let mut soloed = document.clone();
    RoutingCommand::SetStrip {
        node: NodeRef::Input(game),
        strip: Strip {
            gain: 1.0,
            muted: false,
            solo: true,
            pan: 0.0,
        },
    }
    .apply(&mut soloed)
    .unwrap();

    // Two identical engines; one solos the game input.
    let mut plain = rig();
    let mut solo = rig();
    start(&mut plain, &document);
    start(&mut solo, &document);
    apply(&solo, &soloed);
    for _ in 0..5 {
        plain.step();
        solo.step();
        for track in &document.tracks {
            let key = NodeKey::Track(track.id);
            assert_eq!(plain.output(key), solo.output(key), "{key}");
        }
    }
    let key = SourceKey(game.get());
    assert_eq!(
        solo.output(NodeKey::Bus(monitor)),
        input_block(&solo, key),
        "the monitor hears only the soloed input"
    );
    assert_ne!(
        plain.output(NodeKey::Bus(monitor)),
        solo.output(NodeKey::Bus(monitor))
    );
}

#[test]
fn destination_mixes_follow_a_track_or_their_own_inputs() {
    let mut document = document();
    let game = document.inputs[1].id;
    let track2 = document.tracks[1].id;
    connect(
        &mut document,
        NodeRef::Input(game),
        NodeRef::Track(track2),
        TapPoint::PostFader,
    );
    let follow = DestinationId::from_raw(1);
    let custom = DestinationId::from_raw(2);
    document.routes.destination_mixes = vec![
        (follow, DestinationMix::Follow(MixRef::Track(track2))),
        (
            custom,
            DestinationMix::Custom(vec![CustomMixEntry {
                input: game,
                gain: 0.5,
                muted: false,
                tap: TapPoint::PreFader,
            }]),
        ),
    ];
    let mut rig = rig();
    start(&mut rig, &document);
    rig.step();
    assert_eq!(
        rig.output(NodeKey::Destination(follow)),
        rig.output(NodeKey::Track(track2))
    );
    let half: Vec<Vec<f32>> = input_block(&rig, SourceKey(game.get()))
        .iter()
        .map(|c| c.iter().map(|s| s * 0.5).collect())
        .collect();
    assert_eq!(rig.output(NodeKey::Destination(custom)), half);
}

#[test]
fn a_mono_track_hears_both_sides_at_half_and_disconnects_leave_silence() {
    let mut document = document();
    let game = document.inputs[1].id;
    let mut track = document.tracks[1].clone();
    track.layout = ChannelLayout::Mono;
    RoutingCommand::UpdateTrack(Box::new(track.clone()))
        .apply(&mut document)
        .unwrap();
    connect(
        &mut document,
        NodeRef::Input(game),
        NodeRef::Track(track.id),
        TapPoint::PostFader,
    );
    let mut rig = rig();
    start(&mut rig, &document);
    rig.step();
    let input = input_block(&rig, SourceKey(game.get()));
    let mono: Vec<f32> = input[0]
        .iter()
        .zip(&input[1])
        .map(|(l, r)| l * 0.5 + r * 0.5)
        .collect();
    let out = rig.output(NodeKey::Track(track.id));
    assert_eq!(out.len(), 1);
    for (a, b) in out[0].iter().zip(&mono) {
        assert!((a - b).abs() <= 1e-7);
    }

    let connection = document.connections.last().unwrap().id;
    RoutingCommand::Disconnect { connection }
        .apply(&mut document)
        .unwrap();
    apply(&rig, &document);
    rig.step();
    // The ramp block fades out, then exact silence.
    assert!(!silent(&rig.output(NodeKey::Track(track.id))));
    rig.step();
    assert!(silent(&rig.output(NodeKey::Track(track.id))));
}

#[test]
fn taps_deliver_their_node_layout() {
    let mut document = document();
    let game = document.inputs[1].id;
    let (mono, surround) = (document.tracks[1].clone(), document.tracks[2].clone());
    for (track, layout) in [
        (mono.clone(), ChannelLayout::Mono),
        (surround.clone(), ChannelLayout::FivePointOne),
    ] {
        let id = track.id;
        let mut track = track;
        track.layout = layout;
        RoutingCommand::UpdateTrack(Box::new(track))
            .apply(&mut document)
            .unwrap();
        connect(
            &mut document,
            NodeRef::Input(game),
            NodeRef::Track(id),
            TapPoint::PostFader,
        );
    }
    let mut rig = rig();
    start(&mut rig, &document);
    let mono_tap = rig
        .engine
        .open_tap(TapId::Track(mono.id), TapConfig::default())
        .unwrap();
    let surround_tap = rig
        .engine
        .open_tap(TapId::Track(surround.id), TapConfig::default())
        .unwrap();
    assert_eq!(mono_tap.layout, ChannelLayout::Mono);
    assert_eq!(surround_tap.layout, ChannelLayout::FivePointOne);
    assert!(rig
        .engine
        .open_tap(
            TapId::Track(AudioTrackId::from_raw(99)),
            TapConfig::default()
        )
        .is_err());
    rig.run(3);
    let frame = mono_tap.frames.try_recv().unwrap();
    assert_eq!(frame.frame.layout, ChannelLayout::Mono);
    assert_eq!(frame.frame.data.len(), 480 * 4);
    let frame = surround_tap.frames.try_recv().unwrap();
    assert_eq!(frame.frame.data.len(), 480 * 6 * 4);

    // The surround track disappears: its tap keeps its timeline with
    // silence.
    let node = NodeRef::Track(surround.id);
    let before: Vec<_> = surround_tap.frames.try_iter().collect();
    RoutingCommand::Remove { node }
        .apply(&mut document)
        .unwrap();
    apply(&rig, &document);
    rig.run(3);
    let after: Vec<_> = surround_tap.frames.try_iter().collect();
    assert_eq!(after.len(), 3);
    assert_eq!(
        after[0].frame.pts.ticks,
        before.last().unwrap().frame.pts.ticks + 480
    );
    assert!(after.iter().all(|f| f.frame.data.iter().all(|b| *b == 0)));
    assert!(rig.driver.node_output(node_key(node)).is_none());
}
