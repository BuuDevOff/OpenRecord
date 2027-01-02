//! The engine: threads, start-up and shutdown (ADR-0019).
//!
//! Threads of a running engine:
//!
//! | Thread | Priority | Does |
//! |---|---|---|
//! | `openrecord-audio-mixer` | MMCSS "Pro Audio" when available | renders one block per deadline with the [`Processor`]; real time |
//! | `openrecord-audio-control` | normal | device events, opens and reopens streams, applies plans, drops retired objects, logs |
//! | `openrecord-audio-taps` | normal | moves tap blocks to the [`CapturedAudioFrame`](openrecord_application::ports::capture::CapturedAudioFrame) channels |
//! | backend device threads | MMCSS "Pro Audio" | one per open stream, owned by the device backend |
//!
//! Block `k` stands for the capture interval starting at
//! `pts_k = pts_0 + 480·k` (1/48000 s) on the media clock, and is
//! rendered once its end is `latency` old, so the device packets that
//! cover it have arrived.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use async_trait::async_trait;
use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioEndpointInfo, AudioFlow, AudioPort, RealtimeClass,
    RealtimeThreads, StreamRequest,
};
use openrecord_application::ports::audio_engine::RoutingCondition;
use openrecord_application::ports::audio_engine::{
    AudioEngineError, AudioEngineMetrics, AudioEnginePort, AudioMeterSource, AudioTapStream,
    GraphPlan, MixPlan, MonitorOutputHandle, MonitorOutputRequest, NodeKey, SoundTrouble,
    SourceKey, TapConfig, TapId,
};
use openrecord_application::ports::audio_engine::{
    AudioFileDecoder, AudioFileSource, FollowedSound,
};
use openrecord_application::ports::audio_meters::AudioMeterLevels;
use openrecord_application::ports::plugin_effects::PluginEffects;
use openrecord_media_core::MediaClock;
use rtrb::RingBuffer;
use tracing::{info, warn};

use crate::applications::ApplicationBackend;
use crate::config::{
    ns_to_samples_floor, samples_to_ns, AudioEngineConfig, BLOCK_PTS, METER_SLOTS, PARAM_SLOTS,
};
use crate::control::{now_ns, ControlCore, ControlLinks};
use crate::effects::chain::{ChainEdit, ChainSpec, EffectChain};
use crate::files::{AudioFileBackend, Pacing};
use crate::graph::compiled::CompiledGraph;
use crate::meters::{MeterBank, MeterLevelsReader, MeterReader};
use crate::metrics::{GraphCounters, MixerCounters};
use crate::network::NetworkBackend;
use crate::rt::command::{
    Command, Garbage, GarbageOut, COMMAND_CAPACITY, DEFERRED_CAPACITY, GARBAGE_CAPACITY,
};
use crate::rt::params::ParamBank;
use crate::rt::processor::{Planar, Processor, ProcessorLinks};
use crate::rt::source::SourceRuntime;
use crate::taps::TapPump;

pub mod monitor_output;

/// Capacity of the device event channel.
const EVENT_CAPACITY: usize = 64;

/// The mixer gives up catching up and jumps to the present when it is
/// this far behind (system suspend, debugger).
const MAX_CATCH_UP: Duration = Duration::from_secs(1);

struct Inner {
    core: Mutex<ControlCore>,
    backend: Arc<dyn AudioDeviceBackend>,
    /// The backend's audio files (ADR-0173); `backend` is this wrapper.
    files: Arc<AudioFileBackend>,
    meters: Arc<dyn AudioMeterSource>,
    levels: Arc<MeterLevelsReader>,
    stop: AtomicBool,
}

impl Inner {
    fn core(&self) -> MutexGuard<'_, ControlCore> {
        self.core.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct Threads {
    mixer: JoinHandle<Processor>,
    control: JoinHandle<()>,
    taps: JoinHandle<()>,
    /// Dropped to wake the tap thread, which sleeps while no tap is open.
    stop_taps: crossbeam_channel::Sender<()>,
}

/// The real-time audio engine.
///
/// Implements [`AudioEnginePort`]; dropping it stops every thread and
/// device stream.
pub struct AudioEngine {
    inner: Arc<Inner>,
    threads: Mutex<Option<Threads>>,
}

impl std::fmt::Debug for AudioEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioEngine")
            .field("backend", &self.inner.backend.backend_id())
            .field("stopped", &self.inner.stop.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

/// Drives an engine built with [`AudioEngine::manual`] one step at a
/// time, on the caller's thread, for deterministic tests.
pub struct ManualDriver {
    processor: Processor,
    pump: TapPump,
    inner: Arc<Inner>,
    latency_ns: i64,
}

impl std::fmt::Debug for ManualDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ManualDriver")
            .field("processor", &self.processor)
            .finish_non_exhaustive()
    }
}

struct Parts {
    inner: Arc<Inner>,
    processor: Processor,
    pump: TapPump,
    mixer: Arc<MixerCounters>,
}

fn build(
    config: &AudioEngineConfig,
    devices: Arc<dyn AudioDeviceBackend>,
    clock: Arc<dyn MediaClock>,
    pacing: Pacing,
) -> Result<Parts, AudioEngineError> {
    config.validate()?;
    // Applications, the network and audio files are streams behind the
    // device port (ADR-0323, ADR-0173).
    let devices = Arc::new(ApplicationBackend::new(devices));
    let devices = Arc::new(NetworkBackend::new(devices, Arc::clone(&clock)));
    let files = Arc::new(AudioFileBackend::new(devices, Arc::clone(&clock), pacing));
    let backend: Arc<dyn AudioDeviceBackend> = Arc::clone(&files) as Arc<dyn AudioDeviceBackend>;
    let (command_tx, command_rx) = RingBuffer::new(COMMAND_CAPACITY);
    let (garbage_tx, garbage_rx) = RingBuffer::new(GARBAGE_CAPACITY);
    let meters = Arc::new(MeterBank::new(METER_SLOTS));
    let params = Arc::new(ParamBank::new(PARAM_SLOTS));
    let graph = Arc::new(GraphCounters::default());
    let mixer = Arc::new(MixerCounters::default());
    let (event_tx, event_rx) = crossbeam_channel::bounded(EVENT_CAPACITY);
    let subscription = match backend.subscribe(event_tx) {
        Ok(subscription) => Some(subscription),
        Err(error) => {
            warn!(%error, "audio device notifications unavailable: defaults are not followed");
            None
        }
    };
    // A tap slot is freed only after the pump has received its reader,
    // so at most `max_taps` registrations are ever in flight and the
    // control thread's send never waits.
    let (pump_tx, pump_rx) = crossbeam_channel::bounded(config.max_taps.max(1));
    let first_pts = ns_to_samples_floor(now_ns(clock.as_ref()) - config.latency_ns());
    let mut core = ControlCore::new(
        config.clone(),
        Arc::clone(&backend),
        clock,
        ControlLinks {
            commands: command_tx,
            garbage: garbage_rx,
            pump: pump_tx,
            events: event_rx,
            subscription,
            meters: Arc::clone(&meters),
            mixer: Arc::clone(&mixer),
            params: Arc::clone(&params),
            graph: Arc::clone(&graph),
        },
    );
    let processor = Processor::new(
        AudioEngineConfig::MAX_SOURCES,
        config.max_taps,
        command_rx,
        GarbageOut::new(garbage_tx),
        first_pts,
        ProcessorLinks {
            meters: Arc::clone(&meters),
            counters: Arc::clone(&mixer),
            params: Arc::clone(&params),
            graph,
        },
        core.take_initial_graph(),
    );
    let preallocated = processor.preallocated_bytes()
        + params.bytes()
        + meters.bytes()
        + COMMAND_CAPACITY * std::mem::size_of::<Command>()
        + (GARBAGE_CAPACITY + DEFERRED_CAPACITY) * std::mem::size_of::<Garbage>();
    core.set_preallocated(preallocated as u64);
    let inner = Arc::new(Inner {
        core: Mutex::new(core),
        backend,
        files,
        levels: Arc::new(MeterLevelsReader::new(Arc::clone(&meters))),
        meters: Arc::new(MeterReader::new(meters)),
        stop: AtomicBool::new(false),
    });
    Ok(Parts {
        inner,
        processor,
        pump: TapPump::new(pump_rx),
        mixer,
    })
}

impl AudioEngine {
    /// Start an engine with its mixer, control and tap threads. No source
    /// is open until [`AudioEnginePort::apply`] is called.
    pub fn start(
        config: &AudioEngineConfig,
        backend: Arc<dyn AudioDeviceBackend>,
        clock: Arc<dyn MediaClock>,
        realtime: Arc<dyn RealtimeThreads>,
    ) -> Result<Self, AudioEngineError> {
        let parts = build(config, backend, Arc::clone(&clock), Pacing::Threaded)?;
        let inner = Arc::clone(&parts.inner);
        inner.core().set_realtime(Arc::clone(&realtime));

        // Before the mixer, which wakes it after each block.
        let tap_inner = Arc::clone(&inner);
        let tap_period = config.tap_period;
        let mut pump = parts.pump;
        let (stop_taps, taps_stopped) = crossbeam_channel::bounded(1);
        let taps = spawn("openrecord-audio-taps", move || {
            while !tap_inner.stop.load(Ordering::Acquire) {
                let closed = pump.run_once();
                if !closed.is_empty() {
                    tap_inner.core().close_taps(&closed);
                }
                if pump.is_empty() {
                    pump.wait_for_a_tap(&taps_stopped);
                } else {
                    // Until the mixer has rendered a block (ADR-0479).
                    // Two periods are the most a tap waits when no wake
                    // comes, as for a frame kept back by a full channel:
                    // at one period the wait ran out just before the
                    // mixer's wake about every other block, and the thread
                    // woke 144 times a second for 100 blocks.
                    std::thread::park_timeout(tap_period * 2);
                }
            }
        })?;
        let tap_thread = taps.thread().clone();

        let mixer_stop = Arc::clone(&inner);
        let mixer_clock = clock;
        let latency_ns = config.latency_ns();
        let counters = parts.mixer;
        let mut processor = parts.processor;
        let mixer = spawn("openrecord-audio-mixer", move || {
            let guard = realtime.promote_current_thread(RealtimeClass::ProAudio);
            counters.realtime.store(guard.is_some(), Ordering::Relaxed);
            run_mixer(
                &mut processor,
                mixer_clock.as_ref(),
                latency_ns,
                &counters,
                &mixer_stop.stop,
                &tap_thread,
            );
            drop(guard);
            processor
        })?;

        let control_inner = Arc::clone(&inner);
        let period = config.control_period;
        let control = spawn("openrecord-audio-control", move || {
            let events = control_inner.core().event_receiver();
            while !control_inner.stop.load(Ordering::Acquire) {
                let first = match events.recv_timeout(period) {
                    Ok(event) => Some(event),
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => None,
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                        std::thread::sleep(period);
                        None
                    }
                };
                control_inner.core().tick(first);
            }
        })?;

        info!(
            backend = inner.backend.backend_id(),
            latency_ms = u64::try_from(config.latency.as_millis()).unwrap_or(u64::MAX),
            "audio engine started"
        );
        Ok(Self {
            inner,
            threads: Mutex::new(Some(Threads {
                mixer,
                control,
                taps,
                stop_taps,
            })),
        })
    }

    /// Build an engine without threads, and the driver that steps it.
    /// Its audio files are paced by the driver too
    /// ([`ManualDriver::pump_audio_files`]).
    pub fn manual(
        config: &AudioEngineConfig,
        backend: Arc<dyn AudioDeviceBackend>,
        clock: Arc<dyn MediaClock>,
    ) -> Result<(Self, ManualDriver), AudioEngineError> {
        let latency_ns = config.latency_ns();
        let parts = build(config, backend, clock, Pacing::Manual)?;
        let engine = Self {
            inner: Arc::clone(&parts.inner),
            threads: Mutex::new(None),
        };
        let driver = ManualDriver {
            processor: parts.processor,
            pump: parts.pump,
            inner: parts.inner,
            latency_ns,
        };
        Ok((engine, driver))
    }

    /// Stop every thread and device stream. Idempotent; also done on
    /// drop.
    pub fn shutdown(&self) {
        self.inner.stop.store(true, Ordering::Release);
        let threads = self
            .threads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(threads) = threads {
            // The mixer hands its processor back: retired sources are
            // dropped here, not on the real-time thread.
            let processor = threads.mixer.join();
            let _ = threads.control.join();
            drop(threads.stop_taps);
            // The mixer wakes it no more.
            threads.taps.thread().unpark();
            let _ = threads.taps.join();
            drop(processor);
            info!("audio engine stopped");
        }
        self.inner.core().shutdown();
    }
}

impl AudioEngine {
    /// Reach the effects plugins make through `plugins` (ADR-0449). Call
    /// it before the first plan: only the chains built afterwards use it.
    pub fn set_plugin_effects(&self, plugins: Arc<dyn PluginEffects>) {
        self.inner.core().set_plugin_effects(plugins);
    }

    /// Run the effect chain `spec` on node `key` (an input strip, a bus,
    /// a track, a destination mix), on its pre-fader signal, or remove it
    /// with `None` (ADR-0071). A new chain replaces the old one and
    /// starts from silence; to change a running chain, use
    /// [`edit_effect_chain`](Self::edit_effect_chain). Returns the
    /// chain's latency in samples at 48 kHz.
    ///
    /// # Errors
    ///
    /// [`AudioEngineError::InvalidPlan`] when every chain slot is taken,
    /// [`AudioEngineError::Stopped`] after shutdown.
    pub fn set_effect_chain(
        &self,
        key: NodeKey,
        spec: Option<ChainSpec>,
    ) -> Result<usize, AudioEngineError> {
        self.inner.core().set_chain(key, spec)
    }

    /// Change the running chain of node `key` (bypass, wet/dry, effect
    /// parameters) without rebuilding it: its state carries on.
    ///
    /// # Errors
    ///
    /// [`AudioEngineError::InvalidPlan`] when the node has no chain or
    /// the edit names no slot it runs (slots past
    /// [`MAX_SLOTS`](crate::effects::chain::MAX_SLOTS) are not run), the
    /// wrong kind of effect or no EQ band,
    /// [`AudioEngineError::Stopped`] after shutdown.
    pub fn edit_effect_chain(&self, key: NodeKey, edit: ChainEdit) -> Result<(), AudioEngineError> {
        self.inner.core().edit_chain(key, edit)
    }

    /// Read the audio files that are not WAV, and the sounds of the
    /// scenes' videos, through `decoder` (ADR-0304). Without one, they
    /// are silent. Set it before the first plan.
    pub fn set_file_decoder(&self, decoder: Arc<dyn AudioFileDecoder>) {
        self.inner.files.set_decoder(decoder);
    }

    /// The latency of node `key`'s effect chain in samples at 48 kHz:
    /// the sum over its effects, bypassed or not.
    #[must_use]
    pub fn effect_chain_latency(&self, key: NodeKey) -> Option<usize> {
        self.inner.core().chain_latency(key)
    }

    /// The latency of what node `key` sends in the running graph, in
    /// samples at 48 kHz, once the delays of latency compensation run
    /// (ADR-0156, ADR-0200): the slowest path into it, its own chain's
    /// latency, and the padding of an output lined up with the others.
    #[must_use]
    pub fn path_latency(&self, key: NodeKey) -> Option<usize> {
        self.inner.core().compensation().latency(key)
    }

    /// The latency every track and destination mix that feeds no other
    /// node leaves with, in samples at 48 kHz.
    #[must_use]
    pub fn output_latency(&self) -> usize {
        self.inner.core().compensation().output_latency
    }

    /// The graph of the plan the engine runs now: what was applied last,
    /// after any guard of its sender (a feed muted on the Monitor bus,
    /// ADR-0254, shows here).
    #[must_use]
    pub fn running_graph(&self) -> GraphPlan {
        self.inner.core().graph_plan().clone()
    }

    /// The live levels of every meter, with the engine's ballistics:
    /// falling peak, peak hold, RMS window and clip latch per channel
    /// (TASK.md 6.1q, 6.5). Lock-free; see
    /// [`AudioMeterLevels`](openrecord_application::ports::audio_meters::AudioMeterLevels).
    #[must_use]
    pub fn meter_levels(&self) -> Arc<dyn AudioMeterLevels> {
        Arc::clone(&self.inner.levels) as Arc<dyn AudioMeterLevels>
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn spawn<T: Send + 'static>(
    name: &str,
    body: impl FnOnce() -> T + Send + 'static,
) -> Result<JoinHandle<T>, AudioEngineError> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(body)
        .map_err(|error| {
            AudioEngineError::Device(AudioDeviceError::Backend {
                backend: "engine",
                message: format!("cannot spawn {name}: {error}"),
            })
        })
}

/// Deadline of the block starting at `pts`: its end plus the latency.
fn deadline_ns(pts: i64, latency_ns: i64) -> i64 {
    samples_to_ns(pts + BLOCK_PTS).saturating_add(latency_ns)
}

/// The mixer loop. Real time: sleeps until each block's deadline, renders
/// it, wakes `taps`, which moves the block to those who read it, and
/// records how late it was. No allocation, lock or logging: waking a
/// parked thread is one atomic swap and, when it sleeps, one system call.
fn run_mixer(
    processor: &mut Processor,
    clock: &dyn MediaClock,
    latency_ns: i64,
    counters: &MixerCounters,
    stop: &AtomicBool,
    taps: &std::thread::Thread,
) {
    let block_ns = samples_to_ns(BLOCK_PTS);
    let max_catch_up = i64::try_from(MAX_CATCH_UP.as_nanos()).unwrap_or(i64::MAX);
    while !stop.load(Ordering::Acquire) {
        let deadline = deadline_ns(processor.next_pts(), latency_ns);
        let now = now_ns(clock);
        if now < deadline {
            let wait = u64::try_from(deadline - now).unwrap_or(0);
            std::thread::sleep(Duration::from_nanos(wait));
            continue;
        }
        let late = now - deadline;
        if late > max_catch_up {
            processor.skip_to(ns_to_samples_floor(now - latency_ns));
            counters.late_blocks.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        processor.process_block();
        taps.unpark();
        if late > block_ns {
            counters.late_blocks.fetch_add(1, Ordering::Relaxed);
        }
        let late_us = u64::try_from(late / 1_000).unwrap_or(0);
        counters.max_late_us.fetch_max(late_us, Ordering::Relaxed);
    }
}

impl ManualDriver {
    /// Pts of the next block.
    #[must_use]
    pub fn next_pts(&self) -> i64 {
        self.processor.next_pts()
    }

    /// Media-clock time at which the next block is due.
    #[must_use]
    pub fn next_deadline_ns(&self) -> i64 {
        deadline_ns(self.processor.next_pts(), self.latency_ns)
    }

    /// Render one block now and return its pts. Same code as the mixer
    /// thread runs; allocates nothing.
    pub fn run_block(&mut self) -> i64 {
        self.processor.process_block()
    }

    /// The Master bus of the last block, planar (silence without one).
    #[must_use]
    pub fn master(&self) -> Planar<'_> {
        self.processor.master()
    }

    /// The graph the mixer runs.
    #[must_use]
    pub fn graph(&self) -> Option<&CompiledGraph> {
        self.processor.graph()
    }

    /// Post-fader signal of node `key` in the last block.
    #[must_use]
    pub fn node_output(&self, key: NodeKey) -> Option<Planar<'_>> {
        let graph = self.processor.graph()?;
        graph.find(key).map(|i| Planar::new(graph.post(i)))
    }

    /// The effect chain the mixer runs on node `key`.
    #[must_use]
    pub fn effect_chain(&self, key: NodeKey) -> Option<&EffectChain> {
        self.processor.chain(key)
    }

    /// Output of source `key` in the last block (after its trim), planar
    /// stereo; silence when it rendered nothing.
    #[must_use]
    pub fn source_output(&self, key: SourceKey) -> Option<&[Vec<f32>]> {
        self.processor.source(key).map(SourceRuntime::output)
    }

    /// The graph plan the control side last installed.
    #[must_use]
    pub fn graph_plan(&self) -> GraphPlan {
        self.inner.core().graph_plan().clone()
    }

    /// Move tap blocks to their channels (the tap thread's work).
    pub fn pump_taps(&mut self) {
        let closed = self.pump.run_once();
        if !closed.is_empty() {
            self.inner.core().close_taps(&closed);
        }
    }

    /// One control pass (the control thread's work).
    pub fn control_tick(&mut self) {
        self.inner.core().tick(None);
    }

    /// Deliver the packets of every open audio file due on the clock,
    /// each waiting for its reader (the file pacer threads' work,
    /// ADR-0173). Returns how many were delivered.
    pub fn pump_audio_files(&self) -> usize {
        self.inner.files.pump()
    }
}

#[async_trait]
impl AudioPort for AudioEngine {
    async fn enumerate_devices(&self) -> Result<Vec<String>, ApplicationError> {
        let endpoints = self
            .inner
            .backend
            .enumerate()
            .map_err(|error| ApplicationError::Adapter(error.to_string()))?;
        Ok(endpoints
            .into_iter()
            .map(|endpoint| {
                let flow = match endpoint.flow {
                    AudioFlow::Render => "output",
                    AudioFlow::Capture => "input",
                };
                format!("{} ({flow})", endpoint.name)
            })
            .collect())
    }
}

impl AudioEnginePort for AudioEngine {
    fn apply(&self, plan: MixPlan) -> Result<(), AudioEngineError> {
        self.inner.core().apply(plan)
    }

    fn open_tap(&self, tap: TapId, config: TapConfig) -> Result<AudioTapStream, AudioEngineError> {
        self.inner.core().open_tap(tap, config)
    }

    fn meters(&self) -> Arc<dyn AudioMeterSource> {
        Arc::clone(&self.inner.meters)
    }

    fn metrics(&self) -> AudioEngineMetrics {
        self.inner.core().metrics()
    }

    fn endpoints(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        self.inner.backend.enumerate()
    }

    fn set_audio_files(&self, files: Vec<AudioFileSource>) {
        self.inner.files.set_files(files);
    }

    fn set_followed_sounds(&self, sounds: Vec<FollowedSound>) {
        self.inner.files.set_followed(sounds);
    }

    fn restart_audio_file(&self, key: SourceKey) -> bool {
        self.inner.files.restart(key)
    }

    fn sound_trouble(&self, key: SourceKey) -> Option<SoundTrouble> {
        self.inner.files.trouble(key)
    }

    fn set_condition(&self, condition: RoutingCondition, active: bool) {
        self.inner.core().set_condition(condition, active);
    }

    fn set_stream_request(&self, key: SourceKey, request: StreamRequest) {
        self.inner.core().set_stream_request(key, request);
    }

    fn open_monitor_output(
        &self,
        request: MonitorOutputRequest,
    ) -> Result<Box<dyn MonitorOutputHandle>, AudioEngineError> {
        Ok(Box::new(self.open_monitor(&request)?))
    }
}
