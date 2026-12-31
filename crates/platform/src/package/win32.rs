//! The identity and the activation of an MSIX package. This module may use
//! `unsafe`; each block states why it is sound (same policy as ADR-0015).
//!
//! Source: `GetCurrentApplicationUserModelId`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/appmodel/nf-appmodel-getcurrentapplicationusermodelid>:
//! `APPMODEL_ERROR_NO_APPLICATION` for a process without one.

#![allow(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]

use std::sync::OnceLock;

use windows::core::PWSTR;
use windows::ApplicationModel::Activation::ActivationKind;
use windows::ApplicationModel::AppInstance;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::Packaging::Appx::{
    GetCurrentApplicationUserModelId, APPLICATION_USER_MODEL_ID_MAX_LENGTH,
};

/// The app user model id of the package, read once.
pub(super) fn app_id() -> Option<&'static str> {
    static ID: OnceLock<Option<String>> = OnceLock::new();
    ID.get_or_init(read_app_id).as_deref()
}

fn read_app_id() -> Option<String> {
    let mut text = [0_u16; APPLICATION_USER_MODEL_ID_MAX_LENGTH as usize];
    let mut len = APPLICATION_USER_MODEL_ID_MAX_LENGTH;
    // SAFETY: `text` holds `len` units, which outlive the call; Windows
    // writes at most that many and says how many it wrote.
    let found =
        unsafe { GetCurrentApplicationUserModelId(&raw mut len, Some(PWSTR(text.as_mut_ptr()))) };
    if found != ERROR_SUCCESS {
        return None;
    }
    // Its length counts the 0 at its end.
    let len = usize::try_from(len).ok()?.checked_sub(1)?;
    String::from_utf16(text.get(..len)?).ok()
}

/// Whether the startup task of the package started this process.
pub(super) fn started_by_task() -> bool {
    AppInstance::GetActivatedEventArgs()
        .and_then(|activated| activated.Kind())
        .is_ok_and(|kind| kind == ActivationKind::StartupTask)
}
