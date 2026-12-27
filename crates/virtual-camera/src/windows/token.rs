//! The SID of the account running Open Record, to compare with the
//! installation's allow-list.

use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// Closes a handle on drop.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this module and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// The current process user's SID as a string (`S-1-5-21-...`).
#[must_use]
pub fn current_user_sid() -> Option<String> {
    let mut token = HANDLE::default();
    // SAFETY: GetCurrentProcess returns a pseudo handle that needs no
    // closing; `token` is a valid out-parameter.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) }.ok()?;
    let token = Owned(token);

    let mut size = 0u32;
    // SAFETY: a size query: no buffer, `size` receives the needed length.
    // It fails with ERROR_INSUFFICIENT_BUFFER by design.
    let _ = unsafe { GetTokenInformation(token.0, TokenUser, None, 0, &raw mut size) };
    if size == 0 {
        return None;
    }
    // u64 words keep the buffer aligned for TOKEN_USER and its SID pointer.
    let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
    // SAFETY: `buffer` is writable for at least `size` bytes.
    unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size,
            &raw mut size,
        )
    }
    .ok()?;
    // SAFETY: GetTokenInformation succeeded, so the 8-byte aligned buffer
    // starts with a TOKEN_USER whose SID points inside the buffer, which
    // outlives `user`.
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };

    let mut text = PWSTR::null();
    // SAFETY: `user.User.Sid` is a valid SID (see above); `text` receives
    // a LocalAlloc'd string freed below.
    unsafe { ConvertSidToStringSidW(user.User.Sid, &raw mut text) }.ok()?;
    // SAFETY: on success `text` is a NUL-terminated UTF-16 string.
    let sid = unsafe { text.to_string() }.ok();
    // SAFETY: `text` was allocated by ConvertSidToStringSidW with LocalAlloc
    // and is freed exactly once.
    let _ = unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
    sid
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::security::Sid;

    #[test]
    fn the_current_user_has_a_valid_sid() {
        let sid = current_user_sid().expect("current user SID");
        assert!(Sid::parse(&sid).is_some(), "{sid}");
    }
}
