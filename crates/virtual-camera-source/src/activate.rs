//! The activation object (`IMFActivate`) that Frame Server creates first.
//!
//! As the Frame Server documentation requires, the attributes set on it
//! (the camera's symbolic link and any configuration given at creation)
//! are copied into the media source's attribute store when the source is
//! activated, and `DetachObject` and `ShutdownObject` return `E_NOTIMPL`.
//! Every `IMFAttributes` method is forwarded to an inner store created by
//! `MFCreateAttributes`, through its vtable, so caller pointers reach Media
//! Foundation unchanged.
//!
//! The source is created on the first `ActivateObject` and reused while it
//! is not shut down. A private attribute may redirect it to a test ring
//! (`Local\OpenRecord.VirtualCamera.test.*`; any other name is refused).
//! The source refuses such a ring when it runs under a service account, as
//! inside Frame Server, or cannot read its account (see `ring_reader`): it
//! then shows the placeholder only.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use core::ffi::c_void;
use std::sync::Mutex;

use windows::Win32::Foundation::{E_INVALIDARG, E_NOTIMPL, E_POINTER, E_UNEXPECTED};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFActivate_Impl, IMFAttributes, IMFAttributes_Impl, IMFMediaSource,
    IMFMediaSourceEx, MFCreateAttributes, MF_ATTRIBUTES_MATCH_TYPE, MF_ATTRIBUTE_TYPE,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows_core::{implement, ComObject, IUnknown, Interface, Ref, BOOL, GUID, PCWSTR, PWSTR};

use crate::com::{self, LiveObject, Shared};
use crate::ring_reader::RingTarget;
use crate::shared::ids::{is_valid_test_ring_name, TEST_RING_ATTRIBUTE_U128};
use crate::source::MediaSource;

#[implement(IMFActivate)]
pub(crate) struct Activate {
    attributes: Shared<IMFAttributes>,
    source: Mutex<Option<ComObject<MediaSource>>>,
    _live: LiveObject,
}

impl Activate {
    pub(crate) fn new() -> windows_core::Result<Self> {
        let mut attributes = None;
        // SAFETY: `attributes` is a valid out-parameter.
        unsafe { MFCreateAttributes(&raw mut attributes, 4) }?;
        let attributes = attributes.ok_or_else(|| windows_core::Error::from(E_UNEXPECTED))?;
        Ok(Self {
            attributes: Shared(attributes),
            source: Mutex::new(None),
            _live: LiveObject::new(),
        })
    }

    /// The inner store and its raw pointer, for vtable calls.
    fn store(&self) -> (&IMFAttributes, *mut c_void) {
        (&self.attributes, self.attributes.as_raw())
    }

    /// The ring the source should use: the production ring, or a valid
    /// test ring named by the private attribute.
    fn ring_target(&self) -> windows_core::Result<RingTarget> {
        let key = GUID::from_u128(TEST_RING_ATTRIBUTE_U128);
        let mut text = PWSTR::null();
        let mut length = 0u32;
        // SAFETY: both out-parameters are valid; on success the string is
        // allocated with CoTaskMemAlloc and freed below.
        let read = unsafe {
            self.attributes
                .GetAllocatedString(&raw const key, &raw mut text, &raw mut length)
        };
        if read.is_err() {
            return Ok(RingTarget::Production);
        }
        // SAFETY: on success `text` is a NUL-terminated string.
        let name = unsafe { text.to_string() };
        // SAFETY: `text` was allocated by Media Foundation with
        // CoTaskMemAlloc and is not used after this.
        unsafe { CoTaskMemFree(Some(text.0.cast_const().cast())) };
        match name {
            Ok(name) if is_valid_test_ring_name(&name) => Ok(RingTarget::Test(name)),
            _ => Err(E_INVALIDARG.into()),
        }
    }
}

impl IMFActivate_Impl for Activate_Impl {
    fn ActivateObject(&self, riid: *const GUID, ppv: *mut *mut c_void) -> windows_core::Result<()> {
        // SAFETY: COM passes a null or writable out-pointer.
        unsafe { com::clear_out(ppv) }?;
        if riid.is_null() {
            return Err(E_POINTER.into());
        }
        let mut cached = self
            .source
            .lock()
            .map_err(|_| windows_core::Error::from(E_UNEXPECTED))?;
        let reusable = cached
            .as_ref()
            .filter(|source| !source.is_shut_down())
            .cloned();
        let source = if let Some(source) = reusable {
            source
        } else {
            let source = MediaSource::create(self.ring_target()?)?;
            // The Frame Server documentation: the activate attributes are
            // copied into the source's attribute store.
            // SAFETY: both stores are valid attribute stores.
            unsafe { self.attributes.CopyAllItems(source.attributes()) }?;
            *cached = Some(source.clone());
            source
        };
        let source: IMFMediaSource = source.to_interface::<IMFMediaSourceEx>().cast()?;
        // SAFETY: `riid` is readable and `ppv` writable; QueryInterface adds
        // the reference it returns.
        unsafe { source.query(riid, ppv) }.ok()
    }

    fn ShutdownObject(&self) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn DetachObject(&self) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
}

// Every method forwards to the inner store. The arguments are passed on
// untouched, so the caller's contract for each pointer is the inner
// store's contract.
impl IMFAttributes_Impl for Activate_Impl {
    fn GetItem(&self, guidkey: *const GUID, pvalue: *mut PROPVARIANT) -> windows_core::Result<()> {
        let (store, raw) = self.store();
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { (store.vtable().GetItem)(raw, guidkey, pvalue) }.ok()
    }

    fn GetItemType(&self, guidkey: *const GUID) -> windows_core::Result<MF_ATTRIBUTE_TYPE> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.GetItemType(guidkey) }
    }

    fn CompareItem(
        &self,
        guidkey: *const GUID,
        value: *const PROPVARIANT,
    ) -> windows_core::Result<BOOL> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.CompareItem(guidkey, value) }
    }

    fn Compare(
        &self,
        theirs: Ref<'_, IMFAttributes>,
        matchtype: MF_ATTRIBUTES_MATCH_TYPE,
    ) -> windows_core::Result<BOOL> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.Compare(theirs.as_ref(), matchtype) }
    }

    fn GetUINT32(&self, guidkey: *const GUID) -> windows_core::Result<u32> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.GetUINT32(guidkey) }
    }

    fn GetUINT64(&self, guidkey: *const GUID) -> windows_core::Result<u64> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.GetUINT64(guidkey) }
    }

    fn GetDouble(&self, guidkey: *const GUID) -> windows_core::Result<f64> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.GetDouble(guidkey) }
    }

    fn GetGUID(&self, guidkey: *const GUID) -> windows_core::Result<GUID> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.GetGUID(guidkey) }
    }

    fn GetStringLength(&self, guidkey: *const GUID) -> windows_core::Result<u32> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.GetStringLength(guidkey) }
    }

    fn GetString(
        &self,
        guidkey: *const GUID,
        value: PWSTR,
        capacity: u32,
        length: *mut u32,
    ) -> windows_core::Result<()> {
        let (store, raw) = self.store();
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { (store.vtable().GetString)(raw, guidkey, value, capacity, length) }.ok()
    }

    fn GetAllocatedString(
        &self,
        guidkey: *const GUID,
        value: *mut PWSTR,
        length: *mut u32,
    ) -> windows_core::Result<()> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.GetAllocatedString(guidkey, value, length) }
    }

    fn GetBlobSize(&self, guidkey: *const GUID) -> windows_core::Result<u32> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.GetBlobSize(guidkey) }
    }

    fn GetBlob(
        &self,
        guidkey: *const GUID,
        buffer: *mut u8,
        capacity: u32,
        size: *mut u32,
    ) -> windows_core::Result<()> {
        let (store, raw) = self.store();
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { (store.vtable().GetBlob)(raw, guidkey, buffer, capacity, size) }.ok()
    }

    fn GetAllocatedBlob(
        &self,
        guidkey: *const GUID,
        buffer: *mut *mut u8,
        size: *mut u32,
    ) -> windows_core::Result<()> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.GetAllocatedBlob(guidkey, buffer, size) }
    }

    fn GetUnknown(
        &self,
        guidkey: *const GUID,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> windows_core::Result<()> {
        let (store, raw) = self.store();
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { (store.vtable().GetUnknown)(raw, guidkey, riid, ppv) }.ok()
    }

    fn SetItem(&self, guidkey: *const GUID, value: *const PROPVARIANT) -> windows_core::Result<()> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.SetItem(guidkey, value) }
    }

    fn DeleteItem(&self, guidkey: *const GUID) -> windows_core::Result<()> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.DeleteItem(guidkey) }
    }

    fn DeleteAllItems(&self) -> windows_core::Result<()> {
        // SAFETY: a plain call on a live attribute store.
        unsafe { self.attributes.DeleteAllItems() }
    }

    fn SetUINT32(&self, guidkey: *const GUID, value: u32) -> windows_core::Result<()> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.SetUINT32(guidkey, value) }
    }

    fn SetUINT64(&self, guidkey: *const GUID, value: u64) -> windows_core::Result<()> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.SetUINT64(guidkey, value) }
    }

    fn SetDouble(&self, guidkey: *const GUID, value: f64) -> windows_core::Result<()> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.SetDouble(guidkey, value) }
    }

    fn SetGUID(&self, guidkey: *const GUID, value: *const GUID) -> windows_core::Result<()> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.SetGUID(guidkey, value) }
    }

    fn SetString(&self, guidkey: *const GUID, value: &PCWSTR) -> windows_core::Result<()> {
        let (store, raw) = self.store();
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { (store.vtable().SetString)(raw, guidkey, *value) }.ok()
    }

    fn SetBlob(
        &self,
        guidkey: *const GUID,
        buffer: *const u8,
        size: u32,
    ) -> windows_core::Result<()> {
        let (store, raw) = self.store();
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { (store.vtable().SetBlob)(raw, guidkey, buffer, size) }.ok()
    }

    fn SetUnknown(
        &self,
        guidkey: *const GUID,
        unknown: Ref<'_, IUnknown>,
    ) -> windows_core::Result<()> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.SetUnknown(guidkey, unknown.as_ref()) }
    }

    fn LockStore(&self) -> windows_core::Result<()> {
        // SAFETY: a plain call on a live attribute store.
        unsafe { self.attributes.LockStore() }
    }

    fn UnlockStore(&self) -> windows_core::Result<()> {
        // SAFETY: a plain call on a live attribute store.
        unsafe { self.attributes.UnlockStore() }
    }

    fn GetCount(&self) -> windows_core::Result<u32> {
        // SAFETY: a plain call on a live attribute store.
        unsafe { self.attributes.GetCount() }
    }

    fn GetItemByIndex(
        &self,
        index: u32,
        guidkey: *mut GUID,
        pvalue: *mut PROPVARIANT,
    ) -> windows_core::Result<()> {
        let (store, raw) = self.store();
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { (store.vtable().GetItemByIndex)(raw, index, guidkey, pvalue) }.ok()
    }

    fn CopyAllItems(&self, destination: Ref<'_, IMFAttributes>) -> windows_core::Result<()> {
        // SAFETY: forwarded unchanged to a live attribute store.
        unsafe { self.attributes.CopyAllItems(destination.as_ref()) }
    }
}
