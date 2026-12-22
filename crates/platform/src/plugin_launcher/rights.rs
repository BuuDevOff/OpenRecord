//! The rights a plugin process runs with (ADR-0269): fewer than those of
//! the user who started Open Record. This module may use `unsafe`; each
//! block states why it is sound.
//!
//! [`lowered_token`] is Open Record's own token with every privilege taken
//! out but the one to pass through folders, the Administrators group kept
//! only to be denied, and the low integrity level: Windows then refuses the
//! process every write to the user's files, settings and registry, and
//! every handle or window message into the user's other programs. It can
//! still read what the user can read.
//!
//! [`writable_when_lowered`] gives the plugin its own data folder back.
//!
//! Sources: `CreateRestrictedToken`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-createrestrictedtoken>;
//! starting a process at low integrity and labelling a folder,
//! <https://learn.microsoft.com/en-us/previous-versions/dotnet/articles/bb625960(v=msdn.10)>;
//! `AddMandatoryAce`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-addmandatoryace>;
//! `SetFileSecurityW`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-setfilesecurityw>.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::os::windows::io::{FromRawHandle, OwnedHandle};

use ::windows::core::PCWSTR;
use ::windows::Win32::Foundation::HANDLE;
use ::windows::Win32::Security::{
    AddMandatoryAce, CreateRestrictedToken, CreateWellKnownSid, InitializeAcl,
    InitializeSecurityDescriptor, SetFileSecurityW, SetSecurityDescriptorSacl, SetTokenInformation,
    TokenIntegrityLevel, WinBuiltinAdministratorsSid, WinLowLabelSid, ACL, ACL_REVISION,
    CONTAINER_INHERIT_ACE, DISABLE_MAX_PRIVILEGE, LABEL_SECURITY_INFORMATION, OBJECT_INHERIT_ACE,
    PSECURITY_DESCRIPTOR, PSID, SECURITY_DESCRIPTOR, SID_AND_ATTRIBUTES, TOKEN_ADJUST_DEFAULT,
    TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, WELL_KNOWN_SID_TYPE,
};
use ::windows::Win32::System::SystemServices::{
    SECURITY_DESCRIPTOR_REVISION, SE_GROUP_INTEGRITY, SYSTEM_MANDATORY_LABEL_NO_WRITE_UP,
};
use ::windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use super::win32::{byte_size, raw};

/// The most bytes a security identifier takes (`SECURITY_MAX_SID_SIZE` is
/// 68), in words so that it is aligned.
type SidBuffer = [u32; 17];

/// A well-known security identifier.
fn well_known(kind: WELL_KNOWN_SID_TYPE) -> io::Result<SidBuffer> {
    let mut sid: SidBuffer = [0; 17];
    let mut size = byte_size::<SidBuffer>()?;
    // SAFETY: the buffer holds `size` bytes, enough for any identifier;
    // these two need no domain.
    unsafe { CreateWellKnownSid(kind, None, Some(pointer(&mut sid)), &raw mut size) }?;
    Ok(sid)
}

fn pointer(sid: &mut SidBuffer) -> PSID {
    PSID(sid.as_mut_ptr().cast::<c_void>())
}

/// Open Record's own token with the least rights a plugin runs with; see
/// the module documentation.
pub(super) fn lowered_token() -> io::Result<OwnedHandle> {
    let mut own = HANDLE::default();
    // SAFETY: the pseudo handle of this process needs no closing; the
    // out-pointer is valid.
    unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT,
            &raw mut own,
        )
    }?;
    // SAFETY: the call succeeded: the handle is open and ours.
    let own = unsafe { OwnedHandle::from_raw_handle(own.0) };

    let mut administrators = well_known(WinBuiltinAdministratorsSid)?;
    let denied = [SID_AND_ATTRIBUTES {
        Sid: pointer(&mut administrators),
        Attributes: 0,
    }];
    let mut lowered = HANDLE::default();
    // SAFETY: the token is open for duplication; the one identifier to
    // deny lives past the call; the out-pointer is valid.
    unsafe {
        CreateRestrictedToken(
            raw(&own),
            DISABLE_MAX_PRIVILEGE,
            Some(&denied),
            None,
            None,
            &raw mut lowered,
        )
    }?;
    // SAFETY: the call succeeded: the handle is open and ours.
    let lowered = unsafe { OwnedHandle::from_raw_handle(lowered.0) };

    let mut low = well_known(WinLowLabelSid)?;
    let label = TOKEN_MANDATORY_LABEL {
        Label: SID_AND_ATTRIBUTES {
            Sid: pointer(&mut low),
            Attributes: SE_GROUP_INTEGRITY.cast_unsigned(),
        },
    };
    // SAFETY: the new token has the access of the one it was made from;
    // `label` is the structure the class names and points to an
    // identifier that lives past the call.
    unsafe {
        SetTokenInformation(
            raw(&lowered),
            TokenIntegrityLevel,
            (&raw const label).cast::<c_void>(),
            byte_size::<TOKEN_MANDATORY_LABEL>()?,
        )
    }?;
    Ok(lowered)
}

/// Let a low-integrity process write into the folder `folder` (a
/// NUL-ended path) and into what is made in it from now on. What is
/// already inside keeps its level: nothing is followed or walked.
pub(super) fn writable_when_lowered(folder: &[u16]) -> io::Result<()> {
    debug_assert_eq!(folder.last(), Some(&0));
    let mut low = well_known(WinLowLabelSid)?;
    // An access control list of one entry: its header, the entry's own
    // 8 bytes and the identifier, with room to spare. In words: aligned.
    let mut list = [0_u32; 32];
    let acl = list.as_mut_ptr().cast::<ACL>();
    // SAFETY: `acl` points to 128 zeroed, aligned bytes, more than the
    // list needs, and the size given is theirs; `low` is an identifier.
    unsafe {
        InitializeAcl(acl, byte_size::<[u32; 32]>()?, ACL_REVISION)?;
        AddMandatoryAce(
            acl,
            ACL_REVISION,
            OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE,
            SYSTEM_MANDATORY_LABEL_NO_WRITE_UP,
            pointer(&mut low),
        )?;
    }
    let mut descriptor = SECURITY_DESCRIPTOR::default();
    let descriptor = PSECURITY_DESCRIPTOR((&raw mut descriptor).cast::<c_void>());
    // SAFETY: `descriptor` is a whole security descriptor, and it, the
    // list it refers to and the NUL-ended path outlive the calls.
    unsafe {
        InitializeSecurityDescriptor(descriptor, SECURITY_DESCRIPTOR_REVISION)?;
        SetSecurityDescriptorSacl(descriptor, true, Some(acl), false)?;
        SetFileSecurityW(
            PCWSTR(folder.as_ptr()),
            LABEL_SECURITY_INFORMATION,
            descriptor,
        )
        .ok()?;
    }
    Ok(())
}

const _: () = assert!(size_of::<SidBuffer>() == 68);
