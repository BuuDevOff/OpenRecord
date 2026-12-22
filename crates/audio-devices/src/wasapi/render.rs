//! Shared-mode, event-driven render (playback) streams (ADR-0199).
//!
//! `open` spawns the stream's device thread. The thread joins the MTA,
//! finds the endpoint and checks that it is an active render endpoint
//! before activating anything, then initialises an `IAudioClient` in the
//! format the engine writes (interleaved 32-bit float, its rate and
//! channels) with `AUTOCONVERTPCM` and `SRC_DEFAULT_QUALITY`: the audio
//! engine converts that to the endpoint's mix format, so the stream does
//! not depend on the device's rate or speaker count. It reports the
//! format, then waits: if the pending stream is dropped it releases
//! everything and exits; when the engine starts it with a source, it
//! joins MMCSS, fills the buffer with silence, starts the client and, on
//! every buffer event, asks the source for the frames the device has
//! room for.
//!
//! The fill loop runs in real time: the source writes into a scratch
//! buffer sized from `GetBufferSize` once, which is copied into the
//! device's buffer; nothing allocates, locks or logs. Frames the source
//! does not fill stay silent and are counted as an underrun.
//!
//! Nothing here changes a system setting: no default device, volume,
//! format or exclusive-mode change.
//!
//! References:
//! <https://learn.microsoft.com/en-us/windows/win32/coreaudio/rendering-a-stream>,
//! <https://learn.microsoft.com/en-us/windows/win32/coreaudio/audclnt-streamflags-xxx-constants>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudiorenderclient-getbuffer>.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use ::windows::Win32::Foundation::{WAIT_EVENT, WAIT_OBJECT_0, WAIT_TIMEOUT};
use ::windows::Win32::Media::Audio::{
    IAudioClient, IAudioRenderClient, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_DEVICE_INVALIDATED,
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_NOPERSIST,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, WAVEFORMATEX,
};
use ::windows::Win32::System::Com::CLSCTX_ALL;
use ::windows::Win32::System::Threading::WaitForMultipleObjects;
use crossbeam_channel::{Receiver, Sender};
use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, AudioOutputSource, AudioRenderHandle, AudioRenderMetrics,
    PendingAudioRender, RealtimeClass, RealtimeThreads, RenderBuffer, RenderFormat, SampleEncoding,
    StreamEnd, StreamFormat, StreamMode,
};

use super::backend_error;
use super::com::{ComScope, OwnedEvent};
use super::enumerate::{create_enumerator, open_device};
use crate::format::{default_channel_mask, float_extensible, write_f32_le};

/// Requested buffer duration, in 100 ns units (20 ms). Unlike capture,
/// what is written into a render buffer waits there to be played: the
/// buffer is delay, so it is kept to two periods of the usual 10 ms.
const BUFFER_DURATION_HNS: i64 = 200_000;

/// Longest wait for a buffer event; a timeout lets the thread notice an
/// invalidated device and is counted.
const WAIT_TIMEOUT_MS: u32 = 200;

/// Counters and flags shared between the device thread and the handle.
#[derive(Debug)]
struct Shared {
    stop: OwnedEvent,
    ended: AtomicBool,
    realtime: AtomicBool,
    requests: AtomicU64,
    frames: AtomicU64,
    underruns: AtomicU64,
    underrun_frames: AtomicU64,
    wait_timeouts: AtomicU64,
}

impl Shared {
    fn new() -> ::windows::core::Result<Self> {
        Ok(Self {
            stop: OwnedEvent::new()?,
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
pub(crate) struct WasapiPendingRender {
    endpoint: AudioEndpointId,
    format: StreamFormat,
    start: Option<Sender<Box<dyn AudioOutputSource>>>,
    shared: Arc<Shared>,
    thread: Option<DeviceThread>,
}

/// Spawn the device thread of a render stream and wait for its format.
pub(crate) fn open(
    endpoint: AudioEndpointId,
    format: RenderFormat,
    realtime: Arc<dyn RealtimeThreads>,
) -> Result<WasapiPendingRender, AudioDeviceError> {
    if format.sample_rate == 0 || format.channels == 0 {
        return Err(AudioDeviceError::UnsupportedFormat(
            "no rate or no channel".into(),
        ));
    }
    let shared = Arc::new(Shared::new().map_err(|e| backend_error("create the stop event", &e))?);
    let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
    let (start_tx, start_rx) = crossbeam_channel::bounded(1);
    let thread_shared = Arc::clone(&shared);
    let thread_endpoint = endpoint.clone();
    let thread = std::thread::Builder::new()
        .name("openrecord-wasapi-render".into())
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
        .map_err(|e| AudioDeviceError::Backend {
            backend: super::BACKEND_ID,
            message: format!("cannot spawn the render thread: {e}"),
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
                message: "the render thread exited during set-up".into(),
            });
        }
    };
    Ok(WasapiPendingRender {
        endpoint,
        format,
        start: Some(start_tx),
        shared,
        thread: Some(thread),
    })
}

impl PendingAudioRender for WasapiPendingRender {
    fn format(&self) -> &StreamFormat {
        &self.format
    }

    fn start(
        mut self: Box<Self>,
        source: Box<dyn AudioOutputSource>,
    ) -> Result<Box<dyn AudioRenderHandle>, AudioDeviceError> {
        let start = self.start.take();
        let sent = start.is_some_and(|start| start.send(source).is_ok());
        if !sent {
            return Err(AudioDeviceError::Backend {
                backend: super::BACKEND_ID,
                message: "the render thread is gone".into(),
            });
        }
        Ok(Box::new(WasapiRenderHandle {
            endpoint: self.endpoint.clone(),
            format: self.format,
            shared: Arc::clone(&self.shared),
            thread: self.thread.take(),
        }))
    }
}

impl Drop for WasapiPendingRender {
    fn drop(&mut self) {
        // Never started: closing the start channel makes the device
        // thread release the client and exit.
        drop(self.start.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A running render stream.
#[derive(Debug)]
struct WasapiRenderHandle {
    endpoint: AudioEndpointId,
    format: StreamFormat,
    shared: Arc<Shared>,
    thread: Option<DeviceThread>,
}

impl WasapiRenderHandle {
    fn stop_thread(&mut self) -> Option<Box<dyn AudioOutputSource>> {
        self.shared.stop.set();
        self.thread
            .take()
            .and_then(|thread| thread.join().ok().flatten())
    }
}

impl AudioRenderHandle for WasapiRenderHandle {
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

impl Drop for WasapiRenderHandle {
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
    let end = stream.run(source.as_mut(), shared);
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

/// The COM objects of one render stream, owned by its device thread.
struct RenderStream {
    client: IAudioClient,
    render: IAudioRenderClient,
    event: OwnedEvent,
    format: StreamFormat,
    scratch: Vec<f32>,
    position: u64,
}

impl RenderStream {
    fn open(endpoint: &AudioEndpointId, format: RenderFormat) -> Result<Self, AudioDeviceError> {
        let enumerator = create_enumerator()?;
        // `Loopback` names the render flow: direction and state are
        // checked here, before activation, so a capture endpoint is never
        // activated for playback.
        let device = open_device(&enumerator, endpoint, StreamMode::Loopback)?;
        // SAFETY: valid device, no activation parameters.
        let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
            .map_err(|e| backend_error("activate the audio client", &e))?;
        let wave = float_extensible(format.sample_rate, format.channels, format.channel_mask);
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            | AUDCLNT_STREAMFLAGS_NOPERSIST
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        // SAFETY: `wave` holds a complete `WAVEFORMATEXTENSIBLE` (packed,
        // so any address is aligned for it), alive for the call; shared
        // mode requires a periodicity of 0.
        unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                flags,
                BUFFER_DURATION_HNS,
                0,
                wave.as_ptr().cast::<WAVEFORMATEX>(),
                None,
            )
        }
        .map_err(|e| backend_error("initialise the render client", &e))?;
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
        let render: IAudioRenderClient = unsafe { client.GetService() }
            .map_err(|e| backend_error("get the render client", &e))?;
        let format = StreamFormat {
            sample_rate: format.sample_rate,
            channels: format.channels,
            channel_mask: if format.channel_mask == 0 {
                default_channel_mask(format.channels)
            } else {
                format.channel_mask
            },
            encoding: SampleEncoding::Float32,
            buffer_frames,
            device_period: Duration::from_nanos(u64::try_from(period_hns).unwrap_or(0) * 100),
        };
        let scratch = vec![0.0; buffer_frames.max(1) as usize * usize::from(format.channels)];
        Ok(Self {
            client,
            render,
            event,
            format,
            scratch,
            position: 0,
        })
    }

    /// Fill the buffer with silence, start the client and feed it until
    /// stopped or lost.
    fn run(&mut self, source: &mut dyn AudioOutputSource, shared: &Shared) -> StreamEnd {
        if let Err(error) = self.prefill() {
            return stream_end(&error);
        }
        // SAFETY: initialised client with its event set.
        if let Err(error) = unsafe { self.client.Start() } {
            return stream_end(&error);
        }
        let handles = [self.event.raw(), shared.stop.raw()];
        let stop_signalled = WAIT_EVENT(WAIT_OBJECT_0.0 + 1);
        let end = loop {
            // SAFETY: both handles stay open for the whole loop.
            let wait = unsafe { WaitForMultipleObjects(&handles, false, WAIT_TIMEOUT_MS) };
            if wait == stop_signalled {
                break StreamEnd::Stopped;
            }
            if wait == WAIT_TIMEOUT {
                shared.wait_timeouts.fetch_add(1, Ordering::Relaxed);
            } else if wait != WAIT_OBJECT_0 {
                break StreamEnd::Failed(i32::from_ne_bytes(wait.0.to_ne_bytes()));
            }
            if let Err(error) = self.fill(source, shared) {
                break stream_end(&error);
            }
        };
        // SAFETY: started client; stopping an invalidated one just fails.
        let _ = unsafe { self.client.Stop() };
        end
    }

    /// Hand the whole buffer over as silence, so the device does not
    /// start on an empty buffer.
    fn prefill(&mut self) -> ::windows::core::Result<()> {
        let frames = self.format.buffer_frames;
        if frames == 0 {
            return Ok(());
        }
        // SAFETY: initialised, not started client; the buffer is
        // released at once without being touched.
        unsafe { self.render.GetBuffer(frames) }?;
        let silent = u32::from_ne_bytes(AUDCLNT_BUFFERFLAGS_SILENT.0.to_ne_bytes());
        // SAFETY: releases the frames obtained just above, flagged
        // silent so their content is ignored.
        unsafe { self.render.ReleaseBuffer(frames, silent) }
    }

    /// Give the device every frame it has room for. Real time.
    fn fill(
        &mut self,
        source: &mut dyn AudioOutputSource,
        shared: &Shared,
    ) -> ::windows::core::Result<()> {
        // SAFETY: started client.
        let padding = unsafe { self.client.GetCurrentPadding() }?;
        let room = self.format.buffer_frames.saturating_sub(padding);
        if room == 0 {
            return Ok(());
        }
        let channels = usize::from(self.format.channels);
        let samples = room as usize * channels;
        let scratch = &mut self.scratch[..samples];
        scratch.fill(0.0);
        let filled = source
            .on_render(RenderBuffer {
                samples: scratch,
                channels: self.format.channels,
                frames: room,
                device_position: self.position,
            })
            .min(room);
        // SAFETY: started client; `room` frames fit in the buffer
        // because the padding was just read.
        let data = unsafe { self.render.GetBuffer(room) }?;
        if !data.is_null() {
            // SAFETY: `GetBuffer` returned room for `room` frames of the
            // stream's format (`channels` 32-bit floats each), writable
            // until `ReleaseBuffer`. Written as bytes, so the buffer's
            // alignment does not matter.
            let bytes = unsafe { std::slice::from_raw_parts_mut(data, samples * 4) };
            write_f32_le(&self.scratch[..samples], bytes);
        }
        // SAFETY: releases the frames obtained by `GetBuffer`.
        unsafe { self.render.ReleaseBuffer(room, 0) }?;
        self.position += u64::from(room);
        shared.requests.fetch_add(1, Ordering::Relaxed);
        shared.frames.fetch_add(u64::from(room), Ordering::Relaxed);
        if filled < room {
            shared.underruns.fetch_add(1, Ordering::Relaxed);
            shared
                .underrun_frames
                .fetch_add(u64::from(room - filled), Ordering::Relaxed);
        }
        Ok(())
    }
}

fn stream_end(error: &::windows::core::Error) -> StreamEnd {
    if error.code() == AUDCLNT_E_DEVICE_INVALIDATED {
        StreamEnd::DeviceLost
    } else {
        StreamEnd::Failed(error.code().0)
    }
}
