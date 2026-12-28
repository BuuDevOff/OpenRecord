//! The two values in the user's registry. The only unsafe code of the start
//! with Windows. Not run by any test: a test would change the computer it
//! runs on.

#![allow(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]

use ::windows::core::{w, HSTRING, PCWSTR};
use ::windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use ::windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_ROUTINE_FLAGS,
    REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
};
use openrecord_application::ports::system_start::SystemStartError;

use super::{Result, StartupValues};

/// The programs Windows starts with the user's session.
const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// What the user switched off among them.
const APPROVED: PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
/// The name of our value in both.
const NAME: PCWSTR = w!("Open Record");
/// The largest value read.
const LARGEST: usize = 64 << 10;

/// The user's registry.
pub(super) struct UserRegistry;

fn failure(error: WIN32_ERROR) -> SystemStartError {
    if error == ERROR_ACCESS_DENIED {
        SystemStartError::Denied
    } else {
        SystemStartError::Unavailable
    }
}

/// The bytes of our value in `key`, `None` when there is none of `kind`.
fn read(key: PCWSTR, kind: REG_ROUTINE_FLAGS) -> Result<Option<Vec<u8>>> {
    let mut len = 0;
    // SAFETY: static strings; with no buffer only the length is written.
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            NAME,
            kind,
            None,
            None,
            Some(&raw mut len),
        )
    };
    if found == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    found.ok().map_err(|_| failure(found))?;
    let size = usize::try_from(len).unwrap_or(usize::MAX);
    if size > LARGEST {
        return Err(SystemStartError::Unavailable);
    }
    let mut bytes = vec![0_u8; size];
    // SAFETY: `bytes` holds `len` bytes, which outlive the call.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            NAME,
            kind,
            None,
            Some(bytes.as_mut_ptr().cast()),
            Some(&raw mut len),
        )
    };
    read.ok().map_err(|_| failure(read))?;
    bytes.truncate(usize::try_from(len).unwrap_or(0));
    Ok(Some(bytes))
}

impl StartupValues for UserRegistry {
    fn command(&self) -> Result<Option<String>> {
        Ok(read(RUN, RRF_RT_REG_SZ)?.map(|bytes| {
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .take_while(|unit| *unit != 0)
                .collect();
            String::from_utf16_lossy(&units)
        }))
    }

    fn set_command(&self, command: Option<&str>) -> Result<()> {
        let done = match command {
            Some(command) => {
                let text = HSTRING::from(command);
                // With the 0 at its end.
                let len = u32::try_from((text.len() + 1) * 2)
                    .map_err(|_| SystemStartError::Unavailable)?;
                // SAFETY: static strings, and `text` with its final 0, which
                // outlives the call.
                unsafe {
                    RegSetKeyValueW(
                        HKEY_CURRENT_USER,
                        RUN,
                        NAME,
                        REG_SZ.0,
                        Some(text.as_ptr().cast()),
                        len,
                    )
                }
            }
            // SAFETY: static strings.
            None => unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) },
        };
        if done == ERROR_FILE_NOT_FOUND && command.is_none() {
            return Ok(());
        }
        done.ok().map_err(|_| failure(done))
    }

    fn approval(&self) -> Result<Option<Vec<u8>>> {
        read(APPROVED, RRF_RT_REG_BINARY)
    }
}
