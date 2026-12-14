//! Effect chains edited through the routing service while the engine
//! runs (ADR-0071).
//!
//! An [`AudioRoutingService`] drives a manually stepped engine over a
//! simulated 440 Hz desktop device. Its chain on the Master bus is edited
//! between blocks: bypasses, mixes and parameters must reach the running
//! chain as edits (the same chain object keeps running, its changes
//! smoothed), effects added, moved or removed must swap a new chain in
//! between two blocks, crossfaded with the one it replaces, and the
//! mixer must keep producing every block, finite, without a gap in its
//! timestamps.

mod support;

use std::sync::Arc;

use openrecord_application::errors::ApplicationError;
use openrecord_application::in_memory::InMemoryAudioRoutingRepository;
use openrecord_application::ports::audio_engine::{AudioEnginePort, NodeKey};
use openrecord_application::ports::audio_routing::AudioPresetCodec;
use openrecord_application::services::audio_routing::{
    AudioRoutingError, AudioRoutingService, EditOutcome,
};
use openrecord_audio::effects::chain::EffectChain;
use openrecord_domain::audio_routing::{
    CompressorSettings, Effect, EffectError, EffectSlot, LimiterSettings, NodeRef, RoutingPreset,
};
use support::rig::{Rig, Tone};

const DESKTOP: [Tone; 1] = [("desktop", 440.0, 0.5)];

/// Presets are not used here.
struct NoCodec;

impl AudioPresetCodec for NoCodec {
    fn encode(&self, _: &RoutingPreset) -> Result<Vec<u8>, ApplicationError> {
        Err(ApplicationError::Adapter("no preset codec".into()))
    }

    fn decode(&self, _: &[u8]) -> Result<RoutingPreset, ApplicationError> {
        Err(ApplicationError::Adapter("no preset codec".into()))
    }
}

/// What a run of blocks looked like on the Master bus.
#[derive(Debug, Clone, Copy)]
struct Stats {
    /// Largest step between two consecutive samples of a channel.
    max_step: f32,
    /// Smallest block peak.
    min_peak: f32,
}

/// Follows the Master bus across blocks: timestamps without a gap,
/// finite samples, steps measured across block edges too.
struct Probe {
    key: NodeKey,
    pts: Option<i64>,
    last: Option<[f32; 2]>,
    blocks: usize,
}

impl Probe {
    fn run(&mut self, rig: &mut Rig, blocks: usize) -> Stats {
        let mut stats = Stats {
            max_step: 0.0,
            min_peak: f32::MAX,
        };
        for _ in 0..blocks {
            let pts = rig.step();
            if let Some(previous) = self.pts {
                assert_eq!(pts, previous + 480, "a block was skipped or repeated");
            }
            self.pts = Some(pts);
            self.blocks += 1;
            let output = rig.output(self.key);
            assert_eq!(output.len(), 2);
            let mut peak = 0.0_f32;
            for (channel, samples) in output.iter().enumerate() {
                assert_eq!(samples.len(), 480);
                let mut previous = self.last.map(|l| l[channel]);
                for &sample in samples {
                    assert!(sample.is_finite());
                    peak = peak.max(sample.abs());
                    if let Some(previous) = previous {
                        stats.max_step = stats.max_step.max((sample - previous).abs());
                    }
                    previous = Some(sample);
                }
            }
            self.last = Some([output[0][479], output[1][479]]);
            stats.min_peak = stats.min_peak.min(peak);
        }
        stats
    }
}

fn running_chain(rig: &Rig, key: NodeKey) -> Option<*const EffectChain> {
    rig.driver.effect_chain(key).map(std::ptr::from_ref)
}

fn compressor(ratio: f32) -> Effect {
    Effect::Compressor(CompressorSettings {
        threshold_db: -20.0,
        ratio,
        ..CompressorSettings::default()
    })
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_live_engine_keeps_running_while_its_chain_is_edited() {
    let mut rig = Rig::new(&DESKTOP);
    let service = AudioRoutingService::open(
        Arc::new(InMemoryAudioRoutingRepository::default()),
        Arc::new(NoCodec),
    )
    .unwrap();
    service
        .attach_engine(Arc::clone(&rig.engine) as Arc<dyn AudioEnginePort>)
        .unwrap();
    let master_id = service.document().master().unwrap().id;
    let master = NodeRef::Bus(master_id);
    let key = NodeKey::Bus(master_id);
    rig.warm_up();
    let mut probe = Probe {
        key,
        pts: None,
        last: None,
        blocks: 0,
    };
    let baseline = probe.run(&mut rig, 50);
    println!(
        "no chain: largest step {:.5}, smallest block peak {:.4}",
        baseline.max_step, baseline.min_peak
    );
    assert!(
        baseline.min_peak > 0.45,
        "the desktop tone reaches the Master bus"
    );
    assert_eq!(running_chain(&rig, key), None);

    // Each edit is applied between two blocks, then the engine keeps
    // rendering. `swap` says whether a new chain must be running.
    let edit = |rig: &mut Rig,
                probe: &mut Probe,
                label: &str,
                swap: bool,
                change: &dyn Fn() -> Result<EditOutcome, AudioRoutingError>| {
        let before = running_chain(rig, key);
        assert_eq!(change().unwrap(), EditOutcome::Applied, "{label}");
        let stats = probe.run(rig, 10);
        let after = running_chain(rig, key);
        if swap {
            assert_ne!(after, before, "{label}: a new chain runs");
        } else {
            assert_eq!(
                after, before,
                "{label}: the running chain is edited in place"
            );
        }
        println!(
            "{label}: {} chain, largest step {:.5}, smallest block peak {:.4}",
            if swap { "new" } else { "same" },
            stats.max_step,
            stats.min_peak
        );
        stats
    };

    // A chain set on the node fades in over what it played (here the dry
    // signal), and a removed one fades out.
    let mut faded = vec![edit(
        &mut rig,
        &mut probe,
        "add a compressor",
        true,
        &|| service.add_effect(master, None, EffectSlot::new(compressor(2.0))),
    )];
    probe.run(&mut rig, 50);
    let mut in_place = vec![edit(
        &mut rig,
        &mut probe,
        "compressor ratio 2 -> 8",
        false,
        &|| service.set_effect(master, 0, compressor(8.0)),
    )];
    in_place.push(edit(
        &mut rig,
        &mut probe,
        "compressor mix 1 -> 0.5",
        false,
        &|| service.set_effect_mix(master, 0, 0.5),
    ));
    in_place.push(edit(
        &mut rig,
        &mut probe,
        "compressor bypassed",
        false,
        &|| service.set_effect_bypass(master, 0, true),
    ));
    in_place.push(edit(
        &mut rig,
        &mut probe,
        "compressor back",
        false,
        &|| service.set_effect_bypass(master, 0, false),
    ));

    faded.push(edit(&mut rig, &mut probe, "add a limiter", true, &|| {
        service.add_effect(
            master,
            None,
            EffectSlot::new(Effect::Limiter(LimiterSettings::default())),
        )
    }));
    // 5 ms of lookahead at 48 kHz.
    assert_eq!(rig.engine.effect_chain_latency(key), Some(240));
    probe.run(&mut rig, 20);
    in_place.push(edit(
        &mut rig,
        &mut probe,
        "limiter ceiling -1 -> -9 dB",
        false,
        &|| {
            service.set_effect(
                master,
                1,
                Effect::Limiter(LimiterSettings {
                    ceiling_db: -9.0,
                    ..LimiterSettings::default()
                }),
            )
        },
    ));

    // Refused edits change nothing in the engine.
    let running = running_chain(&rig, key);
    let error = service
        .set_effect(master, 0, compressor(500.0))
        .unwrap_err();
    assert!(matches!(
        error,
        AudioRoutingError::Effect(EffectError::OutOfRange(_))
    ));
    println!("refused: {error}");
    probe.run(&mut rig, 5);
    assert_eq!(running_chain(&rig, key), running);

    faded.push(edit(
        &mut rig,
        &mut probe,
        "limiter moved first",
        true,
        &|| service.move_effect(master, 1, 0),
    ));
    faded.push(edit(&mut rig, &mut probe, "limiter removed", true, &|| {
        service.remove_effect(master, 0)
    }));
    assert_eq!(rig.engine.effect_chain_latency(key), Some(0));
    let running = running_chain(&rig, key);
    let chain = rig.driver.effect_chain(key).unwrap();
    assert_eq!(chain.slots().len(), 1);
    assert_eq!(running, Some(std::ptr::from_ref(chain)));
    assert_eq!(
        service.remove_effect(master, 0).unwrap(),
        EditOutcome::Applied
    );
    let removal = probe.run(&mut rig, 5);
    println!(
        "last effect removed: largest step {:.5}, smallest block peak {:.4}",
        removal.max_step, removal.min_peak
    );
    faded.push(removal);
    assert_eq!(running_chain(&rig, key), None, "the last effect removed");
    assert_eq!(rig.engine.effect_chain_latency(key), None);

    // Undo brings the compressor back.
    assert_eq!(service.undo().unwrap(), EditOutcome::Applied);
    probe.run(&mut rig, 5);
    assert_eq!(rig.driver.effect_chain(key).unwrap().slots().len(), 1);

    let after = probe.run(&mut rig, 50);
    assert!(after.min_peak > 0.1, "the tone still plays");

    // In-place edits are smoothed: no step larger than twice the tone's
    // own largest step.
    for stats in &in_place {
        assert!(
            stats.max_step <= 2.0 * baseline.max_step,
            "{stats:?} against {baseline:?}"
        );
        assert!(stats.min_peak > 0.1, "{stats:?}");
    }
    // A chain set or removed is crossfaded: no click (without the fade,
    // steps of 0.34 to 0.47). The two outputs differ by at most about
    // 1.0, spread over the 960 samples of the fade.
    for stats in &faded {
        assert!(
            stats.max_step <= 1.5 * baseline.max_step,
            "{stats:?} against {baseline:?}"
        );
    }

    let mixer = rig.engine.metrics().mixer;
    println!(
        "blocks probed {}, mixer blocks {}, commands {}, garbage deferred {}, leaked {}",
        probe.blocks, mixer.blocks, mixer.commands, mixer.garbage_deferred, mixer.garbage_leaked
    );
    assert_eq!(mixer.garbage_leaked, 0);
}

#[test]
fn a_chain_restored_with_its_node_runs_from_the_first_block() {
    let mut rig = Rig::new(&DESKTOP);
    let service = AudioRoutingService::open(
        Arc::new(InMemoryAudioRoutingRepository::default()),
        Arc::new(NoCodec),
    )
    .unwrap();
    service
        .attach_engine(Arc::clone(&rig.engine) as Arc<dyn AudioEnginePort>)
        .unwrap();
    let master_id = service.document().master().unwrap().id;
    let master = NodeRef::Bus(master_id);
    let key = NodeKey::Bus(master_id);
    service
        .add_effect(master, None, EffectSlot::new(compressor(4.0)))
        .unwrap();
    rig.warm_up();
    assert!(running_chain(&rig, key).is_some());

    // Removing the Master bus removes its chain; undoing the removal
    // brings both back, the chain installed before the graph that has
    // the node again.
    service
        .edit(&openrecord_domain::audio_routing::RoutingCommand::Remove { node: master })
        .unwrap();
    rig.run(5);
    assert_eq!(running_chain(&rig, key), None);
    assert!(rig.driver.node_output(key).is_none());
    service.undo().unwrap();
    rig.step();
    assert!(rig.driver.node_output(key).is_some());
    // The node's first block ran with the chain linked to it.
    let graph = rig.driver.graph().unwrap();
    let index = graph.find(key).unwrap();
    assert!(graph.insert_of(index).is_some(), "the chain is linked");
    let chain = rig.driver.effect_chain(key).expect("the chain is back");
    assert_eq!(chain.slots().len(), 1);
    assert_eq!(rig.engine.effect_chain_latency(key), Some(0));
}
