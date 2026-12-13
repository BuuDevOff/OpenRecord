//! The install and the removal, step by step, over [`Machine`]: the
//! registry and file operations of the former install and uninstall
//! scripts, with the same keys, values, types and order.
//!
//! Keys are created with default security, so they inherit from their
//! parents, and the installed DLL inherits the Program Files folder's
//! permissions, as with the scripts: no explicit ACL is written.

use std::path::{Path, PathBuf};

use super::image::{check_component, MACHINE_ARM64, MACHINE_X64};
use super::{user_account_sid, Outcome, MIN_WINDOWS_BUILD};
use crate::shared::ids;
use crate::shared::security::Sid;

/// Largest camera component read. The release build is well under 1 MiB.
pub const MAX_COMPONENT_BYTES: u64 = 32 * 1024 * 1024;

/// The media source's COM threading model.
pub const THREADING_MODEL: &str = "Both";
const THREADING_MODEL_VALUE: &str = "ThreadingModel";

/// The installation folder, under Program Files.
const INSTALL_FOLDERS: [&str; 2] = ["OpenRecord", "VirtualCamera"];

/// What the step needs to know about this PC and this executable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// The Windows build number.
    pub os_build: Option<u32>,
    /// The PE machine type of the processor (not of this process, which
    /// may be emulated).
    pub native_machine: Option<u16>,
    /// Whether this process is 64-bit, so that it sees the 64-bit
    /// registry and Program Files.
    pub process_is_64_bit: bool,
    /// The Program Files folder.
    pub program_files: Option<PathBuf>,
    /// Where the component is expected: next to the executable.
    pub component: Option<PathBuf>,
    /// Whether `vcruntime140.dll` is in the system folder.
    pub vc_runtime_installed: bool,
}

/// What Windows says a SID is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountKind {
    /// A user account.
    User,
    /// A group, an alias or a well-known group.
    Group,
    /// Unknown here, for instance a domain account while the domain is
    /// out of reach.
    Unknown,
}

/// A failed registry or file operation. It carries no path or value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MachineError {
    /// The file is in use (Frame Server holds the DLL).
    InUse,
    /// Anything else.
    Failed,
}

impl From<MachineError> for Outcome {
    fn from(error: MachineError) -> Self {
        match error {
            MachineError::InUse => Self::InUse,
            MachineError::Failed => Self::Failed,
        }
    }
}

/// The registry (`HKEY_LOCAL_MACHINE`, 64-bit view) and the file system.
/// Keys are paths below `HKEY_LOCAL_MACHINE`; `None` names a key's
/// default value.
pub trait Machine {
    /// A `REG_MULTI_SZ` value; `None` when the key or the value is
    /// missing or has another type.
    fn read_multi_string(
        &self,
        key: &str,
        value: &str,
    ) -> Result<Option<Vec<String>>, MachineError>;
    /// Create `key` if needed and set a `REG_SZ` value.
    fn set_string(
        &mut self,
        key: &str,
        value: Option<&str>,
        data: &str,
    ) -> Result<(), MachineError>;
    /// Create `key` if needed and set a `REG_MULTI_SZ` value.
    fn set_multi_string(
        &mut self,
        key: &str,
        value: &str,
        data: &[String],
    ) -> Result<(), MachineError>;
    /// Create `key` if needed and set a `REG_DWORD` value.
    fn set_dword(&mut self, key: &str, value: &str, data: u32) -> Result<(), MachineError>;
    /// Delete `key`, its values and its subkeys. A missing key is not an
    /// error.
    fn delete_tree(&mut self, key: &str) -> Result<(), MachineError>;
    /// Delete `key` if it has no value and no subkey.
    fn delete_key_if_empty(&mut self, key: &str) -> Result<(), MachineError>;
    /// The file's bytes, at most `limit + 1` of them; `None` when it is
    /// missing.
    fn read_file(&self, path: &Path, limit: u64) -> Result<Option<Vec<u8>>, MachineError>;
    /// Create the folders up to `path` and replace the file with `bytes`.
    fn replace_file(&mut self, path: &Path, bytes: &[u8]) -> Result<(), MachineError>;
    /// Delete the file. A missing file is not an error.
    fn remove_file(&mut self, path: &Path) -> Result<(), MachineError>;
    /// Delete the folder if it exists and is empty.
    fn remove_dir_if_empty(&mut self, path: &Path) -> Result<(), MachineError>;
    /// What the SID stands for.
    fn account_kind(&self, sid: &Sid) -> AccountKind;
}

/// What an install did, in counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Installed {
    /// Accounts in the allow-list now.
    pub allowed: usize,
    /// Entries of the previous allow-list dropped because they were not
    /// valid SIDs.
    pub dropped: usize,
    /// Whether the DLL was written (it is not when the installed one is
    /// identical).
    pub copied: bool,
}

/// The installation folder under `program_files`.
#[must_use]
pub fn install_dir(program_files: &Path) -> PathBuf {
    INSTALL_FOLDERS
        .iter()
        .fold(program_files.to_path_buf(), |path, folder| {
            path.join(folder)
        })
}

/// The installed DLL under `program_files`.
#[must_use]
pub fn installed_component(program_files: &Path) -> PathBuf {
    install_dir(program_files).join(ids::COMPONENT_FILE_NAME)
}

/// The processor's machine type, if this PC can run the camera.
fn supported_machine(facts: &Facts) -> Result<u16, Outcome> {
    if facts.os_build.is_none_or(|build| build < MIN_WINDOWS_BUILD) || !facts.process_is_64_bit {
        return Err(Outcome::Unsupported);
    }
    match facts.native_machine {
        Some(machine @ (MACHINE_X64 | MACHINE_ARM64)) => Ok(machine),
        _ => Err(Outcome::Unsupported),
    }
}

/// Install the component and allow `user`, as the install script did:
/// checks first, then the DLL, then the settings, then the COM
/// registration. The source refuses to create its frame ring without an
/// allow-list, so a half-finished install never exposes the ring. Nothing
/// is written when a check fails.
pub fn install(machine: &mut dyn Machine, facts: &Facts, user: &Sid) -> Result<Installed, Outcome> {
    let native = supported_machine(facts)?;
    if user_account_sid(user.as_str()).is_none() || machine.account_kind(user) == AccountKind::Group
    {
        return Err(Outcome::BadArguments);
    }
    let source = facts
        .component
        .as_deref()
        .ok_or(Outcome::ComponentMissing)?;
    let bytes = machine
        .read_file(source, MAX_COMPONENT_BYTES)?
        .ok_or(Outcome::ComponentMissing)?;
    if u64::try_from(bytes.len()).map_or(true, |len| len > MAX_COMPONENT_BYTES) {
        return Err(Outcome::InvalidComponent);
    }
    check_component(&bytes, native, facts.vc_runtime_installed)
        .map_err(|_| Outcome::InvalidComponent)?;
    let program_files = facts.program_files.as_deref().ok_or(Outcome::Failed)?;
    let target = installed_component(program_files);
    let target_text = target.to_str().ok_or(Outcome::Failed)?;

    let existing = machine
        .read_multi_string(ids::SETTINGS_KEY, ids::ALLOWED_USERS_VALUE)?
        .unwrap_or_default();
    let (allowed, dropped) = merge_allow_list(&existing, user);

    let current = machine.read_file(&target, MAX_COMPONENT_BYTES)?;
    let copied = current.as_deref() != Some(bytes.as_slice());
    if copied {
        machine.replace_file(&target, &bytes)?;
    }

    machine.set_multi_string(ids::SETTINGS_KEY, ids::ALLOWED_USERS_VALUE, &allowed)?;
    machine.set_dword(
        ids::SETTINGS_KEY,
        ids::PROTOCOL_VERSION_VALUE,
        ids::PROTOCOL_VERSION,
    )?;
    machine.set_string(ids::CLASS_KEY, None, ids::SOURCE_DESCRIPTION)?;
    machine.set_string(ids::INPROC_SERVER_KEY, None, target_text)?;
    machine.set_string(
        ids::INPROC_SERVER_KEY,
        Some(THREADING_MODEL_VALUE),
        THREADING_MODEL,
    )?;
    Ok(Installed {
        allowed: allowed.len(),
        dropped,
        copied,
    })
}

/// The previous allow-list with `user` added at the end, duplicates
/// removed and order kept, and how many previous entries were dropped
/// because they are not valid SIDs: the source refuses a list holding
/// one, so keeping it would leave the camera unusable for everyone.
fn merge_allow_list(existing: &[String], user: &Sid) -> (Vec<String>, usize) {
    let mut allowed: Vec<String> = Vec::new();
    let mut dropped = 0;
    for entry in existing {
        match Sid::parse(entry) {
            Some(sid) if !allowed.iter().any(|kept| kept == sid.as_str()) => {
                allowed.push(sid.as_str().to_owned());
            }
            Some(_) => {}
            None => dropped += 1,
        }
    }
    if !allowed.iter().any(|kept| kept == user.as_str()) {
        allowed.push(user.as_str().to_owned());
    }
    (allowed, dropped)
}

/// Remove the component, as the uninstall script did: the COM
/// registration first, so no new camera loads the DLL, then the settings,
/// then the DLL at its fixed place (never a path read from the registry)
/// and the folders it leaves empty. A DLL still loaded by Frame Server
/// cannot be deleted: the registry is then clean and the outcome is
/// [`Outcome::InUse`].
pub fn uninstall(machine: &mut dyn Machine, facts: &Facts) -> Result<(), Outcome> {
    if !facts.process_is_64_bit {
        return Err(Outcome::Unsupported);
    }
    machine.delete_tree(ids::CLASS_KEY)?;
    machine.delete_tree(ids::SETTINGS_KEY)?;
    machine.delete_key_if_empty(ids::VENDOR_KEY)?;
    let program_files = facts.program_files.as_deref().ok_or(Outcome::Failed)?;
    let removed = machine.remove_file(&installed_component(program_files));
    // Best effort: an empty folder left behind is harmless.
    let dir = install_dir(program_files);
    if machine.remove_dir_if_empty(&dir).is_ok() {
        if let Some(parent) = dir.parent() {
            let _ = machine.remove_dir_if_empty(parent);
        }
    }
    removed.map_err(Outcome::from)
}
