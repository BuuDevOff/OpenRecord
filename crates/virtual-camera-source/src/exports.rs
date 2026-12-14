//! The DLL's two exports. There is no `DllRegisterServer`: only Open
//! Record's own elevated install step registers the CLSID (ADR-0033).

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use core::ffi::c_void;

use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, E_POINTER, S_FALSE, S_OK};
use windows::Win32::System::Com::IClassFactory;
use windows_core::{ComObject, Interface, GUID, HRESULT};

use crate::com;
use crate::factory::ClassFactory;
use crate::shared::ids::SOURCE_CLSID_U128;

/// COM entry point: the class factory of the camera media source.
///
/// # Safety
///
/// Called by COM: `rclsid` and `riid` must be null or readable GUIDs and
/// `ppv` null or a writable pointer.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    // SAFETY: `ppv` is null or writable, per the contract.
    if let Err(error) = unsafe { com::clear_out(ppv) } {
        return error.code();
    }
    // SAFETY: `rclsid` is null or readable, per the contract.
    let Some(clsid) = (unsafe { com::read_guid(rclsid) }) else {
        return E_POINTER;
    };
    if clsid != GUID::from_u128(SOURCE_CLSID_U128) {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    if riid.is_null() {
        return E_POINTER;
    }
    let factory: IClassFactory = ComObject::new(ClassFactory::new()).into_interface();
    // SAFETY: `riid` is readable and `ppv` writable; QueryInterface adds
    // the reference it returns, and `factory` releases ours on return.
    unsafe { factory.query(riid, ppv) }
}

/// COM entry point: whether the DLL may be unloaded, which is when no
/// object of it is alive and no server lock is held.
#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if com::can_unload() {
        S_OK
    } else {
        S_FALSE
    }
}
