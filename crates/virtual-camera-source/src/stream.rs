//! The camera's single video stream (`IMFMediaStream2`) and its pacing
//! thread.
//!
//! `RequestSample` queues the caller's token (at most
//! [`MAX_PENDING_REQUESTS`]). While the stream runs, a thread wakes at the
//! negotiated frame rate on a high-resolution waitable timer; at each tick
//! it beats the ring's reader heartbeat and, when a request is pending,
//! answers it with one sample: the latest ring frame, the last good frame
//! or the placeholder (`shared::feed`). Due times come from
//! `shared::pacing::Pacer`, so they do not drift and a late thread
//! resynchronises instead of bursting.
//!
//! The thread holds only the event queue and shared state, never a COM
//! reference to the stream or source, so the final `Release` of either can
//! never run on it (it does release the request tokens, which belong to
//! the pipeline). It is joined by `stop`, `shutdown` and `Drop`, before
//! the stream's object count is released, so `DllCanUnloadNow` cannot let
//! the DLL unload under it.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;

use windows::Win32::Foundation::{E_OUTOFMEMORY, E_UNEXPECTED, S_OK};
use windows::Win32::Media::MediaFoundation::{
    IMFAsyncCallback, IMFAsyncResult, IMFAttributes, IMFMediaEvent, IMFMediaEventGenerator_Impl,
    IMFMediaEventQueue, IMFMediaSource, IMFMediaStream2, IMFMediaStream2_Impl, IMFMediaStream_Impl,
    IMFStreamDescriptor, MEMediaSample, MEStreamStarted, MEStreamStopped, MFGetSystemTime,
    MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS, MF_E_INVALID_STATE_TRANSITION,
    MF_E_MEDIA_SOURCE_WRONGSTATE, MF_E_NOTACCEPTING, MF_E_SHUTDOWN, MF_STREAM_STATE,
    MF_STREAM_STATE_PAUSED, MF_STREAM_STATE_RUNNING, MF_STREAM_STATE_STOPPED,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows_core::{implement, IUnknown, Ref, Weak, GUID, HRESULT};

use crate::clock::{now_100ns, Sleeper, StopSignal, Wake};
use crate::com::{event_type, LiveObject, Shared};
use crate::events::EventGenerator;
use crate::ring_reader::RingMemory;
use crate::sample;
use crate::shared::feed::Feed;
use crate::shared::formats::MediaFormat;
use crate::shared::pacing::{Pace, Pacer};
use crate::shared::ring::RingReader;

/// Most sample requests kept waiting.
pub(crate) const MAX_PENDING_REQUESTS: usize = 8;

/// The ring as shared by the source (which requests formats) and the
/// pacing thread (which beats the heartbeat and reads frames).
pub(crate) type SharedRing = Arc<Mutex<RingReader<RingMemory>>>;

fn unexpected() -> windows_core::Error {
    E_UNEXPECTED.into()
}

/// A pending request's token; requests may carry none.
type Token = Option<Shared<IUnknown>>;

/// State shared with the pacing thread.
#[derive(Debug)]
struct StreamShared {
    queue: Shared<IMFMediaEventQueue>,
    state: Mutex<StreamState>,
}

#[derive(Debug, Default)]
struct StreamState {
    /// Between start and stop, and not stopped with `SetStreamState`.
    running: bool,
    tokens: VecDeque<Token>,
}

impl StreamShared {
    fn lock(&self) -> windows_core::Result<MutexGuard<'_, StreamState>> {
        self.state.lock().map_err(|_| unexpected())
    }

    /// Whether the stream runs, and the next pending token if any.
    fn next_request(&self) -> (bool, Option<Token>) {
        match self.lock() {
            Ok(mut state) => {
                let token = if state.running {
                    state.tokens.pop_front()
                } else {
                    None
                };
                (state.running, token)
            }
            Err(_) => (false, None),
        }
    }

    /// Put back a token whose sample could not be built; it is retried at
    /// the next tick.
    fn retry(&self, token: Token) {
        if let Ok(mut state) = self.lock() {
            if state.running {
                state.tokens.push_front(token);
            }
        }
    }

    fn deliver(&self, feed: &Feed, token: Token) {
        let format = feed.format();
        let duration = format
            .frame_interval()
            .and_then(|interval| i64::try_from(interval).ok())
            .unwrap_or(0);
        // SAFETY: a plain call; the time is QPC-based, as Frame Server
        // requires.
        let time = unsafe { MFGetSystemTime() };
        let token_ref = token.as_ref().map(|token| &token.0);
        match sample::build(&format, feed.frame(), time, duration, token_ref) {
            Ok(sample) => {
                // SAFETY: the queue takes its own reference to the sample.
                let _ = unsafe {
                    self.queue.QueueEventParamUnk(
                        event_type(MEMediaSample),
                        &GUID::zeroed(),
                        S_OK,
                        &sample,
                    )
                };
            }
            Err(_) => self.retry(token),
        }
    }
}

/// The pacing thread of a running stream.
#[derive(Debug)]
struct Pacing {
    stop: Arc<StopSignal>,
    thread: JoinHandle<()>,
}

impl Pacing {
    fn join(self) {
        self.stop.raise();
        // A panic inside the thread cannot happen (panics are denied, and
        // the release profile aborts); the join result carries nothing.
        let _ = self.thread.join();
    }
}

fn run(
    shared: &StreamShared,
    ring: Option<&SharedRing>,
    mut feed: Feed,
    stop: &StopSignal,
    sleeper: &Sleeper,
) {
    let format = feed.format();
    let Some(mut pacer) = Pacer::new(now_100ns(), format.fps_num, format.fps_den) else {
        return;
    };
    while !stop.is_raised() {
        match pacer.poll(now_100ns()) {
            Pace::Wait(delay) => {
                if sleeper.sleep(delay, stop) == Wake::Stop {
                    break;
                }
            }
            Pace::Deliver { .. } => {
                let now = now_100ns();
                let (running, token) = shared.next_request();
                if let Some(Ok(reader)) = ring.map(|ring| ring.lock()) {
                    // Beat only while running: a stream stopped with
                    // SetStreamState lets the writer go idle after 1 s.
                    if running {
                        reader.heartbeat(now);
                    }
                    if token.is_some() {
                        feed.update(Some(&*reader), now);
                    }
                } else if token.is_some() {
                    feed.update(None::<&RingReader<RingMemory>>, now);
                }
                if let Some(token) = token {
                    shared.deliver(&feed, token);
                }
            }
        }
    }
}

#[implement(IMFMediaStream2)]
pub(crate) struct MediaStream {
    queue: Shared<IMFMediaEventQueue>,
    descriptor: Shared<IMFStreamDescriptor>,
    attributes: Shared<IMFAttributes>,
    /// The source, weakly: the source owns the stream.
    parent: OnceLock<Shared<Weak<IMFMediaSource>>>,
    shared: Arc<StreamShared>,
    pacing: Mutex<Option<Pacing>>,
    shut_down: AtomicBool,
    _live: LiveObject,
}

impl MediaStream {
    pub(crate) fn new(
        queue: IMFMediaEventQueue,
        descriptor: IMFStreamDescriptor,
        attributes: IMFAttributes,
    ) -> Self {
        let queue = Shared(queue);
        Self {
            shared: Arc::new(StreamShared {
                queue: queue.clone(),
                state: Mutex::new(StreamState::default()),
            }),
            queue,
            descriptor: Shared(descriptor),
            attributes: Shared(attributes),
            parent: OnceLock::new(),
            pacing: Mutex::new(None),
            shut_down: AtomicBool::new(false),
            _live: LiveObject::new(),
        }
    }

    /// Set the owning source once, after it is created.
    pub(crate) fn set_parent(&self, parent: Weak<IMFMediaSource>) {
        let _ = self.parent.set(Shared(parent));
    }

    /// The stream's attribute store (`IMFMediaSourceEx::GetStreamAttributes`).
    pub(crate) fn attributes(&self) -> IMFAttributes {
        self.attributes.0.clone()
    }

    fn generator(&self) -> EventGenerator<'_> {
        EventGenerator {
            queue: &self.queue,
            shut_down: &self.shut_down,
        }
    }

    /// Stop and join the pacing thread, if any. The lock on the handle is
    /// released before joining.
    fn join_pacing(&self) {
        let pacing = self.pacing.lock().ok().and_then(|mut pacing| pacing.take());
        if let Some(pacing) = pacing {
            pacing.join();
        }
    }

    /// Flush pending requests and mark the stream stopped.
    fn halt(&self) -> windows_core::Result<()> {
        let mut state = self.shared.lock()?;
        state.running = false;
        state.tokens.clear();
        Ok(())
    }

    /// Start (or restart) streaming `format`, reading `ring`: the pacing
    /// thread runs and requests are accepted. [`Self::announce_start`]
    /// then tells Frame Server.
    pub(crate) fn start(
        &self,
        format: MediaFormat,
        ring: Option<SharedRing>,
    ) -> windows_core::Result<()> {
        if self.shut_down.load(Ordering::SeqCst) {
            return Err(MF_E_SHUTDOWN.into());
        }
        self.join_pacing();
        self.halt()?;
        let feed = Feed::new(format, now_100ns()).ok_or_else(unexpected)?;
        let stop = Arc::new(StopSignal::new()?);
        let sleeper = Sleeper::new()?;
        self.shared.lock()?.running = true;
        let shared = Arc::clone(&self.shared);
        let thread_stop = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("openrecord-camera-pacing".into())
            .spawn(move || run(&shared, ring.as_ref(), feed, &thread_stop, &sleeper));
        let Ok(thread) = thread else {
            self.halt()?;
            return Err(E_OUTOFMEMORY.into());
        };
        *self.pacing.lock().map_err(|_| unexpected())? = Some(Pacing { stop, thread });
        Ok(())
    }

    /// Queue `MEStreamStarted` with `start_time`, once the source has
    /// queued its own events (the order of the Frame Server sample).
    pub(crate) fn announce_start(&self, start_time: &PROPVARIANT) -> windows_core::Result<()> {
        // SAFETY: the value is a valid PROPVARIANT the queue copies.
        unsafe {
            self.queue.QueueEventParamVar(
                event_type(MEStreamStarted),
                &GUID::zeroed(),
                S_OK,
                std::ptr::from_ref(start_time),
            )
        }
    }

    /// Stop streaming without telling the pipeline (the stream was
    /// deselected).
    pub(crate) fn deselect(&self) -> windows_core::Result<()> {
        self.join_pacing();
        self.halt()
    }

    /// Stop streaming, drop pending requests and queue `MEStreamStopped`.
    pub(crate) fn stop(&self) -> windows_core::Result<()> {
        if self.shut_down.load(Ordering::SeqCst) {
            return Err(MF_E_SHUTDOWN.into());
        }
        self.join_pacing();
        self.halt()?;
        // SAFETY: a plain call on a live queue, with no value.
        unsafe {
            self.queue.QueueEventParamVar(
                event_type(MEStreamStopped),
                &GUID::zeroed(),
                S_OK,
                std::ptr::null(),
            )
        }
    }

    /// Stop for good: join the thread, drop requests, shut the queue down
    /// (which releases the events it still holds).
    pub(crate) fn shutdown(&self) {
        self.shut_down.store(true, Ordering::SeqCst);
        self.join_pacing();
        let _ = self.halt();
        // SAFETY: a plain call on a live queue.
        let _ = unsafe { self.queue.Shutdown() };
    }
}

impl Drop for MediaStream {
    fn drop(&mut self) {
        // The source normally shut the stream down already; this covers a
        // pipeline that released it without doing so.
        self.join_pacing();
    }
}

impl IMFMediaEventGenerator_Impl for MediaStream_Impl {
    fn GetEvent(
        &self,
        flags: MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS,
    ) -> windows_core::Result<IMFMediaEvent> {
        self.generator().get_event(flags)
    }

    fn BeginGetEvent(
        &self,
        callback: Ref<'_, IMFAsyncCallback>,
        state: Ref<'_, IUnknown>,
    ) -> windows_core::Result<()> {
        self.generator().begin_get_event(callback, state)
    }

    fn EndGetEvent(&self, result: Ref<'_, IMFAsyncResult>) -> windows_core::Result<IMFMediaEvent> {
        self.generator().end_get_event(result)
    }

    fn QueueEvent(
        &self,
        met: u32,
        extended_type: *const GUID,
        status: HRESULT,
        value: *const PROPVARIANT,
    ) -> windows_core::Result<()> {
        self.generator()
            .queue_event(met, extended_type, status, value)
    }
}

impl IMFMediaStream_Impl for MediaStream_Impl {
    fn GetMediaSource(&self) -> windows_core::Result<IMFMediaSource> {
        if self.shut_down.load(Ordering::SeqCst) {
            return Err(MF_E_SHUTDOWN.into());
        }
        self.parent
            .get()
            .and_then(|parent| parent.0.upgrade())
            .ok_or_else(|| MF_E_SHUTDOWN.into())
    }

    fn GetStreamDescriptor(&self) -> windows_core::Result<IMFStreamDescriptor> {
        if self.shut_down.load(Ordering::SeqCst) {
            return Err(MF_E_SHUTDOWN.into());
        }
        Ok(self.descriptor.0.clone())
    }

    fn RequestSample(&self, token: Ref<'_, IUnknown>) -> windows_core::Result<()> {
        if self.shut_down.load(Ordering::SeqCst) {
            return Err(MF_E_SHUTDOWN.into());
        }
        let mut state = self.shared.lock()?;
        if !state.running {
            return Err(MF_E_MEDIA_SOURCE_WRONGSTATE.into());
        }
        if state.tokens.len() >= MAX_PENDING_REQUESTS {
            return Err(MF_E_NOTACCEPTING.into());
        }
        state.tokens.push_back(token.cloned().map(Shared));
        Ok(())
    }
}

impl IMFMediaStream2_Impl for MediaStream_Impl {
    fn SetStreamState(&self, value: MF_STREAM_STATE) -> windows_core::Result<()> {
        if self.shut_down.load(Ordering::SeqCst) {
            return Err(MF_E_SHUTDOWN.into());
        }
        let started = self.pacing.lock().map_err(|_| unexpected())?.is_some();
        let mut state = self.shared.lock()?;
        match value {
            MF_STREAM_STATE_RUNNING if started => state.running = true,
            MF_STREAM_STATE_STOPPED => {
                state.running = false;
                state.tokens.clear();
            }
            // Running before the source started, or paused (Frame Server
            // sources do not pause).
            MF_STREAM_STATE_RUNNING | MF_STREAM_STATE_PAUSED => {
                return Err(MF_E_INVALID_STATE_TRANSITION.into())
            }
            _ => return Err(windows::Win32::Foundation::E_INVALIDARG.into()),
        }
        Ok(())
    }

    fn GetStreamState(&self) -> windows_core::Result<MF_STREAM_STATE> {
        if self.shut_down.load(Ordering::SeqCst) {
            return Err(MF_E_SHUTDOWN.into());
        }
        let running = self.shared.lock()?.running;
        Ok(if running {
            MF_STREAM_STATE_RUNNING
        } else {
            MF_STREAM_STATE_STOPPED
        })
    }
}
