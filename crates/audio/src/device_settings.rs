//! Settings > Audio over the running engine (TASK.md 6.10b, ADR-0183,
//! ADR-0285): the [`AudioDeviceSettings`] of the app.
//!
//! - **Report.** Every input of the applied routing, with its device's
//!   state from the engine's source status and the endpoint list
//!   ([`input_device_state`]), the buffer sizes its device accepts
//!   ([`buffer_choice`], bounded by the engine's latency), and its latency
//!   to the monitor ([`AudioEngine::monitor_latencies`], on the plan the
//!   feedback guard leaves); then the monitor's device and buffer, or why
//!   it cannot be used, with what the guard keeps off it
//!   ([`guard_monitoring`]).
//! - **Buffer sizes.** A size the device accepts is kept in a
//!   [`BufferSizeStore`] by the input's stable identifier and asked of
//!   the engine ([`AudioEnginePort::set_stream_request`]), which opens the
//!   input's stream again with it. The kept sizes are asked of the engine
//!   once it runs, before the routing opens any stream
//!   ([`EngineDeviceSettings::attach`]), so a kept size costs no second
//!   open at start.
//! - **Loopback.** A loopback stream runs at the period of the device it
//!   records, which the engine cannot change (ADR-0201): such an input is
//!   offered its device's default size only.
//!
//! Creating the settings reads nothing; [`attach`](EngineDeviceSettings::attach)
//! reads the store only. The report lists the devices, so it is read
//! off the UI thread, as the port says. Logs carry source keys and frame
//! counts, never a device's name or a label.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use openrecord_application::ports::audio::{
    resolve_endpoint, AudioDeviceBackend, AudioDeviceError, AudioEndpointId, AudioEndpointInfo,
    BufferSize, BufferSizeRange, StreamMode, StreamRequest,
};
use openrecord_application::ports::audio_device_settings::buffer_sizes::{
    BufferSizeStore, ChosenBufferSizes,
};
use openrecord_application::ports::audio_device_settings::{
    buffer_choice, input_device_state, AudioDeviceReport, AudioDeviceSettings, BufferChangeError,
    InputDevice, MonitorReport,
};
use openrecord_application::ports::audio_engine::{
    AudioEngineMetrics, AudioEnginePort, SourceKey, SourcePlan, SourceStatus,
};
use openrecord_application::services::audio_plan::monitoring::{
    guard_monitoring, monitor_output_request, resolve_monitor_output, validate_buffer_size,
    BufferRole, PathLatency,
};
use openrecord_application::services::audio_routing::AudioRoutingService;
use tracing::{info, warn};

use crate::engine::AudioEngine;

mod shared;

#[derive(Default)]
struct State {
    /// The running engine, once [`EngineDeviceSettings::attach`] saw it.
    engine: Option<Weak<AudioEngine>>,
    /// The sizes kept, as the store last accepted them.
    chosen: ChosenBufferSizes,
}

/// Settings > Audio over the running engine. See the module.
pub struct EngineDeviceSettings {
    backend: Arc<dyn AudioDeviceBackend>,
    routing: Arc<AudioRoutingService>,
    store: Arc<dyn BufferSizeStore>,
    state: Mutex<State>,
}

impl std::fmt::Debug for EngineDeviceSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineDeviceSettings")
            .field("backend", &self.backend.backend_id())
            .finish_non_exhaustive()
    }
}

impl EngineDeviceSettings {
    /// The settings of the devices of `backend` for the inputs of
    /// `routing`, keeping the chosen sizes in `store`. Reads nothing: the
    /// report says the engine is not running until
    /// [`attach`](Self::attach).
    #[must_use]
    pub fn new(
        backend: Arc<dyn AudioDeviceBackend>,
        routing: Arc<AudioRoutingService>,
        store: Arc<dyn BufferSizeStore>,
    ) -> Self {
        Self {
            backend,
            routing,
            store,
            state: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `engine` runs: read the kept sizes and ask it for each, then
    /// report and set over it. Call it before the routing is applied, so
    /// each input's first stream opens at its kept size. Blocks on the
    /// disk; lists no device. Sizes that cannot be read are not used:
    /// each device keeps its own period.
    pub fn attach(&self, engine: &Arc<AudioEngine>) {
        let chosen = self.store.load().unwrap_or_else(|error| {
            warn!(%error, "the kept audio buffer sizes were not read: each device keeps its own");
            ChosenBufferSizes::new()
        });
        for (key, size) in &chosen {
            engine.set_stream_request(*key, StreamRequest::with_period(*size));
        }
        if !chosen.is_empty() {
            info!(
                inputs = chosen.len(),
                "kept audio buffer sizes asked of the devices"
            );
        }
        let mut state = self.lock();
        state.engine = Some(Arc::downgrade(engine));
        state.chosen = chosen;
    }

    /// The running engine.
    fn engine(&self) -> Result<Arc<AudioEngine>, AudioDeviceError> {
        self.lock()
            .engine
            .as_ref()
            .and_then(Weak::upgrade)
            .ok_or_else(|| AudioDeviceError::Unsupported("the audio engine is not running".into()))
    }

    /// The endpoint `source` reads now: the one its stream has open, or
    /// the one its selector names among `endpoints`.
    fn endpoint_of<'a>(
        source: &SourcePlan,
        metrics: &AudioEngineMetrics,
        endpoints: &'a [AudioEndpointInfo],
    ) -> Option<&'a AudioEndpointInfo> {
        let open: Option<&AudioEndpointId> = metrics
            .sources
            .iter()
            .find(|m| m.key == source.key)
            .and_then(|m| m.endpoint.as_ref());
        match open {
            Some(id) => endpoints.iter().find(|e| &e.id == id),
            None => resolve_endpoint(endpoints, &source.endpoint)
                .ok()
                .and_then(|resolved| endpoints.iter().find(|e| e.id == resolved.info.id)),
        }
    }

    /// The buffer sizes the stream of `source` on `endpoint` may be
    /// given: the device's range for a capture, its default alone for a
    /// loopback; `None` when the device reports no range.
    fn range_of(
        &self,
        source: &SourcePlan,
        endpoint: Option<&AudioEndpointInfo>,
    ) -> Option<BufferSizeRange> {
        let range = self.backend.endpoint_details(&endpoint?.id).ok()?.buffer?;
        Some(match source.mode {
            StreamMode::Capture => range,
            StreamMode::Loopback => BufferSizeRange {
                min_frames: range.default_frames,
                max_frames: range.default_frames,
                step_frames: 1,
                ..range
            },
        })
    }
}

impl AudioDeviceSettings for EngineDeviceSettings {
    fn report(&self) -> Result<AudioDeviceReport, AudioDeviceError> {
        let engine = self.engine()?;
        let plan = self.routing.plan();
        let document = self.routing.document();
        let endpoints = self.backend.enumerate()?;
        let metrics = engine.metrics();
        let chosen = self.lock().chosen.clone();
        let (monitor, latencies): (MonitorReport, Vec<PathLatency>) =
            match monitor_output_request(&document) {
                None => (MonitorReport::Off, Vec::new()),
                Some(request) => {
                    match resolve_monitor_output(self.backend.as_ref(), &request.device, None) {
                        Err(error) => (MonitorReport::Unusable(error), Vec::new()),
                        Ok(output) => {
                            let mut guarded = plan.clone();
                            let refused = guard_monitoring(
                                self.backend.as_ref(),
                                &mut guarded,
                                request.bus,
                                &output,
                            )?;
                            let latencies = engine.monitor_latencies(
                                &guarded.effective_graph(),
                                request.bus,
                                output.buffer,
                            );
                            (
                                MonitorReport::On {
                                    output: output.buffer,
                                    refused,
                                },
                                latencies,
                            )
                        }
                    }
                }
            };
        let inputs = plan
            .sources
            .iter()
            .map(|source| {
                let status = metrics
                    .sources
                    .iter()
                    .find(|m| m.key == source.key)
                    .map_or(SourceStatus::Starting, |m| m.status);
                let endpoint = Self::endpoint_of(source, &metrics, &endpoints);
                let range = self.range_of(source, endpoint);
                InputDevice {
                    source: source.key,
                    label: source.label.clone(),
                    state: input_device_state(status, endpoint.map(|e| e.state)),
                    buffer: buffer_choice(
                        range.as_ref(),
                        BufferRole::Input,
                        chosen.get(&source.key).map(|size| size.frames),
                        metrics.latency,
                    ),
                    shared: shared::shared_buffer(
                        source,
                        chosen.get(&source.key).copied(),
                        &plan.sources,
                        &metrics,
                    ),
                    monitor_latency: latencies.iter().find(|l| l.source == source.key).copied(),
                }
            })
            .collect();
        Ok(AudioDeviceReport { inputs, monitor })
    }

    fn all_streaming(&self) -> bool {
        // Without an engine no report can be read either.
        self.engine().map_or(true, |engine| {
            let sources = engine.metrics().sources;
            sources.iter().all(|m| m.status == SourceStatus::Running)
        })
    }

    fn set_buffer_size(
        &self,
        source: SourceKey,
        frames: Option<u32>,
    ) -> Result<Option<BufferSize>, BufferChangeError> {
        let engine = self.engine()?;
        let plan = self.routing.plan();
        let input = plan
            .sources
            .iter()
            .find(|s| s.key == source)
            .ok_or(BufferChangeError::UnknownInput)?;
        let endpoints = self.backend.enumerate()?;
        let metrics = engine.metrics();
        let endpoint = Self::endpoint_of(input, &metrics, &endpoints);
        let range = self.range_of(input, endpoint);
        let size =
            validate_buffer_size(range.as_ref(), BufferRole::Input, frames, metrics.latency)?;
        // A loopback runs at its device's own period whatever is asked.
        let kept = size.filter(|_| frames.is_some() && input.mode == StreamMode::Capture);
        {
            let mut state = self.lock();
            let mut chosen = state.chosen.clone();
            match kept {
                Some(size) => chosen.insert(source, size),
                None => chosen.remove(&source),
            };
            if chosen != state.chosen {
                if let Err(error) = self.store.save(&chosen) {
                    warn!(%error, source = source.0, "the buffer size is used for this run only");
                }
                state.chosen = chosen;
            }
        }
        engine.set_stream_request(
            source,
            kept.map_or(StreamRequest::DEFAULT, StreamRequest::with_period),
        );
        info!(
            source = source.0,
            frames = kept.map_or(0, |size| size.frames),
            "audio buffer size chosen"
        );
        Ok(size)
    }
}

#[cfg(test)]
mod tests;
