//! COM apartment scope and kernel event handles.

use ::windows::core::{HRESULT, PCWSTR};
use ::windows::Win32::Foundation::{CloseHandle, HANDLE, RPC_E_CHANGED_MODE};
use ::windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use ::windows::Win32::System::Threading::{CreateEventW, SetEvent};

/// Membership of the calling thread in the multithreaded apartment,
/// released on drop. Declare it before any COM object so the objects are
/// released first.
#[derive(Debug)]
pub(crate) struct ComScope {
    // COM initialisation is per thread: the scope must stay on it.
    _not_send: std::marker::PhantomData<*const ()>,
}

impl ComScope {
    /// Join the MTA. Fails with `RPC_E_CHANGED_MODE` on a thread that is
    /// already single-threaded.
    pub(crate) fn mta() -> Result<Self, HRESULT> {
        // SAFETY: no reserved pointer; a successful call (S_OK or S_FALSE)
        // is balanced by `CoUninitialize` in `drop` on this same thread.
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if result.is_ok() {
            Ok(Self {
                _not_send: std::marker::PhantomData,
            })
        } else {
            Err(result)
        }
    }
}

impl Drop for ComScope {
    fn drop(&mut self) {
        // SAFETY: balances the successful `CoInitializeEx` of `mta`, on the
        // same thread (the type is not `Send`).
        unsafe { CoUninitialize() };
    }
}

/// Run `body` in the MTA: on this thread when it can join the MTA, on a
/// short-lived helper thread when this thread is single-threaded (a UI
/// thread, for instance). COM objects never leave `body`.
pub(crate) fn with_mta<T: Send>(body: impl FnOnce() -> T + Send) -> T {
    match ComScope::mta() {
        Ok(scope) => {
            let result = body();
            drop(scope);
            result
        }
        Err(code) => {
            if code != RPC_E_CHANGED_MODE {
                tracing::debug!(
                    code = code.0,
                    "CoInitializeEx failed; using a helper thread"
                );
            }
            std::thread::scope(|scope| {
                let helper = scope.spawn(|| {
                    let _com = ComScope::mta().ok();
                    body()
                });
                match helper.join() {
                    Ok(result) => result,
                    Err(panic) => std::panic::resume_unwind(panic),
                }
            })
        }
    }
}

/// An auto-reset kernel event, closed on drop.
#[derive(Debug)]
pub(crate) struct OwnedEvent(HANDLE);

// SAFETY: an event handle names a process-wide kernel object; waiting on
// it, setting it and closing it are valid from any thread. `OwnedEvent`
// closes it exactly once, in `drop`.
unsafe impl Send for OwnedEvent {}
// SAFETY: `SetEvent` and the waits are thread-safe kernel calls; shared
// references only perform those.
unsafe impl Sync for OwnedEvent {}

impl OwnedEvent {
    /// An unnamed, auto-reset, initially non-signalled event.
    pub(crate) fn new() -> ::windows::core::Result<Self> {
        // SAFETY: default security, no name; the handle is owned by the
        // returned value.
        let handle = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }?;
        Ok(Self(handle))
    }

    /// The raw handle, valid while `self` lives.
    pub(crate) fn raw(&self) -> HANDLE {
        self.0
    }

    /// Signal the event.
    pub(crate) fn set(&self) {
        // SAFETY: the handle is open for as long as `self` lives.
        let _ = unsafe { SetEvent(self.0) };
    }
}

impl Drop for OwnedEvent {
    fn drop(&mut self) {
        // SAFETY: the handle came from `CreateEventW` and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}
