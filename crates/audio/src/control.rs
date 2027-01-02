//! The control side of the engine: everything that may allocate, block
//! or log (ADR-0019).
//!
//! [`ControlCore`] applies plans, opens and reopens device streams,
//! follows default endpoints, builds source runtimes and taps and sends
//! them to the mixer through the command ring, and drops what the mixer
//! retires. The decisions themselves live in the pure
//! [`state::ControlState`]; this module executes them.
//!
//! Each [`Action::Open`](state::Action::Open) is executed at once and its
//! outcome fed back before the next input, so the state machine never
//! sees two opens of the same source in flight.

pub mod latency;
pub mod state;

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioDeviceEvent, AudioDeviceSubscription,
    AudioEndpointId, AudioFlow, AudioStreamHandle, AudioStreamMetrics, EndpointSelector,
    RealtimeThreads, StreamEnd, StreamRequest,
};
use openrecord_application::ports::audio_engine::{
    AudioEngineError, AudioEngineMetrics, AudioTapStream, ChainPlan, GraphMetrics, GraphPlan,
    MixPlan, NodeKey, NodePlan, RoutingCondition, SourceKey, SourceMetrics, SourcePlan,
    SourceStatus, TapConfig, TapId, TapMetrics, ENGINE_SAMPLE_RATE,
};
use openrecord_application::ports::plugin_effects::PluginEffects;
use openrecord_media_core::{ChannelLayout, MediaClock};
use rtrb::{Consumer, Producer};
use tracing::{debug, info, warn};

use crate::config::{
    AudioEngineConfig, BLOCK_FRAMES, EFFECT_CHAIN_SLOTS, MIX_CHANNELS, SAMPLE_RATE,
};
use crate::effects::chain::{ChainEdit, ChainSpec, EffectChain};
use crate::effects::plugin::PluginLinks;
use crate::effects::{Effect, ProcessSpec};
use crate::graph::compile::{Compiled, Delays, GraphCompiler};
use crate::graph::compiled::CompiledGraph;
use crate::meters::MeterBank;
use crate::metrics::{
    read, GraphCounters, MixerCounters, SourceCounters, StreamEndFlag, TapCounters,
};
use crate::rt::command::{Command, Garbage};
use crate::rt::params::ParamBank;
use crate::rt::source::SourceRuntime;
use crate::rt::tap::{tap_ring, tap_rings, TapRing};
use crate::taps::TapReader;
use state::{Action, ControlState, Input, Phase};

/// Blocks a tap ring holds (2 s).
const TAP_RING_BLOCKS: usize = 200;

/// Those of them in the ring every block goes to while the pump keeps up
/// (160 ms), the others in the one that is only written while it is late
/// (ADR-0484).
const TAP_RING_NEAR_BLOCKS: usize = 16;

struct ActiveStream {
    handle: Box<dyn AudioStreamHandle>,
    end: Arc<StreamEndFlag>,
}

struct SourceEntry {
    slot: usize,
    plan: SourcePlan,
    counters: Arc<SourceCounters>,
    stream: Option<ActiveStream>,
    endpoint: Option<AudioEndpointId>,
    matched_by_name: bool,
    opened_once: bool,
    reopens: u64,
    open_failures: u64,
    last_device: AudioStreamMetrics,
}

struct TapEntry {
    tap: TapId,
    counters: Arc<TapCounters>,
}

/// A tap opened with [`ControlCore::open_ring_tap`].
pub(crate) struct RingTap {
    /// Its slot, for [`ControlCore::close_taps`].
    pub slot: usize,
    /// Layout of its blocks.
    pub layout: ChannelLayout,
    /// The reader half of its ring.
    pub ring: TapRing,
    /// Its counters (overflows).
    pub counters: Arc<TapCounters>,
}

/// The effect chain of one node, as the control side knows it.
struct ChainEntry {
    slot: usize,
    spec: ChainSpec,
    /// Channels it was prepared for: the node's input layout.
    channels: usize,
    latency: usize,
}

/// Everything the control thread owns.
pub struct ControlCore {
    config: AudioEngineConfig,
    backend: Arc<dyn AudioDeviceBackend>,
    /// The effects plugins make (ADR-0449).
    plugins: PluginLinks,
    clock: Arc<dyn MediaClock>,
    start_ns: i64,
    state: ControlState,
    commands: Producer<Command>,
    backlog: VecDeque<Command>,
    garbage: Consumer<Garbage>,
    sources: BTreeMap<SourceKey, SourceEntry>,
    /// What each source's stream asks of its device (ADR-0285), kept
    /// across plans: a source that leaves the plan and comes back opens
    /// with it again.
    requests: BTreeMap<SourceKey, StreamRequest>,
    free_slots: Vec<usize>,
    taps: Vec<Option<TapEntry>>,
    chains: BTreeMap<NodeKey, ChainEntry>,
    free_chain_slots: Vec<usize>,
    pump: Sender<TapReader>,
    events: Receiver<AudioDeviceEvent>,
    subscription: Option<Box<dyn AudioDeviceSubscription>>,
    mixer: Arc<MixerCounters>,
    compiler: GraphCompiler,
    graph: GraphPlan,
    compensation: latency::Compensation,
    graph_counters: Arc<GraphCounters>,
    initial: Option<Box<CompiledGraph>>,
    preallocated: u64,
    device_events: u64,
    rescans: u64,
    last_log_ns: i64,
    shut_down: bool,
}

impl std::fmt::Debug for ControlCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ControlCore")
            .field("backend", &self.backend.backend_id())
            .field("sources", &self.sources.len())
            .field("taps", &self.taps.iter().flatten().count())
            .finish_non_exhaustive()
    }
}

/// Channels the control core needs.
pub(crate) struct ControlLinks {
    pub commands: Producer<Command>,
    pub garbage: Consumer<Garbage>,
    pub pump: Sender<TapReader>,
    pub events: Receiver<AudioDeviceEvent>,
    pub subscription: Option<Box<dyn AudioDeviceSubscription>>,
    pub meters: Arc<MeterBank>,
    pub mixer: Arc<MixerCounters>,
    pub params: Arc<ParamBank>,
    pub graph: Arc<GraphCounters>,
}

impl ControlCore {
    pub(crate) fn new(
        config: AudioEngineConfig,
        backend: Arc<dyn AudioDeviceBackend>,
        clock: Arc<dyn MediaClock>,
        links: ControlLinks,
    ) -> Self {
        let start_ns = now_ns(clock.as_ref());
        let mut core = Self {
            taps: (0..config.max_taps).map(|_| None).collect(),
            free_slots: (0..AudioEngineConfig::MAX_SOURCES).rev().collect(),
            config,
            backend,
            plugins: PluginLinks::default(),
            clock,
            start_ns,
            state: ControlState::new(),
            commands: links.commands,
            backlog: VecDeque::new(),
            garbage: links.garbage,
            sources: BTreeMap::new(),
            requests: BTreeMap::new(),
            chains: BTreeMap::new(),
            free_chain_slots: (0..EFFECT_CHAIN_SLOTS).rev().collect(),
            pump: links.pump,
            events: links.events,
            subscription: links.subscription,
            mixer: links.mixer,
            compiler: GraphCompiler::new(links.params, links.meters),
            graph: GraphPlan::default(),
            compensation: latency::Compensation::default(),
            graph_counters: links.graph,
            initial: None,
            preallocated: 0,
            device_events: 0,
            rescans: 0,
            last_log_ns: start_ns,
            shut_down: false,
        };
        // The graph of an empty plan, a Master bus feeding track 1, is
        // handed to the processor when it is built.
        let graph = GraphPlan::default_for(&[]);
        let order = graph.validate(&[]).expect("the default graph is valid");
        let none = Delays::default();
        if let Ok(Compiled::Graph(compiled)) =
            core.compiler.compile(&graph, &order, &|_| None, 0, &none)
        {
            core.initial = Some(compiled);
        }
        core.graph = graph;
        core
    }

    /// The first graph, for the processor (once).
    pub(crate) fn take_initial_graph(&mut self) -> Option<Box<CompiledGraph>> {
        self.initial.take()
    }

    /// Reach plugin effects through `plugins`, in the chains built from now
    /// on.
    pub(crate) fn set_plugin_effects(&mut self, plugins: Arc<dyn PluginEffects>) {
        self.plugins.plugins = plugins;
    }

    /// Raise the threads of plugin effects through `realtime`.
    pub(crate) fn set_realtime(&mut self, realtime: Arc<dyn RealtimeThreads>) {
        self.plugins.realtime = realtime;
    }

    /// Record the bytes the engine allocated up front, for the metrics.
    pub(crate) fn set_preallocated(&mut self, bytes: u64) {
        self.preallocated = bytes;
    }

    /// Plan the latency compensation of `graph`, compile it and send it
    /// to the mixer (or only its gains).
    fn install(&mut self, graph: GraphPlan, order: &[usize]) -> Result<(), AudioEngineError> {
        let compensation = latency::compensate(&graph, &|key| {
            self.chains.get(&key).map_or(0, |entry| entry.latency)
        })?;
        let slots: BTreeMap<SourceKey, usize> =
            self.sources.iter().map(|(k, e)| (*k, e.slot)).collect();
        let applied = self
            .graph_counters
            .applied_generation
            .load(std::sync::atomic::Ordering::Acquire);
        match self.compiler.compile(
            &graph,
            order,
            &|key| slots.get(&key).copied(),
            applied,
            &compensation.delays,
        )? {
            Compiled::Parameters => {
                debug!("audio graph: gains updated in place");
            }
            Compiled::Graph(compiled) => {
                debug!(
                    generation = compiled.generation(),
                    nodes = compiled.nodes().len(),
                    connections = compiled.connections().len(),
                    bytes = compiled.bytes(),
                    "audio graph compiled"
                );
                // A chain whose node changes layout is rebuilt for it and
                // installed just before the graph, in the same block.
                self.rebuild_chains(&graph);
                self.send(Command::SwapGraph(compiled));
            }
            Compiled::Faded {
                fade,
                graph: compiled,
            } => {
                debug!(
                    generation = compiled.generation(),
                    nodes = compiled.nodes().len(),
                    connections = compiled.connections().len(),
                    bytes = compiled.bytes() + fade.bytes(),
                    "audio graph compiled, after a fade of the nodes it drops"
                );
                // The mixer swaps one graph per block: the fade renders
                // one block with the running chains. Rebuilt chains
                // follow the new graph, so they are installed in its
                // block (commands after a swap still apply in it).
                self.send(Command::SwapGraph(fade));
                self.send(Command::SwapGraph(compiled));
                self.rebuild_chains(&graph);
            }
        }
        self.graph = graph;
        self.compensation = compensation;
        Ok(())
    }

    /// Compile the running graph again, so its delays follow the
    /// latency of a chain that changed.
    fn recompensate(&mut self) {
        let graph = self.graph.clone();
        let installed = graph
            .validate(&[])
            .and_then(|order| self.install(graph, &order));
        if let Err(error) = installed {
            warn!(%error, "latency compensation kept as it was");
        }
    }

    /// The latency compensation of the running graph.
    pub(crate) fn compensation(&self) -> &latency::Compensation {
        &self.compensation
    }

    /// Tell the graph whether `condition` holds (ADR-0200).
    pub(crate) fn set_condition(&mut self, condition: RoutingCondition, active: bool) {
        if self.compiler.condition(condition) != active {
            info!(%condition, active, "routing condition changed");
        }
        self.compiler.set_condition(condition, active);
    }

    /// Ask the device of source `key` for `request` (ADR-0285). A source
    /// that streams now has its stream closed, then opened again with
    /// it: a device whose period one stream holds refuses another period
    /// to a second one (WASAPI's engine periodicity lock, ADR-0201), so
    /// the old stream cannot run while the new one opens. A failed open
    /// is retried as a failed switch is. Any other source gets the
    /// request at its next open. The same request again changes nothing.
    pub(crate) fn set_stream_request(&mut self, key: SourceKey, request: StreamRequest) {
        let previous = if request == StreamRequest::DEFAULT {
            self.requests.remove(&key)
        } else {
            self.requests.insert(key, request)
        };
        if previous.unwrap_or_default() == request || self.shut_down {
            return;
        }
        let streaming = self
            .sources
            .get(&key)
            .is_some_and(|entry| entry.stream.is_some());
        info!(
            source = key.0,
            frames = request.period.map_or(0, |period| period.frames),
            reopen = streaming,
            "audio source buffer size changed"
        );
        if streaming {
            self.run(vec![Action::Close(key), Action::Open(key)]);
        }
    }

    /// Rebuild, for `graph`, every chain whose node's channel count
    /// changes.
    fn rebuild_chains(&mut self, graph: &GraphPlan) {
        let changed: Vec<NodeKey> = self
            .chains
            .iter()
            .filter(|(key, entry)| chain_channels(graph, **key) != entry.channels)
            .map(|(key, _)| *key)
            .collect();
        for key in changed {
            if let Some(entry) = self.chains.get(&key) {
                let spec = entry.spec.clone();
                // The node already has a slot: this cannot run out.
                if let Err(error) = self.install_chain(key, spec, graph) {
                    warn!(node = %key, %error, "effect chain not rebuilt");
                }
            }
        }
    }

    /// Build and prepare a chain for node `key` of `graph` and send it to
    /// the mixer. Its latency, or an error when every chain slot is
    /// taken.
    fn install_chain(
        &mut self,
        key: NodeKey,
        spec: ChainSpec,
        graph: &GraphPlan,
    ) -> Result<usize, AudioEngineError> {
        let slot = match self.chains.get(&key) {
            Some(entry) => entry.slot,
            None => self.free_chain_slots.pop().ok_or_else(|| {
                AudioEngineError::InvalidPlan(format!(
                    "too many effect chains (at most {EFFECT_CHAIN_SLOTS})"
                ))
            })?,
        };
        let channels = chain_channels(graph, key);
        let mut chain = Box::new(EffectChain::with_plugins(&spec, &self.plugins));
        chain.prepare(ProcessSpec {
            sample_rate: SAMPLE_RATE,
            channels,
            max_frames: BLOCK_FRAMES,
        });
        let latency = chain.latency();
        debug!(node = %key, effects = spec.slots.len(), channels, latency, "effect chain built");
        self.chains.insert(
            key,
            ChainEntry {
                slot,
                spec,
                channels,
                latency,
            },
        );
        self.send(Command::SetChain { slot, key, chain });
        Ok(latency)
    }

    /// Run `spec` on node `key`, replacing its chain (whose state is
    /// lost), or remove the chain with `None`. Returns the new chain's
    /// latency in samples (0 when removed). A node not in the graph keeps
    /// its chain until it appears.
    pub(crate) fn set_chain(
        &mut self,
        key: NodeKey,
        spec: Option<ChainSpec>,
    ) -> Result<usize, AudioEngineError> {
        if self.shut_down {
            return Err(AudioEngineError::Stopped);
        }
        let before = self.chain_latency(key).unwrap_or(0);
        let installed = if let Some(spec) = spec {
            let graph = self.graph.clone();
            self.install_chain(key, spec, &graph)
        } else {
            if let Some(entry) = self.chains.remove(&key) {
                self.send(Command::ClearChain { slot: entry.slot });
                // Reused last: the removed chain fades out in its slot,
                // and a new chain set there would cut that fade.
                self.free_chain_slots.insert(0, entry.slot);
                info!(node = %key, "effect chain removed");
            }
            Ok(0)
        };
        if installed.as_ref().is_ok_and(|&latency| latency != before) {
            self.recompensate();
        }
        self.flush_commands();
        installed
    }

    /// Change the running chain of node `key` without rebuilding it.
    pub(crate) fn edit_chain(
        &mut self,
        key: NodeKey,
        edit: ChainEdit,
    ) -> Result<(), AudioEngineError> {
        if self.shut_down {
            return Err(AudioEngineError::Stopped);
        }
        let Some(entry) = self.chains.get_mut(&key) else {
            return Err(AudioEngineError::InvalidPlan(format!(
                "no effect chain on {key}"
            )));
        };
        if !entry.spec.apply(edit) {
            return Err(AudioEngineError::InvalidPlan(format!(
                "effect chain edit does not fit the chain on {key}: {edit:?}"
            )));
        }
        let slot = entry.slot;
        self.send(Command::EditChain { slot, edit });
        Ok(())
    }

    /// The latency of node `key`'s chain, in samples.
    pub(crate) fn chain_latency(&self, key: NodeKey) -> Option<usize> {
        self.chains.get(&key).map(|e| e.latency)
    }

    /// A receiver of device events, for the control thread to wait on.
    pub(crate) fn event_receiver(&self) -> Receiver<AudioDeviceEvent> {
        self.events.clone()
    }

    fn now(&self) -> Duration {
        let elapsed = now_ns(self.clock.as_ref()).saturating_sub(self.start_ns);
        Duration::from_nanos(u64::try_from(elapsed).unwrap_or(0))
    }

    /// Replace the plan.
    pub(crate) fn apply(&mut self, plan: MixPlan) -> Result<(), AudioEngineError> {
        if self.shut_down {
            return Err(AudioEngineError::Stopped);
        }
        plan.validate()?;
        let graph = plan.effective_graph().into_owned();
        let order = graph.validate(&plan.sources)?;
        let wanted: BTreeMap<SourceKey, SourcePlan> =
            plan.sources.into_iter().map(|s| (s.key, s)).collect();
        let removed: Vec<SourceKey> = self
            .sources
            .keys()
            .filter(|key| !wanted.contains_key(key))
            .copied()
            .collect();
        // A removed input sounds for one more block, the one that fades
        // it out (ADR-0112): its stream and slot go after the graph.
        let mut leaving: Vec<(SourceKey, SourceEntry)> = removed
            .into_iter()
            .filter_map(|key| self.take_source(key))
            .collect();
        let now = self.now();
        for (key, source) in wanted {
            let gain = effective_gain(&source);
            if let Some(entry) = self.sources.get_mut(&key) {
                let slot = entry.slot;
                let gain_changed = effective_gain(&entry.plan).to_bits() != gain.to_bits();
                let offset_changed = entry.plan.sync_offset != source.sync_offset;
                if gain_changed {
                    self.send(Command::SetGain { slot, gain });
                }
                if offset_changed {
                    let offset = source.sync_offset;
                    self.send(Command::SetSyncOffset { slot, offset });
                }
                let entry = self.sources.get_mut(&key).expect("present");
                entry.plan = source.clone();
            } else {
                if self.free_slots.is_empty() {
                    // Every slot is taken: one that leaves is cut short.
                    if let Some((key, entry)) = leaving.pop() {
                        self.drop_source(key, entry);
                    }
                }
                let Some(slot) = self.free_slots.pop() else {
                    return Err(AudioEngineError::InvalidPlan("no free source slot".into()));
                };
                // The input's name stays out of the log (the threat model,
                // section 5.2): the key says which one it is.
                info!(source = key.0, "audio source added");
                self.sources.insert(
                    key,
                    SourceEntry {
                        slot,
                        plan: source.clone(),
                        counters: Arc::default(),
                        stream: None,
                        endpoint: None,
                        matched_by_name: false,
                        opened_once: false,
                        reopens: 0,
                        open_failures: 0,
                        last_device: AudioStreamMetrics::default(),
                    },
                );
            }
            let actions = self.state.handle(
                now,
                Input::Upsert {
                    key,
                    selector: source.endpoint,
                    mode: source.mode,
                },
            );
            self.run(actions);
        }
        // Chains a node of the new graph runs are installed before the
        // graph, so a node never plays a block without its chain; slots
        // of removed chains are emptied after it.
        let cleared = match &plan.effects {
            Some(effects) => self.reconcile_chains(effects, &graph),
            None => Vec::new(),
        };
        // New sources are installed (or will be when their stream opens);
        // the graph comes after them in the command ring.
        let installed = self.install(graph, &order);
        for slot in cleared {
            self.send(Command::ClearChain { slot });
        }
        for (key, entry) in leaving {
            self.drop_source(key, entry);
        }
        self.flush_commands();
        installed
    }

    /// Bring the chains to `wanted` (ADR-0071), for `graph`:
    ///
    /// - a chain equal to the running one is left alone;
    /// - a chain that differs only in bypasses, mixes and parameters is
    ///   reached with run-time edits, smoothed, with its state kept;
    /// - any other chain is built, prepared here and swapped in between
    ///   two blocks;
    /// - chains not wanted any more are dropped from the books, and their
    ///   slots returned for the caller to empty once the graph is sent
    ///   (unless a new chain took the slot over).
    fn reconcile_chains(&mut self, wanted: &[ChainPlan], graph: &GraphPlan) -> Vec<usize> {
        let wanted: BTreeMap<NodeKey, ChainSpec> = wanted
            .iter()
            .filter(|c| !c.chain.is_empty())
            .map(|c| (c.key, ChainSpec::from(&c.chain)))
            .collect();
        let removed: Vec<NodeKey> = self
            .chains
            .keys()
            .filter(|key| !wanted.contains_key(key))
            .copied()
            .collect();
        let mut cleared = Vec::with_capacity(removed.len());
        for key in removed {
            if let Some(entry) = self.chains.remove(&key) {
                // Reused last: a new chain takes a fresh slot when it can.
                self.free_chain_slots.insert(0, entry.slot);
                cleared.push(entry.slot);
                info!(node = %key, "effect chain removed");
            }
        }
        let mut edits = Vec::new();
        for (key, spec) in wanted {
            let channels = chain_channels(graph, key);
            let edited = match self.chains.get_mut(&key) {
                Some(entry) if entry.spec == spec => true,
                Some(entry)
                    if entry.channels == channels && entry.spec.edits_to(&spec, &mut edits) =>
                {
                    entry.spec = spec.clone();
                    true
                }
                _ => false,
            };
            if edited {
                let slot = self.chains.get(&key).map_or(usize::MAX, |e| e.slot);
                if !edits.is_empty() {
                    debug!(node = %key, edits = edits.len(), "effect chain edited");
                }
                for edit in edits.drain(..) {
                    self.send(Command::EditChain { slot, edit });
                }
            } else if let Err(error) = self.install_chain(key, spec, graph) {
                // The plan holds at most as many chains as there are
                // slots, and removed chains freed theirs first.
                warn!(node = %key, %error, "effect chain not installed");
            }
        }
        cleared.retain(|slot| !self.chains.values().any(|e| e.slot == *slot));
        cleared
    }

    /// Take source `key` out of the books. Its stream keeps running and
    /// its slot stays taken until [`drop_source`](Self::drop_source).
    fn take_source(&mut self, key: SourceKey) -> Option<(SourceKey, SourceEntry)> {
        let now = self.now();
        // The only action is to close the stream, which leaves with the
        // entry.
        self.state.handle(now, Input::Remove { key });
        self.sources.remove(&key).map(|entry| (key, entry))
    }

    /// Empty the slot of a source taken out and stop its stream.
    fn drop_source(&mut self, key: SourceKey, entry: SourceEntry) {
        self.send(Command::ClearSource { slot: entry.slot });
        // Reused last, as the slots of removed chains.
        self.free_slots.insert(0, entry.slot);
        if let Some(stream) = entry.stream {
            drop(stream.handle.stop());
        }
        info!(source = key.0, "audio source removed");
    }

    /// Execute actions until the state machine has nothing more to ask.
    fn run(&mut self, mut actions: Vec<Action>) {
        while !actions.is_empty() {
            let mut next = Vec::new();
            for action in actions {
                let now = self.now();
                match action {
                    Action::Open(key) => {
                        let input = match self.open(key) {
                            Ok(endpoint) => Input::Opened { key, endpoint },
                            Err(error) => {
                                if let Some(entry) = self.sources.get_mut(&key) {
                                    entry.open_failures += 1;
                                }
                                // Said once; the retries of a device or an
                                // application that stays away are not.
                                if matches!(self.state.phase(key), Some(Phase::Waiting { .. })) {
                                    debug!(source = key.0, %error, "audio source still not open");
                                } else {
                                    warn!(source = key.0, %error, "audio source open failed");
                                }
                                Input::OpenFailed { key }
                            }
                        };
                        next.extend(self.state.handle(now, input));
                    }
                    Action::Close(key) => self.close(key),
                }
            }
            actions = next;
        }
    }

    /// Resolve and open the stream of `key`; switch to it once started.
    fn open(&mut self, key: SourceKey) -> Result<AudioEndpointId, AudioDeviceError> {
        let Some((selector, mode)) = self.state.target(key).map(|(s, m)| (s.clone(), m)) else {
            return Err(AudioDeviceError::NotFound);
        };
        let resolved = self.backend.resolve(&selector)?;
        if resolved.info.flow != mode.flow() {
            return Err(AudioDeviceError::WrongFlow {
                expected: mode.flow(),
                actual: resolved.info.flow,
            });
        }
        let endpoint = resolved.info.id.clone();
        let request = self.requests.get(&key).copied().unwrap_or_default();
        let pending = self.backend.open_stream(&endpoint, mode, request)?;
        let format = *pending.format();
        let entry = self.sources.get(&key).ok_or(AudioDeviceError::NotFound)?;
        let end = Arc::new(StreamEndFlag::default());
        let (runtime, sink) = SourceRuntime::new(
            key,
            mode,
            &format,
            &self.config,
            effective_gain(&entry.plan),
            Arc::clone(&entry.counters),
            Arc::clone(&end),
        )
        .map_err(AudioDeviceError::UnsupportedFormat)?;
        let mut runtime = runtime;
        runtime.set_sync_offset(entry.plan.sync_offset);
        if runtime.has_nonstandard_layout() {
            warn!(
                source = key.0,
                channels = format.channels,
                mask = format.channel_mask,
                "no standard layout for this channel count: first two channels mixed"
            );
        }
        let handle = pending.start(Box::new(sink))?;
        let slot = entry.slot;
        self.send(Command::SetSource {
            slot,
            source: Box::new(runtime),
        });
        let entry = self
            .sources
            .get_mut(&key)
            .ok_or(AudioDeviceError::NotFound)?;
        let old = entry.stream.replace(ActiveStream { handle, end });
        if entry.opened_once {
            entry.reopens += 1;
        }
        entry.opened_once = true;
        entry.endpoint = Some(endpoint.clone());
        entry.matched_by_name = resolved.matched_by_name;
        if resolved.matched_by_name {
            warn!(
                source = key.0,
                "remembered endpoint id not found: matched by its unique name"
            );
        }
        info!(
            source = key.0,
            rate = format.sample_rate,
            channels = format.channels,
            buffer_frames = format.buffer_frames,
            period_us = u64::try_from(format.device_period.as_micros()).unwrap_or(u64::MAX),
            ?mode,
            "audio stream opened"
        );
        if let Some(old) = old {
            // The new stream already runs: stop the old one, and drop its
            // sink here, on the control thread.
            drop(old.handle.stop());
        }
        Ok(endpoint)
    }

    fn close(&mut self, key: SourceKey) {
        if let Some(entry) = self.sources.get_mut(&key) {
            if let Some(stream) = entry.stream.take() {
                entry.last_device = stream.handle.metrics();
                drop(stream.handle.stop());
                info!(source = key.0, "audio stream closed");
            }
            entry.endpoint = None;
        }
    }

    /// One control pass: events, ended streams, retries, commands,
    /// garbage, periodic log.
    pub(crate) fn tick(&mut self, first_event: Option<AudioDeviceEvent>) {
        if self.shut_down {
            return;
        }
        let mut events: Vec<AudioDeviceEvent> = first_event.into_iter().collect();
        events.extend(self.events.try_iter());
        for event in events {
            self.device_events += 1;
            debug!(?event, "audio device event");
            let now = self.now();
            let actions = self.state.handle(now, Input::Device(event));
            self.run(actions);
        }
        if self
            .subscription
            .as_ref()
            .is_some_and(|s| s.take_missed_events())
        {
            self.rescan();
        }
        let ended: Vec<(SourceKey, StreamEnd)> = self
            .sources
            .iter()
            .filter_map(|(key, entry)| {
                let stream = entry.stream.as_ref()?;
                let end = stream
                    .end
                    .get()
                    .or_else(|| stream.handle.has_ended().then_some(StreamEnd::Failed(0)))?;
                Some((*key, end))
            })
            .collect();
        for (key, end) in ended {
            warn!(source = key.0, ?end, "audio stream ended");
            let now = self.now();
            let actions = self.state.handle(now, Input::StreamEnded { key, end });
            self.run(actions);
        }
        let now = self.now();
        let actions = self.state.handle(now, Input::Tick);
        self.run(actions);
        self.flush_commands();
        self.drain_garbage();
        self.log_counters();
    }

    fn rescan(&mut self) {
        self.rescans += 1;
        let default = |flow| {
            self.backend
                .resolve(&EndpointSelector::Default(flow))
                .ok()
                .map(|r| r.info.id)
        };
        let input = Input::Rescan {
            render_default: default(AudioFlow::Render),
            capture_default: default(AudioFlow::Capture),
        };
        let now = self.now();
        let actions = self.state.handle(now, input);
        self.run(actions);
    }

    fn send(&mut self, command: Command) {
        self.backlog.push_back(command);
        self.flush_commands();
    }

    fn flush_commands(&mut self) {
        while let Some(command) = self.backlog.pop_front() {
            if let Err(rtrb::PushError::Full(command)) = self.commands.push(command) {
                self.backlog.push_front(command);
                break;
            }
        }
    }

    /// Drop what the mixer retired.
    pub(crate) fn drain_garbage(&mut self) {
        while let Ok(item) = self.garbage.pop() {
            drop(item);
        }
    }

    fn log_counters(&mut self) {
        let now = now_ns(self.clock.as_ref());
        let period = i64::try_from(self.config.log_period.as_nanos()).unwrap_or(i64::MAX);
        if now.saturating_sub(self.last_log_ns) < period {
            return;
        }
        self.last_log_ns = now;
        let mixer = self.mixer.snapshot();
        debug!(
            blocks = mixer.blocks,
            late = mixer.late_blocks,
            max_late_us = mixer.max_late_us,
            realtime = mixer.realtime,
            "audio mixer"
        );
        for (key, entry) in &self.sources {
            let c = &entry.counters;
            let sync = c.sync.snapshot();
            debug!(
                source = key.0,
                packets = read(&c.packets),
                overrun_frames = read(&c.overrun_frames),
                underruns = read(&c.underrun_blocks),
                idle = read(&c.idle_blocks),
                gaps = read(&c.gap_frames),
                discontinuities = read(&c.discontinuities),
                resyncs = read(&c.resyncs),
                drift_ppm = sync.drift_ppm.unwrap_or(f64::NAN),
                phase_error_us = sync.phase_error_us,
                clamped_blocks = sync.clamped_blocks,
                "audio source"
            );
        }
    }

    /// Open a tap.
    pub(crate) fn open_tap(
        &mut self,
        tap: TapId,
        config: TapConfig,
    ) -> Result<AudioTapStream, AudioEngineError> {
        if self.shut_down {
            return Err(AudioEngineError::Stopped);
        }
        let Some(layout) = self.graph.tap_node(tap).map(NodePlan::output_layout) else {
            return Err(AudioEngineError::UnknownTap(tap));
        };
        let channels = usize::from(layout.channel_count());
        let Some(slot) = self.taps.iter().position(Option::is_none) else {
            return Err(AudioEngineError::TooManyTaps(self.config.max_taps));
        };
        let counters = Arc::new(TapCounters::default());
        let (writer, ring) = tap_rings(
            tap,
            channels,
            BLOCK_FRAMES,
            (TAP_RING_NEAR_BLOCKS, TAP_RING_BLOCKS - TAP_RING_NEAR_BLOCKS),
            Arc::clone(&counters),
        );
        let (sender, frames) = crossbeam_channel::bounded(config.queue_blocks.max(1));
        let reader = TapReader::new(tap, slot, layout, ring, sender, Arc::clone(&counters));
        self.pump
            .send(reader)
            .map_err(|_| AudioEngineError::Stopped)?;
        self.taps[slot] = Some(TapEntry { tap, counters });
        self.send(Command::SetTap { slot, tap: writer });
        info!(%tap, "audio tap opened");
        Ok(AudioTapStream {
            tap,
            sample_rate: ENGINE_SAMPLE_RATE,
            layout,
            frames,
        })
    }

    /// The sources of the plan last applied.
    pub(crate) fn source_plans(&self) -> Vec<SourcePlan> {
        self.sources
            .values()
            .map(|entry| entry.plan.clone())
            .collect()
    }

    /// The endpoint each source with a stream records now: not the one
    /// its plan names while a switch to it fails.
    pub(crate) fn recording(&self) -> Vec<(SourceKey, AudioEndpointId)> {
        self.sources
            .iter()
            .filter_map(|(key, entry)| Some((*key, entry.endpoint.clone()?)))
            .collect()
    }

    /// Open a tap whose ring the caller reads instead of the pump: the
    /// monitor output's (ADR-0199). The ring holds `blocks` blocks.
    /// [`close_taps`](Self::close_taps) closes it.
    pub(crate) fn open_ring_tap(
        &mut self,
        tap: TapId,
        blocks: usize,
    ) -> Result<RingTap, AudioEngineError> {
        if self.shut_down {
            return Err(AudioEngineError::Stopped);
        }
        let Some(layout) = self.graph.tap_node(tap).map(NodePlan::output_layout) else {
            return Err(AudioEngineError::UnknownTap(tap));
        };
        let Some(slot) = self.taps.iter().position(Option::is_none) else {
            return Err(AudioEngineError::TooManyTaps(self.config.max_taps));
        };
        let counters = Arc::new(TapCounters::default());
        let (writer, ring) = tap_ring(
            tap,
            usize::from(layout.channel_count()),
            BLOCK_FRAMES,
            blocks.max(1),
            Arc::clone(&counters),
        );
        self.taps[slot] = Some(TapEntry {
            tap,
            counters: Arc::clone(&counters),
        });
        self.send(Command::SetTap { slot, tap: writer });
        info!(%tap, "audio ring tap opened");
        Ok(RingTap {
            slot,
            layout,
            ring,
            counters,
        })
    }

    /// Forget taps whose receiver was dropped.
    pub(crate) fn close_taps(&mut self, slots: &[usize]) {
        for &slot in slots {
            if let Some(entry) = self.taps.get_mut(slot).and_then(Option::take) {
                info!(tap = %entry.tap, "audio tap closed");
                self.send(Command::ClearTap { slot });
            }
        }
    }

    /// Counter snapshot.
    pub(crate) fn metrics(&self) -> AudioEngineMetrics {
        let sources = self
            .sources
            .iter()
            .map(|(key, entry)| {
                let c = &entry.counters;
                let status = match self.state.phase(*key) {
                    Some(Phase::Running { .. }) => SourceStatus::Running,
                    Some(Phase::Waiting { .. }) => SourceStatus::Reconnecting,
                    Some(Phase::Starting) | None => SourceStatus::Starting,
                };
                SourceMetrics {
                    key: *key,
                    status,
                    endpoint: entry.endpoint.clone(),
                    matched_by_name: entry.matched_by_name,
                    format: entry.stream.as_ref().map(|s| *s.handle.format()),
                    device: entry
                        .stream
                        .as_ref()
                        .map_or(entry.last_device, |s| s.handle.metrics()),
                    packets: read(&c.packets),
                    frames: read(&c.frames),
                    overrun_frames: read(&c.overrun_frames),
                    underrun_blocks: read(&c.underrun_blocks),
                    idle_blocks: read(&c.idle_blocks),
                    idle_resumes: read(&c.idle_resumes),
                    gap_frames: read(&c.gap_frames),
                    discontinuities: read(&c.discontinuities),
                    timestamp_errors: read(&c.timestamp_errors),
                    resyncs: read(&c.resyncs),
                    reopens: entry.reopens,
                    open_failures: entry.open_failures,
                    sync: c.sync.snapshot(),
                }
            })
            .collect();
        let taps = self
            .taps
            .iter()
            .flatten()
            .map(|entry| TapMetrics {
                tap: entry.tap,
                frames_delivered: read(&entry.counters.frames_delivered),
                overflow_blocks: read(&entry.counters.overflow_blocks),
                spilled_blocks: read(&entry.counters.spilled_blocks),
                filled_blocks: read(&entry.counters.filled_blocks),
            })
            .collect();
        AudioEngineMetrics {
            mixer: self.mixer.snapshot(),
            graph: self.graph_metrics(),
            preallocated_bytes: self.preallocated,
            sources,
            taps,
            device_events: self.device_events,
            device_rescans: self.rescans,
            latency: self.config.latency,
        }
    }

    fn graph_metrics(&self) -> GraphMetrics {
        let g = &self.graph_counters;
        let load = |a: &std::sync::atomic::AtomicU64| a.load(std::sync::atomic::Ordering::Relaxed);
        GraphMetrics {
            generation_sent: self.compiler.generation(),
            generation_applied: load(&g.applied_generation),
            applied_pts: g.applied_pts.load(std::sync::atomic::Ordering::Relaxed),
            swaps: load(&g.swaps),
            parameter_updates: self.compiler.parameter_updates(),
            nodes: u32::try_from(load(&g.nodes)).unwrap_or(u32::MAX),
            connections: u32::try_from(load(&g.connections)).unwrap_or(u32::MAX),
            bytes: load(&g.bytes),
        }
    }

    /// The graph of the current plan.
    pub(crate) fn graph_plan(&self) -> &GraphPlan {
        &self.graph
    }

    /// Stop every stream and drop what is left. Idempotent.
    pub(crate) fn shutdown(&mut self) {
        if self.shut_down {
            return;
        }
        self.shut_down = true;
        for entry in self.sources.values_mut() {
            if let Some(stream) = entry.stream.take() {
                drop(stream.handle.stop());
            }
        }
        self.subscription = None;
        self.drain_garbage();
    }
}

/// Channels a chain on node `key` processes: the node's input layout,
/// or stereo while the node is not in the graph.
fn chain_channels(graph: &GraphPlan, key: NodeKey) -> usize {
    graph.node(key).map_or(MIX_CHANNELS, |node| {
        usize::from(node.layout.channel_count())
    })
}

fn effective_gain(plan: &SourcePlan) -> f32 {
    if plan.muted {
        0.0
    } else {
        plan.gain
    }
}

/// Media-clock time in nanoseconds.
pub(crate) fn now_ns(clock: &dyn MediaClock) -> i64 {
    clock.now().as_nanos().unwrap_or(i64::MAX)
}
