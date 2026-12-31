//! The installer on Windows: [`Host`] with administrator rights, [`Desk`]
//! with the person's own, and the entry point.
//!
//! The tests never run [`System`]'s changes: they would install the
//! program for real. The release workflow does, on a computer it throws
//! away (`tools/release/windows/check-installer.ps1`).

#![allow(unsafe_code)]

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use openrecord_application::ports::program_setup::{
    FolderLook, Found, PlaceProblem, ProgramSetup, SetupChoices, SetupDone, SetupProblem,
};
use openrecord_application::ports::virtual_camera::VirtualCameraPort;
use openrecord_platform::{
    SystemAnimations, SystemDisplayLanguages, SystemHighContrast, SystemWindowBackdrop,
};
use openrecord_ui::{run_setup, SetupSystem, SetupTask};
use openrecord_virtual_camera::setup as camera;
use openrecord_virtual_camera::setup::{Machine, MIN_WINDOWS_BUILD};
use openrecord_virtual_camera::windows::setup::{
    LaunchError, Launcher, ShellLauncher, SystemMachine,
};
use openrecord_virtual_camera::windows::{
    current_user_sid, Environment, SystemEnvironment, WindowsVirtualCamera,
};
use windows::core::{Interface, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_SHARING_VIOLATION, ERROR_SUCCESS, HANDLE, LPARAM, WPARAM,
};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{
    SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegGetValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_EXPAND_SZ, REG_SZ,
    REG_VALUE_TYPE, RRF_RT_REG_SZ,
};
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_Desktop, FOLDERID_ProgramFiles, FOLDERID_PublicDesktop,
    IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
};

use crate::access::{self, Trusted};
use crate::arguments::{parse, Choice, CommandLine, Start, Step};
use crate::files;
use crate::pack;
use crate::path_list;
use crate::place::{self, FOLDER};
use crate::start::{self, Choices, Desk, OwnCopy, UPDATE_WAIT};
use crate::step::{self, Camera, Entry, Host, Install, Need, Outcome, Place, PROGRAM, UNINSTALLER};
use crate::windows_place::{self, Held, Mode};

/// The folder asked for with `/DIR=`, as it was written.
static ASKED_DIR: OnceLock<Option<String>> = OnceLock::new();
/// The shortcuts' file name, in every place.
const SHORTCUT: &str = "Open Record.lnk";
/// The id Windows knows the running program by (`APP_USER_MODEL_ID` in
/// `crates/platform/src/toast.rs`, ADR-0247): its notifications and its
/// place on the taskbar go by the shortcut that carries it.
const APP_USER_MODEL_ID: &str = "BuuDevOff.OpenRecord";
/// Open Record in Windows' list of programs. Never change it: it is the
/// key of the Inno Setup installer before this one, so that an
/// installation for all users is taken over rather than listed twice.
const UNINSTALL_KEY: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\\
                             {76FCCBDD-5E3B-4559-A0E8-1D5934B2F15A}_is1";
const SITE: &str = "https://github.com/BuuDevOff/OpenRecord";

/// How long the step with administrator rights may take: writing the
/// files on a slow disk, and the camera.
const STEP_TIMEOUT: Duration = Duration::from_secs(600);
/// How long the program may take to set up its camera.
const CAMERA_TIMEOUT: Duration = Duration::from_secs(120);
/// How long the older installer's uninstaller may take.
const OWN_COPY_TIMEOUT: Duration = Duration::from_secs(90);
/// How long the step waits for the program's last processes to end.
const LAST_PROCESSES: Duration = Duration::from_secs(5);
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// Run the program and return its exit code.
#[must_use]
pub fn run() -> i32 {
    // As the linker's flag does for the libraries loaded at the start.
    // SAFETY: no pointer; it changes this process's search order only.
    let _ = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
    // Not the folder it was started in, which may have to go.
    if let Some(windows) = windows_dir() {
        let _ = std::env::set_current_dir(windows);
    }
    // SAFETY: this thread, for the whole life of the process.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let outcome = match parse(std::env::args_os().skip(1)) {
        CommandLine::Refused => Outcome::BadArguments,
        CommandLine::Step(asked) => return i32::from(run_step(&asked).code()),
        CommandLine::Start(asked) => begin(asked),
    };
    i32::from(outcome.exit_code())
}

/// What an installation without a question asks for: nothing changes, and
/// the program moves only for who wrote `/DIR=`.
fn silent_choices() -> Choices {
    Choices {
        folder: ASKED_DIR.get().cloned().flatten(),
        ..Choices::UPDATE
    }
}

fn begin(asked: Start) -> Outcome {
    let _ = ASKED_DIR.set(asked.dir);
    let uninstalls = crate::PACK.is_empty();
    let task = match (uninstalls, asked.silent) {
        (true, false) => Some(SetupTask::Uninstall),
        (false, false) => Some(SetupTask::Install),
        (false, true) if !asked.hidden => Some(SetupTask::Update),
        (_, true) => None,
    };
    let shown = task.and_then(|task| {
        let system = SetupSystem {
            languages: Arc::new(SystemDisplayLanguages),
            contrast: Arc::new(SystemHighContrast),
            motion: Arc::new(SystemAnimations),
            backdrop: Arc::new(SystemWindowBackdrop::new()),
        };
        run_setup(Arc::new(System), task, &system)
    });
    let outcome = match shown {
        Some(result) => Outcome::from(result),
        // An update goes on without a window that could not open.
        None if !asked.silent => Outcome::Failed,
        None if uninstalls => start::uninstall(&System),
        None => start::install(&System, &silent_choices(), UPDATE_WAIT),
    };
    if outcome.is_done() && asked.silent && asked.relaunch {
        System.open_program();
    }
    outcome
}

/// What the window asks for, done.
impl ProgramSetup for System {
    fn find(&self) -> Found {
        Found {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            installed: [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER]
                .into_iter()
                .find_map(|root| listed(root, "DisplayVersion")),
            camera: runs_cameras().then(has_camera),
            desktop: has_shortcut(Place::Desktop)
                || self.own_copy().is_some_and(|copy| copy.on_desktop),
            folder: ASKED_DIR
                .get()
                .cloned()
                .flatten()
                .map(|dir| place::completed(&dir))
                .or_else(installed_dir)
                .or_else(|| install_dir().and_then(|dir| dir.to_str().map(str::to_owned)))
                .unwrap_or_default(),
            needs: crate::NEEDS,
        }
    }

    fn look(&self, folder: &str) -> FolderLook {
        let folder = place::completed(folder);
        let problem = place::check(&folder).and_then(|()| look_at(&folder)).err();
        FolderLook {
            free: windows_place::free_bytes(&folder),
            folder,
            problem,
        }
    }

    fn install(&self, choices: SetupChoices) -> Result<SetupDone, SetupProblem> {
        let camera = if runs_cameras() {
            Choice::from(choices.camera)
        } else {
            Choice::Keep
        };
        let choices = Choices {
            camera,
            desktop: choices.desktop.into(),
            folder: Some(choices.folder),
        };
        start::install(self, &choices, Duration::ZERO).into()
    }

    fn update(&self) -> Result<SetupDone, SetupProblem> {
        start::install(self, &silent_choices(), UPDATE_WAIT).into()
    }

    fn uninstall(&self) -> Result<SetupDone, SetupProblem> {
        start::uninstall(self).into()
    }

    fn open(&self) {
        self.open_program();
    }
}

/// The step with administrator rights.
fn run_step(asked: &Step) -> Outcome {
    let Some(dir) = install_dir() else {
        return Outcome::Failed;
    };
    // Whatever account was given the rights: a failure shows when the
    // files are read back.
    let _ = windows_place::own_as(access::ADMINISTRATORS);
    let mut admin = Admin::default();
    match asked {
        Step::Uninstall => step::uninstall(&mut admin, &dir),
        Step::Install {
            user,
            camera,
            desktop,
            place,
        } => {
            let Ok(files) = pack::read(crate::PACK) else {
                return Outcome::Failed;
            };
            let asked = Install {
                files: &files,
                version: env!("CARGO_PKG_VERSION"),
                user,
                camera: *camera,
                desktop: *desktop,
                place: place.as_deref().map(Path::new),
            };
            step::install(&mut admin, &dir, &asked)
        }
    }
}

/// This computer.
#[derive(Debug, Clone, Copy)]
pub struct System;

fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// A folder of the shell, `None` when this computer has none.
fn known_folder(id: &GUID) -> Option<PathBuf> {
    // SAFETY: the id is alive for the call; no token means this user.
    let path = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.ok()?;
    // SAFETY: the shell returns a NUL-terminated string.
    let units = unsafe { path.as_wide() }.to_vec();
    // SAFETY: allocated by the shell with CoTaskMemAlloc, unused after.
    unsafe { CoTaskMemFree(Some(path.0.cast_const().cast())) };
    Some(OsString::from_wide(&units).into())
}

/// Where Open Record is installed for every account unless a person
/// chose another folder (ADR-0469).
pub(crate) fn install_dir() -> Option<PathBuf> {
    Some(known_folder(&FOLDERID_ProgramFiles)?.join(FOLDER))
}

/// Whether `dir` is the folder in Program Files.
fn is_default(dir: &str) -> bool {
    install_dir()
        .as_deref()
        .and_then(Path::to_str)
        .is_some_and(|default| place::is_one(default, dir))
}

/// The folder Windows' list of programs names for every account, when it
/// is written as an installation folder. Only administrators write there;
/// the list of one account is never read for this.
fn listed_dir() -> Option<String> {
    place::listed(&listed(HKEY_LOCAL_MACHINE, "InstallLocation")?)
}

/// Check the folder `dir`, a checked text, with this process's rights, and
/// hold it.
fn hold_dir(dir: &str, mode: Mode) -> Result<Held, PlaceProblem> {
    if is_default(dir) {
        return windows_place::hold(dir, mode, None);
    }
    place::reserved(dir, &windows_place::reserved())?;
    windows_place::hold(dir, mode, Some(Trusted::ADMINISTRATORS))
}

/// What the window can say of a folder before Windows is asked.
fn look_at(dir: &str) -> Result<(), PlaceProblem> {
    hold_dir(dir, Mode::Look).map(Held::release)
}

/// Where the program is installed, when that folder is still one only
/// administrators can change.
fn installed_dir() -> Option<String> {
    listed_dir().filter(|dir| look_at(dir).is_ok() && Path::new(dir).join(PROGRAM).is_file())
}

pub(crate) fn windows_dir() -> Option<PathBuf> {
    let mut buffer = [0; 512];
    // SAFETY: the buffer is writable for the length the call is given.
    let length = unsafe { GetSystemWindowsDirectoryW(Some(&mut buffer)) };
    let units = buffer.get(..usize::try_from(length).ok()?)?;
    (!units.is_empty()).then(|| OsString::from_wide(units).into())
}

fn shortcut(place: Place) -> Option<PathBuf> {
    let folder = match place {
        Place::StartMenu => &FOLDERID_CommonPrograms,
        Place::Desktop => &FOLDERID_PublicDesktop,
    };
    Some(known_folder(folder)?.join(SHORTCUT))
}

fn failed(what: &str) -> io::Error {
    io::Error::other(what.to_owned())
}

/// Wait for `child`; its exit code, `None` when it took longer.
fn wait(child: &mut Child, timeout: Duration) -> Option<i32> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.code(),
            Err(_) => return None,
            Ok(None) if start.elapsed() > timeout => return None,
            Ok(None) => std::thread::sleep(LOOK_AGAIN),
        }
    }
}

fn quiet(program: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

// --- With administrator rights ----------------------------------------------

/// Whether the program file at `path` is running, in any session: Windows
/// then refuses to open it for writing.
fn is_open(path: &Path) -> bool {
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .is_err_and(|error| {
            error
                .raw_os_error()
                .is_some_and(|code| i64::from(code) == i64::from(ERROR_SHARING_VIOLATION.0))
        })
}

/// The environment every account starts from, open.
struct EnvironmentKey(HKEY);

impl EnvironmentKey {
    fn open() -> io::Result<Self> {
        let name = wide("SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment");
        let mut key = HKEY::default();
        // SAFETY: a null-ended name that outlives the call, and a valid
        // local for the key, closed on drop.
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(name.as_ptr()),
                None,
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                &raw mut key,
            )
        };
        if status == ERROR_SUCCESS {
            Ok(Self(key))
        } else {
            Err(failed("the environment"))
        }
    }

    /// The PATH as it is written, and the type of its value. An error for
    /// anything that could not be written back as it was read.
    fn path(&self) -> io::Result<(String, REG_VALUE_TYPE)> {
        let name = wide("Path");
        // Longer than an environment variable can be.
        let mut bytes = vec![0_u8; 128 * 1024];
        let mut size = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
        let mut kind = REG_VALUE_TYPE::default();
        // SAFETY: the key is open to read; `size` is the size of `bytes`,
        // and every pointer is to a local that outlives the call.
        let status = unsafe {
            RegQueryValueExW(
                self.0,
                PCWSTR(name.as_ptr()),
                None,
                Some(&raw mut kind),
                Some(bytes.as_mut_ptr()),
                Some(&raw mut size),
            )
        };
        if status != ERROR_SUCCESS || (kind != REG_SZ && kind != REG_EXPAND_SZ) {
            return Err(failed("the PATH"));
        }
        let mut units: Vec<u16> = bytes[..size as usize]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        while units.last() == Some(&0) {
            units.pop();
        }
        let list = String::from_utf16(&units).map_err(|_| failed("the PATH"))?;
        if list.contains('\0') {
            return Err(failed("the PATH"));
        }
        Ok((list, kind))
    }

    fn set_path(&self, list: &str, kind: REG_VALUE_TYPE) -> io::Result<()> {
        let name = wide("Path");
        let bytes: Vec<u8> = wide(list).into_iter().flat_map(u16::to_le_bytes).collect();
        // SAFETY: the key is open to write; the name and the bytes, both
        // null-ended, outlive the call.
        let status =
            unsafe { RegSetValueExW(self.0, PCWSTR(name.as_ptr()), None, kind, Some(&bytes)) };
        if status == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(failed("the PATH"))
        }
    }
}

impl Drop for EnvironmentKey {
    fn drop(&mut self) {
        // SAFETY: opened by `open`, closed once.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

/// Have the programs that follow it, Explorer first, read the environment
/// again: a terminal opened from now on has the new PATH.
fn tell_environment_changed() {
    let what = wide("Environment");
    // SAFETY: a null-ended text that outlives the call, which waits for
    // each window no longer than the time given.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(what.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            500,
            None,
        );
    }
}

fn has_shortcut(place: Place) -> bool {
    shortcut(place).is_some_and(|path| path.is_file())
}

fn has_camera() -> bool {
    known_folder(&FOLDERID_ProgramFiles)
        .is_some_and(|folder| camera::installed_component(&folder).is_file())
}

/// This computer for the step with administrator rights, and the folders
/// it holds.
#[derive(Debug, Default)]
struct Admin {
    held: Vec<(PathBuf, Held)>,
}

impl Host for Admin {
    fn registered(&self) -> Option<PathBuf> {
        listed_dir().map(PathBuf::from)
    }

    fn hold(&mut self, dir: &Path, need: Need) -> Result<(), PlaceProblem> {
        let mode = match need {
            Need::Room => Mode::Room,
            Need::Installed => Mode::Installed,
        };
        let held = hold_dir(dir.to_str().ok_or(PlaceProblem::Written)?, mode)?;
        self.held.push((dir.to_owned(), held));
        Ok(())
    }

    fn release(&mut self, dir: &Path) {
        while let Some(at) = self.held.iter().position(|(held, _)| held == dir) {
            self.held.swap_remove(at).1.release();
        }
    }

    fn is_sealed(&self, dir: &Path) -> bool {
        // Program Files gives its own permissions, as it always did.
        dir.to_str().is_some_and(is_default)
            || windows_place::is_sealed(dir, Trusted::ADMINISTRATORS)
    }

    fn runs(&self, path: &Path) -> bool {
        let start = Instant::now();
        while is_open(path) {
            if start.elapsed() > LAST_PROCESSES {
                return true;
            }
            std::thread::sleep(LOOK_AGAIN);
        }
        false
    }

    fn register(&mut self, dir: &Path, entry: &Entry) -> io::Result<()> {
        let program = dir.join(PROGRAM).display().to_string();
        let uninstaller = format!("\"{}\"", dir.join(UNINSTALLER).display());
        let texts = [
            ("DisplayName", "Open Record".to_owned()),
            ("DisplayVersion", entry.version.clone()),
            ("DisplayIcon", program),
            ("Publisher", "BuuDevOff".to_owned()),
            ("InstallLocation", format!("{}\\", dir.display())),
            ("QuietUninstallString", format!("{uninstaller} /VERYSILENT")),
            ("UninstallString", uninstaller),
            ("URLInfoAbout", SITE.to_owned()),
            ("HelpLink", format!("{SITE}/issues")),
            ("URLUpdateInfo", format!("{SITE}/releases")),
        ];
        let numbers = [
            ("NoModify", 1),
            ("NoRepair", 1),
            ("EstimatedSize", entry.kibibytes),
        ];
        let mut machine = SystemMachine;
        texts
            .iter()
            .try_for_each(|(name, text)| machine.set_string(UNINSTALL_KEY, Some(name), text))
            .and_then(|()| {
                numbers
                    .iter()
                    .try_for_each(|(name, number)| machine.set_dword(UNINSTALL_KEY, name, *number))
            })
            .map_err(|_| failed("the list of programs"))
    }

    fn unregister(&mut self) -> io::Result<()> {
        SystemMachine
            .delete_tree(UNINSTALL_KEY)
            .map_err(|_| failed("the list of programs"))
    }

    fn has_shortcut(&self, place: Place) -> bool {
        has_shortcut(place)
    }

    fn add_shortcut(&mut self, place: Place, program: &Path) -> io::Result<()> {
        let path = shortcut(place).ok_or_else(|| failed("no such folder"))?;
        write_shortcut(&path, program).map_err(io::Error::other)
    }

    fn remove_shortcut(&mut self, place: Place) -> io::Result<()> {
        let Some(path) = shortcut(place) else {
            return Ok(());
        };
        match files::patiently(|| fs::remove_file(&path)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    fn set_on_path(&mut self, dir: &Path, on: bool) -> io::Result<()> {
        let dir = dir.to_str().ok_or_else(|| failed("the folder's name"))?;
        let key = EnvironmentKey::open()?;
        let (list, kind) = key.path()?;
        let changed = if on {
            path_list::with(&list, dir)
        } else {
            path_list::without(&list, dir)
        };
        let Some(list) = changed else {
            return Ok(());
        };
        key.set_path(&list, kind)?;
        tell_environment_changed();
        Ok(())
    }

    fn has_camera(&self) -> bool {
        has_camera()
    }

    /// Started by this process, the program has administrator rights too.
    fn camera(&mut self, program: &Path, user: Option<&str>) -> Camera {
        let mut command = quiet(program);
        match user {
            Some(user) => command.args([camera::INSTALL_ARGUMENT, user]),
            None => command.arg(camera::UNINSTALL_ARGUMENT),
        };
        let Ok(mut child) = command.spawn() else {
            return Camera::Failed;
        };
        let code = wait(&mut child, CAMERA_TIMEOUT).and_then(|code| u32::try_from(code).ok());
        match code.map(camera::Outcome::from_code) {
            Some(camera::Outcome::Done) => Camera::Done,
            Some(camera::Outcome::InUse) => Camera::InUse,
            _ => Camera::Failed,
        }
    }

    /// A running program cannot be deleted, but it can be moved.
    fn delete_running(&mut self, path: &Path) -> io::Result<()> {
        if fs::remove_file(path).is_ok() || !path.exists() {
            return Ok(());
        }
        let moved = windows_dir().map(|windows| {
            windows
                .join("Temp")
                .join(format!("openrecord-uninstall-{}.exe", std::process::id()))
        });
        if let Some(moved) = moved.filter(|moved| fs::rename(path, moved).is_ok()) {
            // Left in Windows' folder of temporary files at worst.
            let _ = delete_at_restart(&moved);
            return Ok(());
        }
        delete_at_restart(path)?;
        path.parent().map_or(Ok(()), delete_at_restart)
    }
}

fn delete_at_restart(path: &Path) -> io::Result<()> {
    let path = wide(path);
    // SAFETY: the path is NUL-terminated and alive for the call; no new
    // name means deletion.
    unsafe {
        MoveFileExW(
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            MOVEFILE_DELAY_UNTIL_REBOOT,
        )
    }
    .map_err(io::Error::other)
}

/// A shortcut at `path` to `program`, carrying [`APP_USER_MODEL_ID`].
/// Needs COM on this thread ([`run`]).
fn write_shortcut(path: &Path, program: &Path) -> windows::core::Result<()> {
    let (path, target) = (wide(path), wide(program));
    let folder = wide(program.parent().unwrap_or(program));
    let (key, id) = (PKEY_AppUserModel_ID, PROPVARIANT::from(APP_USER_MODEL_ID));
    // SAFETY: COM is initialised on this thread; every string is
    // NUL-terminated and alive until the end; the property's value is
    // copied by the store.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(PCWSTR(target.as_ptr()))?;
        link.SetWorkingDirectory(PCWSTR(folder.as_ptr()))?;
        let store: IPropertyStore = link.cast()?;
        store.SetValue(&raw const key, &raw const id)?;
        store.Commit()?;
        let file: IPersistFile = link.cast()?;
        file.Save(PCWSTR(path.as_ptr()), true)
    }
}

// --- With the person's own rights -------------------------------------------

/// Closes a handle.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: opened by this module and closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// The file of the process `id`, when this person may know it.
fn image_of(id: u32) -> Option<PathBuf> {
    // SAFETY: no pointer is passed; the handle is closed by its owner.
    let process = Owned(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) }.ok()?);
    let mut buffer = vec![0; 1024];
    let mut length = u32::try_from(buffer.len()).ok()?;
    // SAFETY: the buffer is writable for `length` characters, which the
    // call replaces by the length it wrote.
    unsafe {
        QueryFullProcessImageNameW(
            process.0,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &raw mut length,
        )
    }
    .ok()?;
    let units = buffer.get(..usize::try_from(length).ok()?)?;
    Some(OsString::from_wide(units).into())
}

/// The files of the running programs called `name`.
fn running(name: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    // SAFETY: no pointer is passed; the handle is closed by its owner.
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return found;
    };
    let snapshot = Owned(snapshot);
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).unwrap_or(0),
        ..Default::default()
    };
    // SAFETY: the snapshot is open and `entry` carries its size, as both
    // calls want.
    let mut more = unsafe { Process32FirstW(snapshot.0, &raw mut entry) };
    while more.is_ok() {
        let units = entry.szExeFile;
        let end = units.iter().position(|unit| *unit == 0);
        let file = String::from_utf16_lossy(&units[..end.unwrap_or(units.len())]);
        if file.eq_ignore_ascii_case(name) {
            found.extend(image_of(entry.th32ProcessID));
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot.0, &raw mut entry) };
    }
    found
}

/// A text of Open Record's entry in the list of programs under `root`.
fn listed(root: HKEY, value: &str) -> Option<String> {
    let (key, value) = (wide(UNINSTALL_KEY), wide(value));
    let mut buffer = vec![0_u16; 1024];
    let mut size = u32::try_from(buffer.len() * 2).ok()?;
    // SAFETY: both names are NUL-terminated and the buffer is writable for
    // `size` bytes, all alive for the call.
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    let end = buffer.iter().position(|unit| *unit == 0)?;
    (status == ERROR_SUCCESS && end > 0).then(|| String::from_utf16_lossy(&buffer[..end]))
}

/// The folder of a copy an older installer put in this person's folders.
fn own_copy_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(listed(HKEY_CURRENT_USER, "InstallLocation")?);
    (dir.is_absolute() && dir.join(UNINSTALLER).is_file()).then_some(dir)
}

/// Whether this Windows can have a virtual camera.
fn runs_cameras() -> bool {
    SystemEnvironment
        .os_build()
        .is_some_and(|build| build >= MIN_WINDOWS_BUILD)
}

impl Desk for System {
    fn open_record_runs(&self) -> bool {
        // From any folder: one Open Record runs at a time (ADR-0314), so an
        // older copy left open would come forward in place of this one.
        !running(PROGRAM).is_empty()
    }

    fn pause(&self, time: Duration) {
        std::thread::sleep(time);
    }

    fn user(&self) -> Option<String> {
        current_user_sid()
    }

    fn elevated(&self, step: &Step) -> Outcome {
        let launcher = ShellLauncher {
            timeout: STEP_TIMEOUT,
        };
        let arguments = step.arguments();
        let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
        match launcher.run_elevated(&words) {
            Ok(code) => Outcome::from_code(code),
            Err(LaunchError::Declined) => Outcome::Declined,
            Err(LaunchError::Failed) => Outcome::Failed,
        }
    }

    fn own_copy(&self) -> Option<OwnCopy> {
        own_copy_dir().map(|_| OwnCopy {
            on_desktop: known_folder(&FOLDERID_Desktop)
                .is_some_and(|desktop| desktop.join(SHORTCUT).is_file()),
        })
    }

    fn forget_cameras(&self) {
        // One that cannot go is an entry without a picture; the rest is
        // removed all the same.
        let _ = WindowsVirtualCamera::system().forget();
    }

    fn remove_own_copy(&self) -> bool {
        let Some(dir) = own_copy_dir() else {
            return true;
        };
        let start = Instant::now();
        let uninstaller = dir.join(UNINSTALLER);
        let started = quiet(&uninstaller)
            .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
            .spawn();
        if started.is_err() {
            return false;
        }
        // It goes on in a copy of itself: its end is that it is gone. Its
        // folder may stay, empty, while the program that started the
        // update has it as its own.
        while uninstaller.exists() || own_copy_dir().is_some() {
            if start.elapsed() > OWN_COPY_TIMEOUT {
                return false;
            }
            std::thread::sleep(LOOK_AGAIN);
        }
        true
    }

    fn open_program(&self) -> bool {
        installed_dir()
            .map(PathBuf::from)
            .or_else(install_dir)
            .is_some_and(|dir| quiet(&dir.join(PROGRAM)).current_dir(&dir).spawn().is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same_file(one: &Path, other: &Path) -> bool {
        one.to_string_lossy().to_lowercase() == other.to_string_lossy().to_lowercase()
    }

    #[test]
    fn this_program_is_found_among_the_running_ones() {
        let own = std::env::current_exe().unwrap();
        let name = own.file_name().unwrap().to_str().unwrap();
        assert!(running(name).iter().any(|image| same_file(image, &own)));
        assert_eq!(running("no such program.exe").len(), 0);
        // Windows refuses to write into a program that runs.
        assert!(is_open(&own));
        assert!(!is_open(Path::new("no such file")));
    }

    #[test]
    fn a_shortcut_carries_the_programs_id() {
        // SAFETY: this test's thread only.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let link = std::env::temp_dir().join(format!("openrecord-link-{}.lnk", std::process::id()));
        write_shortcut(&link, &std::env::current_exe().unwrap()).unwrap();
        let bytes = fs::read(&link).unwrap();
        let _ = fs::remove_file(&link);
        let id: Vec<u8> = APP_USER_MODEL_ID
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert!(bytes.windows(id.len()).any(|part| part == id));
    }

    #[test]
    fn it_installs_under_program_files() {
        let dir = install_dir().unwrap();
        assert!(dir.is_absolute() && dir.ends_with(FOLDER));
        assert!(windows_dir().is_some_and(|windows| windows.is_dir()));
    }
}
