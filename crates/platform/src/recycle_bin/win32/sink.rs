//! The progress sink that keeps the shell from deleting for good
//! (ADR-0241). `PreDeleteItem` refuses an item whose flags lack
//! `TSF_DELETE_RECYCLE_IF_POSSIBLE`, which cancels its delete and every
//! later one; `PostDeleteItem` notes an item deleted without a copy in
//! the Recycle Bin, so such a delete is never reported as a move there.
//!
//! The COM object is written by hand over the vtable the `windows` crate
//! publishes: its `#[implement]` macro expands to `::windows_core` paths,
//! which would need `windows-core` as a direct dependency.
//!
//! Sources: `IFileOperationProgressSink::PreDeleteItem`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperationprogresssink-predeleteitem>
//! ("In the case of an error value, the delete operation and all
//! subsequent operations pending … are canceled");
//! `IFileOperationProgressSink::PostDeleteItem`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperationprogresssink-postdeleteitem>
//! (`psiNewlyCreated` is the item now in the Recycle Bin, NULL when the
//! item was fully deleted); `TRANSFER_SOURCE_FLAGS`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/ne-shobjidl_core-_transfer_source_flags>;
//! `IUnknown`'s reference counting and `QueryInterface` rules,
//! <https://learn.microsoft.com/en-us/windows/win32/api/unknwn/nn-unknwn-iunknown>.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::sync::atomic::{fence, AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use windows::core::{IUnknown, IUnknown_Vtbl, Interface, GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::{E_ABORT, E_NOINTERFACE, E_POINTER, S_OK};
use windows::Win32::UI::Shell::{
    IFileOperationProgressSink, IFileOperationProgressSink_Vtbl, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};

/// What the sink saw during one operation.
#[derive(Debug, Default)]
pub(super) struct Verdicts {
    /// An item was about to be deleted without the Recycle Bin, and the
    /// sink stopped it.
    refused: AtomicBool,
    /// An item was deleted and is not in the Recycle Bin.
    destroyed: AtomicBool,
}

impl Verdicts {
    /// Whether the sink stopped a delete that would not have recycled.
    pub(super) fn refused(&self) -> bool {
        self.refused.load(Ordering::Acquire)
    }

    /// Whether the shell reported an item deleted for good.
    pub(super) fn destroyed(&self) -> bool {
        self.destroyed.load(Ordering::Acquire)
    }
}

/// Whether the flags of `PreDeleteItem` send the item to the Recycle Bin.
const fn recycles(flags: u32) -> bool {
    // The constant is a small positive flag; the cast keeps its bits.
    flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0.cast_unsigned() != 0
}

/// The COM object: the vtable pointer first, as every interface pointer
/// expects, then the reference count and the shared verdicts.
#[repr(C)]
struct Sink {
    vtable: &'static IFileOperationProgressSink_Vtbl,
    references: AtomicU32,
    verdicts: Arc<Verdicts>,
}

/// A progress sink writing to `verdicts`. The interface holds the only
/// reference; the object is freed when the last one is released.
pub(super) fn guard(verdicts: Arc<Verdicts>) -> IFileOperationProgressSink {
    let sink = Box::into_raw(Box::new(Sink {
        vtable: &VTABLE,
        references: AtomicU32::new(1),
        verdicts,
    }));
    // SAFETY: `sink` is a live, heap-allocated object whose first field
    // is a pointer to a complete `IFileOperationProgressSink` vtable; the
    // interface takes over the one reference it was created with.
    unsafe { IFileOperationProgressSink::from_raw(sink.cast()) }
}

static VTABLE: IFileOperationProgressSink_Vtbl = IFileOperationProgressSink_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: query_interface,
        AddRef: add_ref,
        Release: release,
    },
    StartOperations: nothing,
    FinishOperations: finish,
    PreRenameItem: named,
    PostRenameItem: renamed,
    PreMoveItem: placing,
    PostMoveItem: placed,
    PreCopyItem: placing,
    PostCopyItem: placed,
    PreDeleteItem: pre_delete,
    PostDeleteItem: post_delete,
    PreNewItem: named,
    PostNewItem: created,
    UpdateProgress: progress,
    ResetTimer: nothing,
    PauseTimer: nothing,
    ResumeTimer: nothing,
};

/// The sink behind an interface pointer the shell passed back.
///
/// # Safety
///
/// `this` is a pointer `guard` made that still holds a reference.
unsafe fn sink<'a>(this: *mut c_void) -> &'a Sink {
    // SAFETY: per this function's contract, `this` points at a live
    // `Sink` for as long as the caller holds its reference.
    unsafe { &*this.cast::<Sink>() }
}

unsafe extern "system" fn query_interface(
    this: *mut c_void,
    iid: *const GUID,
    interface: *mut *mut c_void,
) -> HRESULT {
    if iid.is_null() || interface.is_null() {
        return E_POINTER;
    }
    // SAFETY: both pointers were checked above; COM passes a readable
    // GUID and a writable interface slot.
    unsafe {
        let wanted = *iid;
        if wanted == IUnknown::IID || wanted == IFileOperationProgressSink::IID {
            add_ref(this);
            *interface = this;
            S_OK
        } else {
            *interface = std::ptr::null_mut();
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
    // SAFETY: COM calls AddRef on an object it holds a reference to.
    unsafe { sink(this) }
        .references
        .fetch_add(1, Ordering::Relaxed)
        + 1
}

unsafe extern "system" fn release(this: *mut c_void) -> u32 {
    // SAFETY: COM calls Release on an object it holds a reference to.
    let left = unsafe { sink(this) }
        .references
        .fetch_sub(1, Ordering::Release)
        - 1;
    if left == 0 {
        fence(Ordering::Acquire);
        // SAFETY: the last reference is gone; `this` came from
        // `Box::into_raw` in `guard` and nothing else frees it.
        drop(unsafe { Box::from_raw(this.cast::<Sink>()) });
    }
    left
}

unsafe extern "system" fn pre_delete(this: *mut c_void, flags: u32, _item: *mut c_void) -> HRESULT {
    if recycles(flags) {
        return S_OK;
    }
    // SAFETY: the shell calls the sink it holds a reference to.
    unsafe { sink(this) }
        .verdicts
        .refused
        .store(true, Ordering::Release);
    E_ABORT
}

unsafe extern "system" fn post_delete(
    this: *mut c_void,
    _flags: u32,
    _item: *mut c_void,
    result: HRESULT,
    in_bin: *mut c_void,
) -> HRESULT {
    if result.is_ok() && in_bin.is_null() {
        // SAFETY: the shell calls the sink it holds a reference to.
        unsafe { sink(this) }
            .verdicts
            .destroyed
            .store(true, Ordering::Release);
    }
    S_OK
}

unsafe extern "system" fn nothing(_this: *mut c_void) -> HRESULT {
    S_OK
}

unsafe extern "system" fn finish(_this: *mut c_void, _result: HRESULT) -> HRESULT {
    S_OK
}

unsafe extern "system" fn named(
    _this: *mut c_void,
    _flags: u32,
    _item: *mut c_void,
    _name: PCWSTR,
) -> HRESULT {
    S_OK
}

unsafe extern "system" fn renamed(
    _this: *mut c_void,
    _flags: u32,
    _item: *mut c_void,
    _name: PCWSTR,
    _result: HRESULT,
    _created: *mut c_void,
) -> HRESULT {
    S_OK
}

unsafe extern "system" fn placing(
    _this: *mut c_void,
    _flags: u32,
    _item: *mut c_void,
    _folder: *mut c_void,
    _name: PCWSTR,
) -> HRESULT {
    S_OK
}

unsafe extern "system" fn placed(
    _this: *mut c_void,
    _flags: u32,
    _item: *mut c_void,
    _folder: *mut c_void,
    _name: PCWSTR,
    _result: HRESULT,
    _created: *mut c_void,
) -> HRESULT {
    S_OK
}

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn created(
    _this: *mut c_void,
    _flags: u32,
    _folder: *mut c_void,
    _name: PCWSTR,
    _template: PCWSTR,
    _attributes: u32,
    _result: HRESULT,
    _created: *mut c_void,
) -> HRESULT {
    S_OK
}

unsafe extern "system" fn progress(_this: *mut c_void, _total: u32, _done: u32) -> HRESULT {
    S_OK
}

#[cfg(test)]
mod tests {
    //! The sink is driven through its interface, without the shell: no
    //! file is touched.

    use windows::Win32::UI::Shell::{IShellItem, TSF_NORMAL};

    use super::*;

    const RECYCLE: u32 = TSF_DELETE_RECYCLE_IF_POSSIBLE.0.cast_unsigned();

    #[test]
    fn a_delete_that_recycles_goes_on() {
        let verdicts = Arc::new(Verdicts::default());
        let sink = guard(Arc::clone(&verdicts));
        // SAFETY: calls the sink made above; no item is passed.
        let answer = unsafe { sink.PreDeleteItem(RECYCLE | 0x2, None::<&IShellItem>) };
        assert_eq!(answer, Ok(()));
        assert!(!verdicts.refused());
    }

    #[test]
    fn a_delete_that_would_not_recycle_is_stopped() {
        let verdicts = Arc::new(Verdicts::default());
        let sink = guard(Arc::clone(&verdicts));
        let normal = TSF_NORMAL.0.cast_unsigned();
        // SAFETY: calls the sink made above; no item is passed.
        let answer = unsafe { sink.PreDeleteItem(normal, None::<&IShellItem>) };
        assert_eq!(answer.map_err(|error| error.code()), Err(E_ABORT));
        assert!(verdicts.refused());
        assert!(!verdicts.destroyed());
    }

    #[test]
    fn a_delete_with_no_copy_in_the_bin_is_noted() {
        let verdicts = Arc::new(Verdicts::default());
        let sink = guard(Arc::clone(&verdicts));
        let raw = sink.as_raw();
        let post = sink.vtable().PostDeleteItem;
        let none = std::ptr::null_mut();
        // A failed delete removed nothing.
        // SAFETY: calls the sink's own function on its own live pointer;
        // the item pointers are only compared with null, never read.
        let failed = unsafe { post(raw, RECYCLE, raw, E_ABORT, none) };
        assert_eq!(failed, S_OK);
        assert!(!verdicts.destroyed());
        // Recycled: the shell names the item now in the bin (any non-null
        // pointer stands for it here).
        // SAFETY: as above.
        let recycled = unsafe { post(raw, RECYCLE, raw, S_OK, raw) };
        assert_eq!(recycled, S_OK);
        assert!(!verdicts.destroyed());
        // Deleted for good: no item in the bin.
        // SAFETY: as above.
        let destroyed = unsafe { post(raw, RECYCLE, raw, S_OK, none) };
        assert_eq!(destroyed, S_OK);
        assert!(verdicts.destroyed());
    }

    #[test]
    fn the_sink_answers_for_its_two_interfaces_only() {
        let sink = guard(Arc::new(Verdicts::default()));
        let unknown: IUnknown = sink.cast().expect("IUnknown");
        let again: IFileOperationProgressSink = unknown.cast().expect("the sink");
        assert_eq!(again.as_raw(), sink.as_raw());
        let other = sink.cast::<IShellItem>().map_err(|error| error.code());
        assert_eq!(other.err(), Some(E_NOINTERFACE));
    }

    #[test]
    fn the_sink_is_freed_with_its_last_reference() {
        let verdicts = Arc::new(Verdicts::default());
        let sink = guard(Arc::clone(&verdicts));
        let copy = sink.clone();
        let unknown: IUnknown = sink.cast().expect("IUnknown");
        assert_eq!(Arc::strong_count(&verdicts), 2);
        drop(sink);
        drop(copy);
        assert_eq!(Arc::strong_count(&verdicts), 2, "one reference is left");
        drop(unknown);
        assert_eq!(Arc::strong_count(&verdicts), 1, "the object is gone");
    }

    #[test]
    fn only_the_recycle_flag_lets_a_delete_through() {
        assert!(recycles(RECYCLE));
        assert!(recycles(RECYCLE | 0x400));
        assert!(!recycles(0));
        assert!(!recycles(0x400 | 0x2));
    }
}
