//! The only Win32 call of the toasts: the process's app user model id
//! (ADR-0247). This module may use `unsafe`; each block states why it is
//! sound (same policy as ADR-0015).
//!
//! Source: `SetCurrentProcessExplicitAppUserModelID`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-setcurrentprocessexplicitappusermodelid>:
//! it must be called before the process shows any window; the id is at
//! most 128 characters, without spaces. It writes nothing to the
//! registry.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use windows::core::HSTRING;
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;

/// Make `app_id` the process's app user model id; whether Windows took
/// it.
pub(super) fn set_process_app_id(app_id: &str) -> bool {
    let app_id = HSTRING::from(app_id);
    // SAFETY: `app_id` is a NUL-terminated wide string that outlives the
    // call, which only reads it.
    unsafe { SetCurrentProcessExplicitAppUserModelID(&app_id) }.is_ok()
}
