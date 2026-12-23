//! How long Open Record keeps the files it writes for itself, and the
//! crash logs the user can look at and delete (ADR-0344).
//!
//! Nothing is removed by age until the user turned it on, after the page
//! said what goes. From then on the files older than the days chosen are
//! removed when the choice is saved and as each run ends
//! ([`OwnFilesService::sweep`]), never as one starts.
//!
//! Logs carry kinds and counts, never a folder or a file name.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use tracing::{info, warn};

use crate::ports::own_files::{
    CrashLogsKept, FileTally, OwnFileKind, OwnFileStore, OwnFiles, OwnFilesError, OwnFilesSettings,
    OwnFilesState,
};
use crate::ports::preferences::{is_valid_keep_days, PreferencesStore};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Open Record's own files, over the preferences and a store per kind.
pub struct OwnFilesService {
    preferences: Arc<dyn PreferencesStore>,
    stores: Vec<Arc<dyn OwnFileStore>>,
    /// The crash logs' folder, `None` when this run writes none.
    crash_logs: Option<PathBuf>,
    now: fn() -> SystemTime,
}

impl std::fmt::Debug for OwnFilesService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The folder names the account: never printed.
        f.debug_struct("OwnFilesService")
            .field("kinds", &self.kinds())
            .finish_non_exhaustive()
    }
}

impl OwnFilesService {
    /// The files of `stores`, kept as long as `preferences` say, with the
    /// crash logs in `crash_logs`. Nothing is read yet.
    #[must_use]
    pub fn new(
        preferences: Arc<dyn PreferencesStore>,
        stores: Vec<Arc<dyn OwnFileStore>>,
        crash_logs: Option<PathBuf>,
    ) -> Self {
        Self {
            preferences,
            stores,
            crash_logs,
            now: SystemTime::now,
        }
    }

    /// The same, reading the time from `now`, for tests.
    #[must_use]
    pub fn with_clock(mut self, now: fn() -> SystemTime) -> Self {
        self.now = now;
        self
    }

    fn kinds(&self) -> Vec<OwnFileKind> {
        self.stores.iter().map(|store| store.kind()).collect()
    }

    /// Remove the files older than the days the user chose, if any. Does
    /// nothing, and reads no folder, while that is off or when the choice
    /// cannot be read.
    pub fn sweep(&self) -> Vec<OwnFiles> {
        match self.preferences.keep_days() {
            Ok(Some(days)) => self.remove(days),
            Ok(None) => Vec::new(),
            Err(_) => {
                warn!("how long own files are kept could not be read; none was removed");
                Vec::new()
            }
        }
    }

    fn remove(&self, days: u32) -> Vec<OwnFiles> {
        let now = (self.now)();
        self.stores
            .iter()
            .map(|store| {
                let kind = store.kind();
                let tally = store
                    .remove_older_than(DAY * days, now)
                    .unwrap_or_else(|error| {
                        warn!(?kind, io = ?error.kind(), "old files could not be read");
                        FileTally::default()
                    });
                if !tally.is_empty() {
                    info!(?kind, files = tally.files, days, "old files were removed");
                }
                OwnFiles { kind, tally }
            })
            .collect()
    }

    fn crash_log_store(&self) -> Option<&Arc<dyn OwnFileStore>> {
        self.stores
            .iter()
            .find(|store| store.kind() == OwnFileKind::CrashLogs)
    }
}

fn not_read(error: &std::io::Error) -> OwnFilesError {
    OwnFilesError::NotRead(error.kind())
}

impl OwnFilesSettings for OwnFilesService {
    fn state(&self) -> Result<OwnFilesState, OwnFilesError> {
        let keep_days = self
            .preferences
            .keep_days()
            .map_err(|error| OwnFilesError::NotSaved(error.to_string()))?;
        let crash_logs = match (&self.crash_logs, self.crash_log_store()) {
            (Some(folder), Some(store)) => Some(CrashLogsKept {
                folder: folder.clone(),
                tally: store
                    .older_than(Duration::ZERO, (self.now)())
                    .map_err(|error| not_read(&error))?,
            }),
            _ => None,
        };
        Ok(OwnFilesState {
            keep_days,
            crash_logs,
        })
    }

    fn would_remove(&self, days: u32) -> Result<Vec<OwnFiles>, OwnFilesError> {
        let now = (self.now)();
        self.stores
            .iter()
            .map(|store| {
                Ok(OwnFiles {
                    kind: store.kind(),
                    tally: store
                        .older_than(DAY * days, now)
                        .map_err(|error| not_read(&error))?,
                })
            })
            .collect()
    }

    fn keep(&self, days: Option<u32>) -> Result<Vec<OwnFiles>, OwnFilesError> {
        if days.is_some_and(|days| !is_valid_keep_days(days)) {
            return Err(OwnFilesError::NotSaved("out of bounds".to_owned()));
        }
        self.preferences.save_keep_days(days).map_err(|error| {
            // The error may name the preferences file: shown, not logged.
            warn!("how long own files are kept could not be saved");
            OwnFilesError::NotSaved(error.to_string())
        })?;
        info!(?days, "how long own files are kept was changed");
        Ok(days.map_or_else(Vec::new, |days| self.remove(days)))
    }

    fn delete_crash_logs(&self) -> Result<FileTally, OwnFilesError> {
        let store = self.crash_log_store().ok_or(OwnFilesError::Unavailable)?;
        let now = (self.now)();
        let removed = store
            .remove_older_than(Duration::ZERO, now)
            .map_err(|error| not_read(&error))?;
        info!(files = removed.files, "the crash logs were deleted");
        let left = store
            .older_than(Duration::ZERO, now)
            .map_err(|error| not_read(&error))?;
        if left.is_empty() {
            Ok(removed)
        } else {
            Err(OwnFilesError::NotDeleted(left.files))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::Mutex;

    use super::*;
    use crate::in_memory::InMemoryPreferencesStore;
    use crate::ports::preferences::MAX_KEEP_DAYS;

    /// Files of one kind by age in days, each of 10 bytes; `held` ones are
    /// never deleted.
    struct Files {
        kind: OwnFileKind,
        ages: Mutex<Vec<u32>>,
        held: bool,
        unreadable: bool,
        reads: Mutex<u32>,
    }

    impl Files {
        fn new(kind: OwnFileKind, ages: &[u32]) -> Self {
            Self {
                kind,
                ages: Mutex::new(ages.to_vec()),
                held: false,
                unreadable: false,
                reads: Mutex::new(0),
            }
        }

        fn left(&self) -> Vec<u32> {
            self.ages.lock().unwrap().clone()
        }
    }

    impl OwnFileStore for Files {
        fn kind(&self) -> OwnFileKind {
            self.kind
        }

        fn older_than(&self, age: Duration, _now: SystemTime) -> io::Result<FileTally> {
            *self.reads.lock().unwrap() += 1;
            if self.unreadable {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            let mut tally = FileTally::default();
            for days in self.ages.lock().unwrap().iter() {
                if DAY * *days >= age {
                    tally.add(10);
                }
            }
            Ok(tally)
        }

        fn remove_older_than(&self, age: Duration, now: SystemTime) -> io::Result<FileTally> {
            let tally = self.older_than(age, now)?;
            if self.held {
                return Ok(FileTally::default());
            }
            self.ages.lock().unwrap().retain(|days| DAY * *days < age);
            Ok(tally)
        }
    }

    fn tally(files: u32) -> FileTally {
        FileTally {
            files,
            bytes: u64::from(files) * 10,
        }
    }

    fn service(
        crash: &Arc<Files>,
        installers: &Arc<Files>,
    ) -> (OwnFilesService, Arc<InMemoryPreferencesStore>) {
        let preferences = Arc::new(InMemoryPreferencesStore::default());
        let service = OwnFilesService::new(
            Arc::clone(&preferences) as _,
            vec![Arc::clone(crash) as _, Arc::clone(installers) as _],
            Some(PathBuf::from("crash-logs")),
        );
        (service, preferences)
    }

    #[test]
    fn nothing_is_read_or_removed_until_the_user_turns_it_on() {
        let crash = Arc::new(Files::new(OwnFileKind::CrashLogs, &[1, 400]));
        let installers = Arc::new(Files::new(OwnFileKind::UpdateInstallers, &[400]));
        let (service, _) = service(&crash, &installers);
        assert_eq!(service.sweep(), Vec::new());
        assert_eq!(*crash.reads.lock().unwrap(), 0);

        // Asking what would go removes nothing.
        let would = service.would_remove(30).unwrap();
        assert_eq!(
            would,
            [
                OwnFiles {
                    kind: OwnFileKind::CrashLogs,
                    tally: tally(1)
                },
                OwnFiles {
                    kind: OwnFileKind::UpdateInstallers,
                    tally: tally(1)
                },
            ]
        );
        assert_eq!((crash.left(), installers.left()), (vec![1, 400], vec![400]));
    }

    #[test]
    fn turning_it_on_removes_the_old_files_now_and_at_the_end_of_each_run() {
        let crash = Arc::new(Files::new(OwnFileKind::CrashLogs, &[1, 30, 400]));
        let installers = Arc::new(Files::new(OwnFileKind::UpdateInstallers, &[29]));
        let (service, preferences) = service(&crash, &installers);
        let removed = service.keep(Some(30)).unwrap();
        assert_eq!(removed[0].tally, tally(2));
        assert!(removed[1].tally.is_empty());
        assert_eq!((crash.left(), installers.left()), (vec![1], vec![29]));
        assert_eq!(preferences.keep_days().unwrap(), Some(30));

        installers.ages.lock().unwrap().push(31);
        assert_eq!(service.sweep()[1].tally, tally(1));
        assert_eq!(installers.left(), [29]);

        // Off again, old files stay.
        assert_eq!(service.keep(None).unwrap(), Vec::new());
        crash.ages.lock().unwrap().push(365);
        assert_eq!(service.sweep(), Vec::new());
        assert_eq!(crash.left(), [1, 365]);
    }

    #[test]
    fn days_out_of_bounds_are_refused_and_remove_nothing() {
        let crash = Arc::new(Files::new(OwnFileKind::CrashLogs, &[400]));
        let installers = Arc::new(Files::new(OwnFileKind::UpdateInstallers, &[]));
        let (service, preferences) = service(&crash, &installers);
        for days in [0, MAX_KEEP_DAYS + 1] {
            assert!(matches!(
                service.keep(Some(days)),
                Err(OwnFilesError::NotSaved(_))
            ));
        }
        assert_eq!(crash.left(), [400]);
        assert_eq!(preferences.keep_days().unwrap(), None);
    }

    #[test]
    fn a_folder_that_cannot_be_read_does_not_keep_the_other_from_being_swept() {
        let crash = Arc::new(Files {
            unreadable: true,
            ..Files::new(OwnFileKind::CrashLogs, &[400])
        });
        let installers = Arc::new(Files::new(OwnFileKind::UpdateInstallers, &[400]));
        let (service, _) = service(&crash, &installers);
        assert_eq!(service.keep(Some(30)).unwrap()[1].tally, tally(1));
        assert_eq!(
            service.state(),
            Err(OwnFilesError::NotRead(io::ErrorKind::PermissionDenied))
        );
    }

    #[test]
    fn the_crash_logs_are_shown_and_deleted_whatever_their_age() {
        let crash = Arc::new(Files::new(OwnFileKind::CrashLogs, &[0, 5]));
        let installers = Arc::new(Files::new(OwnFileKind::UpdateInstallers, &[0]));
        let (service, _) = service(&crash, &installers);
        let state = service.state().unwrap();
        assert_eq!(state.crash_logs.unwrap().tally, tally(2));
        assert_eq!(service.delete_crash_logs().unwrap(), tally(2));
        assert!(service
            .state()
            .unwrap()
            .crash_logs
            .unwrap()
            .tally
            .is_empty());
        assert_eq!(installers.left(), [0], "only the crash logs go");
    }

    #[test]
    fn a_crash_log_that_stays_is_said() {
        let crash = Arc::new(Files {
            held: true,
            ..Files::new(OwnFileKind::CrashLogs, &[0])
        });
        let installers = Arc::new(Files::new(OwnFileKind::UpdateInstallers, &[]));
        let (service, _) = service(&crash, &installers);
        assert_eq!(
            service.delete_crash_logs(),
            Err(OwnFilesError::NotDeleted(1))
        );
    }
}
