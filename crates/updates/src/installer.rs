//! Downloading a release's installer, checking it and starting it.
//!
//! The installer's SHA-256 is read from `SHA256SUMS.txt` of the same
//! release. That proves the file arrived whole and is the one the release
//! lists; it does not prove who made the release: nothing is signed yet
//! (ADR-0035, ADR-0036).

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::updates::{
    CheckedInstaller, Downloaded, UpdateInstaller, UpdatePackage,
};
use ring::digest::{Context, SHA256};
use tracing::{info, warn};
use ureq::Agent;

use crate::checksums::sha256_of;
use crate::http::agent;
use crate::portable::replace_and_start;

/// The largest `SHA256SUMS.txt` read.
const SUMS_LIMIT: u64 = 64 * 1024;
/// The largest installer downloaded.
const INSTALLER_LIMIT: u64 = 1024 * 1024 * 1024;

/// Names the last installer started, in the download folder: the file is
/// still there, and the program still the old one, when it ended early.
pub(crate) const STARTED_FILE: &str = "started.txt";

/// The end of a macOS release's file name.
const DISK_IMAGE: &str = "-macos-arm64.dmg";

/// How an installer is started once it is checked.
type Launch = Box<dyn Fn(&Path) -> io::Result<()> + Send + Sync>;

/// Downloads an installer into a folder, checks it and starts it.
pub struct DownloadingInstaller {
    agent: Agent,
    folder: PathBuf,
    launch: Launch,
}

impl std::fmt::Debug for DownloadingInstaller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DownloadingInstaller")
            .field("folder", &self.folder)
            .finish_non_exhaustive()
    }
}

impl DownloadingInstaller {
    /// Downloads Windows setup programs into `folder`, over HTTPS only, and
    /// starts them as the release's installer expects (ADR-0371).
    #[must_use]
    pub fn windows_setup(folder: PathBuf) -> Self {
        Self::with(folder, true, Box::new(start_windows_setup))
    }

    /// Downloads release archives into `folder`, over HTTPS only, and
    /// replaces the portable copy at `program` with what they hold.
    #[must_use]
    pub fn windows_portable(folder: PathBuf, program: PathBuf) -> Self {
        Self::portable(folder, program)
    }

    /// As [`Self::windows_portable`], for a folder unpacked from a Linux
    /// release ([`is_unpacked_release`](crate::portable::is_unpacked_release)).
    #[must_use]
    pub fn linux_portable(folder: PathBuf, program: PathBuf) -> Self {
        Self::portable(folder, program)
    }

    /// Downloads the disk images of macOS into `folder`, over HTTPS only,
    /// and opens them: the user drags the new version over the old one,
    /// which macOS lets no program do to itself unseen.
    #[must_use]
    pub fn mac_disk_image(folder: PathBuf) -> Self {
        Self::with(folder, true, Box::new(open_disk_image))
    }

    fn portable(folder: PathBuf, program: PathBuf) -> Self {
        let launch = move |archive: &Path| replace_and_start(archive, &program);
        Self::with(folder, true, Box::new(launch))
    }

    fn with(folder: PathBuf, https_only: bool, launch: Launch) -> Self {
        Self {
            agent: agent(Duration::from_mins(15), https_only),
            folder,
            launch,
        }
    }

    /// Download the installer of `package` and check it. Returns the
    /// checked file; nothing is left behind when the check fails. Files of
    /// earlier updates are removed, and an installer that was already
    /// downloaded is used when it still matches.
    fn download_checked(
        &self,
        package: &UpdatePackage,
        progress: &dyn Fn(Downloaded),
    ) -> Result<PathBuf, String> {
        let name = &package.installer.name;
        if !is_plain_file_name(name) {
            return Err(format!("{name:?} is not a plain file name"));
        }
        let sums = self
            .agent
            .get(&package.checksums.url)
            .call()
            .and_then(|mut response| {
                response
                    .body_mut()
                    .with_config()
                    .limit(SUMS_LIMIT)
                    .read_to_string()
            })
            .map_err(|error| format!("cannot download {}: {error}", package.checksums.name))?;
        let expected = sha256_of(&sums, name)?;

        // The folder's path names the user's account and the reason is
        // shown on screen, which may be streamed: say which folder, not
        // where it is.
        fs::create_dir_all(&self.folder)
            .map_err(|error| format!("cannot create the download folder: {error}"))?;
        self.remove_others(name);
        let part = self.folder.join(format!("{name}.part"));
        let checked = self.folder.join(name);
        if sha256_of_file(&checked).is_ok_and(|digest| digest == expected) {
            return Ok(checked);
        }
        let digest = self
            .download(&package.installer.url, &part, progress)
            .inspect_err(|_| {
                let _ = fs::remove_file(&part);
            })?;
        if digest != expected {
            let _ = fs::remove_file(&part);
            return Err(format!(
                "{name} does not match its SHA-256 in {}",
                package.checksums.name
            ));
        }
        fs::rename(&part, &checked).map_err(|error| format!("cannot keep {name}: {error}"))?;
        Ok(checked)
    }

    /// Remove the installers of other releases and what is left of
    /// downloads that were cut short. A file that cannot be removed stays
    /// until the next update.
    fn remove_others(&self, name: &str) {
        let Ok(entries) = fs::read_dir(&self.folder) else {
            return;
        };
        for entry in entries.flatten() {
            let file = entry.file_name();
            if file != *name && file.to_str().is_some_and(is_release_file) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    /// Stream `url` into `path`, telling `progress` after each piece, and
    /// return its SHA-256.
    fn download(
        &self,
        url: &str,
        path: &Path,
        progress: &dyn Fn(Downloaded),
    ) -> Result<[u8; 32], String> {
        // `UpdateProblem` reads these words: the network and the disk do
        // not ask the same of the user.
        let cut = |error: io::Error| format!("the download was cut: {error}");
        let unsaved = |error: io::Error| format!("cannot save the installer: {error}");
        let mut response = self
            .agent
            .get(url)
            .call()
            .map_err(|error| format!("cannot download the installer: {error}"))?;
        let total = response.body().content_length();
        let mut bytes = 0;
        let mut body = response
            .body_mut()
            .with_config()
            .limit(INSTALLER_LIMIT)
            .reader();
        let mut file = File::create(path).map_err(unsaved)?;
        let mut context = Context::new(&SHA256);
        let mut buffer = vec![0_u8; 64 * 1024];
        loop {
            let read = body.read(&mut buffer).map_err(cut)?;
            if read == 0 {
                break;
            }
            context.update(&buffer[..read]);
            file.write_all(&buffer[..read]).map_err(unsaved)?;
            bytes += read as u64;
            progress(Downloaded { bytes, total });
        }
        file.sync_all().map_err(unsaved)?;
        let mut digest = [0_u8; 32];
        digest.copy_from_slice(context.finish().as_ref());
        Ok(digest)
    }
}

impl UpdateInstaller for DownloadingInstaller {
    fn prepare(
        &self,
        package: &UpdatePackage,
        progress: &dyn Fn(Downloaded),
    ) -> Result<CheckedInstaller, ApplicationError> {
        let path = self
            .download_checked(package, progress)
            .map_err(ApplicationError::Adapter)?;
        info!(installer = %package.installer.name, "update downloaded and checked");
        Ok(CheckedInstaller { path })
    }

    fn launch(&self, installer: &CheckedInstaller) -> Result<(), ApplicationError> {
        info!("starting the update's installer");
        let started = self.folder.join(STARTED_FILE);
        let name = installer.path.file_name().and_then(|name| name.to_str());
        // Opening a disk image replaces nothing by itself: the old version
        // started again is no installer that ended early.
        if let Some(name) = name.filter(|name| !name.ends_with(DISK_IMAGE)) {
            // Without the note the update still installs; only the reason
            // of an early end would not be said.
            if let Err(error) = fs::write(&started, name) {
                warn!(%error, "cannot note which installer was started");
            }
        }
        (self.launch)(&installer.path).map_err(|error| {
            let _ = fs::remove_file(&started);
            ApplicationError::Adapter(format!("cannot start the installer: {error}"))
        })
    }

    fn ended_early(&self, package: &UpdatePackage) -> bool {
        let started = self.folder.join(STARTED_FILE);
        let Ok(name) = fs::read_to_string(&started) else {
            return false;
        };
        let _ = fs::remove_file(&started);
        name == package.installer.name
    }
}

/// Whether the release's Windows setup installed `program`: it puts its
/// uninstaller beside the program, and the portable archive has none.
///
/// The setup only replaces a copy it installed. Started from a portable
/// copy, it would install a second Open Record and leave that one old.
#[must_use]
pub fn installed_by_setup(program: &Path) -> bool {
    program
        .parent()
        .is_some_and(|folder| folder.join("unins000.exe").is_file())
}

/// The SHA-256 of a file.
fn sha256_of_file(path: &Path) -> io::Result<[u8; 32]> {
    let mut file = File::open(path)?;
    let mut context = Context::new(&SHA256);
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        context.update(&buffer[..read]);
    }
    let mut digest = [0_u8; 32];
    digest.copy_from_slice(context.finish().as_ref());
    Ok(digest)
}

/// Whether `name` is an installer or an archive this adapter downloads,
/// whole or in part.
pub(crate) fn is_release_file(name: &str) -> bool {
    let whole = name.strip_suffix(".part").unwrap_or(name);
    whole.starts_with("OpenRecord-")
        && [
            "-setup.exe",
            "-windows-x64.zip",
            "-linux-x64.tar.gz",
            DISK_IMAGE,
        ]
        .iter()
        .any(|end| whole.ends_with(end))
}

/// A name the release workflow gives its files: letters, digits, `.`, `-`
/// and `_`, so that it cannot point outside the download folder.
fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// Start the release's installer (`apps/setup`, ADR-0371) with the switches
/// every published version uses: a progress window only, no questions but
/// Windows' own; it waits for Open Record to close, replaces it, and starts
/// it again when done (`/RELAUNCH=1`). When it ends without installing, this
/// program is opened again.
#[cfg(windows)]
fn start_windows_setup(installer: &Path) -> io::Result<()> {
    run_then_reopen(
        installer,
        "/SILENT /SUPPRESSMSGBOXES /NORESTART /RELAUNCH=1",
        &std::env::current_exe()?,
    )
    .map(drop)
}

/// Show the disk image in the Finder, by the full path of the system's
/// `open`.
#[cfg(target_os = "macos")]
fn open_disk_image(image: &Path) -> io::Result<()> {
    let opened = std::process::Command::new("/usr/bin/open")
        .arg(image)
        .status()?;
    if opened.success() {
        Ok(())
    } else {
        Err(io::Error::other("the disk image could not be opened"))
    }
}

/// Disk images are opened on macOS only.
#[cfg(not(target_os = "macos"))]
fn open_disk_image(_: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// The Windows setup runs on Windows only.
#[cfg(not(windows))]
fn start_windows_setup(_: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Run `installer` with `arguments`, open `program` again if it fails, and
/// delete `installer`.
///
/// Open Record quits so that its files can be replaced, so it cannot wait
/// for the installer itself. The setup of an all-users install asks for
/// administrator rights once it runs, and the user may refuse: it then
/// ends with a non-zero exit code, as after any other failure. The
/// system's command interpreter waits for it, without a window. The paths
/// reach it as environment variables, inside quotes, so that nothing in
/// them is read as a command.
#[cfg(windows)]
fn run_then_reopen(
    installer: &Path,
    arguments: &str,
    program: &Path,
) -> io::Result<std::process::Child> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    // By its full path: a program of that name elsewhere is never run.
    let system = std::env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?;
    let mut command = Command::new(Path::new(&system).join("System32").join("cmd.exe"));
    command
        .raw_arg(format!(
            "/D /S /C \"\"%OPENRECORD_SETUP%\" {arguments} \
             || start \"\" /B \"%OPENRECORD_PROGRAM%\" \
             & del /Q \"%OPENRECORD_SETUP%\"\""
        ))
        .env("OPENRECORD_SETUP", installer)
        .env("OPENRECORD_PROGRAM", program)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(folder) = program.parent() {
        command.current_dir(folder);
    }
    command.spawn()
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use openrecord_application::ports::updates::ReleaseAsset;
    use openrecord_application::services::updates::UpdateProblem;

    use super::*;
    use crate::test_server::{Reply, TestServer};

    const NAME: &str = "OpenRecord-0.2.0-windows-x64-setup.exe";

    fn sha256_hex(bytes: &[u8]) -> String {
        use std::fmt::Write as _;
        ring::digest::digest(&SHA256, bytes)
            .as_ref()
            .iter()
            .fold(String::new(), |mut hex, byte| {
                let _ = write!(hex, "{byte:02x}");
                hex
            })
    }

    struct Fixture {
        server: TestServer,
        folder: PathBuf,
        started: Arc<Mutex<Vec<PathBuf>>>,
        installer: DownloadingInstaller,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    fn fixture(test: &str, replies: Vec<Reply>) -> Fixture {
        let server = TestServer::start(replies);
        let folder =
            std::env::temp_dir().join(format!("openrecord-update-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let started = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&started);
        let installer = DownloadingInstaller::with(
            folder.clone(),
            false,
            Box::new(move |path: &Path| {
                seen.lock().unwrap().push(path.to_path_buf());
                Ok(())
            }),
        );
        Fixture {
            server,
            folder,
            started,
            installer,
        }
    }

    fn package(server: &TestServer, installer_path: &str) -> UpdatePackage {
        UpdatePackage {
            installer: ReleaseAsset {
                name: NAME.to_owned(),
                url: server.url(installer_path),
            },
            checksums: ReleaseAsset {
                name: "SHA256SUMS.txt".to_owned(),
                url: server.url("/SHA256SUMS.txt"),
            },
        }
    }

    #[test]
    fn a_checked_installer_is_kept_and_starts_only_when_launched() {
        let setup = b"a setup program".repeat(10_000);
        let sums = format!(
            "{}  OpenRecord-0.2.0-macos-arm64.dmg\n{}  {NAME}\n",
            "0".repeat(64),
            sha256_hex(&setup)
        );
        // Release files are served through a redirect to another host.
        let f = fixture(
            "ok",
            vec![
                Reply::ok("/SHA256SUMS.txt", sums.as_bytes()),
                Reply::redirect("/download/setup.exe", "/storage/setup.exe"),
                Reply::ok("/storage/setup.exe", &setup),
            ],
        );
        let told = Mutex::new(Vec::new());
        let checked = f
            .installer
            .prepare(&package(&f.server, "/download/setup.exe"), &|at| {
                told.lock().unwrap().push(at);
            })
            .unwrap();
        let told = told.into_inner().unwrap();
        assert!(told.windows(2).all(|two| two[0].bytes < two[1].bytes));
        let size = setup.len() as u64;
        let whole = Downloaded {
            bytes: size,
            total: Some(size),
        };
        assert_eq!(told.last(), Some(&whole));
        assert_eq!(checked.path, f.folder.join(NAME));
        assert_eq!(fs::read(&checked.path).unwrap(), setup);
        assert!(!f.folder.join(format!("{NAME}.part")).exists());
        assert_eq!(*f.started.lock().unwrap(), Vec::<PathBuf>::new());
        f.installer.launch(&checked).unwrap();
        assert_eq!(*f.started.lock().unwrap(), vec![f.folder.join(NAME)]);
    }

    #[test]
    fn a_disk_image_opened_is_not_an_installer_that_ended_early() {
        let f = fixture("dmg", Vec::new());
        fs::create_dir_all(&f.folder).unwrap();
        for (name, early) in [
            ("OpenRecord-0.2.0-macos-arm64.dmg", false),
            ("OpenRecord-0.2.0-linux-x64.tar.gz", true),
        ] {
            assert!(is_release_file(name));
            let path = f.folder.join(name);
            f.installer.launch(&CheckedInstaller { path }).unwrap();
            let mut package = package(&f.server, "/x");
            package.installer.name = name.to_owned();
            assert_eq!(f.installer.ended_early(&package), early, "{name}");
        }
    }

    /// The installer the app is given, not the one of the other tests:
    /// neither the checksums nor the setup may come over plain HTTP, where
    /// both could be replaced together. Nothing is launched here.
    #[test]
    fn the_shipped_installer_takes_neither_file_over_plain_http() {
        let setup = b"a setup program";
        let sums = format!("{}  {NAME}\n", sha256_hex(setup));
        let f = fixture(
            "plain-http",
            vec![
                Reply::ok("/SHA256SUMS.txt", sums.as_bytes()),
                Reply::ok("/setup.exe", setup),
            ],
        );
        let shipped = DownloadingInstaller::windows_setup(f.folder.clone());
        let part = f.folder.join("setup.part");
        fs::create_dir_all(&f.folder).unwrap();

        let error = shipped
            .prepare(&package(&f.server, "/setup.exe"), &|_| {})
            .unwrap_err();
        assert!(error.to_string().contains("SHA256SUMS.txt"), "{error}");
        // The setup on its own, had its checksums come over HTTPS.
        shipped
            .download(&f.server.url("/setup.exe"), &part, &|_| {})
            .unwrap_err();

        assert_eq!(f.server.requests(), Vec::<String>::new());
        let left: Vec<_> = fs::read_dir(&f.folder).unwrap().collect();
        assert!(left.is_empty(), "files were left behind: {left:?}");
    }

    #[test]
    fn the_files_of_earlier_updates_are_removed_and_nothing_else() {
        let setup = b"setup";
        let sums = format!("{}  {NAME}\n", sha256_hex(setup));
        let f = fixture(
            "earlier",
            vec![
                Reply::ok("/SHA256SUMS.txt", sums.as_bytes()),
                Reply::ok("/setup.exe", setup),
            ],
        );
        fs::create_dir_all(&f.folder).unwrap();
        for earlier in [
            "OpenRecord-0.1.0-windows-x64-setup.exe",
            "OpenRecord-0.1.5-windows-x64-setup.exe.part",
            "someone-elses-file.txt",
        ] {
            fs::write(f.folder.join(earlier), b"earlier").unwrap();
        }
        f.installer
            .prepare(&package(&f.server, "/setup.exe"), &|_| {})
            .unwrap();
        let mut left: Vec<String> = fs::read_dir(&f.folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, [NAME, "someone-elses-file.txt"]);
    }

    /// A recording that started during the download holds the installer
    /// back: the next Update uses the file, once it is checked again.
    #[test]
    fn an_installer_kept_from_a_refused_update_is_used_only_while_it_matches() {
        let setup = b"setup";
        let sums = format!("{}  {NAME}\n", sha256_hex(setup));
        let f = fixture(
            "kept",
            vec![
                Reply::ok("/SHA256SUMS.txt", sums.as_bytes()),
                Reply::ok("/setup.exe", setup),
            ],
        );
        let package = package(&f.server, "/setup.exe");
        let downloads = || {
            f.server
                .requests()
                .iter()
                .filter(|head| head.contains("/setup.exe"))
                .count()
        };
        let first = f.installer.prepare(&package, &|_| {}).unwrap();
        assert_eq!(f.installer.prepare(&package, &|_| {}).unwrap(), first);
        assert_eq!(downloads(), 1, "the checked file is used again");

        fs::write(&first.path, b"swapped").unwrap();
        f.installer.prepare(&package, &|_| {}).unwrap();
        assert_eq!(downloads(), 2, "a file that changed is replaced");
        assert_eq!(fs::read(&first.path).unwrap(), setup);
    }

    #[test]
    fn an_installer_that_does_not_match_its_checksum_is_deleted_and_not_started() {
        let sums = format!("{}  {NAME}\n", sha256_hex(b"the real setup"));
        let f = fixture(
            "mismatch",
            vec![
                Reply::ok("/SHA256SUMS.txt", sums.as_bytes()),
                Reply::ok("/setup.exe", b"something else"),
            ],
        );
        let error = f
            .installer
            .prepare(&package(&f.server, "/setup.exe"), &|_| {})
            .unwrap_err();
        assert!(error.to_string().contains("does not match"), "{error}");
        assert_eq!(UpdateProblem::of(&error), UpdateProblem::Mismatch);
        assert!(f.started.lock().unwrap().is_empty());
        let left: Vec<_> = fs::read_dir(&f.folder).unwrap().collect();
        assert!(left.is_empty(), "files were left behind: {left:?}");
    }

    #[test]
    fn without_its_checksum_an_installer_is_not_downloaded() {
        let sums = format!("{}  OpenRecord-0.2.0-linux-x64.AppImage\n", "0".repeat(64));
        let f = fixture(
            "no-line",
            vec![
                Reply::ok("/SHA256SUMS.txt", sums.as_bytes()),
                Reply::ok("/setup.exe", b"setup"),
            ],
        );
        let error = f
            .installer
            .prepare(&package(&f.server, "/setup.exe"), &|_| {})
            .unwrap_err();
        assert!(error.to_string().contains("no line"), "{error}");
        assert_eq!(UpdateProblem::of(&error), UpdateProblem::NoChecksum);
        assert!(f.started.lock().unwrap().is_empty());
        let paths: Vec<String> = f
            .server
            .requests()
            .iter()
            .filter_map(|head| head.split(' ').nth(1).map(str::to_owned))
            .collect();
        assert_eq!(paths, ["/SHA256SUMS.txt"]);
    }

    #[test]
    fn a_failed_download_starts_nothing_and_leaves_nothing() {
        let sums = format!("{}  {NAME}\n", sha256_hex(b"setup"));
        let f = fixture(
            "missing",
            vec![Reply::ok("/SHA256SUMS.txt", sums.as_bytes())],
        );
        let error = f
            .installer
            .prepare(&package(&f.server, "/setup.exe"), &|_| {})
            .unwrap_err();
        assert!(error.to_string().contains("404"), "{error}");
        assert_eq!(UpdateProblem::of(&error), UpdateProblem::Unavailable);
        assert!(f.started.lock().unwrap().is_empty());
        assert!(!f.folder.join(format!("{NAME}.part")).exists());
        assert!(!f.folder.join(NAME).exists());
    }

    /// The connection ends before the file does. The next attempt starts
    /// the download again.
    #[test]
    fn a_download_cut_short_leaves_nothing_and_can_be_tried_again() {
        let setup = b"a setup program".repeat(10_000);
        let sums = format!("{}  {NAME}\n", sha256_hex(&setup));
        let f = fixture(
            "cut",
            vec![
                Reply::ok("/SHA256SUMS.txt", sums.as_bytes()),
                Reply::cut("/cut.exe", &setup, setup.len() / 2),
                Reply::ok("/setup.exe", &setup),
            ],
        );
        let error = f
            .installer
            .prepare(&package(&f.server, "/cut.exe"), &|_| {})
            .unwrap_err();
        assert_eq!(UpdateProblem::of(&error), UpdateProblem::Cut, "{error}");
        assert_eq!(fs::read_dir(&f.folder).unwrap().count(), 0);
        assert!(f.started.lock().unwrap().is_empty());

        let checked = f
            .installer
            .prepare(&package(&f.server, "/setup.exe"), &|_| {})
            .unwrap();
        assert_eq!(fs::read(checked.path).unwrap(), setup);
    }

    /// Nothing listens at the address: what a computer without a network
    /// gets. The folder is not even made.
    #[test]
    fn without_a_network_nothing_is_downloaded_and_it_is_said() {
        let f = fixture("offline", Vec::new());
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let mut package = package(&f.server, "/setup.exe");
        package.checksums.url = format!("http://127.0.0.1:{port}/SHA256SUMS.txt");
        let error = f.installer.prepare(&package, &|_| {}).unwrap_err();
        assert_eq!(
            UpdateProblem::of(&error),
            UpdateProblem::Unreachable,
            "{error}"
        );
        assert!(!f.folder.exists());
    }

    /// The reasons are shown on the Updates page, which may be on a
    /// stream: they never hold the folder's path, which names the user's
    /// account.
    #[test]
    fn failures_on_disk_do_not_show_where_the_folder_is() {
        let setup = b"setup";
        let sums = format!("{}  {NAME}\n", sha256_hex(setup));
        let replies = || {
            vec![
                Reply::ok("/SHA256SUMS.txt", sums.as_bytes()),
                Reply::ok("/setup.exe", setup),
            ]
        };

        // A file where the folder should be.
        let f = fixture("folder-is-a-file", replies());
        fs::write(&f.folder, b"not a folder").unwrap();
        let error = f
            .installer
            .prepare(&package(&f.server, "/setup.exe"), &|_| {})
            .unwrap_err()
            .to_string();
        let _ = fs::remove_file(&f.folder);
        assert!(error.contains("download folder"), "{error}");
        assert_no_path(&error, &f.folder);

        // A folder where the checked installer should go.
        let f = fixture("installer-is-a-folder", replies());
        fs::create_dir_all(f.folder.join(NAME)).unwrap();
        let error = f
            .installer
            .prepare(&package(&f.server, "/setup.exe"), &|_| {})
            .unwrap_err();
        assert_eq!(UpdateProblem::of(&error), UpdateProblem::NotSaved);
        let error = error.to_string();
        assert!(error.contains(&format!("cannot keep {NAME}")), "{error}");
        assert_no_path(&error, &f.folder);
        assert!(f.started.lock().unwrap().is_empty());
    }

    fn assert_no_path(error: &str, folder: &Path) {
        let temp = std::env::temp_dir();
        for path in [folder, temp.as_path()] {
            let shown = path.display().to_string();
            let trimmed = shown.trim_end_matches(['/', '\\']);
            assert!(!error.contains(trimmed), "{error}");
        }
    }

    #[test]
    fn an_installer_that_ended_early_is_told_once_and_for_its_release_only() {
        let f = fixture("ended", vec![]);
        fs::create_dir_all(&f.folder).unwrap();
        let package = package(&f.server, "/setup.exe");
        assert!(!f.installer.ended_early(&package), "none was started");

        let started = |name: &str| CheckedInstaller {
            path: f.folder.join(name),
        };
        f.installer.launch(&started(NAME)).unwrap();
        assert!(f.installer.ended_early(&package));
        assert!(!f.installer.ended_early(&package), "said once");

        // The installer of 0.1.0 did its work: 0.2.0 is offered next.
        f.installer
            .launch(&started("OpenRecord-0.1.0-windows-x64-setup.exe"))
            .unwrap();
        assert!(!f.installer.ended_early(&package));
    }

    #[test]
    fn an_installer_that_cannot_start_did_not_end_early() {
        let mut f = fixture("cannot-start", vec![]);
        fs::create_dir_all(&f.folder).unwrap();
        f.installer.launch = Box::new(|_: &Path| Err(io::ErrorKind::PermissionDenied.into()));
        let checked = CheckedInstaller {
            path: f.folder.join(NAME),
        };
        assert!(f.installer.launch(&checked).is_err());
        assert!(!f.installer.ended_early(&package(&f.server, "/setup.exe")));
    }

    /// The setup of an all-users install whose permission prompt is
    /// refused ends with an error once Open Record has quit. This test
    /// program stands in for the setup: it ends with 0 when asked to list
    /// its tests, and with an error for an option it does not know.
    #[cfg(windows)]
    #[test]
    fn a_setup_that_fails_opens_the_program_again_and_is_deleted() {
        let folder =
            std::env::temp_dir().join(format!("openrecord-update-reopen-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let downloads = folder.join("a user & co (100%)");
        fs::create_dir_all(&downloads).unwrap();
        let setup = downloads.join(NAME);
        let program = folder.join("open record.cmd");
        let opened = folder.join("opened.txt");
        fs::write(&program, "@echo opened>\"%~dp0opened.txt\"\r\n@exit\r\n").unwrap();
        for (arguments, reopens) in [("--list", false), ("--no-such-option", true)] {
            fs::copy(std::env::current_exe().unwrap(), &setup).unwrap();
            run_then_reopen(&setup, arguments, &program)
                .unwrap()
                .wait()
                .unwrap();
            assert!(!setup.exists(), "{arguments}: the setup is deleted");
            let deadline = std::time::Instant::now() + Duration::from_mins(1);
            while reopens && !opened.exists() && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(opened.exists(), reopens, "{arguments}");
        }
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_portable_copy_is_not_one_the_setup_installed() {
        let folder =
            std::env::temp_dir().join(format!("openrecord-update-portable-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let program = folder.join("openrecord.exe");
        for file in ["openrecord.exe", "LICENSE", "THIRD-PARTY-NOTICES.html"] {
            fs::write(folder.join(file), b"").unwrap();
        }
        assert!(!installed_by_setup(&program), "unpacked from the archive");
        fs::write(folder.join("unins000.exe"), b"").unwrap();
        assert!(installed_by_setup(&program), "installed");
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn names_that_could_leave_the_folder_are_refused() {
        for name in [
            "../setup.exe",
            "a/b.exe",
            "a\\b.exe",
            ".hidden",
            "",
            "C:setup.exe",
        ] {
            assert!(!is_plain_file_name(name), "{name:?}");
        }
        assert!(is_plain_file_name(NAME));
        let f = fixture("bad-name", vec![]);
        let mut bad = package(&f.server, "/setup.exe");
        bad.installer.name = "../setup.exe".to_owned();
        assert!(f.installer.prepare(&bad, &|_| {}).is_err());
        assert_eq!(f.server.requests(), Vec::<String>::new());
    }
}
