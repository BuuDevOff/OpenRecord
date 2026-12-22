//! The monitor output: a bus of the mix played on a render device
//! (ADR-0199).
//!
//! The mixer writes each block of the bus into a tap ring, as for any
//! tap; instead of the tap pump, a [`MonitorSource`] reads that ring on
//! the backend's render thread. The source keeps the ring near its
//! target fill (see
//! [`monitor_output`](openrecord_application::ports::audio_engine::monitor_output)
//! for the rules: priming, underruns, skips, overflows). It is real-time
//! code: it copies from the ring into the device's buffer and touches
//! nothing else.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, AudioEndpointInfo, AudioFlow, AudioOutputSource,
    AudioRenderHandle, RenderBuffer, RenderFormat, StreamEnd, StreamFormat,
};
use openrecord_application::ports::audio_engine::{
    AudioEngineError, MonitorOutputHandle, MonitorOutputMetrics, MonitorOutputRequest, TapId,
    ENGINE_BLOCK_FRAMES, ENGINE_SAMPLE_RATE,
};
use openrecord_application::services::audio_plan::monitoring::{
    feedback_reaching, feedback_risks_recording, MonitorOutput as ResolvedMonitor,
};
use openrecord_domain::audio_routing::BusId;
use tracing::info;

use super::{AudioEngine, Inner};
use crate::metrics::{bump, read, TapCounters};
use crate::rt::tap::TapRing;

/// Counters of a monitor output's source, written on the render thread.
#[derive(Debug, Default)]
struct OutputCounters {
    played_frames: AtomicU64,
    priming_frames: AtomicU64,
    underruns: AtomicU64,
    underrun_frames: AtomicU64,
    skipped_frames: AtomicU64,
    ended: AtomicBool,
}

/// Reads a monitor output's ring on the render thread.
#[derive(Debug)]
pub struct MonitorSource {
    ring: TapRing,
    channels: usize,
    /// Samples buffered before playing.
    prime: usize,
    /// Samples past which the oldest are skipped down to `prime`.
    high: usize,
    primed: bool,
    counters: Arc<OutputCounters>,
}

impl MonitorSource {
    fn new(ring: TapRing, channels: usize, request: &MonitorOutputRequest) -> Self {
        let prime = request.prime_frames as usize * channels;
        Self {
            ring,
            channels,
            prime,
            high: prime + request.slack_frames as usize * channels,
            primed: false,
            counters: Arc::new(OutputCounters::default()),
        }
    }

    /// Discard `samples` samples of the ring without reading them.
    fn skip(&mut self, samples: usize) {
        if let Ok(chunk) = self.ring.samples.read_chunk(samples) {
            chunk.commit_all();
        }
    }
}

impl AudioOutputSource for MonitorSource {
    fn on_render(&mut self, buffer: RenderBuffer<'_>) -> u32 {
        // Headers only free the writer's header slots: the samples are
        // read as a stream, whatever the device asks for at once.
        while self.ring.headers.pop().is_ok() {}
        let channels = self.channels;
        if usize::from(buffer.channels) != channels {
            return 0;
        }
        let frames = (buffer.frames as usize).min(buffer.samples.len() / channels);
        let wanted = frames * channels;
        let mut available = self.ring.samples.slots();
        if !self.primed {
            if available < self.prime.max(1) {
                // Planned silence while the ring fills: not an underrun.
                bump(&self.counters.priming_frames, frames as u64);
                return u32::try_from(frames).unwrap_or(u32::MAX);
            }
            self.primed = true;
        }
        if available > self.high {
            // The mixer's clock runs ahead of the device's: come back to
            // the target fill, whole frames only.
            let excess = (available - self.prime) / channels * channels;
            self.skip(excess);
            bump(&self.counters.skipped_frames, (excess / channels) as u64);
            available -= excess;
        }
        let take = wanted.min(available);
        if take > 0 {
            if let Ok(chunk) = self.ring.samples.read_chunk(take) {
                let (first, second) = chunk.as_slices();
                buffer.samples[..first.len()].copy_from_slice(first);
                buffer.samples[first.len()..take].copy_from_slice(second);
                chunk.commit_all();
            }
        }
        let played = take / channels;
        bump(&self.counters.played_frames, played as u64);
        if take < wanted {
            bump(&self.counters.underruns, 1);
            bump(&self.counters.underrun_frames, (frames - played) as u64);
            self.primed = false;
        }
        u32::try_from(played).unwrap_or(u32::MAX)
    }

    fn on_stream_end(&mut self, end: StreamEnd) {
        if end != StreamEnd::Stopped {
            self.counters.ended.store(true, Ordering::Release);
        }
    }
}

/// A bus played on a render device. Stopping or dropping it stops the
/// device stream and the tap that feeds it; drop it before the engine.
pub struct MonitorOutput {
    inner: Arc<Inner>,
    slot: usize,
    endpoint: AudioEndpointId,
    format: StreamFormat,
    handle: Option<Box<dyn AudioRenderHandle>>,
    counters: Arc<OutputCounters>,
    tap: Arc<TapCounters>,
}

impl std::fmt::Debug for MonitorOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MonitorOutput")
            .field("endpoint", &self.endpoint)
            .field("format", &self.format)
            .field("running", &self.handle.is_some())
            .finish_non_exhaustive()
    }
}

impl MonitorOutput {
    /// The endpoint played on.
    #[must_use]
    pub fn endpoint(&self) -> &AudioEndpointId {
        &self.endpoint
    }

    /// The stream format: 48 kHz, the bus's channels.
    #[must_use]
    pub fn format(&self) -> &StreamFormat {
        &self.format
    }

    /// Counter snapshot.
    #[must_use]
    pub fn metrics(&self) -> MonitorOutputMetrics {
        let c = &self.counters;
        MonitorOutputMetrics {
            endpoint: self.endpoint.clone(),
            format: self.format,
            device: self
                .handle
                .as_ref()
                .map_or_else(Default::default, |h| h.metrics()),
            played_frames: read(&c.played_frames),
            priming_frames: read(&c.priming_frames),
            underruns: read(&c.underruns),
            underrun_frames: read(&c.underrun_frames),
            skipped_frames: read(&c.skipped_frames),
            overflow_blocks: read(&self.tap.overflow_blocks),
        }
    }

    /// Whether the device stream ended on its own.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        self.counters.ended.load(Ordering::Acquire)
            || self.handle.as_ref().is_none_or(|h| h.has_ended())
    }

    /// Stop the device stream, then the tap. Idempotent.
    pub fn close(&mut self) {
        if let Some(handle) = self.handle.take() {
            // The source comes back here and is dropped off the render
            // thread.
            drop(handle.stop());
            self.inner.core().close_taps(&[self.slot]);
            info!("monitor output closed");
        }
    }
}

impl Drop for MonitorOutput {
    fn drop(&mut self) {
        self.close();
    }
}

impl MonitorOutputHandle for MonitorOutput {
    fn endpoint(&self) -> &AudioEndpointId {
        &self.endpoint
    }

    fn metrics(&self) -> MonitorOutputMetrics {
        MonitorOutput::metrics(self)
    }

    fn has_ended(&self) -> bool {
        MonitorOutput::has_ended(self)
    }

    fn stop(mut self: Box<Self>) {
        self.close();
    }
}

/// Blocks a monitor output's ring holds: its whole target and slack,
/// and room for the mixer to run three blocks ahead of the device.
fn ring_blocks(request: &MonitorOutputRequest) -> usize {
    let frames = request.prime_frames as usize + request.slack_frames as usize;
    frames.div_ceil(ENGINE_BLOCK_FRAMES as usize) + 3
}

impl AudioEngine {
    /// Refuse to play `bus` on `endpoint` when a source of the running
    /// plan records that device (its loopback, or a microphone of the
    /// same physical device) and reaches the bus through unmuted
    /// connections ([`feedback_reaching`]).
    fn refuse_feedback(
        &self,
        bus: BusId,
        endpoint: &AudioEndpointInfo,
    ) -> Result<(), AudioEngineError> {
        let backend = self.inner.backend.as_ref();
        let output = ResolvedMonitor {
            endpoint: endpoint.clone(),
            matched_by_name: false,
            buffer: None,
            physical_device: backend
                .endpoint_details(&endpoint.id)
                .ok()
                .and_then(|details| details.physical_device),
        };
        let (sources, recording, graph) = {
            let core = self.inner.core();
            (
                core.source_plans(),
                core.recording(),
                core.graph_plan().clone(),
            )
        };
        let risks = feedback_risks_recording(backend, &sources, &recording, &output)?;
        let reaching = feedback_reaching(&graph, bus, &risks);
        if reaching.is_empty() {
            return Ok(());
        }
        let reasons: Vec<String> = reaching.iter().map(ToString::to_string).collect();
        Err(AudioEngineError::Feedback(reasons.join("; ")))
    }

    /// Play the bus `request.bus` on the render device `request.device`
    /// (ADR-0199). The device stream takes the engine's format (48 kHz,
    /// the bus's channels); the platform converts it to the device's.
    ///
    /// The device is resolved now: a default selector plays on the
    /// current default device, and the owner opens a new output when the
    /// default changes or [`MonitorOutput::has_ended`]. A device that a
    /// source the bus hears records is refused: the owner first mutes
    /// those feeds with
    /// [`guard_monitoring`](openrecord_application::services::audio_plan::monitoring::guard_monitoring).
    /// Only the plan running now is checked; the owner guards every plan
    /// it applies while the output plays (ADR-0113).
    ///
    /// # Errors
    ///
    /// [`AudioEngineError::UnknownTap`] for a bus not in the mix,
    /// [`AudioEngineError::TooManyTaps`] when every tap slot is taken,
    /// [`AudioEngineError::Device`] when the device does not resolve to
    /// a render endpoint, cannot be opened, or opens in another format;
    /// [`AudioEngineError::Feedback`] when the bus hears a source that
    /// records the device.
    pub fn open_monitor(
        &self,
        request: &MonitorOutputRequest,
    ) -> Result<MonitorOutput, AudioEngineError> {
        let resolved = self.inner.backend.resolve(&request.device)?;
        if resolved.info.flow != AudioFlow::Render {
            return Err(AudioDeviceError::WrongFlow {
                expected: AudioFlow::Render,
                actual: resolved.info.flow,
            }
            .into());
        }
        self.refuse_feedback(request.bus, &resolved.info)?;
        let endpoint = resolved.info.id;
        let tap = self
            .inner
            .core()
            .open_ring_tap(TapId::Bus(request.bus), ring_blocks(request))?;
        let close_tap = |error: AudioEngineError| {
            self.inner.core().close_taps(&[tap.slot]);
            error
        };
        let channels = tap.layout.channel_count();
        let format = RenderFormat::new(ENGINE_SAMPLE_RATE, u16::from(channels));
        let pending = self
            .inner
            .backend
            .open_render(&endpoint, format)
            .map_err(|error| close_tap(error.into()))?;
        let stream = *pending.format();
        if !format.matches(&stream) {
            drop(pending);
            return Err(close_tap(
                AudioDeviceError::UnsupportedFormat(format!(
                    "the device opened {} Hz, {} channels instead of {} Hz, {}",
                    stream.sample_rate, stream.channels, format.sample_rate, format.channels
                ))
                .into(),
            ));
        }
        let source = MonitorSource::new(tap.ring, usize::from(channels), request);
        let counters = Arc::clone(&source.counters);
        let handle = pending
            .start(Box::new(source))
            .map_err(|error| close_tap(error.into()))?;
        info!(bus = request.bus.get(), channels, "monitor output opened");
        Ok(MonitorOutput {
            inner: Arc::clone(&self.inner),
            slot: tap.slot,
            endpoint,
            format: stream,
            handle: Some(handle),
            counters,
            tap: tap.counters,
        })
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::audio::EndpointSelector;

    use super::*;

    #[test]
    fn the_ring_holds_the_target_the_slack_and_three_blocks() {
        let request = MonitorOutputRequest::new(
            BusId::from_raw(1),
            EndpointSelector::Default(AudioFlow::Render),
        );
        // 960 + 2400 frames are seven blocks, plus three.
        assert_eq!(ring_blocks(&request), 10);
    }
}
