//! The two mixes of a destination that keeps sources live past Instant
//! Delay (TASK.md 17.9b, ADR-0243, ADR-0302), rendered by the engine over
//! simulated devices: the delayed part holds nothing of the source kept
//! live, the live part nothing else, the two add up to the destination's
//! mix, and every other output is bit for bit as without the split.

mod support;

use std::collections::BTreeSet;

use openrecord_application::ports::audio_engine::{
    AudioEnginePort, AudioTapStream, MixPlan, NodeKey, TapConfig, TapId,
};
use openrecord_application::services::audio_plan::build_plan;
use openrecord_application::services::audio_plan::live_split::{
    delayed_tap, live_tap, split, KeptByDestination,
};
use openrecord_domain::audio_routing::{
    default_document, validate, BusKind, ChannelLayout, DeviceRef, InputId, InputKind, MixRef,
    NodeRef, RoutingDocument, TapPoint,
};
use openrecord_domain::ids::DestinationId;
use support::rig::Rig;

/// Desktop audio on "a", a microphone on "b".
const TONES: [support::rig::Tone; 2] = [("a", 1000.0, 0.5), ("b", 440.0, 0.25)];

/// Blocks compared after the warm-up.
const BLOCKS: usize = 100;

const DELAYED: DestinationId = DestinationId::from_raw(1);

fn loopback(endpoint: &str) -> InputKind {
    InputKind::Loopback(DeviceRef {
        endpoint_id: endpoint.into(),
        name_hint: None,
        stable_id: None,
    })
}

/// The desktop (fader 0.8) and the microphone (fader 0.6) into a submix at
/// 0.7 and then the Master bus at 0.9, streamed and recorded on track 1.
fn document() -> (RoutingDocument, InputId) {
    let mut document = default_document();
    document.inputs[0].kind = loopback("a");
    let command = document.add_input_command("Mic", loopback("b"));
    command.apply(&mut document).unwrap();
    let command = document.add_bus_command("Voices", BusKind::Submix, ChannelLayout::Stereo);
    command.apply(&mut document).unwrap();
    document.inputs[0].strip.gain = 0.8;
    document.inputs[1].strip.gain = 0.6;
    let master = document.master().unwrap().id;
    let submix = document.buses.last().unwrap().id;
    for bus in &mut document.buses {
        bus.strip.gain = if bus.id == master { 0.9 } else { 0.7 };
    }
    let mic = document.inputs[1].id;
    let inputs: Vec<InputId> = document.inputs.iter().map(|input| input.id).collect();
    for (from, to) in inputs
        .into_iter()
        .map(|input| (NodeRef::Input(input), NodeRef::Bus(submix)))
        .chain([(NodeRef::Bus(submix), NodeRef::Bus(master))])
    {
        let command = document.connect_command(from, to, TapPoint::PostFader);
        command.apply(&mut document).unwrap();
    }
    document.routes.streaming = Some(MixRef::Bus(master));
    (document, mic)
}

fn start(plan: MixPlan) -> Rig {
    let mut rig = Rig::new(&TONES);
    rig.engine.apply(plan).unwrap();
    rig.warm_up();
    rig
}

fn open(rig: &Rig, tap: TapId) -> AudioTapStream {
    let config = TapConfig {
        queue_blocks: 2 * BLOCKS,
    };
    rig.engine.open_tap(tap, config).unwrap()
}

/// Every sample a tap delivered so far, with the time of the first.
fn drain(tap: &AudioTapStream) -> (Option<i64>, Vec<f32>) {
    let mut first = None;
    let mut samples = Vec::new();
    for frame in tap.frames.try_iter() {
        first.get_or_insert(frame.frame.pts.ticks);
        samples.extend(
            frame
                .frame
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .map(|bytes| f32::from_le_bytes(*bytes)),
        );
    }
    (first, samples)
}

fn peak(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0, |most, sample| most.max(sample.abs()))
}

/// How much of a tone at `hz` the left channel of `samples` holds: the
/// amplitude found by correlation.
fn tone(samples: &[f32], hz: f64) -> f64 {
    let left: Vec<f64> = samples.iter().step_by(2).map(|s| f64::from(*s)).collect();
    let (mut sine, mut cosine) = (0.0, 0.0);
    for (at, sample) in left.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let angle = std::f64::consts::TAU * hz * at as f64 / 48_000.0;
        sine += sample * angle.sin();
        cosine += sample * angle.cos();
    }
    #[allow(clippy::cast_precision_loss)]
    let count = left.len() as f64;
    2.0 * sine.hypot(cosine) / count
}

#[test]
fn the_two_parts_hold_each_its_own_sources_and_add_up_to_the_mix() {
    let (document, mic) = document();
    let whole = build_plan(&validate(&document).unwrap());
    let master = document.master().unwrap().id;
    let track = document.tracks[0].id;
    let mut parts = whole.clone();
    split(
        &mut parts,
        &[KeptByDestination {
            destination: DELAYED,
            follows: Some(NodeKey::Bus(master)),
            inputs: BTreeSet::from([mic]),
        }],
    );

    let mut plain = start(whole);
    let mut divided = start(parts);
    let mix = open(&plain, TapId::Bus(master));
    let recorded = open(&plain, TapId::Track(track));
    let mix_too = open(&divided, TapId::Bus(master));
    let recorded_too = open(&divided, TapId::Track(track));
    let delayed = open(&divided, delayed_tap(DELAYED));
    let live = open(&divided, live_tap(DELAYED));
    for _ in 0..BLOCKS {
        plain.step();
        divided.step();
    }

    let (start, mix) = drain(&mix);
    assert!(peak(&mix) > 0.1, "the mix has sound");
    let bits = |samples: &[f32]| samples.iter().map(|s| s.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(&drain(&mix_too).1), bits(&mix), "the streaming mix");
    assert_eq!(
        bits(&drain(&recorded_too).1),
        bits(&drain(&recorded).1),
        "the recorded track"
    );

    let (delayed_start, delayed) = drain(&delayed);
    let (live_start, live) = drain(&live);
    assert_eq!((delayed_start, live_start), (start, start), "in step");
    assert_eq!(delayed.len(), mix.len());
    let worst = delayed
        .iter()
        .zip(&live)
        .zip(&mix)
        .map(|((delayed, live), mix)| (delayed + live - mix).abs())
        .fold(0.0, f32::max);
    assert!(worst < 1e-6, "the parts miss the mix by {worst}");
    // The desktop is at 1000 Hz, the microphone at 440 Hz: whole periods
    // of both fit the blocks compared.
    assert!(tone(&delayed, 1000.0) > 0.1);
    assert!(tone(&delayed, 440.0) < 1e-3, "the microphone is delayed");
    assert!(tone(&live, 440.0) > 0.05);
    assert!(tone(&live, 1000.0) < 1e-3, "the desktop is heard live");
}
