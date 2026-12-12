//! Open Record — capture adapters.
//!
//! This crate is the implementation side of the port declared in
//! [`openrecord_application::ports::capture`]. It will host:
//!
//! - Windows: WGC + DXGI output duplication, Media Foundation cameras.
//! - Linux: PipeWire + `xdg-desktop-portal` (Wayland), X11 fallback,
//!   V4L2 cameras.
//! - macOS: ScreenCaptureKit, AVFoundation cameras.
//!
//! Today only the [`NullVideoCapturePort`] and [`NullAudioCapturePort`]
//! fixtures compile. Each fixture is split in two halves that share
//! state: the *session* (control side, returned as a trait object by
//! the port) and the *pump* (device side), which tests drive to emit
//! frames and lifecycle signals deterministically, without timers.
//! See `docs/adr/0006-capture-abstraction.md`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use crossbeam_channel::{bounded, Sender, TrySendError};
use openrecord_application::ports::capture::{
    AudioCaptureConfig, AudioCaptureMetricsSnapshot, AudioCaptureOpenResult, AudioCapturePort,
    AudioCaptureSession, AudioCaptureSourceDescriptor, AudioSourceKind, CaptureError, CaptureEvent,
    CaptureSourceId, CapturedAudioFrame, CapturedVideoFrame, PermissionKind, PermissionState,
    VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCapturePort,
    VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ApplicationError;
use openrecord_media_core::{
    AudioFrame, ChannelLayout, ColorSpace, FrameRate, PixelFormat, SampleFormat, Timestamp,
    VideoFrame,
};
use tracing::info;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "windows")]
pub mod windows;

// ===========================================================================
// Shared building blocks
// ===========================================================================

/// Outcome of a fixture pump call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PumpOutcome {
    /// The frame was accepted into the bounded queue.
    Accepted,
    /// The queue was full; the new frame was dropped at the producer.
    DroppedFull,
    /// The session has not been started yet.
    NotRunning,
    /// The session has been stopped, or every receiver is gone.
    Stopped,
}

/// Start / stop flags shared by a fixture session and its pump.
#[derive(Debug, Default)]
struct Lifecycle {
    running: AtomicBool,
    stopped: AtomicBool,
}

impl Lifecycle {
    /// Return the outcome a pump call must report when the session is
    /// not producing, or `None` when frames may flow.
    fn gate(&self) -> Option<PumpOutcome> {
        if self.stopped.load(Ordering::Acquire) {
            Some(PumpOutcome::Stopped)
        } else if self.running.load(Ordering::Acquire) {
            None
        } else {
            Some(PumpOutcome::NotRunning)
        }
    }

    /// Mark the session running. `Ok(true)` on the first transition.
    fn start(&self) -> Result<bool, CaptureError> {
        if self.stopped.load(Ordering::Acquire) {
            return Err(CaptureError::SourceClosed);
        }
        Ok(!self.running.swap(true, Ordering::AcqRel))
    }

    /// Mark the session stopped. `true` on the first transition.
    fn stop(&self) -> bool {
        let first = !self.stopped.swap(true, Ordering::AcqRel);
        self.running.store(false, Ordering::Release);
        first
    }
}

/// Bounded producer implementing the ADR-0006 policy: when the queue is
/// full the *new* frame is dropped, and the number of drops is carried
/// forward to the next accepted frame.
#[derive(Debug)]
struct DropNewestProducer<T> {
    sender: Sender<T>,
    delivered: AtomicU64,
    dropped: AtomicU64,
    pending_drops: AtomicU32,
}

impl<T> DropNewestProducer<T> {
    fn new(sender: Sender<T>) -> Self {
        Self {
            sender,
            delivered: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            pending_drops: AtomicU32::new(0),
        }
    }

    /// Build a frame with the carried drop count and try to enqueue it.
    fn submit(&self, build: impl FnOnce(u32) -> T) -> PumpOutcome {
        let carried = self.pending_drops.swap(0, Ordering::AcqRel);
        match self.sender.try_send(build(carried)) {
            Ok(()) => {
                self.delivered.fetch_add(1, Ordering::Relaxed);
                PumpOutcome::Accepted
            }
            Err(TrySendError::Full(_)) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                self.pending_drops
                    .fetch_add(carried.saturating_add(1), Ordering::AcqRel);
                PumpOutcome::DroppedFull
            }
            Err(TrySendError::Disconnected(_)) => PumpOutcome::Stopped,
        }
    }

    fn delivered(&self) -> u64 {
        self.delivered.load(Ordering::Relaxed)
    }

    fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

fn require_queue_capacity(queue: &str, capacity: usize) -> Result<(), CaptureError> {
    if capacity == 0 {
        return Err(CaptureError::UnsupportedConfig(format!(
            "{queue} queue capacity must be at least 1"
        )));
    }
    Ok(())
}

/// `true` when `requested` is strictly faster than `max`.
fn exceeds_frame_rate(requested: FrameRate, max: FrameRate) -> bool {
    u64::from(requested.num) * u64::from(max.den) > u64::from(max.num) * u64::from(requested.den)
}

/// An NV12 frame that is black in limited range (Y = 16, Cb = Cr = 128).
fn black_nv12_limited(width: u32, height: u32) -> Arc<[u8]> {
    let luma = width as usize * height as usize;
    let mut buffer = vec![16u8; luma + luma / 2];
    buffer[luma..].fill(128);
    Arc::from(buffer.into_boxed_slice())
}

// ===========================================================================
// Null video capture
// ===========================================================================

#[derive(Debug)]
struct NullVideoShared {
    descriptor: VideoCaptureSourceDescriptor,
    frame_rate: FrameRate,
    lifecycle: Lifecycle,
    frames: DropNewestProducer<CapturedVideoFrame>,
    events: Sender<CaptureEvent>,
    signal_losses: AtomicU64,
}

impl NullVideoShared {
    /// Lifecycle events are best effort: if the orchestrator lets the
    /// bounded event queue fill up, further events are discarded.
    fn emit(&self, event: CaptureEvent) {
        let _ = self.events.try_send(event);
    }
}

/// Control side of the fixture video session. This is what
/// [`NullVideoCapturePort`] hands out as a `Box<dyn VideoCaptureSession>`.
#[derive(Debug)]
pub struct NullVideoCaptureSession {
    shared: Arc<NullVideoShared>,
}

impl VideoCaptureSession for NullVideoCaptureSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        if self.shared.lifecycle.start()? {
            self.shared.emit(CaptureEvent::Started);
            info!(source = %self.shared.descriptor.id, "null video capture started");
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        if self.shared.lifecycle.stop() {
            self.shared.emit(CaptureEvent::Stopped);
            info!(source = %self.shared.descriptor.id, "null video capture stopped");
        }
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.shared.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot {
            frames_delivered: self.shared.frames.delivered(),
            frames_dropped: self.shared.frames.dropped(),
            signal_losses: self.shared.signal_losses.load(Ordering::Relaxed),
        }
    }
}

/// Device side of the fixture video session: emits synthetic frames and
/// lifecycle signals on demand.
#[derive(Debug, Clone)]
pub struct NullVideoPump {
    shared: Arc<NullVideoShared>,
}

impl NullVideoPump {
    /// Emit one limited-range black NV12 frame. `frame_index` is turned
    /// into a presentation timestamp using the session's rational frame
    /// rate (time base = `num`, one frame = `den` ticks).
    pub fn pump_frame(&self, frame_index: i64) -> PumpOutcome {
        if let Some(outcome) = self.shared.lifecycle.gate() {
            return outcome;
        }
        let (width, height) = self
            .shared
            .descriptor
            .native_resolution
            .unwrap_or((1920, 1080));
        let rate = self.shared.frame_rate;
        let pts = Timestamp::new(frame_index * i64::from(rate.den), rate.num);
        let source = self.shared.descriptor.id.clone();
        self.shared
            .frames
            .submit(|dropped_since_last| CapturedVideoFrame {
                frame: VideoFrame::Cpu {
                    format: PixelFormat::Nv12,
                    width,
                    height,
                    stride: width,
                    data: black_nv12_limited(width, height),
                    color_space: ColorSpace::BT709_SDR,
                    pts,
                },
                source,
                capture_pts: pts,
                dropped_since_last,
            })
    }

    /// Emit [`CaptureEvent::SignalLost`], as a capture card does when
    /// its HDMI input disappears.
    pub fn simulate_signal_loss(&self) {
        self.shared.signal_losses.fetch_add(1, Ordering::Relaxed);
        self.shared.emit(CaptureEvent::SignalLost);
    }

    /// Emit [`CaptureEvent::SignalRestored`].
    pub fn simulate_signal_restore(&self) {
        self.shared.emit(CaptureEvent::SignalRestored);
    }

    /// Emit [`CaptureEvent::DeviceLost`]. The session stays in place;
    /// the orchestration layer is expected to stop it and reopen.
    pub fn simulate_device_lost(&self) {
        self.shared.emit(CaptureEvent::DeviceLost);
    }
}

/// Fixture [`VideoCapturePort`] exposing one synthetic 1080p60 source.
#[derive(Debug, Default)]
pub struct NullVideoCapturePort;

impl NullVideoCapturePort {
    /// Identifier of the fixture source.
    pub const SOURCE_ID: &'static str = "fixture.null.video";

    /// Return the single fixture [`VideoCaptureSourceDescriptor`].
    #[must_use]
    pub fn descriptor() -> VideoCaptureSourceDescriptor {
        VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new(Self::SOURCE_ID),
            kind: VideoSourceKind::SyntheticTest,
            display_name: "Null synthetic video source".into(),
            native_resolution: Some((1920, 1080)),
            max_frame_rate: Some(FrameRate::FPS_60),
            supports_hdr: false,
            has_audio: false,
        }
    }

    /// Open the fixture and also return the pump that drives it.
    ///
    /// [`VideoCapturePort::open`] calls this and discards the pump.
    pub fn open_with_pump(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: &VideoCaptureConfig,
    ) -> Result<(VideoCaptureOpenResult, NullVideoPump), CaptureError> {
        if source.id.as_str() != Self::SOURCE_ID {
            return Err(CaptureError::UnsupportedConfig(format!(
                "unknown video source {}",
                source.id
            )));
        }
        require_queue_capacity("frame", config.frame_queue_capacity)?;
        require_queue_capacity("event", config.event_queue_capacity)?;
        if config.frame_rate.num == 0 || config.frame_rate.den == 0 {
            return Err(CaptureError::UnsupportedConfig(
                "frame rate must be a positive rational".into(),
            ));
        }
        if let Some(max) = source.max_frame_rate {
            if exceeds_frame_rate(config.frame_rate, max) {
                return Err(CaptureError::UnsupportedConfig(format!(
                    "requested {}/{} fps exceeds source maximum {}/{} fps",
                    config.frame_rate.num, config.frame_rate.den, max.num, max.den
                )));
            }
        }

        let (frame_tx, frame_rx) = bounded(config.frame_queue_capacity);
        let (event_tx, event_rx) = bounded(config.event_queue_capacity);
        let shared = Arc::new(NullVideoShared {
            descriptor: source.clone(),
            frame_rate: config.frame_rate,
            lifecycle: Lifecycle::default(),
            frames: DropNewestProducer::new(frame_tx),
            events: event_tx,
            signal_losses: AtomicU64::new(0),
        });
        let pump = NullVideoPump {
            shared: Arc::clone(&shared),
        };
        let opened = VideoCaptureOpenResult {
            session: Box::new(NullVideoCaptureSession { shared }),
            frames: frame_rx,
            events: event_rx,
        };
        Ok((opened, pump))
    }
}

#[async_trait]
impl VideoCapturePort for NullVideoCapturePort {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![Self::descriptor()])
    }

    async fn permission_state(
        &self,
        _kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        Ok(PermissionState::Granted)
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.open_with_pump(source, &config)
            .map(|(opened, _pump)| opened)
    }
}

// ===========================================================================
// Null audio capture
// ===========================================================================

#[derive(Debug)]
struct NullAudioShared {
    descriptor: AudioCaptureSourceDescriptor,
    sample_rate: u32,
    layout: ChannelLayout,
    lifecycle: Lifecycle,
    frames: DropNewestProducer<CapturedAudioFrame>,
    events: Sender<CaptureEvent>,
}

impl NullAudioShared {
    fn emit(&self, event: CaptureEvent) {
        let _ = self.events.try_send(event);
    }
}

/// Control side of the fixture audio session.
#[derive(Debug)]
pub struct NullAudioCaptureSession {
    shared: Arc<NullAudioShared>,
}

impl AudioCaptureSession for NullAudioCaptureSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        if self.shared.lifecycle.start()? {
            self.shared.emit(CaptureEvent::Started);
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        if self.shared.lifecycle.stop() {
            self.shared.emit(CaptureEvent::Stopped);
        }
        Ok(())
    }

    fn descriptor(&self) -> &AudioCaptureSourceDescriptor {
        &self.shared.descriptor
    }

    fn metrics(&self) -> AudioCaptureMetricsSnapshot {
        AudioCaptureMetricsSnapshot {
            frames_delivered: self.shared.frames.delivered(),
            frames_dropped: self.shared.frames.dropped(),
            // A synthetic source never under-runs or drifts.
            glitches: 0,
        }
    }
}

/// Device side of the fixture audio session.
#[derive(Debug, Clone)]
pub struct NullAudioPump {
    shared: Arc<NullAudioShared>,
}

impl NullAudioPump {
    /// Emit one frame of digital silence (interleaved `f32` zeros).
    /// `first_sample` is the index of the frame's first sample, so the
    /// timestamp is expressed in the session's sample-rate time base.
    pub fn pump_frame(&self, first_sample: i64, samples_per_channel: u32) -> PumpOutcome {
        if let Some(outcome) = self.shared.lifecycle.gate() {
            return outcome;
        }
        let layout = self.shared.layout;
        let sample_rate = self.shared.sample_rate;
        let bytes = samples_per_channel as usize
            * usize::from(layout.channel_count())
            * std::mem::size_of::<f32>();
        let pts = Timestamp::new(first_sample, sample_rate);
        let source = self.shared.descriptor.id.clone();
        self.shared
            .frames
            .submit(|dropped_since_last| CapturedAudioFrame {
                frame: AudioFrame {
                    format: SampleFormat::F32Interleaved,
                    layout,
                    sample_rate,
                    samples_per_channel,
                    data: Arc::from(vec![0u8; bytes].into_boxed_slice()),
                    pts,
                },
                source,
                capture_pts: pts,
                dropped_since_last,
            })
    }
}

/// Fixture [`AudioCapturePort`] exposing one synthetic stereo microphone.
#[derive(Debug, Default)]
pub struct NullAudioCapturePort;

impl NullAudioCapturePort {
    /// Identifier of the fixture source.
    pub const SOURCE_ID: &'static str = "fixture.null.audio";

    /// Return the single fixture [`AudioCaptureSourceDescriptor`].
    #[must_use]
    pub fn descriptor() -> AudioCaptureSourceDescriptor {
        AudioCaptureSourceDescriptor {
            id: CaptureSourceId::new(Self::SOURCE_ID),
            kind: AudioSourceKind::Microphone,
            display_name: "Null synthetic microphone".into(),
            default_sample_rate: 48_000,
            max_channels: 2,
            supports_loopback: false,
        }
    }

    /// Open the fixture and also return the pump that drives it.
    pub fn open_with_pump(
        &self,
        source: &AudioCaptureSourceDescriptor,
        config: &AudioCaptureConfig,
    ) -> Result<(AudioCaptureOpenResult, NullAudioPump), CaptureError> {
        if source.id.as_str() != Self::SOURCE_ID {
            return Err(CaptureError::UnsupportedConfig(format!(
                "unknown audio source {}",
                source.id
            )));
        }
        require_queue_capacity("frame", config.frame_queue_capacity)?;
        require_queue_capacity("event", config.event_queue_capacity)?;
        if config.sample_rate == 0 {
            return Err(CaptureError::UnsupportedConfig(
                "sample rate must be positive".into(),
            ));
        }
        if config.channels > source.max_channels {
            return Err(CaptureError::UnsupportedConfig(format!(
                "{} channels requested, source delivers at most {}",
                config.channels, source.max_channels
            )));
        }
        let layout = ChannelLayout::from_channel_count(config.channels).ok_or_else(|| {
            CaptureError::UnsupportedConfig(format!(
                "no standard layout for {} channels",
                config.channels
            ))
        })?;

        let (frame_tx, frame_rx) = bounded(config.frame_queue_capacity);
        let (event_tx, event_rx) = bounded(config.event_queue_capacity);
        let shared = Arc::new(NullAudioShared {
            descriptor: source.clone(),
            sample_rate: config.sample_rate,
            layout,
            lifecycle: Lifecycle::default(),
            frames: DropNewestProducer::new(frame_tx),
            events: event_tx,
        });
        let pump = NullAudioPump {
            shared: Arc::clone(&shared),
        };
        let opened = AudioCaptureOpenResult {
            session: Box::new(NullAudioCaptureSession { shared }),
            frames: frame_rx,
            events: event_rx,
        };
        Ok((opened, pump))
    }
}

#[async_trait]
impl AudioCapturePort for NullAudioCapturePort {
    async fn enumerate(&self) -> Result<Vec<AudioCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![Self::descriptor()])
    }

    async fn permission_state(
        &self,
        _kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        Ok(PermissionState::Granted)
    }

    async fn open(
        &self,
        source: &AudioCaptureSourceDescriptor,
        config: AudioCaptureConfig,
    ) -> Result<AudioCaptureOpenResult, CaptureError> {
        self.open_with_pump(source, &config)
            .map(|(opened, _pump)| opened)
    }
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use futures::executor::block_on;
    use openrecord_application::ports::capture::VideoFrameReceiverExt;

    use super::*;

    fn open_video(config: &VideoCaptureConfig) -> (VideoCaptureOpenResult, NullVideoPump) {
        NullVideoCapturePort
            .open_with_pump(&NullVideoCapturePort::descriptor(), config)
            .expect("fixture source must open")
    }

    #[test]
    fn video_port_enumerates_single_synthetic_source() {
        let sources = block_on(NullVideoCapturePort.enumerate()).unwrap();
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].kind, VideoSourceKind::SyntheticTest);
        assert_eq!(sources[0].id.as_str(), NullVideoCapturePort::SOURCE_ID);
    }

    #[test]
    fn video_session_opened_through_the_trait_object_starts_and_stops() {
        let port: &dyn VideoCapturePort = &NullVideoCapturePort;
        let mut opened = block_on(port.open(
            &NullVideoCapturePort::descriptor(),
            VideoCaptureConfig::default(),
        ))
        .unwrap();
        opened.session.start().unwrap();
        opened.session.stop().unwrap();
        assert_eq!(opened.events.try_recv().unwrap(), CaptureEvent::Started);
        assert_eq!(opened.events.try_recv().unwrap(), CaptureEvent::Stopped);
    }

    #[test]
    fn video_frames_carry_rational_timestamps_and_limited_range_black() {
        let (mut opened, pump) = open_video(&VideoCaptureConfig::default());
        opened.session.start().unwrap();
        assert_eq!(pump.pump_frame(0), PumpOutcome::Accepted);
        assert_eq!(pump.pump_frame(1), PumpOutcome::Accepted);

        let first = opened.frames.try_recv().unwrap();
        let second = opened.frames.try_recv().unwrap();
        assert_eq!(first.capture_pts, Timestamp::new(0, 60));
        assert_eq!(second.capture_pts, Timestamp::new(1, 60));
        assert_eq!(first.dropped_since_last, 0);
        match first.frame {
            VideoFrame::Cpu { data, .. } => {
                let luma = 1920 * 1080;
                assert_eq!(data.len(), luma + luma / 2);
                assert_eq!(data[0], 16);
                assert_eq!(data[luma], 128);
            }
            VideoFrame::Gpu { .. } => panic!("fixture produces CPU frames"),
        }
        let metrics = opened.session.metrics();
        assert_eq!(metrics.frames_delivered, 2);
        assert_eq!(metrics.frames_dropped, 0);
    }

    #[test]
    fn film_rate_timestamps_use_the_rational_denominator() {
        let config = VideoCaptureConfig {
            frame_rate: FrameRate::FILM,
            ..VideoCaptureConfig::default()
        };
        let (mut opened, pump) = open_video(&config);
        opened.session.start().unwrap();
        pump.pump_frame(3);
        let frame = opened.frames.try_recv().unwrap();
        assert_eq!(frame.capture_pts, Timestamp::new(3 * 1_001, 24_000));
    }

    #[test]
    fn pump_respects_the_session_lifecycle() {
        let (mut opened, pump) = open_video(&VideoCaptureConfig::default());
        assert_eq!(pump.pump_frame(0), PumpOutcome::NotRunning);
        opened.session.start().unwrap();
        assert_eq!(pump.pump_frame(0), PumpOutcome::Accepted);
        opened.session.stop().unwrap();
        assert_eq!(pump.pump_frame(1), PumpOutcome::Stopped);
        assert!(matches!(
            opened.session.start(),
            Err(CaptureError::SourceClosed)
        ));
        // Stop is idempotent and emits a single Stopped event.
        opened.session.stop().unwrap();
        let events: Vec<_> = opened.events.try_iter().collect();
        assert_eq!(events, vec![CaptureEvent::Started, CaptureEvent::Stopped]);
    }

    #[test]
    fn full_queue_drops_newest_and_carries_the_count_forward() {
        let config = VideoCaptureConfig {
            frame_queue_capacity: 2,
            ..VideoCaptureConfig::default()
        };
        let (mut opened, pump) = open_video(&config);
        opened.session.start().unwrap();

        assert_eq!(pump.pump_frame(0), PumpOutcome::Accepted);
        assert_eq!(pump.pump_frame(1), PumpOutcome::Accepted);
        assert_eq!(pump.pump_frame(2), PumpOutcome::DroppedFull);
        assert_eq!(pump.pump_frame(3), PumpOutcome::DroppedFull);

        // Drop-newest: the queued frames are the oldest ones.
        assert_eq!(opened.frames.try_recv().unwrap().capture_pts.ticks, 0);
        assert_eq!(opened.frames.try_recv().unwrap().capture_pts.ticks, 1);

        assert_eq!(pump.pump_frame(4), PumpOutcome::Accepted);
        let next = opened.frames.try_recv().unwrap();
        assert_eq!(next.capture_pts.ticks, 4);
        assert_eq!(next.dropped_since_last, 2);
        assert_eq!(opened.session.metrics().frames_dropped, 2);
    }

    #[test]
    fn drain_to_latest_returns_the_newest_frame_and_empties_the_queue() {
        let (mut opened, pump) = open_video(&VideoCaptureConfig::default());
        opened.session.start().unwrap();
        pump.pump_frame(10);
        pump.pump_frame(11);
        pump.pump_frame(12);

        let latest = opened.frames.drain_to_latest().unwrap();
        assert_eq!(latest.capture_pts, Timestamp::new(12, 60));
        assert!(opened.frames.try_recv().is_err());
        assert!(opened.frames.drain_to_latest().is_none());
    }

    #[test]
    fn signal_and_device_events_arrive_in_order() {
        let (mut opened, pump) = open_video(&VideoCaptureConfig::default());
        opened.session.start().unwrap();
        pump.simulate_signal_loss();
        pump.simulate_signal_restore();
        pump.simulate_device_lost();

        let events: Vec<_> = opened.events.try_iter().collect();
        assert_eq!(
            events,
            vec![
                CaptureEvent::Started,
                CaptureEvent::SignalLost,
                CaptureEvent::SignalRestored,
                CaptureEvent::DeviceLost,
            ]
        );
        assert_eq!(opened.session.metrics().signal_losses, 1);
    }

    #[test]
    fn video_open_rejects_unknown_source_and_invalid_configs() {
        let port = NullVideoCapturePort;
        let mut unknown = NullVideoCapturePort::descriptor();
        unknown.id = CaptureSourceId::new("display.nonexistent");
        assert!(matches!(
            port.open_with_pump(&unknown, &VideoCaptureConfig::default()),
            Err(CaptureError::UnsupportedConfig(_))
        ));

        let too_fast = VideoCaptureConfig {
            frame_rate: FrameRate { num: 120, den: 1 },
            ..VideoCaptureConfig::default()
        };
        assert!(matches!(
            port.open_with_pump(&NullVideoCapturePort::descriptor(), &too_fast),
            Err(CaptureError::UnsupportedConfig(_))
        ));

        let no_queue = VideoCaptureConfig {
            frame_queue_capacity: 0,
            ..VideoCaptureConfig::default()
        };
        assert!(matches!(
            port.open_with_pump(&NullVideoCapturePort::descriptor(), &no_queue),
            Err(CaptureError::UnsupportedConfig(_))
        ));
    }

    #[test]
    fn audio_pump_emits_silence_in_the_sample_rate_time_base() {
        let sources = block_on(NullAudioCapturePort.enumerate()).unwrap();
        assert_eq!(sources.len(), 1);
        let (mut opened, pump) = NullAudioCapturePort
            .open_with_pump(&sources[0], &AudioCaptureConfig::default())
            .unwrap();
        opened.session.start().unwrap();
        assert_eq!(pump.pump_frame(0, 1024), PumpOutcome::Accepted);
        assert_eq!(pump.pump_frame(1024, 1024), PumpOutcome::Accepted);

        let first = opened.frames.try_recv().unwrap();
        let second = opened.frames.try_recv().unwrap();
        assert_eq!(first.frame.layout, ChannelLayout::Stereo);
        assert_eq!(first.frame.data.len(), 1024 * 2 * 4);
        assert!(first.frame.data.iter().all(|&byte| byte == 0));
        assert_eq!(second.capture_pts, Timestamp::new(1024, 48_000));
        assert_eq!(opened.session.metrics().frames_delivered, 2);
    }

    #[test]
    fn audio_open_rejects_channel_counts_the_source_cannot_deliver() {
        let port = NullAudioCapturePort;
        let surround = AudioCaptureConfig {
            channels: 6,
            ..AudioCaptureConfig::default()
        };
        assert!(matches!(
            port.open_with_pump(&NullAudioCapturePort::descriptor(), &surround),
            Err(CaptureError::UnsupportedConfig(_))
        ));
    }
}
