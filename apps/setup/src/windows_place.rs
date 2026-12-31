//! The installation folder on the disk (ADR-0469): checked by what
//! Windows says of it, and held so that it stays what was checked.
//!
//! [`hold`] goes down from the top of the disk, one folder at a time. Each
//! is opened without following a link and without letting another program
//! rename or delete it, and stays open until [`Held::release`]: a folder
//! that was checked cannot be swapped for another while the files are
//! written by their paths. A folder that is missing is made with its
//! permissions in the same call, so it is never open to an account.
//!
//! Nothing here asks for rights: the window runs the same checks with the
//! person's own ([`Mode::Look`]), and the tests run them in a temporary
//! folder with the account that runs them as the one trusted.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, LocalFree, ERROR_SUCCESS, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    ConvertStringSidToSidW, GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT,
};
use windows::Win32::Security::{
    GetAce, GetSecurityDescriptorControl, SetTokenInformation, TokenOwner, ACCESS_ALLOWED_ACE,
    ACE_HEADER, ACL, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
    PSID, SECURITY_ATTRIBUTES, SE_DACL_PROTECTED, TOKEN_ADJUST_DEFAULT, TOKEN_OWNER,
};
use windows::Win32::Storage::FileSystem::{
    CreateDirectoryW, CreateFileW, GetDiskFreeSpaceExW, GetDriveTypeW, GetFileInformationByHandle,
    GetFinalPathNameByHandleW, GetVolumeInformationByHandleW, QueryDosDeviceW,
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY,
    FILE_NAME_NORMALIZED, FILE_SHARE_DELETE, FILE_SHARE_MODE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING, READ_CONTROL,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::GetProfilesDirectoryW;

use crate::access::{self, Access, Entry, Kind, Trusted, What};
use crate::files::LIST;
use crate::place::{self, PlaceProblem, Reserved};
use crate::step::UNINSTALLER;

/// What `GetDriveType` answers for a disk fixed in the computer.
const DRIVE_FIXED: u32 = 3;
/// Windows' errors for a file or a folder that is not there.
const NOT_FOUND: [u32; 2] = [2, 3];
/// And for one this account may not open.
const DENIED: u32 = 5;

/// What a folder is held for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Only to say whether it could be installed in: nothing is made, and
    /// what this account cannot read is left to the step.
    Look,
    /// To install in it: what is missing is made.
    Room,
    /// It is there, with an installation in it.
    Installed,
}

fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

fn text_of(units: &[u16]) -> String {
    let end = units.iter().position(|unit| *unit == 0);
    String::from_utf16_lossy(&units[..end.unwrap_or(units.len())])
}

/// The number Windows gives an error.
fn code_of(error: &windows::core::Error) -> u32 {
    // A bit pattern, read as one.
    #[allow(clippy::cast_sign_loss)]
    let code = error.code().0 as u32;
    code & 0xFFFF
}

/// A file or a folder kept open.
struct Pin(HANDLE);

impl Drop for Pin {
    fn drop(&mut self) {
        // SAFETY: opened by `open`, closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

impl Pin {
    /// Open what is at `path` itself, never what a link there leads to.
    fn open(path: &str, rights: u32, shared: FILE_SHARE_MODE) -> windows::core::Result<Self> {
        let name = wide(path);
        // SAFETY: a NUL-terminated name that outlives the call; the handle
        // is closed by its owner.
        unsafe {
            CreateFileW(
                PCWSTR(name.as_ptr()),
                rights,
                shared,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                None,
            )
        }
        .map(Self)
    }

    /// Open a folder so that it can be neither renamed nor deleted while
    /// this is alive: both need an opening this one does not share with.
    /// The right to list it is what makes Windows count the sharing.
    fn folder(path: &str) -> windows::core::Result<Self> {
        Self::open(
            path,
            FILE_LIST_DIRECTORY.0 | READ_CONTROL.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
        )
    }

    /// Open anything only to read who may change it.
    fn to_read_access(path: &str) -> windows::core::Result<Self> {
        Self::open(
            path,
            READ_CONTROL.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        )
    }

    /// Whether it is a folder, and not a link to one.
    fn is_folder(&self) -> bool {
        let mut information = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: an open handle and a local to write to.
        if unsafe { GetFileInformationByHandle(self.0, &raw mut information) }.is_err() {
            return false;
        }
        let attributes = information.dwFileAttributes;
        attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0
            && attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
    }

    /// Its name as Windows has it, with its drive letter, links and short
    /// names resolved.
    fn real_name(&self) -> Option<String> {
        let mut buffer = [0_u16; 1024];
        // SAFETY: an open handle and a buffer writable for its length.
        let length =
            unsafe { GetFinalPathNameByHandleW(self.0, &mut buffer, FILE_NAME_NORMALIZED) };
        let units = buffer.get(..usize::try_from(length).ok()?)?;
        let name = String::from_utf16(units).ok()?;
        (!name.is_empty()).then(|| name.strip_prefix("\\\\?\\").unwrap_or(&name).to_owned())
    }

    /// The file system of its disk.
    fn file_system(&self) -> String {
        let mut name = [0_u16; 64];
        // SAFETY: an open handle and a buffer writable for its length.
        let read = unsafe {
            GetVolumeInformationByHandleW(self.0, None, None, None, None, Some(&mut name))
        };
        read.map_or_default(|()| text_of(&name))
    }

    /// Who may change it.
    fn access(&self) -> Option<Access> {
        let (mut owner, mut list) = (PSID::default(), std::ptr::null_mut::<ACL>());
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: an open handle with the right to read this, and locals
        // to write to. On success `descriptor` is ours to free, and the
        // owner and the list point into it.
        let status = unsafe {
            GetSecurityInfo(
                self.0,
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                Some(&raw mut owner),
                None,
                Some(&raw mut list),
                None,
                Some(&raw mut descriptor),
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        // SAFETY: the descriptor is alive until it is freed just below.
        let access = unsafe { read_access(descriptor, owner, list) };
        // SAFETY: allocated by GetSecurityInfo, unused after.
        unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
        access
    }
}

/// A SID as text.
///
/// # Safety
///
/// `sid` points to a SID that is alive.
unsafe fn sid_text(sid: PSID) -> Option<String> {
    let mut text = PWSTR::null();
    // SAFETY: by the caller; on success `text` is ours to free.
    unsafe { ConvertSidToStringSidW(sid, &raw mut text) }.ok()?;
    // SAFETY: a NUL-terminated string from the call above.
    let read = unsafe { text.to_string() }.ok();
    // SAFETY: allocated by the call above, unused after.
    unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
    read
}

/// # Safety
///
/// `descriptor` is alive, and `owner` and `list` point into it or are
/// null.
unsafe fn read_access(
    descriptor: PSECURITY_DESCRIPTOR,
    owner: PSID,
    list: *const ACL,
) -> Option<Access> {
    let (mut control, mut revision) = (0_u16, 0_u32);
    // SAFETY: by the caller, and two locals to write to.
    unsafe { GetSecurityDescriptorControl(descriptor, &raw mut control, &raw mut revision) }
        .ok()?;
    if owner.0.is_null() {
        return None;
    }
    // SAFETY: by the caller.
    let owner = unsafe { sid_text(owner) }?;
    let entries = if list.is_null() {
        None
    } else {
        let mut entries = Vec::new();
        // SAFETY: by the caller.
        let count = unsafe { (*list).AceCount };
        for index in 0..u32::from(count) {
            let mut entry = std::ptr::null_mut::<c_void>();
            // SAFETY: an index within the list; the entry points into it.
            unsafe { GetAce(list, index, &raw mut entry) }.ok()?;
            // SAFETY: every entry starts with this header.
            let header = unsafe { *entry.cast::<ACE_HEADER>() };
            let kind = match header.AceType {
                0 => Kind::Allows,
                1 => Kind::Denies,
                _ => Kind::Other,
            };
            let (sid, rights) = if kind == Kind::Other {
                (String::new(), 0)
            } else {
                let plain = entry.cast::<ACCESS_ALLOWED_ACE>();
                // SAFETY: entries of these two kinds have this layout, the
                // SID starting where `SidStart` is.
                unsafe {
                    let sid = PSID((&raw mut (*plain).SidStart).cast());
                    (sid_text(sid)?, (*plain).Mask)
                }
            };
            entries.push(Entry {
                kind,
                sid,
                rights,
                flags: header.AceFlags,
            });
        }
        Some(entries)
    };
    Some(Access {
        owner,
        protected: control & SE_DACL_PROTECTED.0 != 0,
        entries,
    })
}

/// Make the folder `path` with the permissions of [`access::lock`], in one
/// call: it never exists with others.
fn make_locked(path: &str, trusted: Trusted<'_>) -> io::Result<()> {
    let (name, lock) = (wide(path), wide(access::lock_text(trusted)));
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: a NUL-terminated text; on success `descriptor` is ours to
    // free.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(lock.as_ptr()),
            SDDL_REVISION_1,
            &raw mut descriptor,
            None,
        )
    }
    .map_err(io::Error::other)?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    // SAFETY: a NUL-terminated name and attributes alive for the call.
    let made = unsafe { CreateDirectoryW(PCWSTR(name.as_ptr()), Some(&raw const attributes)) };
    // SAFETY: allocated by the conversion above, unused after.
    unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    made.map_err(io::Error::other)
}

/// Have what this process makes from now on belong to `owner`, a SID as
/// text, and say whether Windows took it. The step asks for the
/// administrators: where Windows asks no permission, or from the built-in
/// Administrator account, what a process with administrator rights makes
/// belongs to its account otherwise, and a file must belong to who is
/// trusted ([`is_sealed`]). Windows takes only an owner the process may
/// give: the administrators for a process with their rights.
pub(crate) fn own_as(owner: &str) -> bool {
    let name = wide(owner);
    let mut sid = PSID::default();
    // SAFETY: a NUL-terminated text; on success `sid` is ours to free.
    if unsafe { ConvertStringSidToSidW(PCWSTR(name.as_ptr()), &raw mut sid) }.is_err() {
        return false;
    }
    let mut token = HANDLE::default();
    // SAFETY: this process, and a local to write to; the token is closed
    // below.
    let opened =
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_DEFAULT, &raw mut token) };
    let set = opened.is_ok() && {
        let owner = TOKEN_OWNER { Owner: sid };
        let length = u32::try_from(size_of::<TOKEN_OWNER>()).unwrap_or(0);
        // SAFETY: an open token and a structure alive for the call, of
        // the length given; the SID is alive until it is freed below.
        let set =
            unsafe { SetTokenInformation(token, TokenOwner, (&raw const owner).cast(), length) };
        // SAFETY: opened just above, closed once.
        let _ = unsafe { CloseHandle(token) };
        set.is_ok()
    };
    // SAFETY: allocated by the conversion above, unused after.
    unsafe { LocalFree(Some(HLOCAL(sid.0))) };
    set
}

/// Whether `disk` (`D:\`) is a disk fixed in this computer: not a
/// network, a removable or a substituted drive.
fn is_fixed(disk: &str) -> bool {
    let (root, letter) = (wide(disk), wide(&disk[..2]));
    let mut device = [0_u16; 512];
    // SAFETY: NUL-terminated names and a buffer writable for its length.
    let (kind, named) = unsafe {
        (
            GetDriveTypeW(PCWSTR(root.as_ptr())),
            QueryDosDeviceW(PCWSTR(letter.as_ptr()), Some(&mut device)),
        )
    };
    kind == DRIVE_FIXED && named != 0 && !place::is_substituted(&text_of(&device))
}

/// Folders held open, and those made on the way.
#[derive(Default)]
pub(crate) struct Held {
    pins: Vec<Pin>,
    made: Vec<String>,
}

impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Held")
            .field("folders", &self.pins.len())
            .field("made", &self.made.len())
            .finish()
    }
}

impl Held {
    /// Let go of the folders. Those that were made and hold nothing go.
    pub(crate) fn release(mut self) {
        self.pins.clear();
        for made in self.made.iter().rev() {
            let _ = fs::remove_dir(made);
        }
    }
}

/// Whether the folder at `path` holds nothing, and whether it holds an
/// installation: the uninstaller with the list of its files.
fn holds(path: &str) -> (bool, bool) {
    let empty = fs::read_dir(path).is_ok_and(|mut inside| inside.next().is_none());
    let ours = [UNINSTALLER, LIST]
        .iter()
        .all(|name| Path::new(path).join(name).is_file());
    (empty, ours)
}

/// One folder on the way down: open it, or make it. `judged` is whether
/// its permissions count.
fn step_down(
    at: &str,
    (last, judged): (bool, bool),
    mode: Mode,
    rule: Option<Trusted<'_>>,
    held: &mut Held,
) -> Result<bool, PlaceProblem> {
    let pin = match Pin::folder(at) {
        Ok(pin) => pin,
        Err(error) if NOT_FOUND.contains(&code_of(&error)) => match mode {
            Mode::Look => return Ok(false),
            // In Program Files, nothing installed is nothing to hold.
            Mode::Installed if rule.is_none() => return Ok(false),
            Mode::Installed => return Err(PlaceProblem::Taken),
            Mode::Room => {
                let created = match rule {
                    Some(trusted) => make_locked(at, trusted),
                    None => fs::create_dir(at),
                };
                created.map_err(|_| PlaceProblem::Link)?;
                held.made.push(at.to_owned());
                let pin = Pin::folder(at).map_err(|_| PlaceProblem::Link)?;
                let kept = rule.is_none_or(|trusted| {
                    pin.access()
                        .is_some_and(|access| access::is_locked(&access, trusted))
                });
                if !kept {
                    return Err(PlaceProblem::FileSystem);
                }
                pin
            }
        },
        Err(error) if mode == Mode::Look && code_of(&error) == DENIED => return Ok(false),
        Err(_) => return Err(PlaceProblem::Link),
    };
    if !pin.is_folder() {
        return Err(PlaceProblem::Link);
    }
    let real = pin.real_name().ok_or(PlaceProblem::Link)?;
    let named = match (last, rule) {
        (true, Some(_)) => place::is_same(at, &real),
        _ => place::is_one(at, &real),
    };
    if !named {
        return Err(PlaceProblem::Link);
    }
    if let Some(trusted) = rule.filter(|_| judged) {
        let what = if last { What::Folder } else { What::Above };
        let access = pin.access().ok_or(PlaceProblem::Link)?;
        if !access::is_held(&access, what, trusted) {
            return Err(PlaceProblem::Open);
        }
        if last {
            let (empty, ours) = holds(at);
            if !ours && (mode == Mode::Installed || !empty) {
                return Err(PlaceProblem::Taken);
            }
        }
    }
    held.pins.push(pin);
    Ok(true)
}

/// `unjudged` is how many folders from the top of the disk are held and
/// read for links, but not for who may change them: none, but in the
/// tests, whose temporary folder is under folders of an account.
fn go_down(
    path: &str,
    mode: Mode,
    rule: Option<Trusted<'_>>,
    unjudged: usize,
    held: &mut Held,
) -> Result<(), PlaceProblem> {
    let lettered = path.as_bytes().get(1..3) == Some(b":\\") && path.is_char_boundary(3);
    if !lettered {
        return Err(PlaceProblem::Written);
    }
    let (disk, below) = path.split_at(3);
    // Before it is opened: a network drive is never waited for.
    if rule.is_some() && !is_fixed(disk) {
        return Err(PlaceProblem::Disk);
    }
    let top = Pin::folder(disk).map_err(|_| PlaceProblem::Disk)?;
    if let Some(trusted) = rule {
        if !place::keeps_permissions(&top.file_system()) {
            return Err(PlaceProblem::FileSystem);
        }
        let held_by_administrators = top
            .access()
            .is_some_and(|access| access::is_held(&access, What::Disk, trusted));
        if !held_by_administrators {
            return Err(PlaceProblem::Open);
        }
    }
    held.pins.push(top);
    let names: Vec<&str> = below.split('\\').collect();
    let mut at = disk[..2].to_owned();
    for (index, name) in names.iter().enumerate() {
        at = format!("{at}\\{name}");
        let which = (index + 1 == names.len(), index >= unjudged);
        if !step_down(&at, which, mode, rule, held)? {
            break;
        }
    }
    Ok(())
}

/// Check the folder `path` and hold it, with every folder above it.
///
/// With `rule`, `path` is one a person chose, already checked as a text
/// ([`place::check`]). It is taken when:
///
/// - its disk is fixed in this computer and keeps permissions (NTFS);
/// - no name of the path is a link, a short name or a substituted drive;
/// - only who is trusted can change it, rename it, or rename a folder
///   above it ([`access::is_held`]);
/// - it holds nothing, or an installation.
///
/// Without `rule` it is the folder in Program Files, Windows' own: only
/// links are refused, and what is missing is made as before, with the
/// permissions Program Files gives.
///
/// # Errors
///
/// Why it is refused. Nothing that was made is left.
pub(crate) fn hold(
    path: &str,
    mode: Mode,
    rule: Option<Trusted<'_>>,
) -> Result<Held, PlaceProblem> {
    hold_below(path, mode, rule, 0)
}

fn hold_below(
    path: &str,
    mode: Mode,
    rule: Option<Trusted<'_>>,
    unjudged: usize,
) -> Result<Held, PlaceProblem> {
    let mut held = Held::default();
    match go_down(path, mode, rule, unjudged, &mut held) {
        Ok(()) => Ok(held),
        Err(problem) => {
            held.release();
            Err(problem)
        }
    }
}

/// Whether only who is trusted can change what the folder `dir` holds now.
pub(crate) fn is_sealed(dir: &Path, trusted: Trusted<'_>) -> bool {
    let Ok(inside) = fs::read_dir(dir) else {
        return false;
    };
    inside.into_iter().all(|entry| {
        let Ok(entry) = entry else {
            return false;
        };
        let (path, is_folder) = (
            entry.path(),
            entry.file_type().is_ok_and(|kind| kind.is_dir()),
        );
        let what = if is_folder { What::Folder } else { What::File };
        path.to_str()
            .and_then(|path| Pin::to_read_access(path).ok())
            .and_then(|pin| pin.access())
            .is_some_and(|access| access::is_held(&access, what, trusted))
    })
}

/// The room left on the disk of `path`, for this account. A disk that is
/// not fixed in this computer is not asked: a network drive is never
/// waited for.
pub(crate) fn free_bytes(path: &str) -> Option<u64> {
    let disk = path.get(..3).filter(|disk| disk.ends_with(":\\"))?;
    if !is_fixed(disk) {
        return None;
    }
    let disk = wide(disk);
    let mut free = 0_u64;
    // SAFETY: a NUL-terminated name and a local to write to.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(disk.as_ptr()), Some(&raw mut free), None, None) }.ok()?;
    Some(free)
}

/// The folders of Windows nothing is installed in.
pub(crate) fn reserved() -> Reserved {
    let mut buffer = [0_u16; 512];
    let mut length = u32::try_from(buffer.len()).unwrap_or(0);
    // SAFETY: a buffer writable for `length` characters.
    let accounts =
        unsafe { GetProfilesDirectoryW(Some(PWSTR(buffer.as_mut_ptr())), &raw mut length) }
            .ok()
            .map(|()| text_of(&buffer));
    Reserved {
        windows: crate::windows::windows_dir().and_then(|dir| dir.to_str().map(str::to_owned)),
        accounts,
    }
}

#[cfg(test)]
#[path = "windows_place_tests.rs"]
mod tests;
