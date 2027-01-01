//! Media Foundation start-up and the multithreaded COM apartment
//! (Windows).
//!
//! The encoder MFTs are created in the multithreaded apartment and used
//! only from it. Each [`MfRuntime`] holds a process MTA usage cookie
//! (`CoIncrementMTAUsage`) and a Media Foundation start-up; [`in_mta`]
//! runs a body on a thread of the apartment. The same scheme as the AAC
//! adapter of `openrecord-audio-codecs` (ADR-0022), which this crate may
//! not depend on (ADR-0002).

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::cell::RefCell;

use openrecord_application::ports::encoding::{BackendId, EncoderError};
use windows::core::HRESULT;
use windows::Win32::Media::MediaFoundation::{MFShutdown, MFStartup, MFSTARTUP_LITE, MF_VERSION};
use windows::Win32::System::Com::{
    CoDecrementMTAUsage, CoIncrementMTAUsage, CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED,
    CO_MTA_USAGE_COOKIE,
};

/// A share of Media Foundation and of the process MTA, released on drop.
#[derive(Debug)]
pub struct MfRuntime {
    cookie: CO_MTA_USAGE_COOKIE,
}

// SAFETY: the cookie is an opaque token that `CoDecrementMTAUsage`
// accepts from any thread; `MFShutdown` has no thread affinity.
unsafe impl Send for MfRuntime {}
// SAFETY: as above; the runtime has no method that takes `&self`.
unsafe impl Sync for MfRuntime {}

impl MfRuntime {
    /// Start Media Foundation and keep the MTA alive.
    pub fn acquire() -> windows::core::Result<Self> {
        // SAFETY: no arguments; balanced by `CoDecrementMTAUsage` in drop.
        let cookie = unsafe { CoIncrementMTAUsage() }?;
        // SAFETY: the SDK version constant and the lite flag (no sockets);
        // balanced by `MFShutdown` in drop.
        if let Err(error) = unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) } {
            // SAFETY: the cookie just returned, released once.
            let _ = unsafe { CoDecrementMTAUsage(cookie) };
            return Err(error);
        }
        keep_started();
        Ok(Self { cookie })
    }
}

/// Media Foundation stays started once it was: Windows leaves a thread
/// handle and an event behind about once in thirty full shutdowns and
/// starts, and a recording made one of each.
fn keep_started() {
    static KEPT: std::sync::Once = std::sync::Once::new();
    KEPT.call_once(|| {
        // SAFETY: the SDK version constant and the lite flag. Never
        // balanced, on purpose: this start is the one that lasts as long
        // as the process, and a process may end with Media Foundation
        // started.
        let _ = unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) };
    });
}

impl Drop for MfRuntime {
    fn drop(&mut self) {
        // SAFETY: balances the successful `MFStartup` of `acquire`.
        let _ = unsafe { MFShutdown() };
        // SAFETY: the cookie of `acquire`, released once.
        let _ = unsafe { CoDecrementMTAUsage(self.cookie) };
    }
}

/// This thread's membership of the MTA, released on drop.
struct ComScope;

impl Drop for ComScope {
    fn drop(&mut self) {
        // SAFETY: balances a successful `CoInitializeEx` on this thread.
        unsafe { CoUninitialize() };
    }
}

thread_local! {
    static APARTMENT: RefCell<Option<Result<ComScope, HRESULT>>> = const { RefCell::new(None) };
}

/// Join the calling thread to the MTA for the rest of its life. Fails on
/// a single-threaded apartment thread, where the MFTs must not be used.
pub fn ensure_mta() -> Result<(), HRESULT> {
    APARTMENT.with(|slot| {
        let mut slot = slot.borrow_mut();
        let state = slot.get_or_insert_with(|| {
            // SAFETY: no reserved pointer; a success (S_OK or S_FALSE) is
            // balanced by `ComScope::drop` on this thread.
            let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if result.is_ok() {
                Ok(ComScope)
            } else {
                Err(result)
            }
        });
        state.as_ref().map(|_| ()).map_err(|code| *code)
    })
}

/// Run `body` in the MTA: here when this thread can join it, on a
/// short-lived helper thread otherwise (a UI thread, for instance).
///
/// The thread leaves the MTA again when `body` returns, so a thread that
/// was in no apartment stays free to become single-threaded later; the
/// objects `body` creates stay valid because the [`MfRuntime`] they hold
/// keeps the MTA up.
pub fn in_mta<T: Send>(body: impl FnOnce() -> T + Send) -> T {
    // SAFETY: no reserved pointer; a success (S_OK or S_FALSE) is
    // balanced by the `ComScope` dropped below, on this thread.
    let joined = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if joined.is_ok() {
        let _scope = ComScope;
        return body();
    }
    std::thread::scope(|scope| {
        let helper = scope.spawn(|| {
            let _ = ensure_mta();
            body()
        });
        match helper.join() {
            Ok(result) => result,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}

/// A backend error naming `backend`, what was being done and the error.
pub fn backend_error(backend: &str, context: &str, error: &windows::core::Error) -> EncoderError {
    EncoderError::BackendError {
        backend: BackendId::new(backend),
        message: format!("{context}: {error}"),
    }
}

/// The error of a thread that cannot join the MTA.
pub fn apartment_error(backend: &str, code: HRESULT) -> EncoderError {
    EncoderError::BackendError {
        backend: BackendId::new(backend),
        message: format!(
            "this thread cannot join the multithreaded COM apartment ({:#010x})",
            code.0
        ),
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Media::MediaFoundation::{MFAllocateWorkQueue, MFUnlockWorkQueue};

    use super::*;

    /// A queue of Media Foundation can only be made while it is started.
    fn started() -> bool {
        // SAFETY: no arguments; the queue made is given back at once.
        unsafe {
            MFAllocateWorkQueue()
                .map(|queue| {
                    let _ = MFUnlockWorkQueue(queue);
                })
                .is_ok()
        }
    }

    #[test]
    fn media_foundation_stays_started_after_its_last_share() {
        let share = MfRuntime::acquire().expect("Media Foundation starts");
        assert!(started());
        drop(share);
        assert!(
            started(),
            "a full shutdown and start for each encoder leaves handles behind"
        );
    }
}
