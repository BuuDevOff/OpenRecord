//! The frame ring's shared memory, seen from the media source.
//!
//! The source creates the ring: only Session 0 or privileged processes may
//! create `Global\` file mappings (creating one elsewhere needs
//! `SeCreateGlobalPrivilege`; opening one does not), and Frame Server runs
//! in Session 0. The section is page-file backed and protected by the SDDL
//! built from the installer's allow-list (`shared::security::ring_sddl`):
//! full access for SYSTEM and LOCAL SERVICE, read and write for each
//! allowed user, and a medium mandatory label. A missing or invalid list
//! fails closed: no ring, and the camera shows the placeholder.
//!
//! Test rings (`Local\OpenRecord.VirtualCamera.test.*`) get the default
//! security of the creating process. They are refused when this process
//! runs under a service account, as it does inside Frame Server: there the
//! session namespace is Session 0's, where services create their objects
//! in the global namespace by default, so a `Local\` name would not stay
//! private to a test.
//!
//! The one `unsafe` step of the data path is turning the mapped view into
//! `&[AtomicU64]`, in [`RingMemory::as_ref`].

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::sync::atomic::AtomicU64;

use windows::core::HSTRING;
use windows::Win32::Foundation::{
    CloseHandle, LocalFree, ERROR_SUCCESS, HANDLE, HLOCAL, INVALID_HANDLE_VALUE,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, IsWellKnownSid, TokenUser, WinLocalServiceSid, WinLocalSystemSid,
    WinNetworkServiceSid, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, UnmapViewOfFile, VirtualQuery, FILE_MAP_READ,
    FILE_MAP_WRITE, MEMORY_BASIC_INFORMATION, MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
    SEC_COMMIT,
};
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_MULTI_SZ, RRF_SUBKEY_WOW6464KEY,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_core::PCWSTR;

use crate::shared::ids;
use crate::shared::ring::{Layout, RingReader};
use crate::shared::security::{ring_sddl, split_multi_sz};

/// Which ring the source uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RingTarget {
    /// `Global\OpenRecord.VirtualCamera.v1`, secured by the allow-list.
    Production,
    /// A validated `Local\` test ring with default security.
    Test(String),
}

/// Why no ring could be opened. The camera then shows the placeholder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RingFailure {
    /// The allow-list is missing or invalid: fail closed.
    NoAllowList,
    /// A Win32 call failed, with its HRESULT.
    Os(i32),
    /// The section exists with another size or an invalid header.
    Invalid,
}

/// A mapped view of the ring section.
#[derive(Debug)]
pub(crate) struct RingMemory {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    words: usize,
}

// SAFETY: the handle and the view belong to this value alone and are
// released once, in Drop; the view is only accessed as atomics, so it may
// be shared between threads like the `AtomicU64`s it holds.
unsafe impl Send for RingMemory {}
// SAFETY: see Send: shared access goes through atomics only.
unsafe impl Sync for RingMemory {}

impl AsRef<[AtomicU64]> for RingMemory {
    fn as_ref(&self) -> &[AtomicU64] {
        // SAFETY: `view` maps `words * 8` bytes of committed shared memory
        // (requested size, checked with VirtualQuery), page aligned and so
        // aligned for u64, and stays mapped until Drop, which needs
        // `&mut self` and so cannot run while this borrow lives. AtomicU64
        // has the layout of u64, and both processes access the memory only
        // through atomic operations, so concurrent changes by the writer
        // are not data races.
        unsafe { std::slice::from_raw_parts(self.view.Value.cast::<AtomicU64>(), self.words) }
    }
}

impl Drop for RingMemory {
    fn drop(&mut self) {
        if !self.view.Value.is_null() {
            // SAFETY: the view was mapped by `map` and is unmapped once.
            let _ = unsafe { UnmapViewOfFile(self.view) };
        }
        // SAFETY: the handle is owned by this value and closed once.
        let _ = unsafe { CloseHandle(self.handle) };
    }
}

/// A security descriptor from `ConvertStringSecurityDescriptorToSecurityDescriptorW`,
/// freed with `LocalFree`.
struct LocalDescriptor(PSECURITY_DESCRIPTOR);

impl Drop for LocalDescriptor {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            // SAFETY: the descriptor was allocated by the conversion with
            // LocalAlloc and is freed once.
            let _ = unsafe { LocalFree(Some(HLOCAL(self.0 .0))) };
        }
    }
}

/// The SIDs allowed to write the ring, from HKLM. `None` when the value
/// is missing or not a `REG_MULTI_SZ`.
fn allowed_users() -> Option<Vec<String>> {
    let subkey: Vec<u16> = ids::SETTINGS_KEY.encode_utf16().chain([0]).collect();
    let value: Vec<u16> = ids::ALLOWED_USERS_VALUE.encode_utf16().chain([0]).collect();
    let flags = RRF_RT_REG_MULTI_SZ | RRF_SUBKEY_WOW6464KEY;
    let mut size = 0u32;
    // SAFETY: both names are NUL-terminated buffers alive for the call;
    // with no data pointer the call only writes the size.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            flags,
            None,
            None,
            Some(&raw mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    // Slack in case the value grows between the two calls; capped so a
    // hostile size cannot exhaust memory (the list holds a few SIDs).
    let units = usize::try_from(size).ok()?.div_ceil(2).checked_add(64)?;
    if units > 64 * 1024 {
        return None;
    }
    let mut data = vec![0u16; units];
    let mut size = u32::try_from(units.checked_mul(2)?).ok()?;
    // SAFETY: `data` is writable for `size` bytes, which the call is told;
    // the names are alive and NUL-terminated as above.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            flags,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    data.truncate(usize::try_from(size).ok()?.checked_div(2)?);
    Some(split_multi_sz(&data))
}

/// Create (or open, when it already exists) the ring section `name` and
/// map it. `sddl` is the security descriptor for a new section; an
/// existing section keeps its own.
fn create_section(
    name: &str,
    sddl: Option<&str>,
    layout: &Layout,
) -> Result<RingMemory, RingFailure> {
    let os = |error: windows_core::Error| RingFailure::Os(error.code().0);
    let descriptor = match sddl {
        Some(sddl) => {
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            // SAFETY: `sddl` is a valid HSTRING alive for the call and
            // `descriptor` a valid out-parameter; the result is freed by
            // LocalDescriptor.
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    &HSTRING::from(sddl),
                    SDDL_REVISION_1,
                    &raw mut descriptor,
                    None,
                )
            }
            .map_err(os)?;
            Some(LocalDescriptor(descriptor))
        }
        None => None,
    };
    let attributes = descriptor.as_ref().map(|descriptor| SECURITY_ATTRIBUTES {
        nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
        lpSecurityDescriptor: descriptor.0 .0,
        bInheritHandle: false.into(),
    });
    let size = u64::try_from(layout.total_bytes()).map_err(|_| RingFailure::Invalid)?;
    let high = u32::try_from(size >> 32).map_err(|_| RingFailure::Invalid)?;
    let low = u32::try_from(size & 0xFFFF_FFFF).map_err(|_| RingFailure::Invalid)?;
    // SAFETY: INVALID_HANDLE_VALUE asks for a page-file backed section;
    // the attributes, when present, point at a descriptor alive until the
    // end of this function; the name is alive for the call.
    let handle = unsafe {
        CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            attributes.as_ref().map(std::ptr::from_ref),
            PAGE_READWRITE | SEC_COMMIT,
            high,
            low,
            &HSTRING::from(name),
        )
    }
    .map_err(os)?;
    map(handle, layout)
}

/// Map `layout`'s size of the section `handle`, taking ownership of it.
fn map(handle: HANDLE, layout: &Layout) -> Result<RingMemory, RingFailure> {
    let bytes = layout.total_bytes();
    // SAFETY: `handle` is an open section handle with read and write
    // access. Mapping more than the section holds fails, which is the
    // first size check.
    let view = unsafe { MapViewOfFile(handle, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, bytes) };
    // From here on, Drop releases the handle and the view.
    let memory = RingMemory {
        handle,
        view,
        words: bytes.checked_div(8).unwrap_or(0),
    };
    if view.Value.is_null() {
        return Err(RingFailure::Os(windows_core::Error::from_thread().code().0));
    }
    let mut info = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: `info` is a valid out-parameter of the size passed.
    let written = unsafe {
        VirtualQuery(
            Some(view.Value.cast_const()),
            &raw mut info,
            std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
        )
    };
    if written == 0 || info.RegionSize < bytes || view.Value.align_offset(8) != 0 {
        return Err(RingFailure::Invalid);
    }
    Ok(memory)
}

/// Create the ring of `target` and initialise its header, as the reader.
///
/// An existing section (a previous activation still mapped by Open Record)
/// is reused: its header is rewritten, which a writer already attached
/// survives (tested in `shared::ring`), and its size is checked.
pub(crate) fn open(target: &RingTarget) -> Result<RingReader<RingMemory>, RingFailure> {
    let layout = Layout::V1;
    let memory = match target {
        RingTarget::Production => {
            let allowed = allowed_users().ok_or(RingFailure::NoAllowList)?;
            let sddl = ring_sddl(&allowed).map_err(|_| RingFailure::NoAllowList)?;
            create_section(ids::RING_NAME, Some(&sddl), &layout)?
        }
        RingTarget::Test(name)
            if ids::is_valid_test_ring_name(name) && !runs_as_service_account() =>
        {
            create_section(name, None, &layout)?
        }
        RingTarget::Test(_) => return Err(RingFailure::Invalid),
    };
    RingReader::create(memory, layout).map_err(|_| RingFailure::Invalid)
}

/// Whether this process runs as SYSTEM, LOCAL SERVICE or NETWORK SERVICE,
/// as Frame Server (LOCAL SERVICE) and FrameServerMonitor (SYSTEM) do.
/// `true` as well when the account cannot be read, so that the test ring
/// override fails closed.
pub(crate) fn runs_as_service_account() -> bool {
    let mut token = HANDLE::default();
    // SAFETY: GetCurrentProcess returns a pseudo handle that needs no
    // closing; `token` is a valid out-parameter.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) }.is_err() {
        return true;
    }
    let mut size = 0u32;
    // SAFETY: a size query with no buffer; it fails with
    // ERROR_INSUFFICIENT_BUFFER by design and writes the needed size.
    let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &raw mut size) };
    // A TOKEN_USER is a pointer and a SID of at most 68 bytes; 4 KiB is
    // ample and bounds the allocation.
    let words = usize::try_from(size)
        .ok()
        .filter(|&bytes| bytes > 0 && bytes <= 4096)
        .map(|bytes| bytes.div_ceil(8));
    let service = words.is_none_or(|words| {
        // u64 words keep the buffer aligned for TOKEN_USER and its SID.
        let mut buffer = vec![0u64; words];
        // SAFETY: `buffer` is writable for at least `size` bytes, which
        // the call is told.
        let read = unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                Some(buffer.as_mut_ptr().cast()),
                size,
                &raw mut size,
            )
        };
        if read.is_err() {
            return true;
        }
        // SAFETY: the call succeeded, so the 8-byte aligned buffer starts
        // with a TOKEN_USER whose SID points inside the buffer, which
        // outlives `user`.
        let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
        [WinLocalSystemSid, WinLocalServiceSid, WinNetworkServiceSid]
            .into_iter()
            // SAFETY: `user.User.Sid` is a valid SID inside `buffer`.
            .any(|kind| unsafe { IsWellKnownSid(user.User.Sid, kind) }.as_bool())
    });
    // SAFETY: the token was opened above and is closed once.
    let _ = unsafe { CloseHandle(token) };
    service
}
