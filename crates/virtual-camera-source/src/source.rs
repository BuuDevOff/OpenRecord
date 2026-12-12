//! The camera media source: `IMFMediaSourceEx`, `IKsControl` and
//! `IMFGetService`, the interfaces the Frame Server documentation lists for
//! a custom media source.
//!
//! - One stream (id 0) with the 12 media types of `shared::formats`,
//!   1920x1080 NV12 at 30 fps first. The table is static because the
//!   source is enumerated whether or not Open Record runs.
//! - A live source: `GetCharacteristics` reports `MFMEDIASOURCE_IS_LIVE`;
//!   `Pause` returns `MF_E_INVALID_STATE_TRANSITION`; no seek, no end of
//!   stream events.
//! - The constructor does no work besides building descriptors: the frame
//!   ring is created on the first `Start`. Frame Server also instantiates
//!   the source to publish its sensor group, without starting it, and the
//!   documentation asks to defer work to `Start`.
//! - `Start` queues `MESourceStarted`, then `MENewStream` (first start) or
//!   `MEUpdatedStream` on the source queue, and `MEStreamStarted` on the
//!   stream's own queue, in the order of the Frame Server documentation's
//!   sample. `Stop` queues `MEStreamStopped` and `MESourceStopped`.
//! - After `Shutdown`, every method returns `MF_E_SHUTDOWN`.
//! - No camera controls: `IKsControl` answers
//!   `HRESULT_FROM_WIN32(ERROR_SET_NOT_FOUND)`; no services:
//!   `MF_E_UNSUPPORTED_SERVICE`. `SetD3DManager` is accepted and ignored,
//!   since samples are in system memory.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use core::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use windows::Win32::Foundation::{
    ERROR_SET_NOT_FOUND, E_INVALIDARG, E_POINTER, E_UNEXPECTED, S_OK,
};
use windows::Win32::Media::KernelStreaming::{
    IKsControl, IKsControl_Impl, KSIDENTIFIER, PINNAME_VIDEO_CAPTURE,
};
use windows::Win32::Media::MediaFoundation::{
    IMFAsyncCallback, IMFAsyncResult, IMFAttributes, IMFGetService, IMFGetService_Impl,
    IMFMediaEvent, IMFMediaEventGenerator_Impl, IMFMediaEventQueue, IMFMediaSource,
    IMFMediaSourceEx, IMFMediaSourceEx_Impl, IMFMediaSource_Impl, IMFPresentationDescriptor,
    IMFStreamDescriptor, MENewStream, MESourceStarted, MESourceStopped, MEUpdatedStream,
    MFCreateAttributes, MFCreateEventQueue, MFCreatePresentationDescriptor,
    MFCreateStreamDescriptor, MFFrameSourceTypes_Color, MFGetSystemTime,
    MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS, MFMEDIASOURCE_IS_LIVE,
    MF_DEVICESTREAM_ATTRIBUTE_FRAMESOURCE_TYPES, MF_DEVICESTREAM_FRAMESERVER_SHARED,
    MF_DEVICESTREAM_STREAM_CATEGORY, MF_DEVICESTREAM_STREAM_ID, MF_E_INVALIDMEDIATYPE,
    MF_E_INVALIDSTREAMNUMBER, MF_E_INVALID_STATE_TRANSITION, MF_E_SHUTDOWN,
    MF_E_UNSUPPORTED_SERVICE, MF_E_UNSUPPORTED_TIME_FORMAT,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows_core::{implement, ComObject, IUnknown, Interface, Ref, BOOL, GUID, HRESULT};

use crate::clock::now_100ns;
use crate::com::{self, event_type, propvariant_i64, LiveObject, Shared};
use crate::events::EventGenerator;
use crate::media_types;
use crate::ring_reader::{self, RingTarget};
use crate::stream::{MediaStream, SharedRing};

/// The only stream's identifier.
const STREAM_ID: u32 = 0;

fn unexpected() -> windows_core::Error {
    E_UNEXPECTED.into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Stopped,
    Started,
}

#[derive(Debug)]
struct SourceState {
    phase: Phase,
    /// Whether the stream was selected at the previous start, which makes
    /// the next start send `MEUpdatedStream` instead of `MENewStream`.
    stream_was_selected: bool,
    /// The frame ring, created at the first start and kept until shutdown,
    /// so that Open Record's mapping keeps pointing at it.
    ring: Option<SharedRing>,
}

#[implement(IMFMediaSourceEx, IKsControl, IMFGetService)]
pub(crate) struct MediaSource {
    queue: Shared<IMFMediaEventQueue>,
    attributes: Shared<IMFAttributes>,
    descriptor: Shared<IMFPresentationDescriptor>,
    stream: ComObject<MediaStream>,
    target: RingTarget,
    state: Mutex<SourceState>,
    shut_down: AtomicBool,
    _live: LiveObject,
}

/// Set the stream attributes the Frame Server documentation requires
/// (category and id) and recommends (frame source type, shared mode).
fn set_stream_attributes(attributes: &IMFAttributes) -> windows_core::Result<()> {
    let color = u32::try_from(MFFrameSourceTypes_Color.0).unwrap_or(1);
    // SAFETY: plain calls on a live attribute store with constant keys.
    unsafe {
        attributes.SetGUID(&MF_DEVICESTREAM_STREAM_CATEGORY, &PINNAME_VIDEO_CAPTURE)?;
        attributes.SetUINT32(&MF_DEVICESTREAM_STREAM_ID, STREAM_ID)?;
        attributes.SetUINT32(&MF_DEVICESTREAM_FRAMESERVER_SHARED, 1)?;
        attributes.SetUINT32(&MF_DEVICESTREAM_ATTRIBUTE_FRAMESOURCE_TYPES, color)?;
    }
    Ok(())
}

fn new_attributes(capacity: u32) -> windows_core::Result<IMFAttributes> {
    let mut attributes = None;
    // SAFETY: `attributes` is a valid out-parameter.
    unsafe { MFCreateAttributes(&raw mut attributes, capacity) }?;
    attributes.ok_or_else(unexpected)
}

impl MediaSource {
    /// A source reading `target`, with its stream.
    pub(crate) fn create(target: RingTarget) -> windows_core::Result<ComObject<Self>> {
        let types = media_types::create_all()?;
        let default_type = types.first().cloned().flatten().ok_or_else(unexpected)?;
        // SAFETY: plain calls building descriptors from live media types.
        let (stream_descriptor, descriptor, source_queue, stream_queue) = unsafe {
            let stream_descriptor = MFCreateStreamDescriptor(STREAM_ID, &types)?;
            stream_descriptor
                .GetMediaTypeHandler()?
                .SetCurrentMediaType(&default_type)?;
            set_stream_attributes(&stream_descriptor.cast()?)?;
            let descriptor =
                MFCreatePresentationDescriptor(Some(&[Some(stream_descriptor.clone())]))?;
            descriptor.SelectStream(0)?;
            (
                stream_descriptor,
                descriptor,
                MFCreateEventQueue()?,
                MFCreateEventQueue()?,
            )
        };
        let stream_attributes = new_attributes(4)?;
        set_stream_attributes(&stream_attributes)?;
        let stream = ComObject::new(MediaStream::new(
            stream_queue,
            stream_descriptor,
            stream_attributes,
        ));
        let source = ComObject::new(Self {
            queue: Shared(source_queue),
            attributes: Shared(new_attributes(8)?),
            descriptor: Shared(descriptor),
            stream: stream.clone(),
            target,
            state: Mutex::new(SourceState {
                phase: Phase::Stopped,
                stream_was_selected: false,
                ring: None,
            }),
            shut_down: AtomicBool::new(false),
            _live: LiveObject::new(),
        });
        let interface: IMFMediaSource = source.to_interface::<IMFMediaSourceEx>().cast()?;
        stream.set_parent(interface.downgrade()?);
        Ok(source)
    }

    /// The source's attribute store, which receives the activation
    /// attributes.
    pub(crate) fn attributes(&self) -> &IMFAttributes {
        &self.attributes
    }

    pub(crate) fn is_shut_down(&self) -> bool {
        self.shut_down.load(Ordering::SeqCst)
    }

    fn check(&self) -> windows_core::Result<()> {
        if self.is_shut_down() {
            Err(MF_E_SHUTDOWN.into())
        } else {
            Ok(())
        }
    }

    fn lock(&self) -> windows_core::Result<MutexGuard<'_, SourceState>> {
        self.state.lock().map_err(|_| unexpected())
    }

    fn generator(&self) -> EventGenerator<'_> {
        EventGenerator {
            queue: &self.queue,
            shut_down: &self.shut_down,
        }
    }

    fn queue_source_event(
        &self,
        event: windows::Win32::Media::MediaFoundation::MF_EVENT_TYPE,
        value: *const PROPVARIANT,
    ) -> windows_core::Result<()> {
        // SAFETY: `value` is null or a valid PROPVARIANT the queue copies.
        unsafe {
            self.queue
                .QueueEventParamVar(event_type(event), &GUID::zeroed(), S_OK, value)
        }
    }

    /// Whether the caller's descriptor selects our stream, and the format
    /// it negotiated.
    fn selection(
        descriptor: &IMFPresentationDescriptor,
    ) -> windows_core::Result<Option<crate::shared::formats::MediaFormat>> {
        // SAFETY: plain reads from the caller's live descriptor.
        unsafe {
            let count = descriptor.GetStreamDescriptorCount()?;
            if count == 0 {
                return Err(E_INVALIDARG.into());
            }
            let mut format = None;
            for index in 0..count {
                let mut selected = BOOL::default();
                let mut stream: Option<IMFStreamDescriptor> = None;
                descriptor.GetStreamDescriptorByIndex(index, &raw mut selected, &raw mut stream)?;
                let stream = stream.ok_or_else(unexpected)?;
                if stream.GetStreamIdentifier()? != STREAM_ID {
                    return Err(MF_E_INVALIDSTREAMNUMBER.into());
                }
                if selected.as_bool() {
                    let current = stream.GetMediaTypeHandler()?.GetCurrentMediaType()?;
                    format = Some(
                        media_types::describe(&current)
                            .ok_or_else(|| windows_core::Error::from(MF_E_INVALIDMEDIATYPE))?,
                    );
                }
            }
            Ok(format)
        }
    }

    /// The ring, created on first use. A failure leaves the camera on the
    /// placeholder; the next start tries again.
    fn ring(&self, state: &mut SourceState) -> Option<SharedRing> {
        if state.ring.is_none() {
            state.ring = ring_reader::open(&self.target)
                .ok()
                .map(|reader| Arc::new(Mutex::new(reader)));
        }
        state.ring.clone()
    }
}

impl IMFMediaEventGenerator_Impl for MediaSource_Impl {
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

impl IMFMediaSource_Impl for MediaSource_Impl {
    fn GetCharacteristics(&self) -> windows_core::Result<u32> {
        self.check()?;
        u32::try_from(MFMEDIASOURCE_IS_LIVE.0).map_err(|_| unexpected())
    }

    fn CreatePresentationDescriptor(&self) -> windows_core::Result<IMFPresentationDescriptor> {
        self.check()?;
        // SAFETY: a plain call on our live descriptor.
        unsafe { self.descriptor.Clone() }
    }

    fn Start(
        &self,
        descriptor: Ref<'_, IMFPresentationDescriptor>,
        time_format: *const GUID,
        _start_position: *const PROPVARIANT,
    ) -> windows_core::Result<()> {
        self.check()?;
        let descriptor = descriptor.ok()?;
        // SAFETY: COM passes a null or readable GUID.
        if let Some(format) = unsafe { com::read_guid(time_format) } {
            if format != GUID::zeroed() {
                return Err(MF_E_UNSUPPORTED_TIME_FORMAT.into());
            }
        }
        let mut state = self.lock()?;
        // Again under the lock: a Shutdown that began meanwhile has set
        // the flag and waits for this lock before shutting the stream down.
        self.check()?;
        let format = MediaSource::selection(descriptor)?;
        // A live source starts "now": the start time is the QPC-based
        // system time, as in the Frame Server documentation's sample.
        // SAFETY: a plain call.
        let start_time = propvariant_i64(unsafe { MFGetSystemTime() });
        // SAFETY: plain calls on our live descriptor.
        unsafe {
            if format.is_some() {
                self.descriptor.SelectStream(0)?;
            } else {
                self.descriptor.DeselectStream(0)?;
            }
        }
        // The fallible work (ring, pacing thread) comes first, so that a
        // failed start queues no event. The events then follow the Frame
        // Server sample: MESourceStarted, MENewStream or MEUpdatedStream on
        // the source, then MEStreamStarted on the stream.
        let new_stream = if let Some(format) = format {
            let ring = self.ring(&mut state);
            if let Some(ring) = &ring {
                let mut reader = ring.lock().map_err(|_| unexpected())?;
                reader.request(&format, std::process::id());
                reader.set_streaming(true, now_100ns());
            }
            self.stream.start(format, ring)?;
            Some(if state.stream_was_selected {
                MEUpdatedStream
            } else {
                MENewStream
            })
        } else {
            self.stream.deselect()?;
            None
        };
        state.stream_was_selected = new_stream.is_some();
        state.phase = Phase::Started;
        self.queue_source_event(MESourceStarted, &raw const start_time)?;
        if let Some(event) = new_stream {
            let stream: IUnknown = self.stream.to_interface();
            // SAFETY: the queue takes its own reference to the stream.
            unsafe {
                self.queue
                    .QueueEventParamUnk(event_type(event), &GUID::zeroed(), S_OK, &stream)
            }?;
            self.stream.announce_start(&start_time)?;
        }
        Ok(())
    }

    fn Stop(&self) -> windows_core::Result<()> {
        self.check()?;
        let mut state = self.lock()?;
        self.check()?;
        if state.phase == Phase::Started && state.stream_was_selected {
            self.stream.stop()?;
        }
        if let Some(ring) = &state.ring {
            if let Ok(reader) = ring.lock() {
                reader.set_streaming(false, now_100ns());
            }
        }
        state.phase = Phase::Stopped;
        self.queue_source_event(MESourceStopped, std::ptr::null())
    }

    fn Pause(&self) -> windows_core::Result<()> {
        self.check()?;
        Err(MF_E_INVALID_STATE_TRANSITION.into())
    }

    fn Shutdown(&self) -> windows_core::Result<()> {
        if self.shut_down.swap(true, Ordering::SeqCst) {
            return Err(MF_E_SHUTDOWN.into());
        }
        // The stream is shut down under the state lock: a Start or Stop
        // already past its first check finishes first (and its pacing
        // thread is joined here), and a later one sees the flag. The
        // pacing thread never takes this lock, so joining it here cannot
        // deadlock.
        let mut state = self.state.lock().ok();
        self.stream.shutdown();
        if let Some(state) = state.as_mut() {
            if let Some(ring) = state.ring.take() {
                if let Ok(reader) = ring.lock() {
                    reader.set_streaming(false, now_100ns());
                }
            }
            state.phase = Phase::Stopped;
        }
        drop(state);
        // SAFETY: a plain call on our live queue; it releases the events it
        // still holds.
        unsafe { self.queue.Shutdown() }
    }
}

impl IMFMediaSourceEx_Impl for MediaSource_Impl {
    fn GetSourceAttributes(&self) -> windows_core::Result<IMFAttributes> {
        self.check()?;
        Ok(self.attributes.0.clone())
    }

    fn GetStreamAttributes(&self, stream: u32) -> windows_core::Result<IMFAttributes> {
        self.check()?;
        if stream != STREAM_ID {
            return Err(MF_E_INVALIDSTREAMNUMBER.into());
        }
        Ok(self.stream.attributes())
    }

    fn SetD3DManager(&self, _manager: Ref<'_, IUnknown>) -> windows_core::Result<()> {
        // Samples are in system memory, which Frame Server accepts.
        self.check()
    }
}

impl IKsControl_Impl for MediaSource_Impl {
    fn KsProperty(
        &self,
        _property: *const KSIDENTIFIER,
        _property_length: u32,
        _data: *mut c_void,
        _data_length: u32,
        _returned: *mut u32,
    ) -> windows_core::Result<()> {
        Err(ERROR_SET_NOT_FOUND.to_hresult().into())
    }

    fn KsMethod(
        &self,
        _method: *const KSIDENTIFIER,
        _method_length: u32,
        _data: *mut c_void,
        _data_length: u32,
        _returned: *mut u32,
    ) -> windows_core::Result<()> {
        Err(ERROR_SET_NOT_FOUND.to_hresult().into())
    }

    fn KsEvent(
        &self,
        _event: *const KSIDENTIFIER,
        _event_length: u32,
        _data: *mut c_void,
        _data_length: u32,
        _returned: *mut u32,
    ) -> windows_core::Result<()> {
        Err(ERROR_SET_NOT_FOUND.to_hresult().into())
    }
}

impl IMFGetService_Impl for MediaSource_Impl {
    fn GetService(
        &self,
        _service: *const GUID,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> windows_core::Result<()> {
        // SAFETY: COM passes a null or writable out-pointer.
        unsafe { com::clear_out(ppv) }?;
        if riid.is_null() {
            return Err(E_POINTER.into());
        }
        self.check()?;
        Err(MF_E_UNSUPPORTED_SERVICE.into())
    }
}
