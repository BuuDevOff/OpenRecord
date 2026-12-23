//! Audio device ports (ADR-0019).
//!
//! These traits are the boundary between the real-time audio engine
//! (`openrecord-audio`) and the device backends
//! (`openrecord-audio-devices`). Adapters may not depend on each other
//! (ADR-0002), so everything they exchange is declared here, with std
//! types only.
//!
//! The flow of one capture stream:
//!
//! 1. The engine resolves an [`EndpointSelector`] to an endpoint and
//!    calls [`AudioDeviceBackend::open_loopback`] or
//!    [`AudioDeviceBackend::open_capture`]. The backend negotiates the
//!    shared-mode format and returns a [`PendingAudioStream`] that
//!    reports it, without starting the device.
//! 2. The engine sizes its lock-free buffers from that format and calls
//!    [`PendingAudioStream::start`] with an [`AudioInputSink`].
//! 3. The backend's device thread calls [`AudioInputSink::on_packet`] for
//!    every packet, in real time, and [`AudioInputSink::on_stream_end`]
//!    once when the stream ends.
//! 4. [`AudioStreamHandle::stop`] stops the device thread and hands the
//!    sink back, so it is dropped on the caller's thread and never on the
//!    real-time one.
//!
//! Device notifications (default device changes, hotplug, format
//! changes) arrive through [`AudioDeviceBackend::subscribe`].
//!
//! Playback goes the other way through [`AudioDeviceBackend::open_render`]
//! and the [`render`] module (ADR-0199).

use std::fmt;
use std::time::Duration;

use async_trait::async_trait;
use crossbeam_channel::Sender;
use thiserror::Error;

use crate::errors::ApplicationError;

pub mod applications;
pub mod endpoint_details;
pub mod network;
pub mod plugins;
pub mod render;
pub mod stream_request;

pub use applications::{
    application_device, application_endpoint, find_running, is_application_endpoint,
    RunningApplication,
};
pub use endpoint_details::{
    BufferSize, BufferSizeError, BufferSizeRange, EndpointDetails, PhysicalDeviceId,
};
pub use network::{is_network_endpoint, network_device, network_source};
pub use plugins::{is_plugin_endpoint, plugin_device, plugin_of_endpoint};
pub use render::{
    AudioOutputSource, AudioRenderHandle, AudioRenderMetrics, PendingAudioRender, RenderBuffer,
    RenderFormat,
};
pub use stream_request::StreamRequest;

/// Audio engine adapter port, kept from the first scaffold.
#[async_trait]
pub trait AudioPort: Send + Sync {
    /// Enumerate audio input and output devices.
    async fn enumerate_devices(&self) -> Result<Vec<String>, ApplicationError>;
}

// ---------------------------------------------------------------------------
// Endpoints
// ---------------------------------------------------------------------------

/// Opaque, backend-specific identifier of an audio endpoint.
///
/// On Windows it is the MMDevice endpoint id string, which survives
/// restarts and a USB unplug and replug, but changes when the driver is
/// reinstalled or updated. See [`DeviceRef`] for the fallback.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AudioEndpointId(pub String);

impl AudioEndpointId {
    /// Build an identifier.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The identifier as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for AudioEndpointId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Direction of an endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioFlow {
    /// A playback endpoint (speakers, headphones, HDMI). Captured in
    /// loopback mode only.
    Render,
    /// A recording endpoint (microphone, line-in).
    Capture,
}

/// Role of a default endpoint, mirroring the Windows console,
/// multimedia and communications roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceRole {
    /// Games, system sounds and most applications.
    Console,
    /// Music and video playback.
    Multimedia,
    /// Voice communication.
    Communications,
}

/// Availability of an endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EndpointState {
    /// Present and enabled.
    Active,
    /// Disabled by the user.
    Disabled,
    /// Known to the system but its adapter is not present.
    NotPresent,
    /// Present but nothing is plugged into its jack.
    Unplugged,
}

/// How a device stores one sample, before conversion to `f32`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SampleEncoding {
    /// 32-bit IEEE float.
    Float32,
    /// 16-bit signed integer.
    Int16,
    /// 24-bit signed integer packed in 3 bytes.
    Int24,
    /// 24 valid bits in a 32-bit signed integer container.
    Int24In32,
    /// 32-bit signed integer.
    Int32,
}

impl SampleEncoding {
    /// Bytes per sample.
    #[must_use]
    pub const fn bytes(self) -> usize {
        match self {
            Self::Int16 => 2,
            Self::Int24 => 3,
            Self::Float32 | Self::Int24In32 | Self::Int32 => 4,
        }
    }
}

/// Format of an endpoint as reported by the device, before any stream is
/// opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DeviceFormat {
    /// Frames per second.
    pub sample_rate: u32,
    /// Interleaved channels.
    pub channels: u16,
    /// Speaker positions as a `WAVEFORMATEXTENSIBLE` channel mask, or 0
    /// when the device does not say.
    pub channel_mask: u32,
    /// Sample storage.
    pub encoding: SampleEncoding,
}

/// One endpoint, as listed by [`AudioDeviceBackend::enumerate`].
///
/// Enumeration only reads endpoint properties: it never opens a stream,
/// so listing devices never touches a microphone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioEndpointInfo {
    /// Stable identifier.
    pub id: AudioEndpointId,
    /// User-visible friendly name.
    pub name: String,
    /// Direction.
    pub flow: AudioFlow,
    /// Availability.
    pub state: EndpointState,
    /// Whether this is the default endpoint of its flow for the console
    /// role.
    pub is_default_console: bool,
    /// Whether this is the default endpoint of its flow for the
    /// communications role.
    pub is_default_communications: bool,
    /// Format the audio engine uses for this endpoint, when the device
    /// reports one. A hint only: the format of an opened stream is
    /// [`StreamFormat`].
    pub device_format: Option<DeviceFormat>,
}

/// A remembered endpoint.
///
/// The id is tried first. When it no longer resolves (a driver update
/// changes it), a friendly-name match is accepted only if it is unique,
/// and the result is flagged so the user can confirm it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DeviceRef {
    /// Direction.
    pub flow: AudioFlow,
    /// Endpoint id at the time the reference was saved.
    pub id: AudioEndpointId,
    /// Friendly name at the time the reference was saved.
    pub name_hint: Option<String>,
}

/// Which endpoint a source wants.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EndpointSelector {
    /// The default endpoint of `flow` for the console role, followed when
    /// the user changes it.
    Default(AudioFlow),
    /// One specific endpoint.
    Device(DeviceRef),
}

/// An endpoint chosen for a selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedEndpoint {
    /// The endpoint.
    pub info: AudioEndpointInfo,
    /// Whether the id did not resolve and a unique friendly-name match
    /// was used instead. The user should be told.
    pub matched_by_name: bool,
}

/// Pick the endpoint `selector` designates among `endpoints`.
///
/// Only active endpoints qualify. A [`DeviceRef`] matches by id first,
/// then by a unique friendly name of the same flow.
pub fn resolve_endpoint(
    endpoints: &[AudioEndpointInfo],
    selector: &EndpointSelector,
) -> Result<ResolvedEndpoint, AudioDeviceError> {
    let active = |e: &&AudioEndpointInfo| e.state == EndpointState::Active;
    match selector {
        EndpointSelector::Default(flow) => endpoints
            .iter()
            .filter(active)
            .find(|e| e.flow == *flow && e.is_default_console)
            .map(|info| ResolvedEndpoint {
                info: info.clone(),
                matched_by_name: false,
            })
            .ok_or(AudioDeviceError::NoDefaultEndpoint(*flow)),
        EndpointSelector::Device(device) => {
            if let Some(info) = endpoints.iter().find(|e| e.id == device.id) {
                if info.flow != device.flow {
                    return Err(AudioDeviceError::WrongFlow {
                        expected: device.flow,
                        actual: info.flow,
                    });
                }
                if info.state != EndpointState::Active {
                    return Err(AudioDeviceError::NotActive(info.state));
                }
                return Ok(ResolvedEndpoint {
                    info: info.clone(),
                    matched_by_name: false,
                });
            }
            let Some(name) = device.name_hint.as_deref() else {
                return Err(AudioDeviceError::NotFound);
            };
            let mut matches = endpoints
                .iter()
                .filter(active)
                .filter(|e| e.flow == device.flow && e.name == name);
            match (matches.next(), matches.next()) {
                (Some(info), None) => Ok(ResolvedEndpoint {
                    info: info.clone(),
                    matched_by_name: true,
                }),
                (Some(_), Some(_)) => Err(AudioDeviceError::AmbiguousName),
                (None, _) => Err(AudioDeviceError::NotFound),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Streams
// ---------------------------------------------------------------------------

/// How a stream reads its endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StreamMode {
    /// Capture what a render endpoint plays (system audio).
    Loopback,
    /// Record a capture endpoint (microphone, line-in).
    Capture,
}

impl StreamMode {
    /// The endpoint flow this mode opens.
    #[must_use]
    pub const fn flow(self) -> AudioFlow {
        match self {
            Self::Loopback => AudioFlow::Render,
            Self::Capture => AudioFlow::Capture,
        }
    }
}

/// Format of an opened stream. The samples handed to the sink are always
/// interleaved `f32`; `encoding` says what the device delivered before
/// the backend converted it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StreamFormat {
    /// Frames per second.
    pub sample_rate: u32,
    /// Interleaved channels.
    pub channels: u16,
    /// Speaker positions (`WAVEFORMATEXTENSIBLE` mask), or 0 if unknown.
    pub channel_mask: u32,
    /// Device sample storage.
    pub encoding: SampleEncoding,
    /// Capacity of the shared endpoint buffer, in frames.
    pub buffer_frames: u32,
    /// Scheduling period of the audio engine for this endpoint.
    pub device_period: Duration,
}

/// Status flags of one captured packet.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct PacketFlags(u32);

impl PacketFlags {
    /// No flag.
    pub const NONE: Self = Self(0);
    /// The device lost data before this packet (a glitch).
    pub const DISCONTINUITY: Self = Self(1);
    /// The packet is silence; its samples are not provided.
    pub const SILENT: Self = Self(2);
    /// The capture time of this packet is not valid.
    pub const TIMESTAMP_ERROR: Self = Self(4);

    /// Raw bits.
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Flags from raw bits, dropping unknown ones.
    #[must_use]
    pub const fn from_bits_truncate(bits: u32) -> Self {
        Self(bits & 7)
    }

    /// Whether every flag of `other` is set.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Both sets of flags.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl std::ops::BitOr for PacketFlags {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        self.union(rhs)
    }
}

impl fmt::Debug for PacketFlags {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut set = f.debug_set();
        if self.contains(Self::DISCONTINUITY) {
            set.entry(&"DISCONTINUITY");
        }
        if self.contains(Self::SILENT) {
            set.entry(&"SILENT");
        }
        if self.contains(Self::TIMESTAMP_ERROR) {
            set.entry(&"TIMESTAMP_ERROR");
        }
        set.finish()
    }
}

/// One packet handed to an [`AudioInputSink`]. Borrowed: the sink must
/// copy what it keeps before returning.
#[derive(Debug, Clone, Copy)]
pub struct InputPacket<'a> {
    /// Interleaved samples, `frames * channels` of them. Empty when
    /// [`PacketFlags::SILENT`] is set: the packet then stands for
    /// `frames` frames of silence.
    pub samples: &'a [f32],
    /// Interleaved channels, as in the stream format.
    pub channels: u16,
    /// Frames in this packet.
    pub frames: u32,
    /// Device position of the first frame, in frames since the stream
    /// started. A jump means frames were lost.
    pub device_position: u64,
    /// Capture time of the first frame on the media clock (ADR-0007), in
    /// nanoseconds. Meaningless when [`PacketFlags::TIMESTAMP_ERROR`] is
    /// set.
    pub capture_time_ns: i64,
    /// Status flags.
    pub flags: PacketFlags,
}

/// Why a stream ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StreamEnd {
    /// [`AudioStreamHandle::stop`] was called.
    Stopped,
    /// The endpoint was unplugged, disabled or reconfigured.
    DeviceLost,
    /// The backend failed with this platform error code.
    Failed(i32),
}

/// Receiver of captured packets, called on the backend's device thread.
///
/// # Real-time contract
///
/// [`on_packet`](Self::on_packet) runs on a real-time thread. It must not
/// allocate or free memory, take a lock, log, perform I/O or make any
/// call that can block. It should copy the samples into storage that was
/// allocated in advance (a lock-free ring) and return. The backend never
/// drops the sink on the device thread: [`AudioStreamHandle::stop`]
/// returns it to the caller.
pub trait AudioInputSink: Send + fmt::Debug {
    /// One packet, in device order. Real time: see the trait docs.
    fn on_packet(&mut self, packet: InputPacket<'_>);

    /// Called once, on the device thread, when the stream ends for any
    /// reason. Same real-time rules as [`on_packet`](Self::on_packet).
    fn on_stream_end(&mut self, end: StreamEnd);
}

/// Counters of one device stream, maintained by the backend.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioStreamMetrics {
    /// Packets handed to the sink.
    pub packets: u64,
    /// Frames handed to the sink.
    pub frames: u64,
    /// Packets flagged [`PacketFlags::DISCONTINUITY`].
    pub discontinuities: u64,
    /// Packets flagged [`PacketFlags::SILENT`].
    pub silent_packets: u64,
    /// Packets flagged [`PacketFlags::TIMESTAMP_ERROR`].
    pub timestamp_errors: u64,
    /// Waits for the device event that timed out (expected while a
    /// loopback endpoint renders nothing).
    pub wait_timeouts: u64,
    /// Packets larger than the conversion buffer, delivered in pieces.
    pub split_packets: u64,
    /// Whether the device thread runs with real-time priority.
    pub realtime: bool,
}

/// A negotiated stream that has not started yet.
pub trait PendingAudioStream: Send + fmt::Debug {
    /// The format the stream will deliver.
    fn format(&self) -> &StreamFormat;

    /// Start the device and deliver packets to `sink`.
    fn start(
        self: Box<Self>,
        sink: Box<dyn AudioInputSink>,
    ) -> Result<Box<dyn AudioStreamHandle>, AudioDeviceError>;
}

/// A running device stream.
pub trait AudioStreamHandle: Send + fmt::Debug {
    /// The endpoint being read.
    fn endpoint(&self) -> &AudioEndpointId;

    /// The stream format.
    fn format(&self) -> &StreamFormat;

    /// Counter snapshot.
    fn metrics(&self) -> AudioStreamMetrics;

    /// Whether the device thread has ended on its own (device lost or
    /// failure). [`stop`](Self::stop) still has to be called.
    fn has_ended(&self) -> bool;

    /// Stop the device, join its thread and return the sink so the
    /// caller drops it. Returns `None` if the device thread panicked.
    fn stop(self: Box<Self>) -> Option<Box<dyn AudioInputSink>>;
}

// ---------------------------------------------------------------------------
// Notifications
// ---------------------------------------------------------------------------

/// A change reported by the device system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioDeviceEvent {
    /// The default endpoint of `flow` for `role` changed. `None` when
    /// there is no longer any.
    DefaultChanged {
        /// Direction.
        flow: AudioFlow,
        /// Role.
        role: DeviceRole,
        /// The new default endpoint.
        id: Option<AudioEndpointId>,
    },
    /// An endpoint was added.
    Added(AudioEndpointId),
    /// An endpoint was removed.
    Removed(AudioEndpointId),
    /// An endpoint changed state.
    StateChanged {
        /// The endpoint.
        id: AudioEndpointId,
        /// Its new state.
        state: EndpointState,
    },
    /// The audio engine format of an endpoint changed; open streams on it
    /// must be reopened.
    FormatChanged(AudioEndpointId),
}

/// A registration for device events. Dropping it unregisters.
pub trait AudioDeviceSubscription: Send + fmt::Debug {
    /// Whether events were lost because the channel was full since the
    /// last call. The subscriber should then rescan the endpoints.
    fn take_missed_events(&self) -> bool;
}

// ---------------------------------------------------------------------------
// Backend
// ---------------------------------------------------------------------------

/// A platform audio device backend.
pub trait AudioDeviceBackend: Send + Sync + fmt::Debug {
    /// Backend identifier used in logs and errors.
    fn backend_id(&self) -> &'static str;

    /// List render and capture endpoints. Reads properties only.
    fn enumerate(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError>;

    /// Pick the endpoint for `selector`.
    fn resolve(&self, selector: &EndpointSelector) -> Result<ResolvedEndpoint, AudioDeviceError> {
        resolve_endpoint(&self.enumerate()?, selector)
    }

    /// Negotiate a shared-mode loopback stream on the render endpoint
    /// `render`. Fails with [`AudioDeviceError::WrongFlow`] before
    /// touching the device if `render` is a capture endpoint.
    fn open_loopback(
        &self,
        render: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError>;

    /// Negotiate a shared-mode capture stream on the capture endpoint
    /// `capture`. Fails with [`AudioDeviceError::WrongFlow`] if it is a
    /// render endpoint.
    fn open_capture(
        &self,
        capture: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError>;

    /// Negotiate a `mode` stream on `endpoint` as `request` asks
    /// (ADR-0201): at the device period closest to the one asked that the
    /// device takes, or at its own when it cannot ask for one. The
    /// stream's `StreamFormat::device_period` is the period it got. The
    /// default ignores the request and opens the stream with
    /// [`open_loopback`](Self::open_loopback) or
    /// [`open_capture`](Self::open_capture).
    fn open_stream(
        &self,
        endpoint: &AudioEndpointId,
        mode: StreamMode,
        request: StreamRequest,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        let _ = request;
        match mode {
            StreamMode::Loopback => self.open_loopback(endpoint),
            StreamMode::Capture => self.open_capture(endpoint),
        }
    }

    /// The applications whose audio can be captured on their own, as
    /// capture sources (ADR-0201). Reads only: no stream is opened. The
    /// default, for backends that capture no application, fails with
    /// [`AudioDeviceError::Unsupported`].
    fn application_sources(
        &self,
    ) -> Result<Vec<crate::ports::capture::AudioCaptureSourceDescriptor>, AudioDeviceError> {
        Err(AudioDeviceError::Unsupported(format!(
            "the {} audio backend captures no application",
            self.backend_id()
        )))
    }

    /// The applications playing audio now, one per executable, with what
    /// [`open_application`](Self::open_application) opens for each
    /// (ADR-0323). Reads only: no stream is opened. The default, for
    /// backends that capture no application, fails with
    /// [`AudioDeviceError::Unsupported`].
    fn running_applications(&self) -> Result<Vec<RunningApplication>, AudioDeviceError> {
        Err(AudioDeviceError::Unsupported(format!(
            "the {} audio backend captures no application",
            self.backend_id()
        )))
    }

    /// Negotiate a stream of the audio of the application `source` (an
    /// id [`application_sources`](Self::application_sources) gave) and
    /// its child processes (ADR-0201). The default fails with
    /// [`AudioDeviceError::Unsupported`].
    fn open_application(
        &self,
        source: &crate::ports::capture::CaptureSourceId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        let _ = source;
        Err(AudioDeviceError::Unsupported(format!(
            "the {} audio backend captures no application",
            self.backend_id()
        )))
    }

    /// Negotiate a shared-mode playback stream on the render endpoint
    /// `render` that takes `format` (ADR-0199). Fails with
    /// [`AudioDeviceError::WrongFlow`] before touching the device if
    /// `render` is a capture endpoint, and with
    /// [`AudioDeviceError::UnsupportedFormat`] when the platform cannot
    /// convert `format` to the device's. The default, for backends that
    /// play nothing, fails with [`AudioDeviceError::Unsupported`].
    fn open_render(
        &self,
        render: &AudioEndpointId,
        format: RenderFormat,
    ) -> Result<Box<dyn PendingAudioRender>, AudioDeviceError> {
        let _ = (render, format);
        Err(AudioDeviceError::Unsupported(format!(
            "the {} audio backend plays nothing",
            self.backend_id()
        )))
    }

    /// Register for device events. Callbacks never block: when `events`
    /// is full an event is dropped and
    /// [`AudioDeviceSubscription::take_missed_events`] reports it.
    fn subscribe(
        &self,
        events: Sender<AudioDeviceEvent>,
    ) -> Result<Box<dyn AudioDeviceSubscription>, AudioDeviceError>;

    /// The buffer sizes endpoint `id` accepts and the physical device it
    /// belongs to (ADR-0113). Reads properties only, like
    /// [`enumerate`](Self::enumerate). The default knows neither and
    /// fails with [`AudioDeviceError::NotFound`] for an endpoint that is
    /// not listed.
    fn endpoint_details(&self, id: &AudioEndpointId) -> Result<EndpointDetails, AudioDeviceError> {
        if self.enumerate()?.iter().any(|e| &e.id == id) {
            Ok(EndpointDetails::default())
        } else {
            Err(AudioDeviceError::NotFound)
        }
    }
}

/// Errors raised by audio device backends.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AudioDeviceError {
    /// No backend exists for this platform.
    #[error("audio devices are not supported: {0}")]
    Unsupported(String),
    /// No endpoint matches.
    #[error("audio endpoint not found")]
    NotFound,
    /// There is no default endpoint for this flow.
    #[error("no default {0:?} audio endpoint")]
    NoDefaultEndpoint(AudioFlow),
    /// Several endpoints share the remembered friendly name.
    #[error("several audio endpoints share the remembered name")]
    AmbiguousName,
    /// The endpoint has the wrong direction for the request.
    #[error("audio endpoint flow mismatch: expected {expected:?}, found {actual:?}")]
    WrongFlow {
        /// Direction the request needs.
        expected: AudioFlow,
        /// Direction of the endpoint.
        actual: AudioFlow,
    },
    /// The endpoint exists but is not active.
    #[error("audio endpoint is not active ({0:?})")]
    NotActive(EndpointState),
    /// The device format cannot be handled.
    #[error("unsupported audio format: {0}")]
    UnsupportedFormat(String),
    /// The endpoint disappeared while it was being opened.
    #[error("audio device lost")]
    DeviceLost,
    /// Any other backend failure.
    #[error("audio backend {backend} failed: {message}")]
    Backend {
        /// Backend identifier.
        backend: &'static str,
        /// What failed.
        message: String,
    },
}

// ---------------------------------------------------------------------------
// Real-time threads
// ---------------------------------------------------------------------------

/// Scheduling class requested for a real-time audio thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RealtimeClass {
    /// Low-latency professional audio (MMCSS "Pro Audio" on Windows).
    ProAudio,
    /// General audio (MMCSS "Audio").
    Audio,
}

/// Keeps the current thread promoted; dropping it reverts the promotion.
/// It must be dropped on the thread that created it.
pub trait RealtimeGuard: fmt::Debug {}

/// Platform service that raises a thread's scheduling priority.
pub trait RealtimeThreads: Send + Sync + fmt::Debug {
    /// Promote the calling thread. `None` when the platform refuses or
    /// does not support it; the thread then runs at normal priority and
    /// the caller counts the fallback.
    fn promote_current_thread(&self, class: RealtimeClass) -> Option<Box<dyn RealtimeGuard>>;
}

/// [`RealtimeThreads`] that never promotes, for tests and platforms
/// without a scheduler service.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoRealtimeThreads;

impl RealtimeThreads for NoRealtimeThreads {
    fn promote_current_thread(&self, _class: RealtimeClass) -> Option<Box<dyn RealtimeGuard>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(id: &str, name: &str, flow: AudioFlow, default: bool) -> AudioEndpointInfo {
        AudioEndpointInfo {
            id: AudioEndpointId::new(id),
            name: name.into(),
            flow,
            state: EndpointState::Active,
            is_default_console: default,
            is_default_communications: false,
            device_format: None,
        }
    }

    fn device(flow: AudioFlow, id: &str, name: Option<&str>) -> EndpointSelector {
        EndpointSelector::Device(DeviceRef {
            flow,
            id: AudioEndpointId::new(id),
            name_hint: name.map(Into::into),
        })
    }

    #[test]
    fn default_selector_picks_the_console_default_of_its_flow() {
        let list = [
            endpoint("r1", "Speakers", AudioFlow::Render, false),
            endpoint("r2", "Headphones", AudioFlow::Render, true),
            endpoint("c1", "Mic", AudioFlow::Capture, true),
        ];
        let render = resolve_endpoint(&list, &EndpointSelector::Default(AudioFlow::Render));
        assert_eq!(render.unwrap().info.id.as_str(), "r2");
        let capture = resolve_endpoint(&list, &EndpointSelector::Default(AudioFlow::Capture));
        assert_eq!(capture.unwrap().info.id.as_str(), "c1");
        assert_eq!(
            resolve_endpoint(&list[..1], &EndpointSelector::Default(AudioFlow::Render)),
            Err(AudioDeviceError::NoDefaultEndpoint(AudioFlow::Render))
        );
    }

    #[test]
    fn device_selector_prefers_the_id_then_a_unique_name() {
        let mut list = vec![
            endpoint("new-id", "USB Headset", AudioFlow::Render, false),
            endpoint("c1", "USB Headset", AudioFlow::Capture, false),
        ];
        let by_id = resolve_endpoint(&list, &device(AudioFlow::Render, "new-id", None)).unwrap();
        assert!(!by_id.matched_by_name);

        let stale = device(AudioFlow::Render, "old-id", Some("USB Headset"));
        let by_name = resolve_endpoint(&list, &stale).unwrap();
        assert!(by_name.matched_by_name);
        assert_eq!(by_name.info.id.as_str(), "new-id");

        list.push(endpoint("twin", "USB Headset", AudioFlow::Render, false));
        assert_eq!(
            resolve_endpoint(&list, &stale),
            Err(AudioDeviceError::AmbiguousName)
        );
        assert_eq!(
            resolve_endpoint(&list, &device(AudioFlow::Render, "old-id", None)),
            Err(AudioDeviceError::NotFound)
        );
    }

    #[test]
    fn device_selector_rejects_wrong_flow_and_inactive_endpoints() {
        let mut list = vec![endpoint("c1", "Mic", AudioFlow::Capture, false)];
        assert_eq!(
            resolve_endpoint(&list, &device(AudioFlow::Render, "c1", None)),
            Err(AudioDeviceError::WrongFlow {
                expected: AudioFlow::Render,
                actual: AudioFlow::Capture
            })
        );
        list[0].state = EndpointState::Unplugged;
        assert_eq!(
            resolve_endpoint(&list, &device(AudioFlow::Capture, "c1", None)),
            Err(AudioDeviceError::NotActive(EndpointState::Unplugged))
        );
    }

    #[test]
    fn packet_flags_compose_and_truncate() {
        let flags = PacketFlags::SILENT | PacketFlags::DISCONTINUITY;
        assert!(flags.contains(PacketFlags::SILENT));
        assert!(!flags.contains(PacketFlags::TIMESTAMP_ERROR));
        assert_eq!(PacketFlags::from_bits_truncate(0xFF).bits(), 7);
        assert_eq!(format!("{:?}", PacketFlags::NONE), "{}");
        assert_eq!(StreamMode::Loopback.flow(), AudioFlow::Render);
        assert_eq!(SampleEncoding::Int24.bytes(), 3);
    }

    #[test]
    fn the_default_realtime_service_never_promotes() {
        assert!(NoRealtimeThreads
            .promote_current_thread(RealtimeClass::ProAudio)
            .is_none());
    }
}
