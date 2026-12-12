//! `IMFMediaEventGenerator` for the source and the stream: as the Frame
//! Server documentation requires, every method is routed to an event queue
//! from `MFCreateEventQueue`. `GetEvent` may block, so no lock is held
//! around it; the queue itself is immutable and thread-safe.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Media::MediaFoundation::{
    IMFAsyncCallback, IMFAsyncResult, IMFMediaEvent, IMFMediaEventQueue,
    MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS, MF_E_SHUTDOWN,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows_core::{IUnknown, Ref, GUID, HRESULT};

use crate::com::Shared;

/// An event queue and the shutdown flag of the object that owns it.
#[derive(Debug)]
pub(crate) struct EventGenerator<'a> {
    pub(crate) queue: &'a Shared<IMFMediaEventQueue>,
    pub(crate) shut_down: &'a AtomicBool,
}

impl EventGenerator<'_> {
    fn check(&self) -> windows_core::Result<()> {
        if self.shut_down.load(Ordering::SeqCst) {
            Err(MF_E_SHUTDOWN.into())
        } else {
            Ok(())
        }
    }

    pub(crate) fn get_event(
        &self,
        flags: MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS,
    ) -> windows_core::Result<IMFMediaEvent> {
        self.check()?;
        // SAFETY: a plain call on a live queue.
        unsafe { self.queue.GetEvent(flags.0) }
    }

    pub(crate) fn begin_get_event(
        &self,
        callback: Ref<'_, IMFAsyncCallback>,
        state: Ref<'_, IUnknown>,
    ) -> windows_core::Result<()> {
        self.check()?;
        // SAFETY: the caller's references are passed on unchanged.
        unsafe { self.queue.BeginGetEvent(callback.as_ref(), state.as_ref()) }
    }

    pub(crate) fn end_get_event(
        &self,
        result: Ref<'_, IMFAsyncResult>,
    ) -> windows_core::Result<IMFMediaEvent> {
        self.check()?;
        // SAFETY: the caller's reference is passed on unchanged.
        unsafe { self.queue.EndGetEvent(result.as_ref()) }
    }

    pub(crate) fn queue_event(
        &self,
        met: u32,
        extended_type: *const GUID,
        status: HRESULT,
        value: *const PROPVARIANT,
    ) -> windows_core::Result<()> {
        self.check()?;
        // SAFETY: the caller's pointers are passed on unchanged; the queue
        // copies the value.
        unsafe {
            self.queue
                .QueueEventParamVar(met, extended_type, status, value)
        }
    }
}
