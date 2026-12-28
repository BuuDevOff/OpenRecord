//! The device thread of a capture stream, whatever it reads.
//!
//! As with WASAPI, each stream has its own thread and its own connection:
//! the thread opens the stream, reports its format, waits for the
//! engine's sink, then delivers packets until it is stopped or its device
//! goes away. A pending stream dropped before it starts ends the thread.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

use crossbeam_channel::{Receiver, Sender};
use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, AudioInputSink, AudioStreamHandle, AudioStreamMetrics,
    InputPacket, PacketFlags, PendingAudioStream, RealtimeClass, RealtimeThreads, StreamEnd,
    StreamFormat,
};
use openrecord_media_core::MediaClock;

use super::wake::Wake;
use super::BACKEND_ID;

/// A stream opened by its device thread.
pub(super) trait Capture {
    fn format(&self) -> StreamFormat;

    /// Start and deliver packets until stopped or lost. Runs in real
    /// time: nothing allocates, locks or logs once packets flow.
    fn run(&mut self, sink: &mut dyn AudioInputSink, context: &Context) -> StreamEnd;
}

/// Counters and flags shared between the device thread and the handle.
#[derive(Debug)]
pub(super) struct Shared {
    pub(super) stop: Wake,
    ended: AtomicBool,
    realtime: AtomicBool,
    packets: AtomicU64,
    frames: AtomicU64,
    discontinuities: AtomicU64,
    timestamp_errors: AtomicU64,
    wait_timeouts: AtomicU64,
    split_packets: AtomicU64,
}

impl Shared {
    fn new() -> std::io::Result<Self> {
        Ok(Self {
            stop: Wake::new()?,
            ended: AtomicBool::new(false),
            realtime: AtomicBool::new(false),
            packets: AtomicU64::new(0),
            frames: AtomicU64::new(0),
            discontinuities: AtomicU64::new(0),
            timestamp_errors: AtomicU64::new(0),
            wait_timeouts: AtomicU64::new(0),
            split_packets: AtomicU64::new(0),
        })
    }

    pub(super) fn count_timeout(&self) {
        self.wait_timeouts.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn count_split(&self) {
        self.split_packets.fetch_add(1, Ordering::Relaxed);
    }

    /// Hand `packet` to `sink` and count it.
    pub(super) fn deliver(&self, sink: &mut dyn AudioInputSink, packet: InputPacket<'_>) {
        sink.on_packet(packet);
        self.packets.fetch_add(1, Ordering::Relaxed);
        self.frames
            .fetch_add(u64::from(packet.frames), Ordering::Relaxed);
        if packet.flags.contains(PacketFlags::DISCONTINUITY) {
            self.discontinuities.fetch_add(1, Ordering::Relaxed);
        }
        if packet.flags.contains(PacketFlags::TIMESTAMP_ERROR) {
            self.timestamp_errors.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn metrics(&self) -> AudioStreamMetrics {
        let read = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        AudioStreamMetrics {
            packets: read(&self.packets),
            frames: read(&self.frames),
            discontinuities: read(&self.discontinuities),
            // The server sends silence as samples.
            silent_packets: 0,
            timestamp_errors: read(&self.timestamp_errors),
            wait_timeouts: read(&self.wait_timeouts),
            split_packets: read(&self.split_packets),
            realtime: self.realtime.load(Ordering::Relaxed),
        }
    }
}

/// What a device thread works with.
#[derive(Debug)]
pub(super) struct Context {
    pub(super) clock: Arc<dyn MediaClock>,
    realtime: Arc<dyn RealtimeThreads>,
    pub(super) shared: Arc<Shared>,
}

impl Context {
    /// The media time now, in nanoseconds.
    pub(super) fn now_ns(&self) -> i64 {
        self.clock.now().as_nanos().unwrap_or(0)
    }
}

pub(super) fn backend_error(message: String) -> AudioDeviceError {
    AudioDeviceError::Backend {
        backend: BACKEND_ID,
        message,
    }
}

type DeviceThread = JoinHandle<Option<Box<dyn AudioInputSink>>>;

/// A negotiated stream whose device thread waits for its sink.
#[derive(Debug)]
pub(super) struct Pending {
    endpoint: AudioEndpointId,
    format: StreamFormat,
    start: Option<Sender<Box<dyn AudioInputSink>>>,
    shared: Arc<Shared>,
    thread: Option<DeviceThread>,
}

/// Spawn the device thread `name`, which opens its stream with `open`,
/// and wait for the format. `endpoint` is what the stream is reported
/// under.
pub(super) fn spawn<C: Capture>(
    name: &str,
    endpoint: AudioEndpointId,
    clock: Arc<dyn MediaClock>,
    realtime: Arc<dyn RealtimeThreads>,
    open: impl FnOnce() -> Result<C, AudioDeviceError> + Send + 'static,
) -> Result<Pending, AudioDeviceError> {
    let shared = Arc::new(
        Shared::new().map_err(|error| backend_error(format!("create the stop event: {error}")))?,
    );
    let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
    let (start_tx, start_rx) = crossbeam_channel::bounded(1);
    let context = Context {
        clock,
        realtime,
        shared: Arc::clone(&shared),
    };
    let thread = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || device_thread(open, &context, &reply_tx, &start_rx))
        .map_err(|error| backend_error(format!("cannot spawn the device thread: {error}")))?;
    let format = match reply_rx.recv() {
        Ok(Ok(format)) => format,
        Ok(Err(error)) => {
            let _ = thread.join();
            return Err(error);
        }
        Err(_) => {
            let _ = thread.join();
            return Err(backend_error(
                "the device thread exited during set-up".into(),
            ));
        }
    };
    Ok(Pending {
        endpoint,
        format,
        start: Some(start_tx),
        shared,
        thread: Some(thread),
    })
}

fn device_thread<C: Capture>(
    open: impl FnOnce() -> Result<C, AudioDeviceError>,
    context: &Context,
    reply: &Sender<Result<StreamFormat, AudioDeviceError>>,
    start: &Receiver<Box<dyn AudioInputSink>>,
) -> Option<Box<dyn AudioInputSink>> {
    let mut stream = match open() {
        Ok(stream) => stream,
        Err(error) => {
            let _ = reply.send(Err(error));
            return None;
        }
    };
    if reply.send(Ok(stream.format())).is_err() {
        return None;
    }
    // Wait for the sink; a dropped pending stream ends the thread.
    let mut sink = start.recv().ok()?;
    let guard = context
        .realtime
        .promote_current_thread(RealtimeClass::ProAudio);
    context
        .shared
        .realtime
        .store(guard.is_some(), Ordering::Relaxed);
    let end = stream.run(sink.as_mut(), context);
    if end != StreamEnd::Stopped {
        context.shared.ended.store(true, Ordering::Release);
    }
    // The sink hears of the end while the thread is still promoted; only
    // then is anything released on this thread.
    sink.on_stream_end(end);
    drop(guard);
    drop(stream);
    Some(sink)
}

impl PendingAudioStream for Pending {
    fn format(&self) -> &StreamFormat {
        &self.format
    }

    fn start(
        mut self: Box<Self>,
        sink: Box<dyn AudioInputSink>,
    ) -> Result<Box<dyn AudioStreamHandle>, AudioDeviceError> {
        let start = self.start.take();
        if start.is_none_or(|start| start.send(sink).is_err()) {
            return Err(backend_error("the device thread is gone".into()));
        }
        Ok(Box::new(Handle {
            endpoint: self.endpoint.clone(),
            format: self.format,
            shared: Arc::clone(&self.shared),
            thread: self.thread.take(),
        }))
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        // Never started: closing the start channel makes the device
        // thread close its connection and exit.
        drop(self.start.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A running stream.
struct Handle {
    endpoint: AudioEndpointId,
    format: StreamFormat,
    shared: Arc<Shared>,
    thread: Option<DeviceThread>,
}

impl fmt::Debug for Handle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Handle")
            .field("format", &self.format)
            .finish_non_exhaustive()
    }
}

impl Handle {
    fn stop_thread(&mut self) -> Option<Box<dyn AudioInputSink>> {
        self.shared.stop.set();
        self.thread
            .take()
            .and_then(|thread| thread.join().ok().flatten())
    }
}

impl AudioStreamHandle for Handle {
    fn endpoint(&self) -> &AudioEndpointId {
        &self.endpoint
    }

    fn format(&self) -> &StreamFormat {
        &self.format
    }

    fn metrics(&self) -> AudioStreamMetrics {
        self.shared.metrics()
    }

    fn has_ended(&self) -> bool {
        self.shared.ended.load(Ordering::Acquire)
    }

    fn stop(mut self: Box<Self>) -> Option<Box<dyn AudioInputSink>> {
        self.stop_thread()
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // Dropped without `stop`: stop anyway; the sink is dropped here,
        // off the device thread.
        drop(self.stop_thread());
    }
}
