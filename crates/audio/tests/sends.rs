//! Sends to Aux buses (ADR-0184) through the offline engine over
//! simulated devices: no real device is opened.
//!
//! A microphone sends to two Aux buses and nowhere else: "Pre" before
//! its fader and "Post" after it. Both buses stay at unity, so what each
//! one plays is exactly what its send carries. The routing is edited the
//! way the routing service edits it (domain commands, then
//! `build_plan`) while the engine runs, and every comparison is made on
//! a block after the one-block ramp of the change:
//!
//! - a pre-fader send ignores the microphone's fader, mute and pan: the
//!   Pre bus is the microphone's signal bit for bit whatever they are;
//! - a post-fader send follows them: the Post bus is the signal times
//!   the fader, panned, and silent while the microphone is muted;
//! - each send's level and mute act on that send alone;
//! - the input trim is applied before both taps, so both follow it;
//! - an input monitored only sends nothing (ADR-0154).

mod support;

use openrecord_application::ports::audio_engine::{AudioEnginePort, MixPlan, SourceKey};
use openrecord_application::services::audio_plan::{build_plan, node_key};
use openrecord_domain::audio_routing::{
    default_document, validate, BusId, BusKind, ChannelLayout, ConnectionId, DeviceRef, InputId,
    InputKind, MonitorMode, NodeRef, RoutingCommand, RoutingDocument, SendSettings, Strip,
    TapPoint,
};
use support::rig::{Rig, Tone};

/// Desktop audio on "a", the microphone on "c".
const TONES: [Tone; 2] = [("a", 1000.0, 0.5), ("c", 660.0, 0.4)];

/// Largest difference allowed between a scaled send and the signal times
/// its gains: one rounding of an `f32` product at these levels.
const TOLERANCE: f32 = 1e-6;

/// The routing of the tests and what the tests address in it.
struct Routing {
    document: RoutingDocument,
    mic: InputId,
    pre_bus: BusId,
    post_bus: BusId,
    pre: ConnectionId,
    post: ConnectionId,
}

fn add_aux(document: &mut RoutingDocument, name: &str) -> BusId {
    let command = document.add_bus_command(name, BusKind::Aux, ChannelLayout::Stereo);
    command.apply(document).unwrap();
    document.buses.last().unwrap().id
}

fn routing() -> Routing {
    let mut document = default_document();
    let device = DeviceRef {
        endpoint_id: "c".into(),
        name_hint: None,
        stable_id: None,
    };
    let command = document.add_input_command("Mic", InputKind::Loopback(device));
    command.apply(&mut document).unwrap();
    let mic = document.inputs[1].id;
    let pre_bus = add_aux(&mut document, "Pre");
    let post_bus = add_aux(&mut document, "Post");
    let from = NodeRef::Input(mic);
    for (bus, tap) in [
        (pre_bus, TapPoint::PreFader),
        (post_bus, TapPoint::PostFader),
    ] {
        let command = document.add_send_command(from, bus, tap).unwrap();
        command.apply(&mut document).unwrap();
    }
    let sends = document.sends_of(from);
    validate(&document).unwrap();
    Routing {
        mic,
        pre_bus,
        post_bus,
        pre: sends[0].connection,
        post: sends[1].connection,
        document,
    }
}

fn plan(document: &RoutingDocument) -> MixPlan {
    build_plan(&validate(document).unwrap())
}

/// The engine running `routing`, warmed up.
fn start(routing: &Routing) -> Rig {
    let mut rig = Rig::new(&TONES);
    rig.engine.apply(plan(&routing.document)).unwrap();
    rig.warm_up();
    rig
}

/// Apply `command` to the routing and give the engine its plan.
fn edit(rig: &Rig, routing: &mut Routing, command: &RoutingCommand) {
    command.apply(&mut routing.document).unwrap();
    rig.engine.apply(plan(&routing.document)).unwrap();
}

fn set_strip(rig: &Rig, routing: &mut Routing, strip: Strip) {
    let node = NodeRef::Input(routing.mic);
    edit(rig, routing, &RoutingCommand::SetStrip { node, strip });
}

fn set_send(rig: &Rig, routing: &mut Routing, send: ConnectionId, settings: SendSettings) {
    let command = routing
        .document
        .set_send_command(send, settings)
        .unwrap()
        .expect("a change");
    edit(rig, routing, &command);
}

/// One block as the engine rendered it: the microphone's signal (after
/// its trim) and the two Aux buses, planar.
struct Block {
    mic: Vec<Vec<f32>>,
    pre: Vec<Vec<f32>>,
    post: Vec<Vec<f32>>,
}

/// Render the ramp block of the last change and one more, and return
/// the last.
fn settle(rig: &mut Rig, routing: &Routing) -> Block {
    rig.run(2);
    let mic = rig
        .driver
        .source_output(SourceKey(routing.mic.get()))
        .expect("the microphone's source")
        .to_vec();
    Block {
        mic,
        pre: rig.output(node_key(NodeRef::Bus(routing.pre_bus))),
        post: rig.output(node_key(NodeRef::Bus(routing.post_bus))),
    }
}

fn bits(planar: &[Vec<f32>]) -> Vec<Vec<u32>> {
    planar
        .iter()
        .map(|c| c.iter().map(|s| s.to_bits()).collect())
        .collect()
}

fn peak(planar: &[Vec<f32>]) -> f32 {
    planar.iter().flatten().fold(0.0, |m, s| m.max(s.abs()))
}

/// The largest difference between `got` and `want` times the gain of
/// each channel.
fn scaled_error(got: &[Vec<f32>], want: &[Vec<f32>], gains: [f32; 2]) -> f32 {
    assert_eq!(got.len(), 2);
    got.iter()
        .zip(want)
        .zip(gains)
        .flat_map(|((g, w), gain)| g.iter().zip(w).map(move |(g, w)| (g - w * gain).abs()))
        .fold(0.0, f32::max)
}

fn assert_scaled(name: &str, got: &[Vec<f32>], want: &[Vec<f32>], gains: [f32; 2]) {
    let error = scaled_error(got, want, gains);
    assert!(
        error <= TOLERANCE,
        "{name}: largest difference {error} from the signal times {gains:?}"
    );
}

fn strip(gain: f32, muted: bool, pan: f32) -> Strip {
    Strip {
        gain,
        muted,
        pan,
        ..Strip::default()
    }
}

#[test]
fn a_pre_fader_send_ignores_the_fader_and_a_post_fader_send_follows_it() {
    let mut routing = routing();
    let mut rig = start(&routing);
    let block = settle(&mut rig, &routing);
    // At unity both sends carry the microphone bit for bit.
    assert!(peak(&block.mic) > 0.39, "mic peak {}", peak(&block.mic));
    assert_eq!(bits(&block.pre), bits(&block.mic));
    assert_eq!(bits(&block.post), bits(&block.mic));

    let mut checked = 0;
    for gain in [0.5, 0.25, 0.1, 0.0, 2.0] {
        set_strip(&rig, &mut routing, strip(gain, false, 0.0));
        let block = settle(&mut rig, &routing);
        assert_eq!(bits(&block.pre), bits(&block.mic), "pre at fader {gain}");
        assert_scaled("post", &block.post, &block.mic, [gain; 2]);
        println!(
            "fader {gain}: mic peak {:.4}, pre peak {:.4}, post peak {:.4}",
            peak(&block.mic),
            peak(&block.pre),
            peak(&block.post)
        );
        checked += 1;
    }

    // Muted: the post-fader send is silent, the pre-fader one is not.
    set_strip(&rig, &mut routing, strip(0.5, true, 0.0));
    let block = settle(&mut rig, &routing);
    assert_eq!(bits(&block.pre), bits(&block.mic));
    assert!(block.post.iter().flatten().all(|s| s.to_bits() == 0));

    // Panned hard left: the post-fader send loses its right channel, the
    // pre-fader one keeps both.
    set_strip(&rig, &mut routing, strip(0.5, false, -1.0));
    let block = settle(&mut rig, &routing);
    assert_eq!(bits(&block.pre), bits(&block.mic));
    assert_scaled("post panned", &block.post, &block.mic, [0.5, 0.0]);
    println!(
        "{checked} fader positions, mute and pan: pre-fader bit-exact, post-fader within \
         {TOLERANCE}"
    );
}

#[test]
fn each_send_has_its_own_level_and_mute() {
    let mut routing = routing();
    let mut rig = start(&routing);
    let swaps = rig.engine.metrics().graph.swaps;
    set_strip(&rig, &mut routing, strip(0.25, false, 0.0));
    let (pre, post) = (routing.pre, routing.post);

    // The pre-fader send at half: Pre is half the signal whatever the
    // fader; Post still follows the fader alone.
    let half = SendSettings {
        level: 0.5,
        muted: false,
        tap: TapPoint::PreFader,
    };
    set_send(&rig, &mut routing, pre, half);
    let block = settle(&mut rig, &routing);
    assert_scaled("pre at half", &block.pre, &block.mic, [0.5; 2]);
    assert_scaled("post", &block.post, &block.mic, [0.25; 2]);

    // The post-fader send at +6 dB: fader and level multiply.
    let louder = SendSettings {
        level: 2.0,
        muted: false,
        tap: TapPoint::PostFader,
    };
    set_send(&rig, &mut routing, post, louder);
    let block = settle(&mut rig, &routing);
    assert_scaled("post at +6 dB", &block.post, &block.mic, [0.5; 2]);
    assert_scaled("pre unchanged", &block.pre, &block.mic, [0.5; 2]);

    // Muting one send silences it alone.
    set_send(
        &rig,
        &mut routing,
        pre,
        SendSettings {
            muted: true,
            ..half
        },
    );
    let block = settle(&mut rig, &routing);
    assert!(block.pre.iter().flatten().all(|s| s.to_bits() == 0));
    assert_scaled("post with pre muted", &block.post, &block.mic, [0.5; 2]);
    set_send(
        &rig,
        &mut routing,
        post,
        SendSettings {
            muted: true,
            ..louder
        },
    );
    set_send(&rig, &mut routing, pre, half);
    let block = settle(&mut rig, &routing);
    assert!(block.post.iter().flatten().all(|s| s.to_bits() == 0));
    assert_scaled("pre with post muted", &block.pre, &block.mic, [0.5; 2]);
    // A fader, a send's level and a send's mute only change
    // parameters: no new graph was swapped in.
    assert_eq!(rig.engine.metrics().graph.swaps, swaps);
}

#[test]
fn moving_a_send_before_or_after_the_fader_changes_what_it_follows() {
    let mut routing = routing();
    let mut rig = start(&routing);
    set_strip(&rig, &mut routing, strip(0.25, false, 0.0));
    let unity = |tap| SendSettings {
        level: 1.0,
        muted: false,
        tap,
    };
    let (pre, post) = (routing.pre, routing.post);
    // Pre becomes post-fader: it now follows the fader.
    set_send(&rig, &mut routing, pre, unity(TapPoint::PostFader));
    // Post becomes pre-fader: it no longer does.
    set_send(&rig, &mut routing, post, unity(TapPoint::PreFader));
    // A tap change is a new graph: give it its swap and its fade.
    rig.run(3);
    let block = settle(&mut rig, &routing);
    assert_scaled("pre now post-fader", &block.pre, &block.mic, [0.25; 2]);
    assert_eq!(bits(&block.post), bits(&block.mic));
}

#[test]
fn the_trim_comes_before_both_taps() {
    let mut routing = routing();
    let mut rig = start(&routing);
    let before = settle(&mut rig, &routing);
    let mut input = routing.document.input(routing.mic).unwrap().clone();
    input.trim = 0.5;
    let command = RoutingCommand::UpdateInput(Box::new(input));
    edit(&rig, &mut routing, &command);
    set_strip(&rig, &mut routing, strip(0.5, false, 0.0));
    let block = settle(&mut rig, &routing);
    // The microphone's signal is trimmed: half its earlier peak.
    let (was, now) = (peak(&before.mic), peak(&block.mic));
    assert!((now - was * 0.5).abs() < 0.01, "peak {was} then {now}");
    assert_eq!(bits(&block.pre), bits(&block.mic));
    assert_scaled("post", &block.post, &block.mic, [0.5; 2]);
}

#[test]
fn a_pre_fader_send_holds_still_while_the_fader_ramps() {
    // The block in which the fader moves from unity to silence: the
    // post-fader send ramps down within the block, the pre-fader send
    // does not move at all.
    let mut routing = routing();
    let mut rig = start(&routing);
    settle(&mut rig, &routing);
    set_strip(&rig, &mut routing, strip(0.0, false, 0.0));
    rig.step();
    let mic = rig
        .driver
        .source_output(SourceKey(routing.mic.get()))
        .unwrap()
        .to_vec();
    let pre = rig.output(node_key(NodeRef::Bus(routing.pre_bus)));
    let post = rig.output(node_key(NodeRef::Bus(routing.post_bus)));
    assert_eq!(bits(&pre), bits(&mic));
    // The ramp: never louder than the signal, and silent at its end.
    for (p, m) in post.iter().flatten().zip(mic.iter().flatten()) {
        assert!(p.abs() <= m.abs() + TOLERANCE);
    }
    assert!(post
        .iter()
        .all(|c| c.last().is_some_and(|s| s.abs() < 1e-3)));
}

#[test]
fn a_monitored_only_input_sends_nothing() {
    // ADR-0154: monitored only, an input reaches the monitoring bus and
    // nothing else, its sends included, since an Aux bus may feed a
    // recording or a stream. The sends stay in the document.
    let mut routing = routing();
    let mut rig = start(&routing);
    let command = routing
        .document
        .monitor_command(routing.mic, MonitorMode::MonitorOnly)
        .unwrap()
        .expect("a new mode");
    edit(&rig, &mut routing, &command);
    let block = settle(&mut rig, &routing);
    assert!(peak(&block.mic) > 0.39);
    assert!(block.pre.iter().flatten().all(|s| s.to_bits() == 0));
    assert!(block.post.iter().flatten().all(|s| s.to_bits() == 0));
    let monitor = routing.document.monitoring_bus().unwrap().id;
    let heard = rig.output(node_key(NodeRef::Bus(monitor)));
    assert_eq!(bits(&heard), bits(&block.mic));
    assert_eq!(
        routing.document.sends_of(NodeRef::Input(routing.mic)).len(),
        2
    );

    // Back to off: both sends carry the microphone again.
    let command = routing
        .document
        .monitor_command(routing.mic, MonitorMode::Off)
        .unwrap()
        .expect("a new mode");
    edit(&rig, &mut routing, &command);
    rig.run(3);
    let block = settle(&mut rig, &routing);
    assert_eq!(bits(&block.pre), bits(&block.mic));
    assert_eq!(bits(&block.post), bits(&block.mic));
}
