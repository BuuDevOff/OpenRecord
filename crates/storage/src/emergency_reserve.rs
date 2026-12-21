//! Emergency reserve files (ADR-0063, `TASK.md` 8.4 and 8.5).
//!
//! [`FsEmergencyReserve`] holds space with a file in the output folder,
//! `.openrecord-reserve-<pid>-<n>.tmp`: a leading dot and a `.tmp` end, so
//! no recovery scan and no library takes it for a recording. The file is
//! created with `create_new`, so an existing file is never opened, locked
//! for the whole time it is held, then given its size with `fs4`'s
//! `allocate` (`SetFileInformationByHandle` with `FileAllocationInfo` on
//! Windows, `fallocate` on Linux, `F_PREALLOCATE` on macOS), which really
//! takes the blocks instead of leaving a sparse file. Where the file
//! system cannot preallocate, zeros are written instead.
//!
//! A reserve a crash left keeps its name and loses its lock when its
//! process ends. [`FsEmergencyReserve::clear_stale`] removes such files:
//! only names of exactly this form, only regular files, and only those it
//! can lock itself, so a reserve another running process holds stays.
//! Nothing else in the folder is opened, and no recording is ever
//! truncated or removed.
//!
//! Logs carry the kind of error only, never the folder or a file name.

use std::fmt;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use fs4::FileExt as _;
use openrecord_application::ports::emergency_reserve::{
    EmergencyReserve, ReserveError, SpaceReserve,
};
use tracing::warn;

use crate::volume_space::root_exists;

/// Start of a reserve file's name.
const RESERVE_PREFIX: &str = ".openrecord-reserve-";
/// End of a reserve file's name.
const RESERVE_SUFFIX: &str = ".tmp";
/// Names tried before giving up when each one is taken.
const RESERVE_ATTEMPTS: u32 = 8;
/// Zeros written at a time where preallocation is not supported.
const ZEROS: usize = 1024 * 1024;

/// Numbers the reserves of this process.
static RESERVES: AtomicU64 = AtomicU64::new(0);

/// Holds reserves as files in the output folder.
#[derive(Debug, Default, Clone, Copy)]
pub struct FsEmergencyReserve;

impl EmergencyReserve for FsEmergencyReserve {
    fn reserve(&self, folder: &Path, bytes: u64) -> Result<Box<dyn SpaceReserve>, ReserveError> {
        for _ in 0..RESERVE_ATTEMPTS {
            let path = folder.join(reserve_name());
            let file = match OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => file,
                // Never touched: another name is tried.
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    warn!(kind = ?error.kind(), "the emergency reserve could not be created");
                    return Err(reserve_error(folder, &error));
                }
            };
            return match fill(&file, bytes) {
                Ok(()) => Ok(Box::new(FsSpaceReserve {
                    file: Some(file),
                    path,
                    bytes,
                })),
                Err(error) => {
                    warn!(kind = ?error.kind(), "the emergency reserve could not be allocated");
                    drop(file);
                    if let Err(removal) = fs::remove_file(&path) {
                        warn!(kind = ?removal.kind(), "a partial emergency reserve could not be removed");
                    }
                    Err(reserve_error(folder, &error))
                }
            };
        }
        warn!("every emergency reserve name was taken");
        Err(ReserveError::NotWritable)
    }

    fn clear_stale(&self, folder: &Path) -> Result<u32, ReserveError> {
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            // A folder that is not there yet holds no reserve.
            Err(error) if error.kind() == io::ErrorKind::NotFound && root_exists(folder) => {
                return Ok(0);
            }
            Err(error) => {
                warn!(kind = ?error.kind(), "the folder could not be read for stale reserves");
                return Err(reserve_error(folder, &error));
            }
        };
        let mut removed = 0;
        for entry in entries.flatten() {
            let name = entry.file_name();
            if !name.to_str().is_some_and(is_reserve_name) {
                continue;
            }
            // Links and folders are never followed or removed.
            if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
                continue;
            }
            match remove_if_unheld(&entry.path()) {
                Ok(true) => removed += 1,
                Ok(false) => {}
                Err(error) => {
                    warn!(kind = ?error.kind(), "a stale emergency reserve could not be removed");
                }
            }
        }
        Ok(removed)
    }
}

/// A reserve file, locked while held.
struct FsSpaceReserve {
    /// `None` once released.
    file: Option<File>,
    path: PathBuf,
    bytes: u64,
}

impl fmt::Debug for FsSpaceReserve {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The path holds the account name: never printed.
        f.debug_struct("FsSpaceReserve")
            .field("bytes", &self.bytes)
            .field("held", &self.file.is_some())
            .finish_non_exhaustive()
    }
}

impl FsSpaceReserve {
    fn remove(&mut self) -> Result<(), ReserveError> {
        let Some(file) = self.file.take() else {
            return Ok(());
        };
        // Closed first: the lock goes with the handle, and Windows removes
        // a closed file at once.
        drop(file);
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            // Already gone: its room is free all the same.
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => {
                warn!(kind = ?error.kind(), "the emergency reserve could not be removed");
                Err(ReserveError::NotWritable)
            }
        }
    }
}

impl SpaceReserve for FsSpaceReserve {
    fn bytes(&self) -> u64 {
        self.bytes
    }

    fn release(mut self: Box<Self>) -> Result<(), ReserveError> {
        self.remove()
    }
}

impl Drop for FsSpaceReserve {
    fn drop(&mut self) {
        let _ = self.remove();
    }
}

/// Lock `file` and give it `bytes` of allocated space.
fn fill(file: &File, bytes: u64) -> io::Result<()> {
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Err(io::ErrorKind::WouldBlock.into()),
        Err(TryLockError::Error(error)) => return Err(error),
    }
    match file.allocate(bytes) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::StorageFull => Err(error),
        // The file system cannot preallocate: zeros take the blocks.
        Err(_) => write_zeros(file, bytes),
    }
}

fn write_zeros(mut file: &File, bytes: u64) -> io::Result<()> {
    file.set_len(0)?;
    let zeros = vec![0_u8; ZEROS];
    let mut left = bytes;
    while left > 0 {
        let chunk = usize::try_from(left).map_or(ZEROS, |left| left.min(ZEROS));
        file.write_all(&zeros[..chunk])?;
        left -= chunk as u64;
    }
    file.sync_data()
}

/// Remove the reserve file at `path` if no process holds it. Opens it
/// without truncating or creating anything.
fn remove_if_unheld(path: &Path) -> io::Result<bool> {
    let file = OpenOptions::new().read(true).write(true).open(path)?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(false),
        Err(TryLockError::Error(error)) => return Err(error),
    }
    drop(file);
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        // Its owner or another sweep removed it in between.
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// A name no other reserve of any process uses: the process, the time
/// and a counter.
fn reserve_name() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let count = RESERVES.fetch_add(1, Ordering::Relaxed);
    format!(
        "{RESERVE_PREFIX}{}-{nanos}{count:04}{RESERVE_SUFFIX}",
        std::process::id()
    )
}

/// Whether `name` is `.openrecord-reserve-<digits>-<digits>.tmp`.
fn is_reserve_name(name: &str) -> bool {
    let Some(middle) = name
        .strip_prefix(RESERVE_PREFIX)
        .and_then(|rest| rest.strip_suffix(RESERVE_SUFFIX))
    else {
        return false;
    };
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    middle
        .split_once('-')
        .is_some_and(|(pid, number)| digits(pid) && digits(number))
}

/// What `error`, met while writing in `folder`, means for the reserve.
fn reserve_error(folder: &Path, error: &io::Error) -> ReserveError {
    if !root_exists(folder) {
        return ReserveError::Unavailable;
    }
    match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded | io::ErrorKind::FileTooLarge => {
            ReserveError::Full
        }
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => ReserveError::Unavailable,
        _ => ReserveError::NotWritable,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_application::ports::volume_space::VolumeSpace;
    use openrecord_application::services::disk_space_guard::{SpaceAction, StartDecision};
    use openrecord_application::services::disk_space_monitor::{
        DiskSpaceMonitor, DiskSpaceSettings, ReserveState,
    };
    use openrecord_application::stand_ins::InMemoryVolumeSpace;

    use super::*;
    use crate::test_support::TempDir;

    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * KIB;
    const GIB: u64 = 1024 * MIB;

    /// Names of the reserve files in `folder`, sorted.
    fn reserves_in(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.starts_with(RESERVE_PREFIX))
            .collect();
        names.sort();
        names
    }

    /// A recording and its journal, to check that nothing touches them.
    fn media(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let files = [
            (folder.join("take.mp4"), b"ftyp-and-fragments".to_vec()),
            (folder.join("take.mp4.journal"), b"journal-records".to_vec()),
        ];
        for (path, bytes) in &files {
            fs::write(path, bytes).unwrap();
        }
        files.to_vec()
    }

    fn assert_untouched(files: &[(PathBuf, Vec<u8>)]) {
        for (path, bytes) in files {
            assert_eq!(&fs::read(path).unwrap(), bytes);
        }
    }

    #[test]
    fn reserve_names_are_recognised_exactly() {
        let name = reserve_name();
        assert!(is_reserve_name(&name), "{name}");
        assert!(is_reserve_name(".openrecord-reserve-12-345.tmp"));
        for other in [
            ".openrecord-reserve-.tmp",
            ".openrecord-reserve-12.tmp",
            ".openrecord-reserve-12-.tmp",
            ".openrecord-reserve-a-1.tmp",
            ".openrecord-reserve-1-2.mp4",
            ".openrecord-reserve-1-2-3.tmp",
            "openrecord-reserve-1-2.tmp",
            ".openrecord-write-check-1-2-3.tmp",
            "take.mp4",
        ] {
            assert!(!is_reserve_name(other), "{other}");
        }
    }

    #[test]
    fn a_reserve_is_an_allocated_file_until_released() {
        let dir = TempDir::new("reserve-held");
        let held = FsEmergencyReserve.reserve(dir.path(), 64 * KIB).unwrap();
        assert_eq!(held.bytes(), 64 * KIB);
        let names = reserves_in(dir.path());
        assert_eq!(names.len(), 1);
        assert!(is_reserve_name(&names[0]), "{names:?}");
        let path = dir.path().join(&names[0]);
        let file = File::open(&path).unwrap();
        assert_eq!(file.metadata().unwrap().len(), 64 * KIB);
        assert!(file.allocated_size().unwrap() >= 64 * KIB);
        drop(file);

        held.release().unwrap();
        assert_eq!(reserves_in(dir.path()), Vec::<String>::new());
    }

    #[test]
    fn debug_never_prints_the_folder() {
        let dir = TempDir::new("reserve-debug-private-name");
        let held = FsEmergencyReserve.reserve(dir.path(), KIB).unwrap();
        let printed = format!("{held:?}");
        assert!(!printed.contains("private-name"), "{printed}");
        assert!(!printed.contains(RESERVE_PREFIX), "{printed}");
        assert!(printed.contains("1024"), "{printed}");
    }

    #[test]
    fn zeros_fill_a_reserve_where_preallocation_is_not_supported() {
        let dir = TempDir::new("reserve-zeros");
        let path = dir.path().join("zeros.tmp");
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        // Longer than a chunk and not a multiple of one, over a file that
        // was longer before.
        file.set_len(5 * MIB).unwrap();
        let bytes = 2 * MIB + 3;
        write_zeros(&file, bytes).unwrap();
        drop(file);
        let written = fs::read(&path).unwrap();
        assert_eq!(written.len() as u64, bytes);
        assert!(written.iter().all(|&byte| byte == 0));
    }

    #[test]
    fn dropping_a_reserve_removes_it() {
        let dir = TempDir::new("reserve-dropped");
        let held = FsEmergencyReserve.reserve(dir.path(), 4 * KIB).unwrap();
        assert_eq!(reserves_in(dir.path()).len(), 1);
        drop(held);
        assert_eq!(reserves_in(dir.path()), Vec::<String>::new());
    }

    #[test]
    fn a_reserve_removed_by_someone_else_releases_cleanly() {
        let dir = TempDir::new("reserve-gone");
        let held = FsEmergencyReserve.reserve(dir.path(), 4 * KIB).unwrap();
        let name = reserves_in(dir.path()).remove(0);
        // Unix removes an open file; Windows refuses while it is locked
        // by the holder. Either way the release succeeds.
        let _ = fs::remove_file(dir.path().join(name));
        assert_eq!(held.release(), Ok(()));
        assert_eq!(reserves_in(dir.path()), Vec::<String>::new());
    }

    #[test]
    fn a_missing_folder_gets_no_reserve() {
        let dir = TempDir::new("reserve-missing");
        let missing = dir.path().join("not-there");
        assert_eq!(
            FsEmergencyReserve.reserve(&missing, KIB).err(),
            Some(ReserveError::Unavailable)
        );
        assert_eq!(FsEmergencyReserve.clear_stale(&missing), Ok(0));
        assert!(!missing.exists());
    }

    #[test]
    fn stale_reserves_go_and_everything_else_stays() {
        let dir = TempDir::new("reserve-stale");
        let files = media(dir.path());
        // Left by a crashed process: right name, no lock.
        for name in [
            ".openrecord-reserve-4242-1.tmp",
            ".openrecord-reserve-4243-2.tmp",
        ] {
            fs::write(dir.path().join(name), vec![0_u8; 1024]).unwrap();
        }
        // Not reserves, or not files: kept.
        let lookalikes = [
            ".openrecord-reserve-notes.tmp",
            ".openrecord-reserve-1-2.mp4",
            ".openrecord-write-check-1-2-3.tmp",
        ];
        for name in lookalikes {
            fs::write(dir.path().join(name), b"keep").unwrap();
        }
        fs::create_dir(dir.path().join(".openrecord-reserve-7-7.tmp")).unwrap();
        // Held by a live reserve: kept.
        let live = FsEmergencyReserve.reserve(dir.path(), 4 * KIB).unwrap();
        let ours = format!("{RESERVE_PREFIX}{}-", std::process::id());
        let live_name = reserves_in(dir.path())
            .into_iter()
            .find(|name| name.starts_with(&ours) && name.ends_with(RESERVE_SUFFIX))
            .unwrap();

        assert_eq!(FsEmergencyReserve.clear_stale(dir.path()), Ok(2));
        let mut left = vec![
            live_name.clone(),
            ".openrecord-reserve-7-7.tmp".to_owned(),
            ".openrecord-reserve-notes.tmp".to_owned(),
            ".openrecord-reserve-1-2.mp4".to_owned(),
        ];
        left.sort();
        assert_eq!(reserves_in(dir.path()), left);
        for name in lookalikes {
            assert_eq!(fs::read(dir.path().join(name)).unwrap(), b"keep");
        }
        assert!(dir.path().join(".openrecord-reserve-7-7.tmp").is_dir());
        assert_untouched(&files);
        // The live one still has its size.
        assert_eq!(
            fs::metadata(dir.path().join(&live_name)).unwrap().len(),
            4 * KIB
        );

        // Once released, a second sweep finds nothing more.
        live.release().unwrap();
        assert_eq!(FsEmergencyReserve.clear_stale(dir.path()), Ok(0));
        assert_untouched(&files);
    }

    fn free(available: u64) -> VolumeSpace {
        VolumeSpace {
            available,
            total: 1024 * GIB,
        }
    }

    #[test]
    fn the_monitor_gives_the_reserve_file_back_before_asking_for_the_stop() {
        let dir = TempDir::new("reserve-monitor");
        let files = media(dir.path());
        fs::write(dir.path().join(".openrecord-reserve-9-9.tmp"), b"stale").unwrap();
        // Free space comes from the test, the reserve file from the disk.
        let probe = Arc::new(InMemoryVolumeSpace::new(Ok(free(100 * GIB))));
        let settings = DiskSpaceSettings {
            reserve_bytes: 256 * KIB,
            ..DiskSpaceSettings::DEFAULT
        };
        let mut monitor =
            DiskSpaceMonitor::new(probe.clone(), Arc::new(FsEmergencyReserve), settings).unwrap();

        assert_eq!(monitor.start(dir.path(), 8 * MIB), Ok(StartDecision::Start));
        let names = reserves_in(dir.path());
        assert_eq!(names.len(), 1, "{names:?}");
        assert_ne!(names[0], ".openrecord-reserve-9-9.tmp");
        assert_eq!(
            fs::metadata(dir.path().join(&names[0])).unwrap().len(),
            256 * KIB
        );
        assert_eq!(
            monitor.status().reserve,
            ReserveState::Held { bytes: 256 * KIB }
        );

        probe.set(Ok(free(3 * GIB)));
        assert_eq!(monitor.poll(0), Ok(SpaceAction::Warn));
        assert_eq!(reserves_in(dir.path()).len(), 1);

        probe.set(Ok(free(GIB / 2)));
        assert_eq!(monitor.poll(0), Ok(SpaceAction::StopWithReserve));
        assert_eq!(reserves_in(dir.path()), Vec::<String>::new());
        assert_eq!(monitor.status().reserve, ReserveState::Released);
        assert_untouched(&files);

        monitor.stop();
        assert_eq!(reserves_in(dir.path()), Vec::<String>::new());
        assert_untouched(&files);
    }

    #[test]
    fn a_monitor_dropped_mid_session_leaves_no_reserve() {
        let dir = TempDir::new("reserve-monitor-drop");
        let probe = Arc::new(InMemoryVolumeSpace::new(Ok(free(100 * GIB))));
        let settings = DiskSpaceSettings {
            reserve_bytes: 16 * KIB,
            ..DiskSpaceSettings::DEFAULT
        };
        let mut monitor =
            DiskSpaceMonitor::new(probe, Arc::new(FsEmergencyReserve), settings).unwrap();
        assert_eq!(monitor.start(dir.path(), 0), Ok(StartDecision::Start));
        assert_eq!(reserves_in(dir.path()).len(), 1);
        drop(monitor);
        assert_eq!(reserves_in(dir.path()), Vec::<String>::new());
    }

    /// A recorder that records nothing, for the watch around it: ready
    /// when idle, starting (forever) once started.
    #[derive(Debug, Default)]
    struct Idle {
        running: std::sync::Mutex<bool>,
    }

    impl openrecord_application::ports::recorder::Recorder for Idle {
        fn status(&self) -> openrecord_application::ports::recorder::RecorderStatus {
            use openrecord_application::ports::recorder::RecorderStatus;
            if *self.running.lock().unwrap() {
                RecorderStatus::Starting
            } else {
                RecorderStatus::Ready {
                    setup: "nothing".into(),
                    last: None,
                    problem: None,
                }
            }
        }

        fn start(&self) -> Result<PathBuf, openrecord_application::ports::recorder::RecorderError> {
            *self.running.lock().unwrap() = true;
            Ok(PathBuf::from("take.mp4"))
        }

        fn stop(
            &self,
        ) -> Result<
            openrecord_application::ports::recorder::RecordedFile,
            openrecord_application::ports::recorder::RecorderError,
        > {
            *self.running.lock().unwrap() = false;
            Ok(openrecord_application::ports::recorder::RecordedFile {
                path: PathBuf::from("take.mp4"),
                recorded: std::time::Duration::from_secs(1),
                bytes: 0,
                frames: 0,
                dropped: 0,
                complete: true,
            })
        }
    }

    /// The recordings folder `0`.
    struct Folder(PathBuf);

    impl openrecord_application::ports::recorder::RecordingFolder for Folder {
        fn directory(&self) -> Result<PathBuf, String> {
            Ok(self.0.clone())
        }

        fn local_time(&self) -> openrecord_application::ports::recorder::LocalTime {
            openrecord_application::ports::recorder::LocalTime {
                year: 2026,
                month: 12,
                day: 21,
                hour: 12,
                minute: 0,
                second: 0,
            }
        }
    }

    /// The thresholds `low_floor` and `critical_floor`, whatever the rate.
    fn floors(low_floor: u64, critical_floor: u64) -> DiskSpaceSettings {
        DiskSpaceSettings {
            thresholds: openrecord_application::ports::volume_space::SpaceThresholds {
                low_floor,
                low_seconds: 1,
                critical_floor,
                critical_seconds: 0,
            },
            reserve_bytes: MIB,
        }
    }

    #[test]
    fn the_record_control_reads_the_real_disk_and_holds_a_real_reserve() {
        use openrecord_application::ports::recorder::{Recorder, RecorderError, RecorderStatus};
        use openrecord_application::services::recorder_space::{SpaceWatchedRecorder, DISK_FULL};

        let dir = TempDir::new("record-space");
        let watched = |settings| {
            let monitor = DiskSpaceMonitor::new(
                Arc::new(crate::FsVolumeSpace),
                Arc::new(FsEmergencyReserve),
                settings,
            )
            .unwrap();
            SpaceWatchedRecorder::new(
                Arc::new(Idle::default()),
                Arc::new(Folder(dir.path().to_path_buf())),
                monitor,
            )
        };

        // Every real disk is below a critical level this high.
        let full = watched(floors(u64::MAX, u64::MAX - 1));
        assert_eq!(
            full.start(),
            Err(RecorderError::Folder(DISK_FULL.to_owned()))
        );
        assert_eq!(reserves_in(dir.path()), Vec::<String>::new());

        // And above a critical level of one byte: the start holds a real
        // 1 MiB reserve in the folder until the stop.
        let room = watched(floors(2, 1));
        room.start().expect("it starts");
        let held = reserves_in(dir.path());
        assert_eq!(held.len(), 1, "{held:?}");
        let size = fs::metadata(dir.path().join(&held[0])).unwrap().len();
        assert_eq!(size, MIB);
        assert!(matches!(room.status(), RecorderStatus::Starting));
        room.stop().expect("it stops");
        assert_eq!(reserves_in(dir.path()), Vec::<String>::new());
    }
}
