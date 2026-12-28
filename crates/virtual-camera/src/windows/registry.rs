//! Read-only access to `HKEY_LOCAL_MACHINE` values, and the one value kept
//! under `HKEY_CURRENT_USER` (ADR-0415). Writing to the machine's registry
//! is the job of the elevated setup step (`setup.rs`, ADR-0033).

use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    REG_MULTI_SZ, REG_ROUTINE_FLAGS, RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY,
};

use crate::shared::security::split_multi_sz;

/// NUL-terminated UTF-16.
pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The raw UTF-16 data of `root\subkey\value` (the default value when `value`
/// is `None`), restricted to the types in `flags`, from the 64-bit view.
fn read(
    root: HKEY,
    subkey: &str,
    value: Option<&str>,
    flags: REG_ROUTINE_FLAGS,
) -> Option<Vec<u16>> {
    let subkey = wide(subkey);
    let value = value.map(wide);
    let value_ptr = value
        .as_ref()
        .map_or(PCWSTR::null(), |value| PCWSTR(value.as_ptr()));
    let flags = flags | RRF_SUBKEY_WOW6464KEY;
    let mut size = 0u32;
    // SAFETY: both names are NUL-terminated buffers alive for the call;
    // with no data pointer the call only writes the size to `size`.
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(subkey.as_ptr()),
            value_ptr,
            flags,
            None,
            None,
            Some(&raw mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    // A little slack in case the value grows between the two calls.
    let mut data = vec![0u16; (size as usize).div_ceil(2) + 64];
    let mut size = u32::try_from(data.len() * 2).ok()?;
    // SAFETY: `data` is writable for `size` bytes, which the call is told;
    // the names are alive and NUL-terminated as above.
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(subkey.as_ptr()),
            value_ptr,
            flags,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    data.truncate(size as usize / 2);
    Some(data)
}

/// A `REG_SZ` value (or the key's default value when `value` is `None`).
pub(crate) fn read_string(subkey: &str, value: Option<&str>) -> Option<String> {
    let data = read(HKEY_LOCAL_MACHINE, subkey, value, RRF_RT_REG_SZ)?;
    let end = data
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(data.len());
    String::from_utf16(&data[..end]).ok()
}

/// A `REG_MULTI_SZ` value.
pub(crate) fn read_multi_string(subkey: &str, value: &str) -> Option<Vec<String>> {
    read(HKEY_LOCAL_MACHINE, subkey, Some(value), RRF_RT_REG_MULTI_SZ)
        .map(|data| split_multi_sz(&data))
}

/// A `REG_MULTI_SZ` value of this account; empty when it is missing.
pub(crate) fn read_own_list(subkey: &str, value: &str) -> Vec<String> {
    read(HKEY_CURRENT_USER, subkey, Some(value), RRF_RT_REG_MULTI_SZ)
        .map_or_default(|data| split_multi_sz(&data))
}

/// Write a `REG_MULTI_SZ` value of this account, creating its key; an
/// empty list deletes the value.
pub(crate) fn write_own_list(subkey: &str, value: &str, entries: &[String]) -> Result<(), String> {
    let (subkey, value) = (wide(subkey), wide(value));
    let status = if entries.is_empty() {
        // SAFETY: both names are NUL-terminated buffers alive for the call.
        unsafe {
            RegDeleteKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                PCWSTR(value.as_ptr()),
            )
        }
    } else {
        let mut data: Vec<u16> = entries.iter().flat_map(|entry| wide(entry)).collect();
        data.push(0);
        let size = u32::try_from(data.len() * 2).map_err(|_| "the list is too long".to_owned())?;
        // SAFETY: as above; `data` is readable for `size` bytes.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                PCWSTR(value.as_ptr()),
                REG_MULTI_SZ.0,
                Some(data.as_ptr().cast()),
                size,
            )
        }
    };
    if status == ERROR_SUCCESS || (entries.is_empty() && status == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(format!("registry error {}", status.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_value_every_windows_installation_has() {
        let build = read_string(
            "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
            Some("CurrentBuildNumber"),
        )
        .expect("CurrentBuildNumber");
        assert!(build.parse::<u32>().is_ok(), "{build}");
    }

    #[test]
    fn missing_keys_and_wrong_types_read_as_none() {
        assert_eq!(
            read_string("SOFTWARE\\OpenRecord\\DoesNotExist\\Really", None),
            None
        );
        // CurrentBuildNumber is REG_SZ, not REG_MULTI_SZ.
        assert_eq!(
            read_multi_string(
                "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
                "CurrentBuildNumber"
            ),
            None
        );
    }
}
