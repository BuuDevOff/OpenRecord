//! Playback streams, for monitoring.
//!
//! The stream takes the engine's format as it is (32-bit floats) and the
//! server converts it to the device's. Its buffer holds 20 ms, filled
//! with silence before it starts; then the server asks for frames as it
//! plays them, and the engine's source fills them in real time. A frame
//! the source does not fill is silent and counted as an underrun.
//!
//! When the server says it ran out of sound, which happens on a busy
//! computer, that is counted as an underrun too and the buffer grows by
//! 10 ms, up to 60 ms: a little more delay rather than a sound that
//! breaks again.
//!
//! Like a record stream it has its own thread and connection, plays at
//! 100 % whatever a volume control remembered, without touching the
//! volume of the device, and ends with its device.

use std::fmt;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use openrecord_application::ports::audio::endpoint_details::frames_to_duration;
use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, AudioFlow, AudioOutputSource, AudioRenderHandle,
    AudioRenderMetrics, PendingAudioRender, RealtimeClass, RealtimeThreads, RenderBuffer,
    RenderFormat, SampleEncoding, StreamEnd, StreamFormat,
};
use pulseaudio::protocol::sample_spec::{MAX_CHANNELS, MAX_RATE};
use pulseaudio::protocol::stream::{BufferAttr, StreamFlags};
use pulseaudio::protocol::{
    ChannelVolume, Command, CommandTag, CorkStreamParams, CreatePlaybackStreamReply,
    PlaybackStreamParams, SetPlaybackStreamBufferAttrParams, TagStructReader, DESCRIPTOR_SIZE,
};
use rustix::event::{PollFd, PollFlags};

use super::connection::{stream_end, stream_properties, Connection, Device};
use super::devices;
use super::layout::{float_spec, for_playback};
use super::thread::backend_error;
use super::wake::Wake;
use super::wire::{self, first_integer, Message};
use crate::format::{default_channel_mask, write_f32_le};

/// Periods of 10 ms the buffer holds: what waits in it is delay.
const BUFFER_PERIODS: u32 = 2;

/// Periods it may grow to when the server runs out of sound.
const MAX_BUFFER_PERIODS: u32 = 6;

/// Longest wait for a request; a timeout is counted.
const WAIT_TIMEOUT: Duration = Duration::from_millis(200);

/// Counters and flags shared between the device thread and the handle.
#[derive(Debug)]
struct Shared {
    stop: Wake,
    ended: AtomicBool,
    realtime: AtomicBool,
    requests: AtomicU64,
    frames: AtomicU64,
    underruns: AtomicU64,
    underrun_frames: AtomicU64,
    wait_timeouts: AtomicU64,
}

impl Shared {
    fn new() -> io::Result<Self> {
        Ok(Self {
            stop: Wake::new()?,
            ended: AtomicBool::new(false),
            realtime: AtomicBool::new(false),
            requests: AtomicU64::new(0),
            frames: AtomicU64::new(0),
            underruns: AtomicU64::new(0),
            underrun_frames: AtomicU64::new(0),
            wait_timeouts: AtomicU64::new(0),
        })
    }

    fn metrics(&self) -> AudioRenderMetrics {
        let read = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        AudioRenderMetrics {
            requests: read(&self.requests),
            frames: read(&self.frames),
            underruns: read(&self.underruns),
            underrun_frames: read(&self.underrun_frames),
            wait_timeouts: read(&self.wait_timeouts),
            realtime: self.realtime.load(Ordering::Relaxed),
        }
    }
}

type DeviceThread = JoinHandle<Option<Box<dyn AudioOutputSource>>>;

/// A negotiated render stream whose device thread waits for its source.
#[derive(Debug)]
pub(super) struct PendingRender {
    endpoint: AudioEndpointId,
    format: StreamFormat,
    start: Option<Sender<Box<dyn AudioOutputSource>>>,
    shared: Arc<Shared>,
    thread: Option<DeviceThread>,
}

/// Spawn the device thread of a render stream and wait for its format.
pub(super) fn open(
    endpoint: AudioEndpointId,
    format: RenderFormat,
    realtime: Arc<dyn RealtimeThreads>,
) -> Result<PendingRender, AudioDeviceError> {
    devices::name_of(&endpoint, AudioFlow::Render)?;
    let shared = Arc::new(
        Shared::new().map_err(|error| backend_error(format!("create the stop event: {error}")))?,
    );
    let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
    let (start_tx, start_rx) = crossbeam_channel::bounded(1);
    let thread_shared = Arc::clone(&shared);
    let thread_endpoint = endpoint.clone();
    let thread = std::thread::Builder::new()
        .name("or-pulse-play".into())
        .spawn(move || {
            device_thread(
                &thread_endpoint,
                format,
                realtime.as_ref(),
                &thread_shared,
                &reply_tx,
                &start_rx,
            )
        })
        .map_err(|error| backend_error(format!("cannot spawn the render thread: {error}")))?;
    let format = match reply_rx.recv() {
        Ok(Ok(format)) => format,
        Ok(Err(error)) => {
            let _ = thread.join();
            return Err(error);
        }
        Err(_) => {
            let _ = thread.join();
            return Err(backend_error(
                "the render thread exited during set-up".into(),
            ));
        }
    };
    Ok(PendingRender {
        endpoint,
        format,
        start: Some(start_tx),
        shared,
        thread: Some(thread),
    })
}

impl PendingAudioRender for PendingRender {
    fn format(&self) -> &StreamFormat {
        &self.format
    }

    fn start(
        mut self: Box<Self>,
        source: Box<dyn AudioOutputSource>,
    ) -> Result<Box<dyn AudioRenderHandle>, AudioDeviceError> {
        let start = self.start.take();
        if start.is_none_or(|start| start.send(source).is_err()) {
            return Err(backend_error("the render thread is gone".into()));
        }
        Ok(Box::new(RenderHandle {
            endpoint: self.endpoint.clone(),
            format: self.format,
            shared: Arc::clone(&self.shared),
            thread: self.thread.take(),
        }))
    }
}

impl Drop for PendingRender {
    fn drop(&mut self) {
        // Never started: closing the start channel makes the device
        // thread close its connection and exit.
        drop(self.start.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A running render stream.
struct RenderHandle {
    endpoint: AudioEndpointId,
    format: StreamFormat,
    shared: Arc<Shared>,
    thread: Option<DeviceThread>,
}

impl fmt::Debug for RenderHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RenderHandle")
            .field("format", &self.format)
            .finish_non_exhaustive()
    }
}

impl RenderHandle {
    fn stop_thread(&mut self) -> Option<Box<dyn AudioOutputSource>> {
        self.shared.stop.set();
        self.thread
            .take()
            .and_then(|thread| thread.join().ok().flatten())
    }
}

impl AudioRenderHandle for RenderHandle {
    fn endpoint(&self) -> &AudioEndpointId {
        &self.endpoint
    }

    fn format(&self) -> &StreamFormat {
        &self.format
    }

    fn metrics(&self) -> AudioRenderMetrics {
        self.shared.metrics()
    }

    fn has_ended(&self) -> bool {
        self.shared.ended.load(Ordering::Acquire)
    }

    fn stop(mut self: Box<Self>) -> Option<Box<dyn AudioOutputSource>> {
        self.stop_thread()
    }
}

impl Drop for RenderHandle {
    fn drop(&mut self) {
        // Dropped without `stop`: stop anyway; the source is dropped
        // here, off the device thread.
        drop(self.stop_thread());
    }
}

/// Body of the render thread.
fn device_thread(
    endpoint: &AudioEndpointId,
    format: RenderFormat,
    realtime: &dyn RealtimeThreads,
    shared: &Shared,
    reply: &Sender<Result<StreamFormat, AudioDeviceError>>,
    start: &Receiver<Box<dyn AudioOutputSource>>,
) -> Option<Box<dyn AudioOutputSource>> {
    let mut stream = match RenderStream::open(endpoint, format) {
        Ok(stream) => stream,
        Err(error) => {
            let _ = reply.send(Err(error));
            return None;
        }
    };
    if reply.send(Ok(stream.format)).is_err() {
        return None;
    }
    // Wait for the source; a dropped pending stream ends the thread.
    let mut source = start.recv().ok()?;
    let guard = realtime.promote_current_thread(RealtimeClass::ProAudio);
    shared.realtime.store(guard.is_some(), Ordering::Relaxed);
    let end = match stream.run(source.as_mut(), shared) {
        Ok(end) => end,
        Err(error) => stream_end(&error),
    };
    if end != StreamEnd::Stopped {
        shared.ended.store(true, Ordering::Release);
    }
    // The source hears of the end while the thread is still promoted;
    // only then is anything released on this thread.
    source.on_stream_end(end);
    drop(guard);
    drop(stream);
    Some(source)
}

/// A buffer of `periods` periods, asked for half a period at a time.
fn buffer(period_bytes: u32, frame_bytes: u32, periods: u32) -> BufferAttr {
    BufferAttr {
        target_length: periods * period_bytes,
        // Started by this program, and not stopped when the source is
        // late: the missing frames are silent.
        pre_buffering: 0,
        minimum_request_length: period_bytes / 2 / frame_bytes * frame_bytes,
        ..BufferAttr::default()
    }
}

/// A playback stream on its own connection.
struct RenderStream {
    connection: Connection,
    device: Device,
    channel: u32,
    format: StreamFormat,
    frame_bytes: usize,
    /// Bytes of 10 ms, and periods the buffer holds.
    period_bytes: u32,
    periods: u32,
    /// Bytes the server has room for and was not given yet.
    room: usize,
    scratch: Vec<f32>,
    /// The scratch as a message: its header, then its samples.
    message: Vec<u8>,
    position: u64,
}

impl RenderStream {
    fn open(endpoint: &AudioEndpointId, format: RenderFormat) -> Result<Self, AudioDeviceError> {
        let channels = u8::try_from(format.channels)
            .ok()
            .filter(|&channels| (1..=MAX_CHANNELS).contains(&channels))
            .filter(|_| (1..=MAX_RATE).contains(&format.sample_rate))
            .ok_or_else(|| {
                AudioDeviceError::UnsupportedFormat("no such rate or channels".into())
            })?;
        let channel_mask = match format.channel_mask {
            0 => default_channel_mask(format.channels),
            mask => mask,
        };
        let map = for_playback(channels, channel_mask).ok_or_else(|| {
            AudioDeviceError::UnsupportedFormat("the channels have no known speakers".into())
        })?;
        let name = devices::name_of(endpoint, AudioFlow::Render)?;
        let mut connection = Connection::open().map_err(|failure| failure.into_error("connect"))?;
        connection
            .acknowledge(&Device::events())
            .map_err(|failure| failure.into_error("watch the device"))?;
        // A name the server does not know must fail, not play elsewhere.
        let sink = devices::sink(&mut connection, name.clone())
            .map_err(|failure| failure.into_error("read the device"))?;
        let frame_bytes = u32::from(channels) * 4;
        let period = (format.sample_rate / 100).max(1);
        let wanted = period * BUFFER_PERIODS;
        let period_bytes = period * frame_bytes;
        let reply: CreatePlaybackStreamReply = connection
            .request(&Command::CreatePlaybackStream(PlaybackStreamParams {
                sample_spec: float_spec(format.sample_rate, channels),
                channel_map: map,
                sink_name: Some(sink.name),
                buffer_attr: buffer(period_bytes, frame_bytes, BUFFER_PERIODS),
                cvolume: Some(ChannelVolume::norm(channels)),
                props: stream_properties(c"Monitoring"),
                flags: StreamFlags {
                    start_corked: true,
                    no_move: true,
                    adjust_latency: true,
                    start_muted: Some(false),
                    relative_volume: true,
                    ..StreamFlags::default()
                },
                ..PlaybackStreamParams::default()
            }))
            .map_err(|failure| failure.into_error("open the playback stream"))?;
        if connection.take_changed() {
            // Perhaps this device, removed meanwhile.
            devices::sink(&mut connection, name)
                .map_err(|failure| failure.into_error("read the device"))?;
        }
        let granted = |bytes: u32| (bytes / frame_bytes).min(format.sample_rate);
        let buffer_frames = granted(reply.buffer_attr.target_length).max(wanted);
        let request_frames = match granted(reply.buffer_attr.minimum_request_length) {
            0 => period,
            frames => frames,
        };
        let samples = buffer_frames as usize * usize::from(channels);
        Ok(Self {
            connection,
            device: Device::output(sink.index),
            channel: reply.channel,
            format: StreamFormat {
                sample_rate: format.sample_rate,
                channels: format.channels,
                channel_mask,
                encoding: SampleEncoding::Float32,
                buffer_frames,
                device_period: frames_to_duration(request_frames, format.sample_rate),
            },
            frame_bytes: frame_bytes as usize,
            period_bytes,
            periods: BUFFER_PERIODS,
            room: reply.requested_bytes as usize,
            scratch: vec![0.0; samples],
            message: vec![0; DESCRIPTOR_SIZE + samples * 4],
            position: 0,
        })
    }

    /// Fill the buffer with silence, start the stream and feed it until
    /// stopped or lost.
    fn run(
        &mut self,
        source: &mut dyn AudioOutputSource,
        shared: &Shared,
    ) -> io::Result<StreamEnd> {
        while let Some(frames) = self.next_piece() {
            self.write(frames)?;
        }
        let seq = self.connection.sequence();
        wire::send_small(
            &self.connection.socket,
            seq,
            &Command::CorkPlaybackStream(CorkStreamParams {
                channel: self.channel,
                cork: false,
            }),
            self.connection.version,
        )?;
        loop {
            let mut descriptors = [
                PollFd::new(&self.connection.socket, PollFlags::IN),
                PollFd::new(&shared.stop, PollFlags::IN),
            ];
            let ready = wire::wait(&mut descriptors, WAIT_TIMEOUT)?;
            if !descriptors[1].revents().is_empty() {
                return Ok(StreamEnd::Stopped);
            }
            if !ready {
                shared.wait_timeouts.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            self.connection.inbox.receive(&self.connection.socket)?;
            if let Some(end) = self.handle_messages(shared)? {
                return Ok(end);
            }
            while let Some(frames) = self.next_piece() {
                self.fill(frames, source, shared)?;
            }
        }
    }

    /// Note the room the server reports, and whether it ran out. Real
    /// time.
    fn handle_messages(&mut self, shared: &Shared) -> io::Result<Option<StreamEnd>> {
        let mut underflow = false;
        while let Some(message) = self.connection.inbox.next()? {
            let Message::Control { tag, body, .. } = message else {
                continue;
            };
            if self.device.is_removed(tag, body) {
                return Ok(Some(StreamEnd::DeviceLost));
            }
            if first_integer(body) != Some(self.channel) {
                continue;
            }
            if tag == CommandTag::PlaybackStreamKilled as u32
                || tag == CommandTag::PlaybackStreamMoved as u32
            {
                return Ok(Some(StreamEnd::DeviceLost));
            }
            if tag == CommandTag::Underflow as u32 {
                shared.underruns.fetch_add(1, Ordering::Relaxed);
                underflow = true;
            }
            if tag == CommandTag::Request as u32 {
                let mut body = body;
                let mut reader = TagStructReader::new(&mut body, self.connection.version);
                let bytes = reader
                    .read_u32()
                    .and_then(|_| reader.read_u32())
                    .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
                self.room = self.room.saturating_add(bytes as usize);
            }
        }
        if underflow && self.periods < MAX_BUFFER_PERIODS {
            self.periods += 1;
            let seq = self.connection.sequence();
            // The server asks for the frames this makes room for.
            wire::send_small(
                &self.connection.socket,
                seq,
                &Command::SetPlaybackStreamBufferAttr(SetPlaybackStreamBufferAttrParams {
                    index: self.channel,
                    buffer_attr: buffer(
                        self.period_bytes,
                        u32::from(self.format.channels) * 4,
                        self.periods,
                    ),
                    adjust_latency: true,
                    early_requests: false,
                }),
                self.connection.version,
            )?;
        }
        Ok(None)
    }

    /// The frames to write next: what there is room for, up to the size
    /// of the scratch buffer.
    fn next_piece(&self) -> Option<u32> {
        let frames = (self.room / self.frame_bytes).min(self.format.buffer_frames as usize);
        u32::try_from(frames).ok().filter(|&frames| frames > 0)
    }

    /// Give the server `frames` frames of the source. Real time.
    fn fill(
        &mut self,
        frames: u32,
        source: &mut dyn AudioOutputSource,
        shared: &Shared,
    ) -> io::Result<()> {
        let samples = &mut self.scratch[..frames as usize * usize::from(self.format.channels)];
        samples.fill(0.0);
        let filled = source
            .on_render(RenderBuffer {
                samples,
                channels: self.format.channels,
                frames,
                device_position: self.position,
            })
            .min(frames);
        self.write(frames)?;
        self.position += u64::from(frames);
        shared.requests.fetch_add(1, Ordering::Relaxed);
        shared
            .frames
            .fetch_add(u64::from(frames), Ordering::Relaxed);
        if filled < frames {
            shared.underruns.fetch_add(1, Ordering::Relaxed);
            shared
                .underrun_frames
                .fetch_add(u64::from(frames - filled), Ordering::Relaxed);
        }
        Ok(())
    }

    /// Send the first `frames` frames of the scratch buffer.
    fn write(&mut self, frames: u32) -> io::Result<()> {
        let bytes = frames as usize * self.frame_bytes;
        let message = &mut self.message[..DESCRIPTOR_SIZE + bytes];
        wire::write_audio_header(message, self.channel, u32::try_from(bytes).unwrap_or(0));
        write_f32_le(&self.scratch[..bytes / 4], &mut message[DESCRIPTOR_SIZE..]);
        self.room -= bytes;
        wire::send(&self.connection.socket, message)
    }
}
