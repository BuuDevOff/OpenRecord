//! COM plumbing shared by the objects of this DLL: object and lock
//! counters for `DllCanUnloadNow`, the thread-safety wrapper for Media
//! Foundation objects, and small helpers.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::fmt;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFMediaEventQueue, IMFMediaSource, IMFPresentationDescriptor,
    IMFStreamDescriptor, MF_EVENT_TYPE,
};
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Variant::VT_I8;
use windows_core::{IUnknown, Weak, GUID};

/// Live COM objects of this DLL.
static OBJECTS: AtomicUsize = AtomicUsize::new(0);
/// `IClassFactory::LockServer` locks.
static LOCKS: AtomicUsize = AtomicUsize::new(0);

/// Whether the DLL may be unloaded: no object alive and no server lock.
pub(crate) fn can_unload() -> bool {
    OBJECTS.load(Ordering::SeqCst) == 0 && LOCKS.load(Ordering::SeqCst) == 0
}

/// Take or release a server lock. Releasing without a lock does nothing.
pub(crate) fn lock_server(lock: bool) {
    if lock {
        LOCKS.fetch_add(1, Ordering::SeqCst);
    } else {
        let _ = LOCKS.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1));
    }
}

/// Counts one live COM object from construction to drop. Every COM object
/// of this DLL holds one as its last field, so the count drops only after
/// the object's own `Drop` (which joins its threads) has finished.
#[derive(Debug)]
pub(crate) struct LiveObject(());

impl LiveObject {
    pub(crate) fn new() -> Self {
        OBJECTS.fetch_add(1, Ordering::SeqCst);
        Self(())
    }
}

impl Drop for LiveObject {
    fn drop(&mut self) {
        let _ = OBJECTS.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1));
    }
}

/// Interface types whose objects may be used from any thread.
///
/// The Media Foundation platform objects behind these interfaces (attribute
/// stores from `MFCreateAttributes`, event queues from `MFCreateEventQueue`,
/// presentation and stream descriptors) are free-threaded: Media
/// Foundation's own pipeline calls them from its work-queue threads, and
/// the attribute store and event queue are documented as thread safe. Our
/// own media source is agile (`#[implement]` objects are free-threaded),
/// and sample tokens are opaque objects of the MTA pipeline that are only
/// held and released.
pub(crate) trait FreeThreaded {}

impl FreeThreaded for IMFAttributes {}
impl FreeThreaded for IMFMediaEventQueue {}
impl FreeThreaded for IMFPresentationDescriptor {}
impl FreeThreaded for IMFStreamDescriptor {}
impl FreeThreaded for IUnknown {}
impl FreeThreaded for Weak<IMFMediaSource> {}
impl<T: FreeThreaded> FreeThreaded for Option<T> {}

/// A Media Foundation object held by a `Send + Sync` COM object or moved
/// to another thread.
#[derive(Clone)]
pub(crate) struct Shared<T: FreeThreaded>(pub T);

// SAFETY: `T` is restricted to the free-threaded objects listed on
// `FreeThreaded`; their methods may be called, and their references
// released, from any thread.
unsafe impl<T: FreeThreaded> Send for Shared<T> {}
// SAFETY: as for Send: shared references only make COM calls, which these
// objects synchronise internally.
unsafe impl<T: FreeThreaded> Sync for Shared<T> {}

impl<T: FreeThreaded> fmt::Debug for Shared<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Shared(..)")
    }
}

impl<T: FreeThreaded> std::ops::Deref for Shared<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

/// The `MediaEventType` value of `event`.
pub(crate) fn event_type(event: MF_EVENT_TYPE) -> u32 {
    u32::try_from(event.0).unwrap_or(0)
}

/// A `VT_I8` PROPVARIANT. Needs no clearing.
pub(crate) fn propvariant_i64(value: i64) -> PROPVARIANT {
    PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_I8,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 { hVal: value },
            }),
        },
    }
}

/// Read a GUID passed by pointer, or `None` for a null pointer.
///
/// # Safety
///
/// `guid` must be null or point to a readable GUID.
pub(crate) unsafe fn read_guid(guid: *const GUID) -> Option<GUID> {
    // SAFETY: guaranteed by the caller.
    unsafe { guid.as_ref().copied() }
}

/// Clear an out-pointer and check it is not null.
///
/// # Safety
///
/// `out` must be null or point to a writable pointer.
pub(crate) unsafe fn clear_out(out: *mut *mut core::ffi::c_void) -> windows_core::Result<()> {
    if out.is_null() {
        return Err(windows::Win32::Foundation::E_POINTER.into());
    }
    // SAFETY: `out` is not null and writable per the caller's contract.
    unsafe { out.write(core::ptr::null_mut()) };
    Ok(())
}
