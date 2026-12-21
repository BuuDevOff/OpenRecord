//! An in-memory [`AudioDeviceBackend`] for tests.
//!
//! Endpoints, defaults and formats are set by the test, which also plays
//! the device thread: [`FakeStream::push`] hands a packet to the sink the
//! engine attached. Device events are delivered to subscribers exactly
//! like a platform backend would, so the engine's hotplug handling runs
//! unchanged.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crossbeam_channel::{Sender, TrySendError};
use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioDeviceEvent, AudioDeviceSubscription,
    AudioEndpointId, AudioEndpointInfo, AudioFlow, AudioInputSink, AudioStreamHandle,
    AudioStreamMetrics, DeviceFormat, DeviceRole, EndpointDetails, EndpointState, InputPacket,
    PendingAudioStream, SampleEncoding, StreamEnd, StreamFormat, StreamMode,
};

/// The default shared-mode format of fake endpoints: 48 kHz stereo float.
#[must_use]
pub fn default_format(sample_rate: u32, channels: u16) -> StreamFormat {
    StreamFormat {
        sample_rate,
        channels,
        channel_mask: 0,
        encoding: SampleEncoding::Float32,
        buffer_frames: sample_rate / 50,
        device_period: Duration::from_millis(10),
    }
}

#[derive(Debug)]
struct Endpoint {
    info: AudioEndpointInfo,
    format: StreamFormat,
    details: EndpointDetails,
}

#[derive(Debug, Default)]
struct State {
    endpoints: Vec<Endpoint>,
    subscribers: Vec<(Sender<AudioDeviceEvent>, Arc<AtomicBool>)>,
    streams: Vec<FakeStream>,
    fail_opens: u32,
}

/// The fake backend. Clones share their state.
#[derive(Debug, Clone, Default)]
pub struct FakeDeviceBackend {
    state: Arc<Mutex<State>>,
}

impl FakeDeviceBackend {
    /// A backend without endpoints.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Add an active endpoint with `format`. The first endpoint of a flow
    /// becomes its default. Emits [`AudioDeviceEvent::Added`].
    pub fn add_endpoint(&self, id: &str, name: &str, flow: AudioFlow, format: StreamFormat) {
        let mut state = self.lock();
        let first = !state.endpoints.iter().any(|e| e.info.flow == flow);
        state.endpoints.push(Endpoint {
            info: AudioEndpointInfo {
                id: AudioEndpointId::new(id),
                name: name.to_owned(),
                flow,
                state: EndpointState::Active,
                is_default_console: first,
                is_default_communications: first,
                device_format: Some(DeviceFormat {
                    sample_rate: format.sample_rate,
                    channels: format.channels,
                    channel_mask: format.channel_mask,
                    encoding: format.encoding,
                }),
            },
            format,
            details: EndpointDetails::default(),
        });
        Self::emit_locked(&state, &AudioDeviceEvent::Added(AudioEndpointId::new(id)));
    }

    /// Declare what endpoint `id` reports beyond its listing: the buffer
    /// sizes it accepts and its physical device (none by default).
    pub fn set_endpoint_details(&self, id: &str, details: &EndpointDetails) {
        let mut state = self.lock();
        for endpoint in &mut state.endpoints {
            if endpoint.info.id.as_str() == id {
                endpoint.details = details.clone();
            }
        }
    }

    /// Remove an endpoint: its running streams end with
    /// [`StreamEnd::DeviceLost`], then [`AudioDeviceEvent::Removed`] is
    /// emitted.
    pub fn remove_endpoint(&self, id: &str) {
        let mut state = self.lock();
        state.endpoints.retain(|e| e.info.id.as_str() != id);
        for stream in &state.streams {
            if stream.endpoint().as_str() == id {
                stream.end(StreamEnd::DeviceLost);
            }
        }
        Self::emit_locked(&state, &AudioDeviceEvent::Removed(AudioEndpointId::new(id)));
    }

    /// Make `id` the console default of its flow and emit
    /// [`AudioDeviceEvent::DefaultChanged`] for every role, as Windows
    /// does.
    pub fn set_default(&self, id: &str) {
        let mut state = self.lock();
        let Some(flow) = state
            .endpoints
            .iter()
            .find(|e| e.info.id.as_str() == id)
            .map(|e| e.info.flow)
        else {
            return;
        };
        for endpoint in &mut state.endpoints {
            if endpoint.info.flow == flow {
                let is = endpoint.info.id.as_str() == id;
                endpoint.info.is_default_console = is;
                endpoint.info.is_default_communications = is;
            }
        }
        for role in [
            DeviceRole::Console,
            DeviceRole::Multimedia,
            DeviceRole::Communications,
        ] {
            Self::emit_locked(
                &state,
                &AudioDeviceEvent::DefaultChanged {
                    flow,
                    role,
                    id: Some(AudioEndpointId::new(id)),
                },
            );
        }
    }

    /// Change the shared-mode format of `id`: its streams end as lost
    /// (as WASAPI invalidates them) and
    /// [`AudioDeviceEvent::FormatChanged`] is emitted.
    pub fn set_format(&self, id: &str, format: StreamFormat) {
        let mut state = self.lock();
        for endpoint in &mut state.endpoints {
            if endpoint.info.id.as_str() == id {
                endpoint.format = format;
            }
        }
        for stream in &state.streams {
            if stream.endpoint().as_str() == id {
                stream.end(StreamEnd::DeviceLost);
            }
        }
        Self::emit_locked(
            &state,
            &AudioDeviceEvent::FormatChanged(AudioEndpointId::new(id)),
        );
    }

    /// Make the next `count` opens fail.
    pub fn fail_next_opens(&self, count: u32) {
        self.lock().fail_opens = count;
    }

    /// Emit an arbitrary event.
    pub fn emit(&self, event: &AudioDeviceEvent) {
        Self::emit_locked(&self.lock(), event);
    }

    fn emit_locked(state: &State, event: &AudioDeviceEvent) {
        for (sender, missed) in &state.subscribers {
            if let Err(TrySendError::Full(_)) = sender.try_send(event.clone()) {
                missed.store(true, Ordering::Relaxed);
            }
        }
    }

    /// Every stream started so far, oldest first.
    #[must_use]
    pub fn streams(&self) -> Vec<FakeStream> {
        self.lock().streams.clone()
    }

    /// Streams started and not stopped.
    #[must_use]
    pub fn running_streams(&self) -> Vec<FakeStream> {
        self.lock()
            .streams
            .iter()
            .filter(|s| s.is_running())
            .cloned()
            .collect()
    }

    fn open(
        &self,
        id: &AudioEndpointId,
        mode: StreamMode,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        let mut state = self.lock();
        let endpoint = state
            .endpoints
            .iter()
            .find(|e| &e.info.id == id)
            .ok_or(AudioDeviceError::NotFound)?;
        if endpoint.info.flow != mode.flow() {
            return Err(AudioDeviceError::WrongFlow {
                expected: mode.flow(),
                actual: endpoint.info.flow,
            });
        }
        let format = endpoint.format;
        if state.fail_opens > 0 {
            state.fail_opens -= 1;
            return Err(AudioDeviceError::Backend {
                backend: "fake",
                message: "open failure requested by the test".into(),
            });
        }
        Ok(Box::new(FakePending {
            backend: self.clone(),
            endpoint: id.clone(),
            mode,
            format,
        }))
    }
}

impl AudioDeviceBackend for FakeDeviceBackend {
    fn backend_id(&self) -> &'static str {
        "fake"
    }

    fn enumerate(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        Ok(self
            .lock()
            .endpoints
            .iter()
            .map(|e| e.info.clone())
            .collect())
    }

    fn open_loopback(
        &self,
        render: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        self.open(render, StreamMode::Loopback)
    }

    fn open_capture(
        &self,
        capture: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        self.open(capture, StreamMode::Capture)
    }

    fn subscribe(
        &self,
        events: Sender<AudioDeviceEvent>,
    ) -> Result<Box<dyn AudioDeviceSubscription>, AudioDeviceError> {
        let missed = Arc::new(AtomicBool::new(false));
        self.lock().subscribers.push((events, Arc::clone(&missed)));
        Ok(Box::new(FakeSubscription { missed }))
    }

    fn endpoint_details(&self, id: &AudioEndpointId) -> Result<EndpointDetails, AudioDeviceError> {
        self.lock()
            .endpoints
            .iter()
            .find(|e| &e.info.id == id)
            .map(|e| e.details.clone())
            .ok_or(AudioDeviceError::NotFound)
    }
}

#[derive(Debug)]
struct FakeSubscription {
    missed: Arc<AtomicBool>,
}

impl AudioDeviceSubscription for FakeSubscription {
    fn take_missed_events(&self) -> bool {
        self.missed.swap(false, Ordering::Relaxed)
    }
}

#[derive(Debug)]
struct FakePending {
    backend: FakeDeviceBackend,
    endpoint: AudioEndpointId,
    mode: StreamMode,
    format: StreamFormat,
}

impl PendingAudioStream for FakePending {
    fn format(&self) -> &StreamFormat {
        &self.format
    }

    fn start(
        self: Box<Self>,
        sink: Box<dyn AudioInputSink>,
    ) -> Result<Box<dyn AudioStreamHandle>, AudioDeviceError> {
        let shared = Arc::new(StreamShared {
            endpoint: self.endpoint.clone(),
            mode: self.mode,
            format: self.format,
            sink: Mutex::new(Some(sink)),
            ended: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            packets: AtomicU64::new(0),
            frames: AtomicU64::new(0),
        });
        // Lock the sink once here, on the control side. Where std builds
        // its mutex on pthreads (macOS), the first lock allocates it, and
        // `push`, which plays the device thread, must not allocate.
        drop(shared.sink.lock().unwrap_or_else(PoisonError::into_inner));
        let stream = FakeStream { shared };
        self.backend.lock().streams.push(stream.clone());
        Ok(Box::new(FakeHandle { stream }))
    }
}

#[derive(Debug)]
struct StreamShared {
    endpoint: AudioEndpointId,
    mode: StreamMode,
    format: StreamFormat,
    sink: Mutex<Option<Box<dyn AudioInputSink>>>,
    ended: AtomicBool,
    stopped: AtomicBool,
    packets: AtomicU64,
    frames: AtomicU64,
}

/// The test's side of a started stream: it plays the device thread.
#[derive(Debug, Clone)]
pub struct FakeStream {
    shared: Arc<StreamShared>,
}

impl FakeStream {
    /// The endpoint read.
    #[must_use]
    pub fn endpoint(&self) -> &AudioEndpointId {
        &self.shared.endpoint
    }

    /// The stream mode.
    #[must_use]
    pub fn mode(&self) -> StreamMode {
        self.shared.mode
    }

    /// The stream format.
    #[must_use]
    pub fn format(&self) -> StreamFormat {
        self.shared.format
    }

    /// Whether `other` is a handle to the same stream.
    #[must_use]
    pub fn same_stream(&self, other: &FakeStream) -> bool {
        Arc::ptr_eq(&self.shared, &other.shared)
    }

    /// Whether the stream was started and neither ended nor stopped.
    #[must_use]
    pub fn is_running(&self) -> bool {
        !self.shared.ended.load(Ordering::Acquire) && !self.shared.stopped.load(Ordering::Acquire)
    }

    /// Whether the engine stopped the stream.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.shared.stopped.load(Ordering::Acquire)
    }

    /// Deliver `packet` to the sink, as the device thread would. Ignored
    /// once the stream ended or stopped. Does not allocate: the sink's
    /// mutex was first locked when the stream started.
    pub fn push(&self, packet: InputPacket<'_>) {
        if !self.is_running() {
            return;
        }
        let mut sink = self
            .shared
            .sink
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(sink) = sink.as_mut() {
            sink.on_packet(packet);
            self.shared.packets.fetch_add(1, Ordering::Relaxed);
            self.shared
                .frames
                .fetch_add(u64::from(packet.frames), Ordering::Relaxed);
        }
    }

    /// End the stream on its own, as a lost device would.
    pub fn end(&self, end: StreamEnd) {
        if self.shared.ended.swap(true, Ordering::AcqRel) {
            return;
        }
        let mut sink = self
            .shared
            .sink
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(sink) = sink.as_mut() {
            sink.on_stream_end(end);
        }
    }
}

#[derive(Debug)]
struct FakeHandle {
    stream: FakeStream,
}

impl AudioStreamHandle for FakeHandle {
    fn endpoint(&self) -> &AudioEndpointId {
        &self.stream.shared.endpoint
    }

    fn format(&self) -> &StreamFormat {
        &self.stream.shared.format
    }

    fn metrics(&self) -> AudioStreamMetrics {
        AudioStreamMetrics {
            packets: self.stream.shared.packets.load(Ordering::Relaxed),
            frames: self.stream.shared.frames.load(Ordering::Relaxed),
            ..AudioStreamMetrics::default()
        }
    }

    fn has_ended(&self) -> bool {
        self.stream.shared.ended.load(Ordering::Acquire)
    }

    fn stop(self: Box<Self>) -> Option<Box<dyn AudioInputSink>> {
        let shared = &self.stream.shared;
        shared.stopped.store(true, Ordering::Release);
        let mut sink = shared.sink.lock().unwrap_or_else(PoisonError::into_inner);
        if !shared.ended.swap(true, Ordering::AcqRel) {
            if let Some(sink) = sink.as_mut() {
                sink.on_stream_end(StreamEnd::Stopped);
            }
        }
        sink.take()
    }
}
