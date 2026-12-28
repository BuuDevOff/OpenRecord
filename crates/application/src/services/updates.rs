//! Whether a newer Open Record is offered to this build (ADR-0036).

mod problem;

use std::sync::Arc;

use openrecord_domain::version::{offered_update, Version};

use thiserror::Error;

use crate::errors::ApplicationError;
use crate::ports::live::{GoLive, LiveStatus};
use crate::ports::recorder::{Recorder, RecorderStatus};
use crate::ports::updates::{
    AvailableUpdate, Downloaded, ReleaseAsset, ReleaseFeed, UpdateInstaller, UpdatePackage,
};

pub use problem::UpdateProblem;

/// The file of every release that holds the SHA-256 of its other files
/// (ADR-0035).
pub const CHECKSUMS_FILE: &str = "SHA256SUMS.txt";

/// Which installer installs an update here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdatePlatform {
    /// Windows on x64, installed by the release's setup program, which
    /// replaces the installed program and starts it again.
    WindowsX64,
    /// A portable copy on Windows on x64, which replaces itself with the
    /// release's archive (ADR-0365).
    WindowsPortable,
    /// A folder unpacked from the Linux release on x64, which replaces
    /// itself with the new one (ADR-0398).
    LinuxPortable,
    /// macOS on Apple silicon: the release's disk image is downloaded,
    /// checked and opened, and the user drags the new version over the old
    /// one (ADR-0398).
    MacDiskImage,
    /// A platform that does not install updates from the app, or a copy
    /// in a folder it cannot write to: the user downloads them from the
    /// release page.
    DownloadPage,
}

impl UpdatePlatform {
    /// The installer's file name in the release of `version`, as the
    /// release workflow names it (ADR-0035).
    #[must_use]
    pub fn installer_name(self, version: &Version) -> Option<String> {
        match self {
            Self::WindowsX64 => Some(format!("OpenRecord-{version}-windows-x64-setup.exe")),
            Self::WindowsPortable => Some(format!("OpenRecord-{version}-windows-x64.zip")),
            Self::LinuxPortable => Some(format!("OpenRecord-{version}-linux-x64.tar.gz")),
            Self::MacDiskImage => Some(format!("OpenRecord-{version}-macos-arm64.dmg")),
            Self::DownloadPage => None,
        }
    }
}

/// Whether this build looks for updates at all: a development build or the
/// `0.0.0` placeholder version is never a published release.
#[must_use]
pub fn checks_for_updates(current: &Version, development_build: bool) -> bool {
    !development_build && *current != Version::new(0, 0, 0)
}

/// Whether a recording is starting, running or stopping: an update never
/// starts then.
#[must_use]
pub fn recording_in_flight(status: &RecorderStatus) -> bool {
    matches!(
        status,
        RecorderStatus::Starting
            | RecorderStatus::Recording { .. }
            | RecorderStatus::Stopping { .. }
    )
}

/// Whether a stream is starting, running or stopping: an update never
/// starts then either, since the app quits for it.
#[must_use]
pub fn stream_in_flight(status: &LiveStatus) -> bool {
    matches!(
        status,
        LiveStatus::Starting | LiveStatus::Live { .. } | LiveStatus::Stopping
    )
}

/// Why an update did not start.
#[derive(Debug, Error)]
pub enum InstallError {
    /// A recording starts, runs or stops.
    #[error("a recording is running. Stop it, then update")]
    Recording,
    /// A stream starts, runs or stops.
    #[error("a stream is running. End it, then update")]
    Live,
    /// The download, the check or the start failed.
    #[error(transparent)]
    Failed(#[from] ApplicationError),
}

/// Download and check `package` with `installer`, then start it, unless a
/// recording or a stream starts, runs or stops. `recorder` and `live` are
/// asked before the download and again just before the installer starts,
/// since the download can take minutes. Blocks on the network, and
/// tells `progress` how far the download is.
///
/// On success the installer runs: the app must quit at once.
pub fn install_update(
    installer: &dyn UpdateInstaller,
    recorder: &dyn Recorder,
    live: &dyn GoLive,
    package: &UpdatePackage,
    progress: &dyn Fn(Downloaded),
) -> Result<(), InstallError> {
    let nothing_runs = || {
        if recording_in_flight(&recorder.status()) {
            Err(InstallError::Recording)
        } else if stream_in_flight(&live.status()) {
            Err(InstallError::Live)
        } else {
            Ok(())
        }
    };
    nothing_runs()?;
    let checked = installer.prepare(package, progress)?;
    nothing_runs()?;
    installer.launch(&checked)?;
    Ok(())
}

/// Finds the update offered to the running version.
pub struct UpdateCheck {
    feed: Arc<dyn ReleaseFeed>,
    current: Version,
    platform: UpdatePlatform,
}

impl std::fmt::Debug for UpdateCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpdateCheck")
            .field("current", &self.current)
            .field("platform", &self.platform)
            .finish_non_exhaustive()
    }
}

impl UpdateCheck {
    /// A check for the program at `current`, installed on `platform`.
    #[must_use]
    pub fn new(feed: Arc<dyn ReleaseFeed>, current: Version, platform: UpdatePlatform) -> Self {
        Self {
            feed,
            current,
            platform,
        }
    }

    /// The running version.
    #[must_use]
    pub fn current(&self) -> &Version {
        &self.current
    }

    /// The newest published release offered to the running version (see
    /// [`offered_update`]), or `None` when it is up to date. Blocks on the
    /// network.
    pub fn check(&self) -> Result<Option<AvailableUpdate>, ApplicationError> {
        let releases = self.feed.published()?;
        let Some(version) = offered_update(&self.current, releases.iter().map(|r| &r.version))
        else {
            return Ok(None);
        };
        let release = releases
            .iter()
            .find(|release| release.version == *version)
            .expect("the offered version is one of the releases");
        let asset = |name: &str| -> Option<ReleaseAsset> {
            release
                .assets
                .iter()
                .find(|asset| asset.name == name)
                .cloned()
        };
        let package = self
            .platform
            .installer_name(&release.version)
            .and_then(|name| {
                Some(UpdatePackage {
                    installer: asset(&name)?,
                    checksums: asset(CHECKSUMS_FILE)?,
                })
            });
        Ok(Some(AvailableUpdate {
            version: release.version.clone(),
            page: release.page.clone(),
            package,
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::Duration;

    use openrecord_domain::ids::DestinationId;

    use super::*;
    use crate::ports::live::LiveError;
    use crate::ports::recorder::{RecordedFile, RecorderError};
    use crate::ports::updates::{CheckedInstaller, PublishedRelease};

    /// A recorder whose status the installer fake can change.
    struct FakeRecorder(Mutex<RecorderStatus>);

    impl FakeRecorder {
        fn new(status: RecorderStatus) -> Self {
            Self(Mutex::new(status))
        }

        fn set(&self, status: RecorderStatus) {
            *self.0.lock().unwrap() = status;
        }
    }

    impl Recorder for FakeRecorder {
        fn status(&self) -> RecorderStatus {
            self.0.lock().unwrap().clone()
        }

        fn start(&self) -> Result<PathBuf, RecorderError> {
            Err(RecorderError::Busy)
        }

        fn stop(&self) -> Result<RecordedFile, RecorderError> {
            Err(RecorderError::NotRecording)
        }
    }

    /// A Go Live control whose status the installer fake can change.
    struct FakeLive(Mutex<LiveStatus>);

    impl FakeLive {
        fn off() -> Self {
            Self(Mutex::new(LiveStatus::Ready { problem: None }))
        }

        fn set(&self, status: LiveStatus) {
            *self.0.lock().unwrap() = status;
        }
    }

    impl GoLive for FakeLive {
        fn status(&self) -> LiveStatus {
            self.0.lock().unwrap().clone()
        }

        fn start(&self) -> Result<usize, LiveError> {
            Err(LiveError::Busy)
        }

        fn stop(&self) -> Result<(), LiveError> {
            Err(LiveError::NotLive)
        }

        fn retry(&self, _: DestinationId) -> Result<(), LiveError> {
            Err(LiveError::NotLive)
        }
    }

    fn ready() -> RecorderStatus {
        RecorderStatus::Ready {
            setup: "screen".to_owned(),
            last: None,
            problem: None,
        }
    }

    fn recording() -> RecorderStatus {
        RecorderStatus::Recording {
            path: PathBuf::from("rec.mkv"),
            recorded: Duration::from_secs(3),
            note: None,
            paused: false,
        }
    }

    /// Records its calls; `during_download` runs while it "downloads".
    struct FakeInstaller<'a> {
        calls: Mutex<Vec<&'static str>>,
        during_download: Box<dyn Fn() + Send + Sync + 'a>,
        fails: bool,
    }

    impl<'a> FakeInstaller<'a> {
        fn new(during_download: impl Fn() + Send + Sync + 'a) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                during_download: Box::new(during_download),
                fails: false,
            }
        }

        fn calls(&self) -> Vec<&'static str> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl UpdateInstaller for FakeInstaller<'_> {
        fn prepare(
            &self,
            _: &UpdatePackage,
            _: &dyn Fn(Downloaded),
        ) -> Result<CheckedInstaller, ApplicationError> {
            self.calls.lock().unwrap().push("prepare");
            (self.during_download)();
            if self.fails {
                return Err(ApplicationError::Adapter("does not match".to_owned()));
            }
            Ok(CheckedInstaller {
                path: PathBuf::from("setup.exe"),
            })
        }

        fn launch(&self, installer: &CheckedInstaller) -> Result<(), ApplicationError> {
            assert_eq!(installer.path, PathBuf::from("setup.exe"));
            self.calls.lock().unwrap().push("launch");
            Ok(())
        }
    }

    fn some_package() -> UpdatePackage {
        let asset = |name: &str| ReleaseAsset {
            name: name.to_owned(),
            url: format!("https://example.test/{name}"),
        };
        UpdatePackage {
            installer: asset("OpenRecord-0.2.0-windows-x64-setup.exe"),
            checksums: asset(CHECKSUMS_FILE),
        }
    }

    #[test]
    fn a_portable_copy_takes_the_archive_and_not_the_setup() {
        let version = Version::new(0, 2, 0);
        assert_eq!(
            UpdatePlatform::WindowsPortable
                .installer_name(&version)
                .as_deref(),
            Some("OpenRecord-0.2.0-windows-x64.zip")
        );
        assert_eq!(
            UpdatePlatform::LinuxPortable
                .installer_name(&version)
                .as_deref(),
            Some("OpenRecord-0.2.0-linux-x64.tar.gz")
        );
        assert_eq!(
            UpdatePlatform::MacDiskImage
                .installer_name(&version)
                .as_deref(),
            Some("OpenRecord-0.2.0-macos-arm64.dmg")
        );
        assert_eq!(UpdatePlatform::DownloadPage.installer_name(&version), None);
    }

    #[test]
    fn an_update_downloads_then_starts_when_nothing_records() {
        let recorder = FakeRecorder::new(ready());
        let installer = FakeInstaller::new(|| {});
        install_update(
            &installer,
            &recorder,
            &FakeLive::off(),
            &some_package(),
            &|_| {},
        )
        .unwrap();
        assert_eq!(installer.calls(), ["prepare", "launch"]);
    }

    #[test]
    fn nothing_is_downloaded_while_a_recording_runs() {
        for status in [
            RecorderStatus::Starting,
            recording(),
            RecorderStatus::Stopping {
                path: PathBuf::from("rec.mkv"),
            },
        ] {
            let recorder = FakeRecorder::new(status);
            let installer = FakeInstaller::new(|| {});
            let error = install_update(
                &installer,
                &recorder,
                &FakeLive::off(),
                &some_package(),
                &|_| {},
            )
            .unwrap_err();
            assert!(matches!(error, InstallError::Recording), "{error}");
            assert_eq!(installer.calls(), Vec::<&str>::new());
        }
    }

    #[test]
    fn a_recording_started_during_the_download_keeps_the_installer_from_starting() {
        let recorder = FakeRecorder::new(ready());
        let installer = FakeInstaller::new(|| recorder.set(recording()));
        let error = install_update(
            &installer,
            &recorder,
            &FakeLive::off(),
            &some_package(),
            &|_| {},
        )
        .unwrap_err();
        assert!(matches!(error, InstallError::Recording), "{error}");
        assert_eq!(installer.calls(), ["prepare"]);
    }

    #[test]
    fn nothing_is_downloaded_or_started_while_a_stream_runs() {
        for status in [
            LiveStatus::Starting,
            LiveStatus::Live { destinations: 2 },
            LiveStatus::Stopping,
        ] {
            let recorder = FakeRecorder::new(ready());
            let live = FakeLive::off();
            live.set(status.clone());
            let installer = FakeInstaller::new(|| {});
            let error =
                install_update(&installer, &recorder, &live, &some_package(), &|_| {}).unwrap_err();
            assert!(matches!(error, InstallError::Live), "{error}");
            assert_eq!(installer.calls(), Vec::<&str>::new());

            // Gone live during the download.
            let live = FakeLive::off();
            let installer = FakeInstaller::new(|| live.set(status.clone()));
            let error =
                install_update(&installer, &recorder, &live, &some_package(), &|_| {}).unwrap_err();
            assert!(matches!(error, InstallError::Live), "{error}");
            assert_eq!(installer.calls(), ["prepare"]);
        }
    }

    #[test]
    fn a_failed_check_starts_nothing() {
        let recorder = FakeRecorder::new(ready());
        let mut installer = FakeInstaller::new(|| {});
        installer.fails = true;
        let error = install_update(
            &installer,
            &recorder,
            &FakeLive::off(),
            &some_package(),
            &|_| {},
        )
        .unwrap_err();
        assert!(matches!(error, InstallError::Failed(_)), "{error}");
        assert_eq!(installer.calls(), ["prepare"]);
    }

    #[test]
    fn only_a_recording_in_flight_holds_an_update_back() {
        assert!(recording_in_flight(&RecorderStatus::Starting));
        assert!(recording_in_flight(&recording()));
        assert!(!recording_in_flight(&ready()));
        assert!(!recording_in_flight(&RecorderStatus::Unavailable {
            reason: "none".to_owned(),
        }));
    }

    struct Feed(Result<Vec<PublishedRelease>, &'static str>);

    impl ReleaseFeed for Feed {
        fn published(&self) -> Result<Vec<PublishedRelease>, ApplicationError> {
            self.0
                .clone()
                .map_err(|reason| ApplicationError::Adapter(reason.to_owned()))
        }
    }

    fn v(text: &str) -> Version {
        text.parse().unwrap()
    }

    fn release(version: &str, files: &[&str]) -> PublishedRelease {
        PublishedRelease {
            version: v(version),
            page: format!("https://example.test/releases/v{version}"),
            assets: files
                .iter()
                .map(|name| ReleaseAsset {
                    name: (*name).to_owned(),
                    url: format!("https://example.test/download/v{version}/{name}"),
                })
                .collect(),
        }
    }

    fn check(
        current: &str,
        platform: UpdatePlatform,
        releases: Vec<PublishedRelease>,
    ) -> UpdateCheck {
        UpdateCheck::new(Arc::new(Feed(Ok(releases))), v(current), platform)
    }

    #[test]
    fn the_newest_release_comes_with_its_windows_installer_and_checksums() {
        let releases = vec![
            release(
                "0.1.0",
                &["OpenRecord-0.1.0-windows-x64-setup.exe", CHECKSUMS_FILE],
            ),
            release(
                "0.2.0",
                &[
                    "OpenRecord-0.2.0-windows-x64-setup.exe",
                    "OpenRecord-0.2.0-macos-arm64.dmg",
                    CHECKSUMS_FILE,
                ],
            ),
        ];
        let update = check("0.1.0", UpdatePlatform::WindowsX64, releases)
            .check()
            .unwrap()
            .expect("an update");
        assert_eq!(update.version, v("0.2.0"));
        assert_eq!(update.page, "https://example.test/releases/v0.2.0");
        let package = update.package.expect("a package");
        assert_eq!(
            package.installer.name,
            "OpenRecord-0.2.0-windows-x64-setup.exe"
        );
        assert_eq!(
            package.installer.url,
            "https://example.test/download/v0.2.0/OpenRecord-0.2.0-windows-x64-setup.exe"
        );
        assert_eq!(package.checksums.name, CHECKSUMS_FILE);
    }

    #[test]
    fn an_up_to_date_build_is_offered_nothing() {
        let releases = vec![release("0.2.0", &[]), release("0.1.0", &[])];
        assert_eq!(
            check("0.2.0", UpdatePlatform::WindowsX64, releases)
                .check()
                .unwrap(),
            None
        );
    }

    #[test]
    fn without_its_installer_or_checksums_a_release_is_offered_as_a_page() {
        for files in [
            &["OpenRecord-0.2.0-windows-x64-setup.exe"][..],
            &[CHECKSUMS_FILE][..],
        ] {
            let update = check(
                "0.1.0",
                UpdatePlatform::WindowsX64,
                vec![release("0.2.0", files)],
            )
            .check()
            .unwrap()
            .expect("an update");
            assert_eq!(update.package, None, "{files:?}");
        }
        let update = check(
            "0.1.0",
            UpdatePlatform::DownloadPage,
            vec![release(
                "0.2.0",
                &["OpenRecord-0.2.0-windows-x64-setup.exe", CHECKSUMS_FILE],
            )],
        )
        .check()
        .unwrap()
        .expect("an update");
        assert_eq!(update.package, None);
    }

    #[test]
    fn a_failed_listing_is_an_error() {
        let check = UpdateCheck::new(
            Arc::new(Feed(Err("offline"))),
            v("0.1.0"),
            UpdatePlatform::WindowsX64,
        );
        assert!(check.check().unwrap_err().to_string().contains("offline"));
    }

    #[test]
    fn development_builds_and_the_placeholder_version_never_check() {
        assert!(checks_for_updates(&v("0.1.0"), false));
        assert!(!checks_for_updates(&v("0.1.0"), true));
        assert!(!checks_for_updates(&v("0.0.0"), false));
    }
}
