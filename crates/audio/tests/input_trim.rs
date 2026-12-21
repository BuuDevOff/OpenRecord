//! An input's trim set through the routing service while the engine runs
//! (ADR-0110).
//!
//! An [`AudioRoutingService`] drives a manually stepped engine over a
//! simulated 440 Hz desktop device at half scale. The trim of Desktop
//! Audio is the trim of its source: it must scale what the Master bus
//! hears by exactly its gain once settled, already at the input's own
//! node (so before its effects, fader and sends), reach the engine without
//! reopening anything (the blocks keep coming without a gap), and ramp
//! without a step larger than the tone's own.

mod support;

use std::sync::Arc;

use openrecord_application::errors::ApplicationError;
use openrecord_application::in_memory::InMemoryAudioRoutingRepository;
use openrecord_application::ports::audio_engine::{AudioEnginePort, NodeKey, SourceKey};
use openrecord_application::ports::audio_routing::AudioPresetCodec;
use openrecord_application::services::audio_routing::{AudioRoutingService, EditOutcome};
use openrecord_domain::audio_routing::RoutingPreset;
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

/// The Master bus over a run of blocks.
#[derive(Debug, Clone, Copy)]
struct Stats {
    /// Largest step between two consecutive samples of a channel.
    max_step: f32,
    /// Largest sample.
    peak: f32,
}

/// Follows the Master bus across blocks: timestamps without a gap,
/// finite samples, steps measured across block edges too.
struct Probe {
    key: NodeKey,
    pts: Option<i64>,
    last: Option<[f32; 2]>,
}

impl Probe {
    fn run(&mut self, rig: &mut Rig, blocks: usize) -> Stats {
        let mut stats = Stats {
            max_step: 0.0,
            peak: 0.0,
        };
        for _ in 0..blocks {
            let pts = rig.step();
            if let Some(previous) = self.pts {
                assert_eq!(pts, previous + 480, "a block was skipped or repeated");
            }
            self.pts = Some(pts);
            let output = rig.output(self.key);
            assert_eq!(output.len(), 2);
            for (channel, samples) in output.iter().enumerate() {
                assert_eq!(samples.len(), 480);
                let mut previous = self.last.map(|last| last[channel]);
                for &sample in samples {
                    assert!(sample.is_finite());
                    stats.peak = stats.peak.max(sample.abs());
                    if let Some(previous) = previous {
                        stats.max_step = stats.max_step.max((sample - previous).abs());
                    }
                    previous = Some(sample);
                }
            }
            self.last = Some([output[0][479], output[1][479]]);
        }
        stats
    }
}

#[test]
fn a_trim_scales_the_input_on_the_running_engine_without_a_click() {
    let mut rig = Rig::new(&DESKTOP);
    let service = AudioRoutingService::open(
        Arc::new(InMemoryAudioRoutingRepository::default()),
        Arc::new(NoCodec),
    )
    .unwrap();
    service
        .attach_engine(Arc::clone(&rig.engine) as Arc<dyn AudioEnginePort>)
        .unwrap();
    let document = service.document();
    let desktop = document.inputs[0].id;
    let master = NodeKey::Bus(document.master().unwrap().id);
    rig.warm_up();
    let mut probe = Probe {
        key: master,
        pts: None,
        last: None,
    };
    let unity = probe.run(&mut rig, 50);
    println!(
        "unity trim: peak {:.5}, largest step {:.5}",
        unity.peak, unity.max_step
    );
    assert!(unity.peak > 0.49 && unity.peak <= 0.5 + 1e-4, "{unity:?}");

    // -6.02 dB: half the level once the one-block ramp is over.
    assert_eq!(
        service.set_input_trim(desktop, 0.5, None).unwrap(),
        EditOutcome::Applied
    );
    let ramp = probe.run(&mut rig, 2);
    let half = probe.run(&mut rig, 50);
    println!(
        "trim 0.5: ramp largest step {:.5}, then peak {:.5}",
        ramp.max_step, half.peak
    );
    assert!((half.peak - unity.peak * 0.5).abs() < 1e-3, "{half:?}");
    // The input's own node already hears the trimmed signal.
    let node = rig.output(NodeKey::Input(SourceKey(desktop.get())));
    let node_peak = node
        .iter()
        .flatten()
        .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
    assert!((node_peak - 0.25).abs() < 2e-3, "{node_peak}");
    assert!(
        ramp.max_step <= unity.max_step * 1.05,
        "the ramp steps {} against the tone's own {}",
        ramp.max_step,
        unity.max_step
    );

    // Up to +6.02 dB: twice the level, again without a click.
    service.set_input_trim(desktop, 2.0, None).unwrap();
    let ramp = probe.run(&mut rig, 2);
    let double = probe.run(&mut rig, 50);
    println!(
        "trim 2.0: ramp largest step {:.5}, then peak {:.5}",
        ramp.max_step, double.peak
    );
    assert!((double.peak - unity.peak * 2.0).abs() < 2e-3, "{double:?}");
    assert!(ramp.max_step <= double.max_step * 1.05, "{ramp:?}");

    // Undo goes back to 2.0's predecessor, 0.5, on the engine too.
    service.undo().unwrap();
    probe.run(&mut rig, 2);
    let undone = probe.run(&mut rig, 50);
    assert!((undone.peak - unity.peak * 0.5).abs() < 1e-3, "{undone:?}");
}
