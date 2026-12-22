//! Downloading a release's installer, checking it and starting it.
//!
//! The installer's SHA-256 is read from `SHA256SUMS.txt` of the same
//! release. That proves the file arrived whole and is the one the release
//! lists; it does not prove who made the release: nothing is signed yet
//! (ADR-0035, ADR-0036).

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::updates::{CheckedInstaller, UpdateInstaller, UpdatePackage};
use ring::digest::{Context, SHA256};
use tracing::info;
use ureq::Agent;

use crate::checksums::sha256_of;
use crate::http::agent;

/// The largest `SHA256SUMS.txt` read.
const SUMS_LIMIT: u64 = 64 * 1024;
/// The largest installer downloaded.
const INSTALLER_LIMIT: u64 = 1024 * 1024 * 1024;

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
    /// starts them as the release's Inno Setup installer expects.
    #[must_use]
    pub fn windows_setup(folder: PathBuf) -> Self {
        Self::with(folder, true, Box::new(start_windows_setup))
    }

    fn with(folder: PathBuf, https_only: bool, launch: Launch) -> Self {
        Self {
            agent: agent(Duration::from_mins(15), https_only),
            folder,
            launch,
        }
    }

    /// Download the installer of `package` and check it. Returns the
    /// checked file; nothing is left behind when the check fails.
    fn download_checked(&self, package: &UpdatePackage) -> Result<PathBuf, String> {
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
        let part = self.folder.join(format!("{name}.part"));
        let checked = self.folder.join(name);
        let digest = self
            .download(&package.installer.url, &part)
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

    /// Stream `url` into `path` and return its SHA-256.
    fn download(&self, url: &str, path: &Path) -> Result<[u8; 32], String> {
        let failed =
            |error: &dyn std::fmt::Display| format!("cannot download the installer: {error}");
        let mut response = self.agent.get(url).call().map_err(|e| failed(&e))?;
        let mut body = response
            .body_mut()
            .with_config()
            .limit(INSTALLER_LIMIT)
            .reader();
        let mut file = File::create(path).map_err(|e| failed(&e))?;
        let mut context = Context::new(&SHA256);
        let mut buffer = vec![0_u8; 64 * 1024];
        loop {
            let read = body.read(&mut buffer).map_err(|e| failed(&e))?;
            if read == 0 {
                break;
            }
            context.update(&buffer[..read]);
            file.write_all(&buffer[..read]).map_err(|e| failed(&e))?;
        }
        file.sync_all().map_err(|e| failed(&e))?;
        let mut digest = [0_u8; 32];
        digest.copy_from_slice(context.finish().as_ref());
        Ok(digest)
    }
}

impl UpdateInstaller for DownloadingInstaller {
    fn prepare(&self, package: &UpdatePackage) -> Result<CheckedInstaller, ApplicationError> {
        let path = self
            .download_checked(package)
            .map_err(ApplicationError::Adapter)?;
        info!(installer = %package.installer.name, "update downloaded and checked");
        Ok(CheckedInstaller { path })
    }

    fn launch(&self, installer: &CheckedInstaller) -> Result<(), ApplicationError> {
        info!("starting the update's installer");
        (self.launch)(&installer.path).map_err(|error| {
            ApplicationError::Adapter(format!("cannot start the installer: {error}"))
        })
    }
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

/// Start the release's Inno Setup installer (`tools/release/windows`): a
/// progress window only, no questions; it closes Open Record if it still
/// runs, replaces it in the folder of the previous install, and starts it
/// again when done (`/RELAUNCH=1`).
fn start_windows_setup(installer: &Path) -> io::Result<()> {
    Command::new(installer)
        .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/RELAUNCH=1"])
        .spawn()
        .map(drop)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use openrecord_application::ports::updates::ReleaseAsset;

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
        let checked = f
            .installer
            .prepare(&package(&f.server, "/download/setup.exe"))
            .unwrap();
        assert_eq!(checked.path, f.folder.join(NAME));
        assert_eq!(fs::read(&checked.path).unwrap(), setup);
        assert!(!f.folder.join(format!("{NAME}.part")).exists());
        assert_eq!(*f.started.lock().unwrap(), Vec::<PathBuf>::new());
        f.installer.launch(&checked).unwrap();
        assert_eq!(*f.started.lock().unwrap(), vec![f.folder.join(NAME)]);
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
            .prepare(&package(&f.server, "/setup.exe"))
            .unwrap_err();
        assert!(error.to_string().contains("does not match"), "{error}");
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
            .prepare(&package(&f.server, "/setup.exe"))
            .unwrap_err();
        assert!(error.to_string().contains("no line"), "{error}");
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
            .prepare(&package(&f.server, "/setup.exe"))
            .unwrap_err();
        assert!(error.to_string().contains("404"), "{error}");
        assert!(f.started.lock().unwrap().is_empty());
        assert!(!f.folder.join(format!("{NAME}.part")).exists());
        assert!(!f.folder.join(NAME).exists());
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
            .prepare(&package(&f.server, "/setup.exe"))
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
            .prepare(&package(&f.server, "/setup.exe"))
            .unwrap_err()
            .to_string();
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
        assert!(f.installer.prepare(&bad).is_err());
        assert_eq!(f.server.requests(), Vec::<String>::new());
    }
}
