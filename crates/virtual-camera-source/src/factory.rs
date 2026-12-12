//! The class factory registered for the camera's CLSID. As in Microsoft's
//! VirtualCamera sample, it creates the activation object, not the media
//! source itself.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use core::ffi::c_void;

use windows::Win32::Foundation::{CLASS_E_NOAGGREGATION, E_POINTER};
use windows::Win32::Media::MediaFoundation::IMFActivate;
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows_core::{implement, ComObject, IUnknown, Interface, Ref, BOOL, GUID};

use crate::activate::Activate;
use crate::com::{self, LiveObject};

#[implement(IClassFactory)]
pub(crate) struct ClassFactory {
    _live: LiveObject,
}

impl ClassFactory {
    pub(crate) fn new() -> Self {
        Self {
            _live: LiveObject::new(),
        }
    }
}

impl IClassFactory_Impl for ClassFactory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<'_, IUnknown>,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> windows_core::Result<()> {
        // SAFETY: COM passes a null or writable out-pointer.
        unsafe { com::clear_out(ppv) }?;
        if riid.is_null() {
            return Err(E_POINTER.into());
        }
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let activate: IMFActivate = ComObject::new(Activate::new()?).into_interface();
        // SAFETY: `riid` is readable and `ppv` writable; QueryInterface
        // adds the reference it returns.
        unsafe { activate.query(riid, ppv) }.ok()
    }

    fn LockServer(&self, lock: BOOL) -> windows_core::Result<()> {
        com::lock_server(lock.as_bool());
        Ok(())
    }
}
