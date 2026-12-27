//! Links that read a strip before its effects (ADR-0352), sample by
//! sample through the real engine over a simulated desktop device.
//!
//! The routing is the default one: Desktop Audio into the Master bus into
//! Track 1. The strip of Desktop Audio carries a limiter, which both
//! changes the tone (0.5 down to 0.1) and holds it back 5 ms, so what a
//! link reads shows in the sound and in its time. The links are edited
//! with the commands of the patchbay, through the routing service.

mod support;

use std::sync::Arc;

use openrecord_application::errors::ApplicationError;
use openrecord_application::in_memory::InMemoryAudioRoutingRepository;
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, ConnectionPlan, GraphPlan, NodeKey, NodeKind, NodePlan, SourceKey,
};
use openrecord_application::ports::audio_routing::AudioPresetCodec;
use openrecord_application::services::audio_routing::{AudioRoutingService, EditOutcome};
use openrecord_domain::audio_routing::node_editor::{
    duplicate_links_command, edit, links_tap_command,
};
use openrecord_domain::audio_routing::{
    BusId, BusKind, ConnectionId, Effect, EffectSlot, LimiterSettings, NodeRef, RoutingCommand,
    RoutingDocument, RoutingPreset, Strip, TapPoint,
};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::ChannelLayout;
use support::reference_render::{blocks, max_difference, Reference};
use support::rig::{source, Rig};

/// The limiter's lookahead: 5 ms at 48 kHz.
const LOOKAHEAD: usize = 240;
const BLOCK: usize = 480;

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

/// The first channel of what was heard over some blocks.
struct Heard {
    /// The device's own samples, before anything.
    device: Vec<f32>,
    /// What Desktop Audio sends after its fader.
    desktop: Vec<f32>,
    /// What the Master bus sends.
    master: Vec<f32>,
    /// What Track 1 records.
    track: Vec<f32>,
}

struct Session {
    rig: Rig,
    routing: AudioRoutingService,
    /// Desktop Audio into the Master bus.
    link: ConnectionId,
    desktop: NodeRef,
}

impl Session {
    /// The default routing with a limiter on Desktop Audio, past every
    /// fade.
    fn start() -> Self {
        let rig = Rig::new(&[("desktop", 440.0, 0.5)]);
        let routing = AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(NoCodec),
        )
        .unwrap();
        routing
            .attach_engine(Arc::clone(&rig.engine) as Arc<dyn AudioEnginePort>)
            .unwrap();
        let document = routing.document();
        let desktop = NodeRef::Input(document.inputs[0].id);
        let limiter = Effect::Limiter(LimiterSettings {
            ceiling_db: -20.0,
            ..LimiterSettings::default()
        });
        routing
            .add_effect(desktop, None, EffectSlot::new(limiter))
            .unwrap();
        let link = document.connections[0].id;
        let mut session = Self {
            rig,
            routing,
            link,
            desktop,
        };
        session.rig.warm_up();
        session.rig.run(40);
        session
    }

    fn edit(&mut self, build: impl FnOnce(&mut RoutingDocument) -> Option<RoutingCommand>) {
        assert_eq!(self.routing.edit_with(build).unwrap(), EditOutcome::Applied);
    }

    fn read_at(&mut self, link: ConnectionId, tap: TapPoint) {
        self.edit(|draft| links_tap_command(draft, &[link], tap).unwrap());
    }

    /// Duplicate the link; the copy.
    fn duplicate(&mut self) -> ConnectionId {
        let link = self.link;
        self.edit(|draft| duplicate_links_command(draft, &[link]).unwrap());
        self.routing.draft().connections.last().unwrap().id
    }

    fn set_strip(&mut self, gain: f32, muted: bool) {
        let strip = Strip {
            gain,
            muted,
            ..self.routing.draft().strip(self.desktop).unwrap()
        };
        self.routing.set_strip(self.desktop, strip, None).unwrap();
    }

    /// Render `blocks` blocks and listen everywhere.
    fn listen(&mut self, blocks: usize) -> Heard {
        let document = self.routing.document();
        let NodeRef::Input(input) = self.desktop else {
            unreachable!("Desktop Audio is an input");
        };
        let source = SourceKey(input.get());
        let master = NodeKey::Bus(document.master().unwrap().id);
        let track = NodeKey::Track(document.tracks[0].id);
        let mut heard = Heard {
            device: Vec::new(),
            desktop: Vec::new(),
            master: Vec::new(),
            track: Vec::new(),
        };
        for _ in 0..blocks {
            self.rig.step();
            let device = self.rig.driver.source_output(source).unwrap();
            heard.device.extend(&device[0]);
            for (into, key) in [
                (&mut heard.desktop, NodeKey::Input(source)),
                (&mut heard.master, master),
                (&mut heard.track, track),
            ] {
                into.extend(&self.rig.output(key)[0]);
            }
        }
        heard
    }

    /// [`listen`](Self::listen) once the last edit has settled.
    fn settled(&mut self) -> Heard {
        self.rig.run(20);
        self.listen(20)
    }
}

/// The largest difference between `signal` and what `expected` says of
/// each sample, past the lookahead.
fn error(signal: &[f32], expected: impl Fn(usize) -> f32) -> f32 {
    (LOOKAHEAD..signal.len())
        .map(|n| (signal[n] - expected(n)).abs())
        .fold(0.0, f32::max)
}

fn peak(signal: &[f32]) -> f32 {
    signal.iter().fold(0.0, |peak, s| peak.max(s.abs()))
}

#[test]
fn a_link_before_the_effects_carries_the_untouched_sound_bit_for_bit() {
    let mut session = Session::start();
    let after = session.settled();
    assert!(peak(&after.device) > 0.45);
    assert!(peak(&after.master) < 0.11, "the limiter is heard");

    // Between the effects and the fader: limited still.
    let link = session.link;
    session.read_at(link, TapPoint::PreFader);
    session.set_strip(0.5, false);
    let between = session.settled();
    assert!((0.09..0.11).contains(&peak(&between.master)));
    assert!(peak(&between.desktop) < 0.06, "the fader is after it");

    // Before the effects: the device's samples, with neither the limiter,
    // its delay nor the fader, up to the recorded track.
    session.read_at(link, TapPoint::PreEffects);
    let before = session.settled();
    assert_eq!(before.master, before.device);
    assert_eq!(before.track, before.device);
    assert!(
        peak(&before.desktop) < 0.06,
        "the strip itself is as it was"
    );

    // Mute and solo mean what they mean before the fader.
    session.set_strip(0.5, true);
    let muted = session.settled();
    assert_eq!(peak(&muted.desktop), 0.0);
    assert_eq!(muted.track, muted.device);

    session.edit(|draft| Some(edit::link_mute_command(draft, link, true).unwrap()));
    assert_eq!(peak(&session.settled().track), 0.0, "the link's own mute");
    for _ in 0..4 {
        session.routing.undo().unwrap();
    }
    let undone = session.settled();
    assert!(
        (0.09..0.11).contains(&peak(&undone.master)),
        "limited again"
    );
}

#[test]
fn a_duplicated_link_adds_the_untouched_sound_in_time_with_the_processed_one() {
    let mut session = Session::start();
    let copy = session.duplicate();
    assert_eq!(
        session.routing.draft().connection(copy).unwrap().tap,
        TapPoint::PreEffects
    );
    let link = session.link;
    session.edit(|draft| Some(edit::link_gain_command(draft, copy, 0.5).unwrap()));
    let both = session.settled();
    // The untouched path waits for the limiter's lookahead: without the
    // wait, the two would be 5 ms apart.
    let off = error(&both.master, |n| {
        both.desktop[n] + 0.5 * both.device[n - LOOKAHEAD]
    });
    assert!(off < 1e-6, "{off}");
    let unaligned = error(&both.master, |n| both.desktop[n] + 0.5 * both.device[n]);
    assert!(unaligned > 0.1, "{unaligned}");
    assert_eq!(both.track, both.master);

    // Each link has its own mute.
    session.edit(|draft| Some(edit::link_mute_command(draft, link, true).unwrap()));
    let dry = session.settled();
    let off = error(&dry.master, |n| 0.5 * dry.device[n - LOOKAHEAD]);
    assert!(off < 1e-6, "{off}");
    session.routing.undo().unwrap();
    session.edit(|draft| Some(edit::link_mute_command(draft, copy, true).unwrap()));
    let wet = session.settled();
    assert_eq!(wet.master, wet.desktop);
}

#[test]
fn a_link_before_the_effects_ramps_out_when_it_goes() {
    let mut session = Session::start();
    let link = session.link;
    session.read_at(link, TapPoint::PreEffects);
    session.settled();
    session.edit(|_| Some(RoutingCommand::Disconnect { connection: link }));
    let heard = session.listen(3);
    let off = (0..BLOCK)
        .map(|n| {
            #[allow(clippy::cast_precision_loss)] // At most 480.
            let gain = 1.0 - (n + 1) as f32 / BLOCK as f32;
            (heard.master[n] - heard.device[n] * gain).abs()
        })
        .fold(0.0, f32::max);
    assert!(off < 1e-6, "{off}");
    assert_eq!(peak(&heard.master[BLOCK..]), 0.0);
}

#[test]
fn only_a_strip_read_before_its_effects_keeps_a_copy_of_its_sound() {
    let mut session = Session::start();
    let copies = |rig: &Rig| -> Vec<NodeKey> {
        let graph = rig.driver.graph().unwrap();
        let kept = graph.nodes().iter().filter(|n| n.dry.is_some());
        kept.map(|n| n.key).collect()
    };
    let bytes = session.rig.driver.graph().unwrap().bytes();
    assert_eq!(copies(&session.rig), []);
    session.duplicate();
    session.rig.run(5);
    let NodeRef::Input(input) = session.desktop else {
        unreachable!("Desktop Audio is an input");
    };
    assert_eq!(
        copies(&session.rig),
        [NodeKey::Input(SourceKey(input.get()))]
    );
    session.routing.undo().unwrap();
    session.rig.run(2);
    // The copy lasts one graph more, for the link that ramps out; the
    // next graph has none.
    let desktop = session.desktop;
    session.edit(|draft| {
        let track = NodeRef::Track(draft.tracks[1].id);
        Some(draft.connect_command(desktop, track, TapPoint::PostFader))
    });
    session.rig.run(2);
    session.routing.undo().unwrap();
    session.rig.run(2);
    assert_eq!(copies(&session.rig), []);
    let after = session.rig.driver.graph().unwrap().bytes();
    assert!(after < bytes + 2 * BLOCK * std::mem::size_of::<f32>());
}

fn node(key: NodeKey, kind: NodeKind) -> NodePlan {
    NodePlan {
        key,
        kind,
        layout: ChannelLayout::Stereo,
        gain: 0.8,
        muted: false,
        pan: 0.0,
    }
}

fn link(from: NodeKey, to: NodeKey, tap: TapPoint, gain: f32) -> ConnectionPlan {
    ConnectionPlan {
        from,
        to,
        tap,
        gain,
        muted: false,
        map: None,
    }
}

/// Three links between the same two nodes, one per point, added, changed
/// and removed while the engine runs: every node matches the offline
/// render of the plan, ramps included.
#[test]
fn links_at_every_point_match_the_offline_render_while_they_change() {
    use TapPoint::{PostFader, PreEffects, PreFader};
    let input = NodeKey::Input(SourceKey(1));
    let bus = NodeKey::Bus(BusId::from_raw(10));
    let track = NodeKey::Track(AudioTrackId::from_raw(1));
    let sources = [source(1, "a")];
    let plan = |taps: &[(TapPoint, f32)]| GraphPlan {
        nodes: vec![
            node(input, NodeKind::Input),
            node(bus, NodeKind::Bus(BusKind::Submix)),
            node(track, NodeKind::Track),
        ],
        connections: taps
            .iter()
            .flat_map(|&(tap, gain)| [link(input, bus, tap, gain), link(bus, track, tap, gain)])
            .collect(),
    };
    let stages: [&[(TapPoint, f32)]; 7] = [
        &[(PostFader, 1.0)],
        &[(PostFader, 1.0), (PreEffects, 0.5)],
        &[(PostFader, 0.7), (PreEffects, 0.25), (PreFader, 0.3)],
        &[(PreEffects, 1.0), (PreFader, 0.3)],
        &[(PreFader, 0.3)],
        &[(PreEffects, 0.9)],
        &[(PostFader, 1.0)],
    ];
    let mut rig = Rig::new(&[("a", 1000.0, 0.5)]);
    rig.apply(&sources, &plan(stages[0]));
    rig.warm_up();
    let mut reference = Reference::new(&plan(stages[0]));
    for (stage, taps) in stages.iter().enumerate() {
        rig.apply(&sources, &plan(taps));
        reference.set_plan(&plan(taps));
        for block in 0..4 {
            rig.step();
            let expected = reference.render(&blocks(&rig.source_blocks(&sources)));
            for key in [input, bus, track] {
                let off = max_difference(&rig.output(key), &expected[&key]);
                assert!(off <= 1e-6, "stage {stage} block {block}: {key}: {off:e}");
            }
        }
    }
}
