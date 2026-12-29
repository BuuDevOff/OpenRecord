//! The Win32 side of the camera setup (ADR-0033): the registry and file
//! operations of the elevated step and the facts it needs, and the
//! launcher that starts that step through the permission prompt and
//! waits for it.
//!
//! The tests never reach [`SystemMachine`] or [`ShellLauncher`]: running
//! them installs the camera for real. They exercise `crate::setup`
//! against an in-memory machine, and [`WindowsCameraSetup`] with a fake
//! launcher.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Read};
use std::iter;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use openrecord_application::ports::virtual_camera::{
    SetupAvailability, SetupError, VirtualCameraSetup,
};
use tracing::{info, warn};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, LocalFree, ERROR_ACCESS_DENIED, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND,
    ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION, ERROR_SUCCESS, HANDLE, HLOCAL, HWND,
    WAIT_OBJECT_0, WIN32_ERROR,
};
use windows::Win32::Security::Authorization::ConvertStringSidToSidW;
use windows::Win32::Security::{
    LookupAccountSidW, SidTypeAlias, SidTypeGroup, SidTypeUser, SidTypeWellKnownGroup, PSID,
    SID_NAME_USE,
};
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyExW, RegDeleteTreeW, RegOpenKeyExW, RegQueryInfoKeyW,
    RegSetValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_ALL_ACCESS, KEY_QUERY_VALUE, KEY_SET_VALUE,
    KEY_WOW64_64KEY, REG_DWORD, REG_MULTI_SZ, REG_OPTION_NON_VOLATILE, REG_SAM_FLAGS, REG_SZ,
    REG_VALUE_TYPE,
};
use windows::Win32::System::SystemInformation::{
    GetSystemDirectoryW, IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE_UNKNOWN,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, IsWow64Process2, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    FOLDERID_ProgramFiles, SHGetKnownFolderPath, ShellExecuteExW, KF_FLAG_DEFAULT,
    SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow, SetWindowPos,
    HWND_NOTOPMOST, HWND_TOPMOST, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SW_HIDE,
};

use super::registry::{read_multi_string, wide};
use super::{system, token, WINDOWS_11};
use crate::setup::{
    install, parse_command_line, uninstall, user_account_sid, AccountKind, Command, CommandLine,
    Facts, Machine, MachineError, Outcome, INSTALL_ARGUMENT, MIN_WINDOWS_BUILD, UNINSTALL_ARGUMENT,
};
use crate::shared::ids;
use crate::shared::security::Sid;

/// How long the elevated step may run once the prompt is answered. It
/// copies one small file and writes a few registry values.
const STEP_TIMEOUT: Duration = Duration::from_secs(120);

/// Longest account or domain name `LookupAccountSidW` is given room for.
const NAME_CAPACITY: u32 = 512;

const NEEDS_64_BIT: &str = "The virtual camera needs 64-bit Windows 11.";

// --- The elevated step ------------------------------------------------------

/// Run the setup step if `arguments` (program name excluded) ask for it,
/// and return its exit code; `None` for an ordinary start. Logs nothing:
/// the step may run under another account than the user's.
pub fn run_command_line<I>(arguments: I) -> Option<u8>
where
    I: IntoIterator<Item = OsString>,
{
    let command = match parse_command_line(arguments) {
        CommandLine::App => return None,
        CommandLine::Refused => return Some(Outcome::BadArguments.code()),
        CommandLine::Setup(command) => command,
    };
    let facts = system_facts();
    let mut machine = SystemMachine;
    let result = match command {
        Command::Install(user) => install(&mut machine, &facts, &user).map(|_| ()),
        Command::Uninstall => uninstall(&mut machine, &facts),
    };
    Some(result.err().unwrap_or(Outcome::Done).code())
}

/// This PC and this executable, as the step sees them.
fn system_facts() -> Facts {
    Facts {
        os_build: system::os_build_number(),
        native_machine: native_machine(),
        process_is_64_bit: cfg!(target_pointer_width = "64"),
        program_files: program_files(),
        component: component_next_to_executable(),
        vc_runtime_installed: system_dir()
            .is_some_and(|dir| dir.join("vcruntime140.dll").is_file()),
    }
}

/// The camera component's fixed place: next to the running executable.
fn component_next_to_executable() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    Some(executable.parent()?.join(ids::COMPONENT_FILE_NAME))
}

/// The processor's PE machine type, even when this process is emulated.
fn native_machine() -> Option<u16> {
    let mut process = IMAGE_FILE_MACHINE_UNKNOWN;
    let mut native = IMAGE_FILE_MACHINE_UNKNOWN;
    // SAFETY: the current-process pseudo handle needs no closing; both out
    // pointers are valid locals.
    unsafe { IsWow64Process2(GetCurrentProcess(), &raw mut process, Some(&raw mut native)) }
        .ok()?;
    let IMAGE_FILE_MACHINE(machine) = native;
    (native != IMAGE_FILE_MACHINE_UNKNOWN).then_some(machine)
}

/// The Program Files folder, from the shell rather than the environment.
fn program_files() -> Option<PathBuf> {
    // SAFETY: the folder id is a static GUID; no token means the current
    // user. On success the buffer belongs to us and is freed below.
    let path =
        unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None) }.ok()?;
    // SAFETY: the shell returns a NUL-terminated string.
    let units = unsafe { path.as_wide() }.to_vec();
    // SAFETY: the buffer was allocated by the shell with CoTaskMemAlloc
    // and is not used after this.
    unsafe { CoTaskMemFree(Some(path.0.cast_const().cast())) };
    Some(PathBuf::from(OsString::from_wide(&units)))
}

/// The system folder (`System32`).
fn system_dir() -> Option<PathBuf> {
    let mut buffer = [0u16; 512];
    // SAFETY: the buffer is writable for its length, which the call is
    // given.
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) };
    let length = usize::try_from(length).ok()?;
    let units = buffer.get(..length).filter(|units| !units.is_empty())?;
    Some(PathBuf::from(OsString::from_wide(units)))
}

/// A registry key handle, closed when dropped.
struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful open or create and is
        // closed once.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

fn check(status: WIN32_ERROR) -> Result<(), MachineError> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(MachineError::Failed)
    }
}

/// Open `key` in the 64-bit view; `None` when it does not exist.
fn open(key: &str, access: REG_SAM_FLAGS) -> Result<Option<Key>, MachineError> {
    let name = wide(key);
    let mut handle = HKEY::default();
    // SAFETY: the name is NUL-terminated and alive for the call; `handle`
    // is a valid out pointer.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(name.as_ptr()),
            None,
            access | KEY_WOW64_64KEY,
            &raw mut handle,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    check(status)?;
    Ok(Some(Key(handle)))
}

/// Delete the (empty) `key` from the 64-bit view.
fn delete_key(key: &str) -> Result<(), MachineError> {
    let name = wide(key);
    // SAFETY: the name is NUL-terminated and alive for the call.
    let status = unsafe {
        RegDeleteKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(name.as_ptr()),
            KEY_WOW64_64KEY.0,
            None,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    check(status)
}

/// Create `key` if needed (default security, inherited) and set a value.
fn set_value(
    key: &str,
    value: Option<&str>,
    kind: REG_VALUE_TYPE,
    data: &[u8],
) -> Result<(), MachineError> {
    let name = wide(key);
    let mut handle = HKEY::default();
    // SAFETY: the name is NUL-terminated and alive for the call; no class
    // and no security attributes; `handle` is a valid out pointer.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(name.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_WOW64_64KEY,
            None,
            &raw mut handle,
            None,
        )
    };
    check(status)?;
    let key = Key(handle);
    let value = value.map(wide);
    let value = value
        .as_ref()
        .map_or(PCWSTR::null(), |value| PCWSTR(value.as_ptr()));
    // SAFETY: the key is open with KEY_SET_VALUE; the value name is NUL
    // terminated or null (the default value); the data slice carries its
    // length.
    check(unsafe { RegSetValueExW(key.0, value, None, kind, Some(data)) })
}

/// UTF-16 code units as little-endian bytes.
fn bytes_of(units: &[u16]) -> Vec<u8> {
    units.iter().flat_map(|unit| unit.to_le_bytes()).collect()
}

/// Whether an I/O error means another process holds the file.
fn in_use(error: &io::Error) -> bool {
    error.raw_os_error().is_some_and(|code| {
        [
            ERROR_SHARING_VIOLATION,
            ERROR_LOCK_VIOLATION,
            ERROR_ACCESS_DENIED,
        ]
        .iter()
        .any(|known| i64::from(known.0) == i64::from(code))
    })
}

/// The real registry (`HKEY_LOCAL_MACHINE`, 64-bit view) and file system.
/// Writing needs an administrator.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemMachine;

impl Machine for SystemMachine {
    fn read_multi_string(
        &self,
        key: &str,
        value: &str,
    ) -> Result<Option<Vec<String>>, MachineError> {
        Ok(read_multi_string(key, value))
    }

    fn set_string(
        &mut self,
        key: &str,
        value: Option<&str>,
        data: &str,
    ) -> Result<(), MachineError> {
        set_value(key, value, REG_SZ, &bytes_of(&wide(data)))
    }

    fn set_multi_string(
        &mut self,
        key: &str,
        value: &str,
        data: &[String],
    ) -> Result<(), MachineError> {
        let mut units: Vec<u16> = Vec::new();
        for entry in data {
            units.extend(entry.encode_utf16());
            units.push(0);
        }
        units.push(0);
        set_value(key, Some(value), REG_MULTI_SZ, &bytes_of(&units))
    }

    fn set_dword(&mut self, key: &str, value: &str, data: u32) -> Result<(), MachineError> {
        set_value(key, Some(value), REG_DWORD, &data.to_le_bytes())
    }

    fn delete_tree(&mut self, key: &str) -> Result<(), MachineError> {
        let Some(handle) = open(key, KEY_ALL_ACCESS)? else {
            return Ok(());
        };
        // SAFETY: the key is open with every right RegDeleteTreeW needs; a
        // null subkey deletes its values and subkeys, not the key itself.
        check(unsafe { RegDeleteTreeW(handle.0, PCWSTR::null()) })?;
        drop(handle);
        delete_key(key)
    }

    fn delete_key_if_empty(&mut self, key: &str) -> Result<(), MachineError> {
        let Some(handle) = open(key, KEY_QUERY_VALUE)? else {
            return Ok(());
        };
        let mut subkeys = 0u32;
        let mut values = 0u32;
        // SAFETY: the key is open with KEY_QUERY_VALUE; only the two
        // counts are asked for, into valid locals.
        let status = unsafe {
            RegQueryInfoKeyW(
                handle.0,
                None,
                None,
                None,
                Some(&raw mut subkeys),
                None,
                None,
                Some(&raw mut values),
                None,
                None,
                None,
                None,
            )
        };
        check(status)?;
        drop(handle);
        if subkeys == 0 && values == 0 {
            delete_key(key)
        } else {
            Ok(())
        }
    }

    fn read_file(&self, path: &Path, limit: u64) -> Result<Option<Vec<u8>>, MachineError> {
        let file = match fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(MachineError::Failed),
        };
        let mut bytes = Vec::new();
        file.take(limit.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|_| MachineError::Failed)?;
        Ok(Some(bytes))
    }

    /// Writes a temporary file next to the target, then renames it over
    /// the target, so a failed write never leaves a truncated DLL.
    fn replace_file(&mut self, path: &Path, bytes: &[u8]) -> Result<(), MachineError> {
        let dir = path.parent().ok_or(MachineError::Failed)?;
        fs::create_dir_all(dir).map_err(|_| MachineError::Failed)?;
        let temporary = path.with_extension("dll.new");
        let _ = fs::remove_file(&temporary);
        fs::write(&temporary, bytes).map_err(|_| MachineError::Failed)?;
        fs::rename(&temporary, path).map_err(|error| {
            let _ = fs::remove_file(&temporary);
            if in_use(&error) {
                MachineError::InUse
            } else {
                MachineError::Failed
            }
        })
    }

    fn remove_file(&mut self, path: &Path) -> Result<(), MachineError> {
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) if in_use(&error) => Err(MachineError::InUse),
            Err(_) => Err(MachineError::Failed),
        }
    }

    fn remove_dir_if_empty(&mut self, path: &Path) -> Result<(), MachineError> {
        let mut entries = match fs::read_dir(path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(MachineError::Failed),
        };
        if entries.next().is_some() {
            return Ok(());
        }
        fs::remove_dir(path).map_err(|_| MachineError::Failed)
    }

    fn account_kind(&self, sid: &Sid) -> AccountKind {
        let text = wide(sid.as_str());
        let mut binary = PSID::default();
        // SAFETY: the string is NUL-terminated; on success `binary` points
        // to a SID allocated with LocalAlloc, freed below.
        if unsafe { ConvertStringSidToSidW(PCWSTR(text.as_ptr()), &raw mut binary) }.is_err() {
            return AccountKind::Unknown;
        }
        let mut name = [0u16; NAME_CAPACITY as usize];
        let mut domain = [0u16; NAME_CAPACITY as usize];
        let mut name_length = NAME_CAPACITY;
        let mut domain_length = NAME_CAPACITY;
        let mut kind = SID_NAME_USE::default();
        // SAFETY: `binary` is a valid SID; both buffers are writable for
        // the lengths given, in characters; every out pointer is a valid
        // local. A null system name means this computer.
        let looked_up = unsafe {
            LookupAccountSidW(
                PCWSTR::null(),
                binary,
                Some(PWSTR(name.as_mut_ptr())),
                &raw mut name_length,
                Some(PWSTR(domain.as_mut_ptr())),
                &raw mut domain_length,
                &raw mut kind,
            )
        };
        // SAFETY: allocated by ConvertStringSidToSidW and not used after.
        unsafe { LocalFree(Some(HLOCAL(binary.0))) };
        if looked_up.is_err() {
            AccountKind::Unknown
        } else if kind == SidTypeUser {
            AccountKind::User
        } else if [SidTypeGroup, SidTypeAlias, SidTypeWellKnownGroup].contains(&kind) {
            AccountKind::Group
        } else {
            AccountKind::Unknown
        }
    }
}

// --- The launcher -----------------------------------------------------------

/// Why the elevated step did not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchError {
    /// The user said no to the permission prompt.
    Declined,
    /// It could not be started, or did not finish in time.
    Failed,
}

/// Starts this executable elevated and waits for it.
pub trait Launcher: Send + Sync + 'static {
    /// Run this executable elevated with `arguments`; its exit code.
    fn run_elevated(&self, arguments: &[&str]) -> Result<u32, LaunchError>;
}

/// The operating system's permission prompt (`ShellExecuteExW`, verb
/// `runas`). The step's window is hidden.
#[derive(Debug, Clone, Copy)]
pub struct ShellLauncher {
    /// How long the step may run once the prompt is answered.
    pub timeout: Duration,
}

impl Default for ShellLauncher {
    fn default() -> Self {
        Self {
            timeout: STEP_TIMEOUT,
        }
    }
}

impl Launcher for ShellLauncher {
    fn run_elevated(&self, arguments: &[&str]) -> Result<u32, LaunchError> {
        // The arguments are ours and validated; quoting is never needed.
        if arguments.iter().any(|argument| {
            argument.is_empty() || argument.contains(|c: char| c.is_whitespace() || c == '"')
        }) {
            return Err(LaunchError::Failed);
        }
        let executable = std::env::current_exe().map_err(|_| LaunchError::Failed)?;
        let parameters = arguments.join(" ");
        let timeout = u32::try_from(self.timeout.as_millis()).map_err(|_| LaunchError::Failed)?;
        // A thread of its own, so that its COM apartment is its own.
        std::thread::Builder::new()
            .name("camera setup".into())
            .spawn(move || launch_on_this_thread(&executable, &parameters, timeout))
            .map_err(|_| LaunchError::Failed)?
            .join()
            .map_err(|_| LaunchError::Failed)?
    }
}

/// `ShellExecuteExW` wants COM initialised on the calling thread.
fn launch_on_this_thread(
    executable: &Path,
    parameters: &str,
    timeout: u32,
) -> Result<u32, LaunchError> {
    // SAFETY: initialises COM for this thread only; undone below when it
    // succeeded.
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let result = launch_and_wait(executable, parameters, timeout);
    if com.is_ok() {
        // SAFETY: balances the successful CoInitializeEx above.
        unsafe { CoUninitialize() };
    }
    result
}

/// A process handle, closed when dropped.
struct Process(HANDLE);

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: the handle came from ShellExecuteExW and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn launch_and_wait(executable: &Path, parameters: &str, timeout: u32) -> Result<u32, LaunchError> {
    let file: Vec<u16> = executable
        .as_os_str()
        .encode_wide()
        .chain(iter::once(0))
        .collect();
    let verb = wide("runas");
    let parameters = wide(parameters);
    let front = KeptInFront::take(own_foreground_window());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(size_of::<SHELLEXECUTEINFOW>()).map_err(|_| LaunchError::Failed)?,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: front.0,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: `info` is initialised with its size; the three strings are
    // NUL-terminated and outlive the call. The call blocks until the
    // prompt is answered and the process is created (SEE_MASK_NOASYNC).
    if let Err(error) = unsafe { ShellExecuteExW(&raw mut info) } {
        return Err(if error.code() == ERROR_CANCELLED.to_hresult() {
            LaunchError::Declined
        } else {
            LaunchError::Failed
        });
    }
    if info.hProcess.is_invalid() {
        return Err(LaunchError::Failed);
    }
    let process = Process(info.hProcess);
    // SAFETY: a valid process handle we own.
    if unsafe { WaitForSingleObject(process.0, timeout) } != WAIT_OBJECT_0 {
        return Err(LaunchError::Failed);
    }
    let mut code = 0u32;
    // SAFETY: a valid process handle; `code` is a valid out pointer.
    unsafe { GetExitCodeProcess(process.0, &raw mut code) }.map_err(|_| LaunchError::Failed)?;
    Ok(code)
}

/// Keeps a window above the others while the step runs. Once the prompt is
/// answered Windows gives the foreground to the step, whose window is
/// hidden, and the window that asked goes behind whatever was open.
struct KeptInFront(HWND);

impl KeptInFront {
    /// Keep `window`; nothing is done for a null one.
    fn take(window: HWND) -> Self {
        let kept = Self(window);
        kept.place(HWND_TOPMOST);
        kept
    }

    fn place(&self, after: HWND) {
        if self.0.is_invalid() {
            return;
        }
        // Asked of the window's thread without waiting for it.
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
        // SAFETY: a window of this process, or one that closed since, which
        // the call refuses; no pointer is passed.
        let _ = unsafe { SetWindowPos(self.0, Some(after), 0, 0, 0, 0, flags) };
    }
}

impl Drop for KeptInFront {
    fn drop(&mut self) {
        // No longer above every other window, but still first among the
        // ordinary ones, and with the keyboard when Windows allows it.
        self.place(HWND_NOTOPMOST);
        if !self.0.is_invalid() {
            // SAFETY: as above.
            let _ = unsafe { SetForegroundWindow(self.0) };
        }
    }
}

/// The foreground window if it is ours, so that the prompt comes to the
/// front instead of waiting in the taskbar; otherwise none.
fn own_foreground_window() -> HWND {
    // SAFETY: no arguments; returns a window handle or null.
    let window = unsafe { GetForegroundWindow() };
    let mut process = 0u32;
    // SAFETY: a null or stale window makes the call return 0 and leave
    // `process` alone; `process` is a valid out pointer.
    unsafe { GetWindowThreadProcessId(window, Some(&raw mut process)) };
    if process == std::process::id() {
        window
    } else {
        HWND::default()
    }
}

// --- The port ---------------------------------------------------------------

/// [`VirtualCameraSetup`] on Windows: the component next to the
/// executable, installed by this executable run elevated.
pub struct WindowsCameraSetup<L = ShellLauncher> {
    launcher: L,
    os_build: Option<u32>,
    component: Option<PathBuf>,
    user: Option<String>,
}

impl<L> std::fmt::Debug for WindowsCameraSetup<L> {
    /// Leaves out the account and the path.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowsCameraSetup")
            .field("os_build", &self.os_build)
            .finish_non_exhaustive()
    }
}

impl WindowsCameraSetup {
    /// The setup of this PC and this executable.
    #[must_use]
    pub fn system() -> Self {
        Self::new(
            ShellLauncher::default(),
            system::os_build_number(),
            component_next_to_executable(),
            token::current_user_sid(),
        )
    }
}

impl<L: Launcher> WindowsCameraSetup<L> {
    /// A setup running `launcher`, for Windows build `os_build`, with the
    /// component expected at `component`, allowing the account `user`.
    pub fn new(
        launcher: L,
        os_build: Option<u32>,
        component: Option<PathBuf>,
        user: Option<String>,
    ) -> Self {
        Self {
            launcher,
            os_build,
            component,
            user,
        }
    }

    fn run(&self, arguments: &[&str], action: &str) -> Result<(), SetupError> {
        let code = self
            .launcher
            .run_elevated(arguments)
            .map_err(|error| match error {
                LaunchError::Declined => SetupError::Declined,
                LaunchError::Failed => {
                    SetupError::Failed("Open Record could not ask Windows for permission.".into())
                }
            })?;
        let outcome = Outcome::from_code(code);
        if outcome != Outcome::Done {
            warn!(code, "virtual camera setup step failed");
        }
        match outcome {
            Outcome::Done => Ok(()),
            Outcome::ComponentMissing => Err(SetupError::ComponentMissing),
            Outcome::InUse => Err(SetupError::InUse),
            Outcome::InvalidComponent => Err(SetupError::Failed(
                "The camera component of this build does not work on this PC.".into(),
            )),
            Outcome::Unsupported => Err(SetupError::Failed(NEEDS_64_BIT.into())),
            Outcome::BadArguments => Err(SetupError::Failed(
                "This Windows account cannot be given the camera.".into(),
            )),
            Outcome::Failed => Err(SetupError::Failed(format!(
                "Windows could not finish {action} the camera."
            ))),
        }
    }
}

impl<L: Launcher> VirtualCameraSetup for WindowsCameraSetup<L> {
    fn availability(&self) -> SetupAvailability {
        if self.os_build.is_none_or(|build| build < MIN_WINDOWS_BUILD) {
            return SetupAvailability::NotApplicable {
                reason: WINDOWS_11.into(),
            };
        }
        if !cfg!(target_pointer_width = "64") {
            return SetupAvailability::NotApplicable {
                reason: NEEDS_64_BIT.into(),
            };
        }
        if !self.component.as_deref().is_some_and(Path::is_file) {
            return SetupAvailability::ComponentMissing;
        }
        SetupAvailability::Available
    }

    /// Refuses before any prompt when the component is missing.
    fn install(&self) -> Result<(), SetupError> {
        match self.availability() {
            SetupAvailability::Available => {}
            SetupAvailability::ComponentMissing => return Err(SetupError::ComponentMissing),
            SetupAvailability::NotApplicable { reason } => return Err(SetupError::Failed(reason)),
        }
        let user = self
            .user
            .as_deref()
            .and_then(user_account_sid)
            .ok_or_else(|| {
                SetupError::Failed("This Windows account cannot be given the camera.".into())
            })?;
        info!("asking Windows for permission to install the virtual camera");
        self.run(&[INSTALL_ARGUMENT, user.as_str()], "installing")
    }

    /// Needs no component next to the executable.
    fn uninstall(&self) -> Result<(), SetupError> {
        if let SetupAvailability::NotApplicable { reason } = self.availability() {
            return Err(SetupError::Failed(reason));
        }
        info!("asking Windows for permission to remove the virtual camera");
        self.run(&[UNINSTALL_ARGUMENT], "removing")
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    const USER: &str = "S-1-5-21-1004336348-1177238915-682003330-1001";

    /// Records the command lines and answers with `result`.
    struct FakeLauncher {
        calls: Mutex<Vec<String>>,
        result: Result<u32, LaunchError>,
    }

    impl Launcher for FakeLauncher {
        fn run_elevated(&self, arguments: &[&str]) -> Result<u32, LaunchError> {
            self.calls.lock().unwrap().push(arguments.join(" "));
            self.result
        }
    }

    /// A file standing for the component, removed when dropped.
    struct Component(PathBuf);

    impl Component {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "openrecord-vcam-setup-{tag}-{}.dll",
                std::process::id()
            ));
            fs::write(&path, b"MZ").unwrap();
            Self(path)
        }
    }

    impl Drop for Component {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn setup(
        result: Result<u32, LaunchError>,
        component: Option<PathBuf>,
        user: Option<&str>,
    ) -> WindowsCameraSetup<FakeLauncher> {
        WindowsCameraSetup::new(
            FakeLauncher {
                calls: Mutex::new(Vec::new()),
                result,
            },
            Some(26_100),
            component,
            user.map(str::to_owned),
        )
    }

    fn calls(setup: &WindowsCameraSetup<FakeLauncher>) -> Vec<String> {
        setup.launcher.calls.lock().unwrap().clone()
    }

    #[test]
    fn install_passes_exactly_the_flag_and_this_accounts_sid() {
        let component = Component::new("install");
        let setup = setup(Ok(0), Some(component.0.clone()), Some(USER));
        assert_eq!(setup.availability(), SetupAvailability::Available);
        setup.install().unwrap();
        setup.uninstall().unwrap();
        assert_eq!(
            calls(&setup),
            [
                format!("--vcam-install {USER}"),
                "--vcam-uninstall".to_owned()
            ]
        );
    }

    #[test]
    fn a_missing_component_never_reaches_the_prompt() {
        let missing = std::env::temp_dir().join("openrecord-vcam-setup-absent.dll");
        for component in [None, Some(missing)] {
            let setup = setup(Ok(0), component, Some(USER));
            assert_eq!(setup.availability(), SetupAvailability::ComponentMissing);
            assert_eq!(setup.install(), Err(SetupError::ComponentMissing));
            assert_eq!(calls(&setup), Vec::<String>::new());
        }
    }

    #[test]
    fn an_old_windows_or_an_unusable_account_never_reaches_the_prompt() {
        let component = Component::new("refusals");
        let mut old = setup(Ok(0), Some(component.0.clone()), Some(USER));
        old.os_build = Some(19_045);
        assert!(matches!(
            old.availability(),
            SetupAvailability::NotApplicable { .. }
        ));
        assert!(old.install().is_err());
        assert!(old.uninstall().is_err());
        assert_eq!(calls(&old), Vec::<String>::new());
        for user in [None, Some("S-1-5-18"), Some("S-1-5-32-544")] {
            let setup = setup(Ok(0), Some(component.0.clone()), user);
            assert!(matches!(setup.install(), Err(SetupError::Failed(_))));
            assert_eq!(calls(&setup), Vec::<String>::new());
        }
    }

    #[test]
    fn prompt_answers_and_exit_codes_become_calm_errors() {
        let component = Component::new("codes");
        let cases = [
            (Err(LaunchError::Declined), Some(SetupError::Declined)),
            (
                Ok(u32::from(Outcome::InUse.code())),
                Some(SetupError::InUse),
            ),
            (
                Ok(u32::from(Outcome::ComponentMissing.code())),
                Some(SetupError::ComponentMissing),
            ),
            (Ok(0), None),
        ];
        for (result, expected) in cases {
            let setup = setup(result, Some(component.0.clone()), Some(USER));
            assert_eq!(setup.install().err(), expected);
        }
        for result in [
            Err(LaunchError::Failed),
            Ok(u32::from(Outcome::InvalidComponent.code())),
            Ok(u32::from(Outcome::Unsupported.code())),
            Ok(u32::from(Outcome::BadArguments.code())),
            Ok(u32::from(Outcome::Failed.code())),
            Ok(1),
            Ok(101),
        ] {
            let setup = setup(result, Some(component.0.clone()), Some(USER));
            let Err(SetupError::Failed(text)) = setup.install() else {
                panic!("{result:?}");
            };
            assert!(text.ends_with('.') && !text.contains("ps1"), "{text}");
            assert!(!text.contains(USER) && !text.contains('\\'), "{text}");
        }
    }
}
