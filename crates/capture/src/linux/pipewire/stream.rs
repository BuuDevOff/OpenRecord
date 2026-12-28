//! One video stream of PipeWire, shared by every capture of its source.
//!
//! PipeWire's own thread keeps the newest picture and gives the older ones
//! back; it never waits for a consumer. A second thread copies that
//! picture, when a capture is due for one, and hands it over. So a source
//! that sends 144 pictures a second costs the captures of a scene at 30
//! no more than 30 copies, and each capture may have its own rate, region
//! and pointer.

use std::ffi::{c_char, c_int, c_void, CStr};
use std::fmt;
use std::os::fd::{IntoRawFd as _, OwnedFd};
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use openrecord_application::ports::capture::{CaptureEvent, CaptureRegion};
use openrecord_media_core::MediaClock;

use super::buffer::{self, cursor_bytes, PointerNotes, CROP_BYTES, META_CROP, META_CURSOR};
use super::pod;
use super::sys::{
    library, Library, Opaque, PwBuffer, SpaHook, StreamEvents, DIRECTION_INPUT, FLAG_AUTOCONNECT,
    FLAG_DONT_RECONNECT, FLAG_MAP_BUFFERS, STATE_ERROR, STATE_UNCONNECTED,
};
use crate::linux::output::Output;
use crate::linux::pacing::{nanos, Pacer};
use crate::linux::pixels::{frame, Order, Picture};
use crate::linux::pointer::{self, PointerShape};

/// Why there is no stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::linux) enum Failure {
    /// The PipeWire library is not installed.
    NotInstalled,
    /// PipeWire does not answer, or refused.
    Refused,
    /// The source ended.
    Ended,
    /// No format was agreed on in time.
    NoFormat,
}

/// A buffer this side holds, with the picture in it.
struct Held {
    buffer: *mut PwBuffer,
    /// The picture, whose memory stays as long as the buffer is held.
    picture: Picture<'static>,
}

/// The pointer over the source.
#[derive(Clone, Default)]
struct Pointer {
    shape: Arc<PointerShape>,
    at: Option<(i32, i32)>,
    /// Counts the changes.
    change: u64,
}

/// A copy of a picture of the source.
#[derive(Clone)]
struct Copied {
    pixels: Arc<[u8]>,
    size: (u32, u32),
    /// Its number among the pictures.
    number: u64,
}

/// One capture fed by the stream.
struct Subscriber {
    id: u64,
    output: Arc<Output>,
    pacer: Pacer,
    draws_pointer: bool,
    /// The last picture and pointer it was given.
    picture: u64,
    pointer: u64,
}

#[derive(Default)]
struct State {
    /// The agreed order and size.
    format: Option<(Order, (u32, u32))>,
    held: Option<Held>,
    /// Pictures received.
    pictures: u64,
    copied: Option<Copied>,
    pointer: Pointer,
    subscribers: Vec<Subscriber>,
    subscribed: u64,
    ended: bool,
    stopping: bool,
}

// SAFETY: the pointers in `held` belong to a buffer of the stream, which
// stays until `on_remove_buffer`, and that one waits for the state's lock.
unsafe impl Send for State {}

impl State {
    /// The number of the newest picture that can be handed over, 0 when
    /// there is none.
    fn newest(&self) -> u64 {
        match (&self.held, &self.copied) {
            (Some(_), _) => self.pictures,
            (None, Some(copied)) => copied.number,
            (None, None) => 0,
        }
    }

    /// The newest picture, copied if it was not yet.
    fn copy(&mut self) -> Option<Copied> {
        let newest = self.newest();
        if self
            .copied
            .as_ref()
            .is_none_or(|copied| copied.number != newest)
        {
            let picture = self.held.as_ref()?.picture;
            self.copied = Some(Copied {
                pixels: picture.copy()?,
                size: picture.size,
                number: newest,
            });
        }
        self.copied.clone()
    }

    fn note_pointer(&mut self, notes: PointerNotes) {
        let mut changed = self.pointer.at != notes.at;
        self.pointer.at = notes.at;
        if let Some(shape) = notes.shape {
            changed |= *self.pointer.shape != shape;
            self.pointer.shape = Arc::new(shape);
        }
        self.pointer.change += u64::from(changed);
    }

    /// Who is to be given something at `now`, and how long the others that
    /// have something to get must wait.
    fn due(&mut self, now: i64) -> (Vec<(Arc<Output>, bool)>, Option<Duration>) {
        let (newest, pointer) = (self.newest(), self.pointer.change);
        let (mut due, mut wait) = (Vec::new(), None::<Duration>);
        if newest == 0 {
            return (due, wait);
        }
        for subscriber in &mut self.subscribers {
            let moved = subscriber.draws_pointer && subscriber.pointer != pointer;
            if subscriber.picture == newest && !moved {
                continue;
            }
            let left = subscriber.pacer.wait(now);
            if left.is_zero() {
                subscriber.pacer.taken(now);
                subscriber.picture = newest;
                subscriber.pointer = pointer;
                due.push((Arc::clone(&subscriber.output), subscriber.draws_pointer));
            } else {
                wait = Some(wait.map_or(left, |wait| wait.min(left)));
            }
        }
        (due, wait)
    }
}

/// What the callbacks, the thread that copies and the captures share.
struct Shared {
    library: &'static Library,
    /// The stream, null until it is made.
    stream: AtomicPtr<Opaque>,
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Give `buffer` back to be filled again. Only from PipeWire's thread.
    fn give_back(&self, buffer: *mut PwBuffer) {
        let stream = self.stream.load(Ordering::Acquire);
        // SAFETY: a buffer taken from this stream and given back once, on
        // the thread the library asks for.
        unsafe { (self.library.pw_stream_queue_buffer)(stream, buffer) };
    }

    /// The loop of the thread that hands pictures over.
    fn hand_over(&self, clock: &dyn MediaClock) {
        let mut state = self.state();
        while !state.stopping {
            if state.ended {
                for subscriber in state.subscribers.drain(..) {
                    subscriber.output.emit(CaptureEvent::SourceClosed);
                }
            }
            let now = nanos(clock);
            let (due, wait) = state.due(now);
            if due.is_empty() {
                state = match wait {
                    None => self
                        .changed
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner),
                    Some(wait) => {
                        let waited = self.changed.wait_timeout(state, wait);
                        waited.unwrap_or_else(PoisonError::into_inner).0
                    }
                };
                continue;
            }
            let copied = state.copy();
            let pointer = state.pointer.clone();
            drop(state);
            if let Some(copied) = copied {
                for (output, draws_pointer) in due {
                    let pointer = draws_pointer.then_some(&pointer);
                    deliver(&output, &copied, pointer, now);
                }
            }
            state = self.state();
        }
    }
}

/// Hand `output` its part of `copied`, with `pointer` drawn in.
fn deliver(output: &Output, copied: &Copied, pointer: Option<&Pointer>, now: i64) {
    let Some(area) = output.area(copied.size) else {
        return;
    };
    let size = (area.width, area.height);
    let pointer = pointer.and_then(|pointer| {
        let at = pointer.at?;
        let at = (
            at.0.checked_sub(i32::try_from(area.x).ok()?)?,
            at.1.checked_sub(i32::try_from(area.y).ok()?)?,
        );
        pointer::touches(&pointer.shape, at, size).then_some((&pointer.shape, at))
    });
    let whole = area == CaptureRegion::whole(copied.size.0, copied.size.1);
    let pixels = if whole && pointer.is_none() {
        Some(Arc::clone(&copied.pixels))
    } else {
        let stride = copied.size.0 as usize * 4;
        let start = area.y as usize * stride + area.x as usize * 4;
        let part = Picture {
            bytes: copied.pixels.get(start..).unwrap_or_default(),
            stride,
            size,
            order: Order::Bgr,
        };
        part.copy()
    };
    let Some(mut pixels) = pixels else {
        return;
    };
    if let Some((shape, at)) = pointer {
        // Just copied, so nothing else holds it.
        if let Some(pixels) = Arc::get_mut(&mut pixels) {
            pointer::draw(pixels, size, shape, at);
        }
    }
    output.submit(frame(pixels, size, now));
}

/// What the callbacks were given back.
///
/// # Safety
///
/// `data` must be the address registered with the listener, whose
/// [`Shared`] outlives the stream.
unsafe fn shared<'a>(data: *mut c_void) -> &'a Shared {
    // SAFETY: as asked of the caller.
    unsafe { &*data.cast::<Shared>() }
}

unsafe extern "C" fn on_state_changed(data: *mut c_void, _: c_int, state: c_int, _: *const c_char) {
    if matches!(state, STATE_ERROR | STATE_UNCONNECTED) {
        // SAFETY: called by the library with the listener's data.
        let shared = unsafe { shared(data) };
        shared.state().ended = true;
        shared.changed.notify_all();
    }
}

unsafe extern "C" fn on_param_changed(data: *mut c_void, id: u32, param: *const u32) {
    if id != pod::PARAM_FORMAT || param.is_null() {
        return;
    }
    // SAFETY: called by the library with the listener's data.
    let shared = unsafe { shared(data) };
    // SAFETY: a parameter starts with the size of what follows its two
    // first words, and is that long.
    let words = unsafe {
        let size = param.read() as usize;
        std::slice::from_raw_parts(param, 2 + size / 4)
    };
    let format =
        pod::parse_format(words).and_then(|(format, size)| Some((buffer::order_of(format)?, size)));
    shared.state().format = format;
    if format.is_none() {
        return;
    }
    shared.changed.notify_all();
    let notes = [
        pod::buffers(),
        pod::meta(META_CROP, (CROP_BYTES, CROP_BYTES, CROP_BYTES)),
        pod::meta(
            META_CURSOR,
            (cursor_bytes(64), cursor_bytes(1), cursor_bytes(256)),
        ),
    ];
    let mut params = notes.each_ref().map(Vec::as_ptr);
    let stream = shared.stream.load(Ordering::Acquire);
    // SAFETY: the stream that calls, on its thread; the parameters are
    // copied during the call. The state is not locked: buffers may go.
    unsafe { (shared.library.pw_stream_update_params)(stream, params.as_mut_ptr(), 3) };
}

unsafe extern "C" fn on_remove_buffer(data: *mut c_void, buffer: *mut PwBuffer) {
    // SAFETY: called by the library with the listener's data.
    let mut state = unsafe { shared(data) }.state();
    if state
        .held
        .as_ref()
        .is_some_and(|held| ptr::eq(held.buffer, buffer))
    {
        // Its memory goes with it: a picture not handed over is copied.
        state.copy();
        state.held = None;
    }
}

unsafe extern "C" fn on_process(data: *mut c_void) {
    // SAFETY: called by the library with the listener's data.
    let shared = unsafe { shared(data) };
    let stream = shared.stream.load(Ordering::Acquire);
    let mut state = shared.state();
    loop {
        // SAFETY: the stream that calls, on its thread.
        let buffer = unsafe { (shared.library.pw_stream_dequeue_buffer)(stream) };
        if buffer.is_null() {
            break;
        }
        // SAFETY: held from here until it is given back or removed, which
        // ends every use of its picture.
        let content: Option<&'static _> = unsafe { (*buffer).buffer.as_ref() };
        // SAFETY: as above.
        if let Some(notes) = content.and_then(|content| unsafe { buffer::pointer(content) }) {
            state.note_pointer(notes);
        }
        let picture = content.zip(state.format).and_then(|(content, format)| {
            // SAFETY: as above.
            unsafe { buffer::picture(content, format.1, format.0) }
        });
        let Some(picture) = picture else {
            shared.give_back(buffer);
            continue;
        };
        state.pictures += 1;
        if let Some(older) = state.held.replace(Held { buffer, picture }) {
            shared.give_back(older.buffer);
        }
    }
    drop(state);
    shared.changed.notify_all();
}

static EVENTS: StreamEvents = StreamEvents {
    version: 2,
    destroy: None,
    state_changed: Some(on_state_changed),
    control_info: None,
    io_changed: None,
    param_changed: Some(on_param_changed),
    add_buffer: None,
    remove_buffer: Some(on_remove_buffer),
    process: Some(on_process),
    drained: None,
    command: None,
    trigger_done: None,
};

const NAME: &CStr = c"Open Record";
const PROPERTIES: &CStr = c"{ media.type = Video media.category = Capture media.role = Screen }";

/// The library's objects behind a stream, freed in order.
struct Objects {
    library: &'static Library,
    thread_loop: *mut Opaque,
    context: *mut Opaque,
    core: *mut Opaque,
    stream: *mut Opaque,
    listener: Box<SpaHook>,
}

// SAFETY: made on one thread and freed on one, with the library's own
// thread stopped; nothing else uses them.
unsafe impl Send for Objects {}
// SAFETY: shared references reach nothing.
unsafe impl Sync for Objects {}

impl Objects {
    fn new(library: &'static Library) -> Self {
        Self {
            library,
            thread_loop: ptr::null_mut(),
            context: ptr::null_mut(),
            core: ptr::null_mut(),
            stream: ptr::null_mut(),
            listener: Box::new(SpaHook::new()),
        }
    }

    /// Connect to `remote` and receive from the node `node`.
    fn connect(&mut self, remote: OwnedFd, node: u32, shared: &Arc<Shared>) -> Option<()> {
        let library = self.library;
        let made = |object: *mut Opaque| (!object.is_null()).then_some(object);
        // SAFETY: the calls the library's documentation gives, in its
        // order, on objects just made and checked. Its thread starts last,
        // so nothing runs meanwhile. The listener, the events and `shared`
        // outlive the stream: `Drop` destroys it first.
        unsafe {
            self.thread_loop = made((library.pw_thread_loop_new)(NAME.as_ptr(), ptr::null()))?;
            let main = (library.pw_thread_loop_get_loop)(self.thread_loop);
            self.context = made((library.pw_context_new)(main, ptr::null_mut(), 0))?;
            // The library closes the descriptor.
            self.core = made((library.pw_context_connect_fd)(
                self.context,
                remote.into_raw_fd(),
                ptr::null_mut(),
                0,
            ))?;
            let properties = (library.pw_properties_new_string)(PROPERTIES.as_ptr());
            self.stream = made((library.pw_stream_new)(
                self.core,
                NAME.as_ptr(),
                properties,
            ))?;
            shared.stream.store(self.stream, Ordering::Release);
            (library.pw_stream_add_listener)(
                self.stream,
                &raw mut *self.listener,
                &raw const EVENTS,
                Arc::as_ptr(shared).cast_mut().cast(),
            );
            let formats = pod::formats();
            let mut params = [formats.as_ptr()];
            let connected = (library.pw_stream_connect)(
                self.stream,
                DIRECTION_INPUT,
                node,
                FLAG_AUTOCONNECT | FLAG_MAP_BUFFERS | FLAG_DONT_RECONNECT,
                params.as_mut_ptr(),
                1,
            );
            (connected >= 0 && (library.pw_thread_loop_start)(self.thread_loop) >= 0).then_some(())
        }
    }
}

impl Drop for Objects {
    fn drop(&mut self) {
        let library = self.library;
        // SAFETY: each object was made by `connect` and is freed once,
        // what uses it first, after the thread has ended.
        unsafe {
            if !self.thread_loop.is_null() {
                (library.pw_thread_loop_stop)(self.thread_loop);
            }
            if !self.stream.is_null() {
                (library.pw_stream_destroy)(self.stream);
            }
            if !self.core.is_null() {
                (library.pw_core_disconnect)(self.core);
            }
            if !self.context.is_null() {
                (library.pw_context_destroy)(self.context);
            }
            if !self.thread_loop.is_null() {
                (library.pw_thread_loop_destroy)(self.thread_loop);
            }
        }
    }
}

/// A running stream.
pub(in crate::linux) struct VideoStream {
    /// Freed before `shared`, which its callbacks use.
    objects: Option<Objects>,
    shared: Arc<Shared>,
    copier: Option<JoinHandle<()>>,
}

impl fmt::Debug for VideoStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VideoStream").finish_non_exhaustive()
    }
}

impl VideoStream {
    /// Receive the pictures of the node `node` through `remote`, the
    /// connection the portal opened, stamped on `clock` as they are handed
    /// over.
    pub(in crate::linux) fn connect(
        remote: OwnedFd,
        node: u32,
        clock: Arc<dyn MediaClock>,
    ) -> Result<Self, Failure> {
        let library = library().ok_or(Failure::NotInstalled)?;
        let shared = Arc::new(Shared {
            library,
            stream: AtomicPtr::new(ptr::null_mut()),
            state: Mutex::default(),
            changed: Condvar::new(),
        });
        let mut objects = Objects::new(library);
        objects
            .connect(remote, node, &shared)
            .ok_or(Failure::Refused)?;
        let copier = {
            let shared = Arc::clone(&shared);
            std::thread::Builder::new()
                .name("openrecord-pipewire-capture".into())
                .spawn(move || shared.hand_over(clock.as_ref()))
                .map_err(|_| Failure::Refused)?
        };
        Ok(Self {
            objects: Some(objects),
            shared,
            copier: Some(copier),
        })
    }

    /// Wait until the format is agreed on, and give the size of the
    /// pictures.
    pub(in crate::linux) fn wait_for_format(&self, limit: Duration) -> Result<(u32, u32), Failure> {
        let end = Instant::now() + limit;
        let mut state = self.shared.state();
        loop {
            if state.ended {
                return Err(Failure::Ended);
            }
            if let Some(size) = state.size() {
                return Ok(size);
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Failure::NoFormat);
            }
            let waited = self.shared.changed.wait_timeout(state, left);
            state = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// The size of the pictures, once agreed on.
    pub(in crate::linux) fn size(&self) -> Option<(u32, u32)> {
        self.shared.state().size()
    }

    /// Whether the source ended.
    pub(in crate::linux) fn has_ended(&self) -> bool {
        self.shared.state().ended
    }

    /// The source ended: every capture of it is told.
    pub(in crate::linux) fn end(&self) {
        self.shared.state().ended = true;
        self.shared.changed.notify_all();
    }

    /// Hand `output` the newest picture at once, then those that come, at
    /// the pace of `pacer`.
    pub(in crate::linux) fn subscribe(
        &self,
        output: Arc<Output>,
        pacer: Pacer,
        draws_pointer: bool,
    ) -> Subscription {
        let mut state = self.shared.state();
        state.subscribed += 1;
        let id = state.subscribed;
        state.subscribers.push(Subscriber {
            id,
            output,
            pacer,
            draws_pointer,
            picture: 0,
            pointer: 0,
        });
        drop(state);
        self.shared.changed.notify_all();
        Subscription {
            shared: Arc::clone(&self.shared),
            id,
        }
    }
}

impl State {
    /// The size of the pictures: of the newest one, or as agreed.
    fn size(&self) -> Option<(u32, u32)> {
        let newest = self.held.as_ref().map(|held| held.picture.size);
        newest.or(self.format.map(|(_, size)| size))
    }
}

impl Drop for VideoStream {
    fn drop(&mut self) {
        self.shared.state().stopping = true;
        self.shared.changed.notify_all();
        if let Some(copier) = self.copier.take() {
            let _ = copier.join();
        }
        drop(self.objects.take());
    }
}

/// A capture's place in a stream, given up when dropped.
pub(in crate::linux) struct Subscription {
    shared: Arc<Shared>,
    id: u64,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let mut state = self.shared.state();
        state
            .subscribers
            .retain(|subscriber| subscriber.id != self.id);
    }
}
