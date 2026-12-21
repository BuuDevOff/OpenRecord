//! Shared-mode, event-driven capture and loopback streams.
//!
//! `open` spawns the stream's device thread. The thread joins the MTA,
//! finds the endpoint and checks its direction and state before
//! activating anything, initialises an `IAudioClient` in the endpoint's
//! mix format and reports that format. It then waits: if the pending
//! stream is dropped it releases everything and exits; when the engine
//! starts it with a sink, it joins MMCSS, starts the client and, on every
//! buffer event, drains all available packets into the sink.
//!
//! The drain loop runs in real time: it converts samples into a scratch
//! buffer sized from `GetBufferSize` once, and does not allocate, lock or
//! log. A `GetBuffer` success code may mean "empty", so the loop ends
//! when `GetNextPacketSize` reports zero frames.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use ::windows::Win32::Foundation::{WAIT_EVENT, WAIT_OBJECT_0, WAIT_TIMEOUT};
use ::windows::Win32::Media::Audio::{
    IAudioCaptureClient, IAudioClient, AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR, AUDCLNT_E_DEVICE_INVALIDATED,
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AUDCLNT_STREAMFLAGS_NOPERSIST, WAVEFORMATEX,
};
use ::windows::Win32::System::Com::{CoTaskMemFree, CLSCTX_ALL};
use ::windows::Win32::System::Threading::WaitForMultipleObjects;
use crossbeam_channel::{Receiver, Sender};
use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, AudioInputSink, AudioStreamHandle, AudioStreamMetrics,
    InputPacket, PacketFlags, PendingAudioStream, RealtimeClass, RealtimeThreads, StreamEnd,
    StreamFormat, StreamMode,
};
use openrecord_media_core::MediaClock;

use super::backend_error;
use super::clock::ClockMap;
use super::com::{ComScope, OwnedEvent};
use super::enumerate::{create_enumerator, open_device};
use crate::format::{
    convert_to_f32, parse_wave_format, WaveFormat, WAVEFORMATEX_SIZE, WAVE_FORMAT_PCM,
};

/// Requested buffer duration, in 100 ns units (100 ms). In event-driven
/// shared mode packets still arrive every device period; a larger buffer
/// only gives the device thread more room before data is lost.
const BUFFER_DURATION_HNS: i64 = 1_000_000;

/// Longest wait for a buffer event. A loopback endpoint that renders
/// nothing signals no event at all; the timeout lets the thread notice an
/// invalidated device and is counted.
const WAIT_TIMEOUT_MS: u32 = 200;

/// Counters and flags shared between the device thread and the handle.
#[derive(Debug)]
struct Shared {
    stop: OwnedEvent,
    ended: AtomicBool,
    realtime: AtomicBool,
    packets: AtomicU64,
    frames: AtomicU64,
    discontinuities: AtomicU64,
    silent_packets: AtomicU64,
    timestamp_errors: AtomicU64,
    wait_timeouts: AtomicU64,
    split_packets: AtomicU64,
}

impl Shared {
    fn new() -> ::windows::core::Result<Self> {
        Ok(Self {
            stop: OwnedEvent::new()?,
            ended: AtomicBool::new(false),
            realtime: AtomicBool::new(false),
            packets: AtomicU64::new(0),
            frames: AtomicU64::new(0),
            discontinuities: AtomicU64::new(0),
            silent_packets: AtomicU64::new(0),
            timestamp_errors: AtomicU64::new(0),
            wait_timeouts: AtomicU64::new(0),
            split_packets: AtomicU64::new(0),
        })
    }

    fn metrics(&self) -> AudioStreamMetrics {
        let read = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        AudioStreamMetrics {
            packets: read(&self.packets),
            frames: read(&self.frames),
            discontinuities: read(&self.discontinuities),
            silent_packets: read(&self.silent_packets),
            timestamp_errors: read(&self.timestamp_errors),
            wait_timeouts: read(&self.wait_timeouts),
            split_packets: read(&self.split_packets),
            realtime: self.realtime.load(Ordering::Relaxed),
        }
    }
}

type DeviceThread = JoinHandle<Option<Box<dyn AudioInputSink>>>;

/// A negotiated stream whose device thread waits for its sink.
#[derive(Debug)]
pub(crate) struct WasapiPending {
    endpoint: AudioEndpointId,
    format: StreamFormat,
    start: Option<Sender<Box<dyn AudioInputSink>>>,
    shared: Arc<Shared>,
    thread: Option<DeviceThread>,
}

/// Spawn the device thread of a stream and wait for its format.
pub(crate) fn open(
    endpoint: AudioEndpointId,
    mode: StreamMode,
    clock: Arc<dyn MediaClock>,
    realtime: Arc<dyn RealtimeThreads>,
) -> Result<WasapiPending, AudioDeviceError> {
    let shared = Arc::new(Shared::new().map_err(|e| backend_error("create the stop event", &e))?);
    let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
    let (start_tx, start_rx) = crossbeam_channel::bounded(1);
    let thread_shared = Arc::clone(&shared);
    let thread_endpoint = endpoint.clone();
    let name = match mode {
        StreamMode::Loopback => "openrecord-wasapi-loopback",
        StreamMode::Capture => "openrecord-wasapi-capture",
    };
    let thread = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            device_thread(
                &thread_endpoint,
                mode,
                &DeviceContext {
                    clock,
                    realtime,
                    shared: thread_shared,
                },
                &reply_tx,
                &start_rx,
            )
        })
        .map_err(|e| AudioDeviceError::Backend {
            backend: super::BACKEND_ID,
            message: format!("cannot spawn the device thread: {e}"),
        })?;
    let format = match reply_rx.recv() {
        Ok(Ok(format)) => format,
        Ok(Err(error)) => {
            let _ = thread.join();
            return Err(error);
        }
        Err(_) => {
            let _ = thread.join();
            return Err(AudioDeviceError::Backend {
                backend: super::BACKEND_ID,
                message: "the device thread exited during set-up".into(),
            });
        }
    };
    Ok(WasapiPending {
        endpoint,
        format,
        start: Some(start_tx),
        shared,
        thread: Some(thread),
    })
}

impl PendingAudioStream for WasapiPending {
    fn format(&self) -> &StreamFormat {
        &self.format
    }

    fn start(
        mut self: Box<Self>,
        sink: Box<dyn AudioInputSink>,
    ) -> Result<Box<dyn AudioStreamHandle>, AudioDeviceError> {
        let start = self.start.take();
        let sent = start.is_some_and(|start| start.send(sink).is_ok());
        if !sent {
            return Err(AudioDeviceError::Backend {
                backend: super::BACKEND_ID,
                message: "the device thread is gone".into(),
            });
        }
        Ok(Box::new(WasapiHandle {
            endpoint: self.endpoint.clone(),
            format: self.format,
            shared: Arc::clone(&self.shared),
            thread: self.thread.take(),
        }))
    }
}

impl Drop for WasapiPending {
    fn drop(&mut self) {
        // Never started: closing the start channel makes the device
        // thread release the client and exit.
        drop(self.start.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A running stream.
#[derive(Debug)]
struct WasapiHandle {
    endpoint: AudioEndpointId,
    format: StreamFormat,
    shared: Arc<Shared>,
    thread: Option<DeviceThread>,
}

impl WasapiHandle {
    fn stop_thread(&mut self) -> Option<Box<dyn AudioInputSink>> {
        self.shared.stop.set();
        self.thread
            .take()
            .and_then(|thread| thread.join().ok().flatten())
    }
}

impl AudioStreamHandle for WasapiHandle {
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

impl Drop for WasapiHandle {
    fn drop(&mut self) {
        // Dropped without `stop`: stop anyway; the sink is dropped here,
        // off the device thread.
        drop(self.stop_thread());
    }
}

struct DeviceContext {
    clock: Arc<dyn MediaClock>,
    realtime: Arc<dyn RealtimeThreads>,
    shared: Arc<Shared>,
}

/// Body of the device thread.
fn device_thread(
    endpoint: &AudioEndpointId,
    mode: StreamMode,
    context: &DeviceContext,
    reply: &Sender<Result<StreamFormat, AudioDeviceError>>,
    start: &Receiver<Box<dyn AudioInputSink>>,
) -> Option<Box<dyn AudioInputSink>> {
    // Declared first so every COM object below is released before it.
    let _com = match ComScope::mta() {
        Ok(com) => com,
        Err(code) => {
            let _ = reply.send(Err(AudioDeviceError::Backend {
                backend: super::BACKEND_ID,
                message: format!("CoInitializeEx failed: {code}"),
            }));
            return None;
        }
    };
    let mut stream = match DeviceStream::open(endpoint, mode) {
        Ok(stream) => stream,
        Err(error) => {
            let _ = reply.send(Err(error));
            return None;
        }
    };
    if reply.send(Ok(stream.format)).is_err() {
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
    // The sink hears of the end while the thread is still promoted;
    // only then is anything released on this thread.
    sink.on_stream_end(end);
    drop(guard);
    drop(stream);
    Some(sink)
}

/// The mix format returned by `GetMixFormat`, freed on drop.
pub(super) struct MixFormat(pub(super) *mut WAVEFORMATEX);

impl MixFormat {
    pub(super) fn get(client: &IAudioClient) -> Result<Self, AudioDeviceError> {
        // SAFETY: valid client; the returned memory is owned by `Self`.
        let format = unsafe { client.GetMixFormat() }
            .map_err(|e| backend_error("read the mix format", &e))?;
        if format.is_null() {
            return Err(AudioDeviceError::UnsupportedFormat("no mix format".into()));
        }
        Ok(Self(format))
    }

    /// The structure's bytes ([`format_bytes`]).
    pub(super) fn bytes(&self) -> Vec<u8> {
        // SAFETY: `GetMixFormat` returned a non-null format that `Self`
        // owns until drop.
        unsafe { format_bytes(self.0) }
    }
}

/// Size of `PCMWAVEFORMAT`: a `WAVEFORMATEX` without `cbSize`.
const PCMWAVEFORMAT_SIZE: usize = WAVEFORMATEX_SIZE - 2;

/// The bytes of the format at `format`. For `WAVE_FORMAT_PCM` Windows
/// ignores `cbSize` (the structure may end before it, or it may hold
/// anything), so only the 16 bytes of `PCMWAVEFORMAT` are read and
/// `cbSize` is returned as 0. Any other tag gives the fixed part plus
/// `cbSize` extra bytes.
///
/// # Safety
///
/// `format` must point to a valid `WAVEFORMATEX` (a `PCMWAVEFORMAT` for
/// the PCM tag) followed by its `cbSize` extra bytes, alive for the call.
unsafe fn format_bytes(format: *const WAVEFORMATEX) -> Vec<u8> {
    // SAFETY: the caller guarantees at least the 16 bytes of a
    // `PCMWAVEFORMAT`, which start with `wFormatTag`. The struct is
    // packed, so fields are read unaligned through a raw pointer, never
    // through a reference.
    let tag = unsafe { std::ptr::addr_of!((*format).wFormatTag).read_unaligned() };
    if tag == WAVE_FORMAT_PCM {
        // SAFETY: a PCM format holds at least `PCMWAVEFORMAT_SIZE` bytes.
        let mut bytes =
            unsafe { std::slice::from_raw_parts(format.cast::<u8>(), PCMWAVEFORMAT_SIZE) }.to_vec();
        bytes.extend_from_slice(&0_u16.to_le_bytes());
        return bytes;
    }
    // SAFETY: any other tag is a full WAVEFORMATEX, whose `cbSize` is
    // meaningful; read unaligned as above.
    let extra = unsafe { std::ptr::addr_of!((*format).cbSize).read_unaligned() };
    let len = WAVEFORMATEX_SIZE + usize::from(extra);
    // SAFETY: the caller guarantees `cbSize` bytes of extra format
    // information after the fixed part, in the same allocation.
    unsafe { std::slice::from_raw_parts(format.cast::<u8>(), len) }.to_vec()
}

impl Drop for MixFormat {
    fn drop(&mut self) {
        // SAFETY: allocated by COM for the caller, freed exactly once.
        unsafe { CoTaskMemFree(Some(self.0.cast_const().cast())) };
    }
}

/// The COM objects of one stream, owned by its device thread.
struct DeviceStream {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    event: OwnedEvent,
    format: StreamFormat,
    wave: WaveFormat,
    scratch: Vec<f32>,
}

impl DeviceStream {
    fn open(endpoint: &AudioEndpointId, mode: StreamMode) -> Result<Self, AudioDeviceError> {
        let enumerator = create_enumerator()?;
        // Direction and state are checked here, before activation: a
        // loopback request never activates a capture endpoint.
        let device = open_device(&enumerator, endpoint, mode)?;
        // SAFETY: valid device, no activation parameters.
        let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
            .map_err(|e| backend_error("activate the audio client", &e))?;
        let mix = MixFormat::get(&client)?;
        let wave = parse_wave_format(&mix.bytes()).map_err(AudioDeviceError::UnsupportedFormat)?;
        let mut flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_NOPERSIST;
        if mode == StreamMode::Loopback {
            flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
        }
        // SAFETY: `mix.0` is the format the engine itself proposed, alive
        // for the call; shared mode requires a periodicity of 0.
        unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                flags,
                BUFFER_DURATION_HNS,
                0,
                mix.0,
                None,
            )
        }
        .map_err(|e| backend_error("initialise the audio client", &e))?;
        // SAFETY: initialised client.
        let buffer_frames = unsafe { client.GetBufferSize() }
            .map_err(|e| backend_error("read the buffer size", &e))?;
        let mut period_hns = 0_i64;
        // SAFETY: valid out pointer.
        unsafe { client.GetDevicePeriod(Some(&raw mut period_hns), None) }
            .map_err(|e| backend_error("read the device period", &e))?;
        let event = OwnedEvent::new().map_err(|e| backend_error("create the buffer event", &e))?;
        // SAFETY: initialised for event callbacks; the event outlives the
        // client (fields drop in declaration order: client first).
        unsafe { client.SetEventHandle(event.raw()) }
            .map_err(|e| backend_error("set the buffer event", &e))?;
        // SAFETY: initialised client.
        let capture: IAudioCaptureClient = unsafe { client.GetService() }
            .map_err(|e| backend_error("get the capture client", &e))?;
        let format = StreamFormat {
            sample_rate: wave.sample_rate,
            channels: wave.channels,
            channel_mask: wave.channel_mask,
            encoding: wave.encoding,
            buffer_frames,
            device_period: Duration::from_nanos(u64::try_from(period_hns).unwrap_or(0) * 100),
        };
        let scratch = vec![0.0; buffer_frames.max(1) as usize * usize::from(wave.channels)];
        Ok(Self {
            client,
            capture,
            event,
            format,
            wave,
            scratch,
        })
    }

    /// Start the client and deliver packets until stopped or lost.
    fn run(&mut self, sink: &mut dyn AudioInputSink, context: &DeviceContext) -> StreamEnd {
        let clock = ClockMap::measure(context.clock.as_ref());
        // SAFETY: initialised client with its event set.
        if let Err(error) = unsafe { self.client.Start() } {
            return stream_end(&error);
        }
        let handles = [self.event.raw(), context.shared.stop.raw()];
        let stop_signalled = WAIT_EVENT(WAIT_OBJECT_0.0 + 1);
        let end = loop {
            // SAFETY: both handles stay open for the whole loop.
            let wait = unsafe { WaitForMultipleObjects(&handles, false, WAIT_TIMEOUT_MS) };
            if wait == stop_signalled {
                break StreamEnd::Stopped;
            }
            if wait == WAIT_TIMEOUT {
                context.shared.wait_timeouts.fetch_add(1, Ordering::Relaxed);
            } else if wait != WAIT_OBJECT_0 {
                break StreamEnd::Failed(i32::from_ne_bytes(wait.0.to_ne_bytes()));
            }
            if let Err(error) = self.drain(sink, clock, &context.shared) {
                break stream_end(&error);
            }
        };
        // SAFETY: started client; stopping an invalidated one just fails.
        let _ = unsafe { self.client.Stop() };
        end
    }

    /// Deliver every packet available now. Real time.
    fn drain(
        &mut self,
        sink: &mut dyn AudioInputSink,
        clock: ClockMap,
        shared: &Shared,
    ) -> ::windows::core::Result<()> {
        loop {
            // SAFETY: started capture client.
            let next = unsafe { self.capture.GetNextPacketSize() }?;
            if next == 0 {
                return Ok(());
            }
            let mut data: *mut u8 = std::ptr::null_mut();
            let mut frames = 0_u32;
            let mut flags = 0_u32;
            let mut position = 0_u64;
            let mut qpc = 0_u64;
            // SAFETY: valid out pointers; the buffer is released below
            // before the next `GetBuffer`.
            unsafe {
                self.capture.GetBuffer(
                    &raw mut data,
                    &raw mut frames,
                    &raw mut flags,
                    Some(&raw mut position),
                    Some(&raw mut qpc),
                )
            }?;
            if frames == 0 {
                // SAFETY: releases the (empty) buffer just obtained.
                unsafe { self.capture.ReleaseBuffer(0) }?;
                return Ok(());
            }
            let packet_flags = packet_flags(flags);
            let capture_time_ns = clock.media_ns(qpc);
            if packet_flags.contains(PacketFlags::SILENT) || data.is_null() {
                sink.on_packet(InputPacket {
                    samples: &[],
                    channels: self.wave.channels,
                    frames,
                    device_position: position,
                    capture_time_ns,
                    flags: packet_flags.union(PacketFlags::SILENT),
                });
            } else {
                let len = frames as usize * usize::from(self.wave.block_align);
                // SAFETY: `GetBuffer` returned `frames` frames of
                // `block_align` bytes at `data`, readable until
                // `ReleaseBuffer`.
                let bytes = unsafe { std::slice::from_raw_parts(data, len) };
                self.deliver(
                    sink,
                    bytes,
                    frames,
                    position,
                    capture_time_ns,
                    packet_flags,
                    shared,
                );
            }
            // SAFETY: releases the frames obtained by `GetBuffer`.
            unsafe { self.capture.ReleaseBuffer(frames) }?;
            count(shared, frames, packet_flags);
        }
    }

    /// Convert and hand over one packet, in pieces if it is larger than
    /// the scratch buffer (which `GetBufferSize` sizes, so normally not).
    #[allow(clippy::too_many_arguments)]
    fn deliver(
        &mut self,
        sink: &mut dyn AudioInputSink,
        bytes: &[u8],
        frames: u32,
        position: u64,
        capture_time_ns: i64,
        flags: PacketFlags,
        shared: &Shared,
    ) {
        let channels = usize::from(self.wave.channels);
        let block = usize::from(self.wave.block_align);
        let capacity = (self.scratch.len() / channels).max(1);
        if frames as usize > capacity {
            shared.split_packets.fetch_add(1, Ordering::Relaxed);
        }
        let mut done = 0_usize;
        while done < frames as usize {
            let take = (frames as usize - done).min(capacity);
            let written = convert_to_f32(
                self.wave.encoding,
                &bytes[done * block..(done + take) * block],
                &mut self.scratch[..take * channels],
            );
            let offset_ns =
                i64::try_from(done as u64 * 1_000_000_000 / u64::from(self.wave.sample_rate))
                    .unwrap_or(0);
            sink.on_packet(InputPacket {
                samples: &self.scratch[..written],
                channels: self.wave.channels,
                frames: u32::try_from(take).unwrap_or(u32::MAX),
                device_position: position + done as u64,
                capture_time_ns: capture_time_ns + offset_ns,
                // Only the first piece carries the discontinuity.
                flags: if done == 0 {
                    flags
                } else {
                    PacketFlags::from_bits_truncate(
                        flags.bits() & !PacketFlags::DISCONTINUITY.bits(),
                    )
                },
            });
            done += take;
        }
    }
}

fn packet_flags(flags: u32) -> PacketFlags {
    let mut out = PacketFlags::NONE;
    let has = |flag: i32| flags & u32::from_ne_bytes(flag.to_ne_bytes()) != 0;
    if has(AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0) {
        out = out.union(PacketFlags::DISCONTINUITY);
    }
    if has(AUDCLNT_BUFFERFLAGS_SILENT.0) {
        out = out.union(PacketFlags::SILENT);
    }
    if has(AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0) {
        out = out.union(PacketFlags::TIMESTAMP_ERROR);
    }
    out
}

fn count(shared: &Shared, frames: u32, flags: PacketFlags) {
    shared.packets.fetch_add(1, Ordering::Relaxed);
    shared
        .frames
        .fetch_add(u64::from(frames), Ordering::Relaxed);
    if flags.contains(PacketFlags::DISCONTINUITY) {
        shared.discontinuities.fetch_add(1, Ordering::Relaxed);
    }
    if flags.contains(PacketFlags::SILENT) {
        shared.silent_packets.fetch_add(1, Ordering::Relaxed);
    }
    if flags.contains(PacketFlags::TIMESTAMP_ERROR) {
        shared.timestamp_errors.fetch_add(1, Ordering::Relaxed);
    }
}

fn stream_end(error: &::windows::core::Error) -> StreamEnd {
    if error.code() == AUDCLNT_E_DEVICE_INVALIDATED {
        StreamEnd::DeviceLost
    } else {
        StreamEnd::Failed(error.code().0)
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::audio::SampleEncoding;

    use super::*;
    use crate::format::{EXTENSIBLE_EXTRA, SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_EXTENSIBLE};

    /// A `WAVEFORMATEX` header: tag, channels, rate, bits, `cbSize`.
    fn header(tag: u16, channels: u16, rate: u32, bits: u16, extra: u16) -> Vec<u8> {
        let block = channels * bits / 8;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&tag.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
        bytes.extend_from_slice(&block.to_le_bytes());
        bytes.extend_from_slice(&bits.to_le_bytes());
        bytes.extend_from_slice(&extra.to_le_bytes());
        bytes
    }

    #[test]
    fn a_pcm_format_ignores_cb_size() {
        // A PCM format whose `cbSize` holds garbage: only the 16 bytes
        // of `PCMWAVEFORMAT` are read and `cbSize` comes back as 0.
        let memory = header(WAVE_FORMAT_PCM, 2, 48_000, 16, 0xFFFF);
        // SAFETY: `memory` holds a PCM format; `WAVEFORMATEX` is packed,
        // so any address is aligned for it.
        let bytes = unsafe { format_bytes(memory.as_ptr().cast()) };
        assert_eq!(bytes.len(), WAVEFORMATEX_SIZE);
        assert_eq!(bytes[..PCMWAVEFORMAT_SIZE], memory[..PCMWAVEFORMAT_SIZE]);
        assert_eq!(bytes[PCMWAVEFORMAT_SIZE..], [0, 0]);
        let wave = parse_wave_format(&bytes).unwrap();
        assert_eq!(wave.channels, 2);
        assert_eq!(wave.sample_rate, 48_000);
    }

    #[test]
    fn other_formats_keep_their_extra_bytes() {
        let extra = u16::try_from(EXTENSIBLE_EXTRA).unwrap();
        let mut memory = header(WAVE_FORMAT_EXTENSIBLE, 2, 48_000, 32, extra);
        memory.extend_from_slice(&32_u16.to_le_bytes()); // valid bits
        memory.extend_from_slice(&3_u32.to_le_bytes()); // front left and right
        memory.extend_from_slice(&SUBTYPE_IEEE_FLOAT);
        // Bytes past the structure must not be read.
        let len = memory.len();
        memory.extend_from_slice(&[0xAA; 8]);
        // SAFETY: `memory` holds an extensible format and its extra bytes.
        let bytes = unsafe { format_bytes(memory.as_ptr().cast()) };
        assert_eq!(bytes, memory[..len]);
        let wave = parse_wave_format(&bytes).unwrap();
        assert_eq!(wave.encoding, SampleEncoding::Float32);
        assert_eq!(wave.channel_mask, 3);
    }
}
