//! The folder of the Instant Delay ring file (`TASK.md` 17.3e,
//! ADR-0242): the folder chosen in Settings, else the default the
//! composition root names (`delay` in Open Record's folder of the
//! per-user cache, never the recordings folder), with the free space on
//! its volume for the page's free-space line.
//!
//! The preference is read at every call, so a folder chosen in Settings
//! applies to the next activation; a delay already running keeps its
//! file. A folder the user picks is checked first (made if missing, a
//! file written and deleted in it) and nothing is saved when it fails.
//! Choosing the default by hand keeps no path, so the default follows a
//! cache folder that moves.
//!
//! The ring file a crash left is removed at the next start in both the
//! chosen and the default folder (the storage adapter's
//! `FsDelayRing::clear_stale_at_start` over `ring_folders`), so moving
//! the folder leaves nothing behind.
//!
//! Logs say which rule named the folder and what happened, never the
//! path: it holds the account name.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tracing::{info, warn};

use crate::ports::delay_folder::{
    DelayFolderError, DelayFolderSettings, DelayFolderSource, DelayFolderState,
};
use crate::ports::preferences::PreferencesStore;
use crate::ports::recordings_folder::FolderCheck;
use crate::ports::volume_space::{VolumeSpace, VolumeSpaceProbe};

/// The ring file's folder, over the preferences, a folder check and a
/// free-space probe.
pub struct DelayFolderService {
    preferences: Arc<dyn PreferencesStore>,
    default: Option<PathBuf>,
    check: Arc<dyn FolderCheck>,
    space: Arc<dyn VolumeSpaceProbe>,
}

impl std::fmt::Debug for DelayFolderService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The default folder names the account: never printed.
        f.debug_struct("DelayFolderService").finish_non_exhaustive()
    }
}

impl DelayFolderService {
    /// The folder over `preferences`, with `default` when none is chosen
    /// (`None` when the system names no cache folder), `check` for a
    /// folder the user picks and `space` for the free-space line.
    #[must_use]
    pub fn new(
        preferences: Arc<dyn PreferencesStore>,
        default: Option<PathBuf>,
        check: Arc<dyn FolderCheck>,
        space: Arc<dyn VolumeSpaceProbe>,
    ) -> Self {
        Self {
            preferences,
            default,
            check,
            space,
        }
    }

    /// Where the next ring file goes: the chosen folder, else the
    /// default.
    ///
    /// # Errors
    ///
    /// When the saved choice cannot be read.
    pub fn folder(&self) -> Result<Option<PathBuf>, DelayFolderError> {
        Ok(self.chosen()?.or_else(|| self.default.clone()))
    }

    fn chosen(&self) -> Result<Option<PathBuf>, DelayFolderError> {
        self.preferences.delay_folder().map_err(|error| {
            warn!("the delay folder setting could not be read");
            DelayFolderError::NotSaved(error.to_string())
        })
    }

    /// Free space on `folder`'s volume, read on the nearest folder that
    /// exists: the default folder is made only when the delay starts.
    fn space_of(&self, folder: &Path) -> Option<VolumeSpace> {
        folder
            .ancestors()
            .find_map(|folder| self.space.space(folder).ok())
    }

    fn state_with(&self, chosen: Option<PathBuf>) -> DelayFolderState {
        let source = if chosen.is_some() {
            DelayFolderSource::Chosen
        } else {
            DelayFolderSource::Default
        };
        let folder = chosen.or_else(|| self.default.clone());
        let space = folder.as_deref().and_then(|folder| self.space_of(folder));
        DelayFolderState {
            folder,
            source,
            space,
        }
    }

    fn save(&self, folder: Option<&Path>) -> Result<DelayFolderState, DelayFolderError> {
        self.preferences
            .save_delay_folder(folder)
            .map_err(|error| {
                // The error names the preferences file: shown, not logged.
                warn!("the delay folder could not be saved");
                DelayFolderError::NotSaved(error.to_string())
            })?;
        Ok(self.state_with(folder.map(Path::to_path_buf)))
    }
}

impl DelayFolderSettings for DelayFolderService {
    fn state(&self) -> Result<DelayFolderState, DelayFolderError> {
        let chosen = self.chosen()?;
        Ok(self.state_with(chosen))
    }

    fn choose(&self, folder: &Path) -> Result<DelayFolderState, DelayFolderError> {
        if self.default.as_deref() == Some(folder) {
            info!("the default delay folder was chosen");
            return self.save(None);
        }
        if let Err(problem) = self.check.prepare(folder) {
            warn!(?problem, "the chosen delay folder was refused");
            return Err(DelayFolderError::Problem(problem));
        }
        let state = self.save(Some(folder))?;
        info!("a custom delay folder was chosen");
        Ok(state)
    }

    fn reset(&self) -> Result<DelayFolderState, DelayFolderError> {
        let state = self.save(None)?;
        info!("the delay folder is the default folder again");
        Ok(state)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::in_memory::InMemoryPreferencesStore;
    use crate::ports::recordings_folder::FolderProblem;
    use crate::ports::volume_space::VolumeSpaceError;
    use crate::stand_ins::InMemoryVolumeSpace;

    /// An absolute path on this system.
    fn absolute(name: &str) -> PathBuf {
        let root = if cfg!(windows) { r"Z:\" } else { "/mnt" };
        Path::new(root).join(name)
    }

    /// A check that refuses one folder and remembers every folder asked.
    #[derive(Default)]
    struct Check {
        refused: Option<(PathBuf, FolderProblem)>,
        asked: Mutex<Vec<PathBuf>>,
    }

    impl FolderCheck for Check {
        fn prepare(&self, folder: &Path) -> Result<(), FolderProblem> {
            self.asked.lock().unwrap().push(folder.to_path_buf());
            match &self.refused {
                Some((refused, problem)) if refused == folder => Err(*problem),
                _ => Ok(()),
            }
        }
    }

    const SPACE: VolumeSpace = VolumeSpace {
        available: 300_000_000_000,
        total: 2_000_000_000_000,
    };

    struct Setup {
        service: DelayFolderService,
        preferences: Arc<InMemoryPreferencesStore>,
        check: Arc<Check>,
        space: Arc<InMemoryVolumeSpace>,
    }

    fn setup(check: Check) -> Setup {
        let preferences = Arc::new(InMemoryPreferencesStore::default());
        let check = Arc::new(check);
        let space = Arc::new(InMemoryVolumeSpace::new(Ok(SPACE)));
        let service = DelayFolderService::new(
            Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
            Some(absolute("cache").join("delay")),
            Arc::clone(&check) as Arc<dyn FolderCheck>,
            Arc::clone(&space) as Arc<dyn VolumeSpaceProbe>,
        );
        Setup {
            service,
            preferences,
            check,
            space,
        }
    }

    #[test]
    fn the_default_folder_with_its_free_space_until_one_is_chosen() {
        let setup = setup(Check::default());
        let state = setup.service.state().unwrap();
        assert_eq!(state.source, DelayFolderSource::Default);
        assert_eq!(state.folder, Some(absolute("cache").join("delay")));
        assert_eq!(state.space, Some(SPACE));
        assert_eq!(setup.service.folder().unwrap(), state.folder);
        // Reading checks nothing and makes nothing.
        assert!(setup.check.asked.lock().unwrap().is_empty());

        let chosen = absolute("Delay");
        let state = setup.service.choose(&chosen).unwrap();
        assert_eq!(state.source, DelayFolderSource::Chosen);
        assert_eq!(state.folder, Some(chosen.clone()));
        assert_eq!(
            *setup.check.asked.lock().unwrap(),
            std::slice::from_ref(&chosen)
        );
        assert_eq!(
            setup.preferences.delay_folder().unwrap(),
            Some(chosen.clone())
        );
        assert_eq!(setup.service.folder().unwrap(), Some(chosen));

        let state = setup.service.reset().unwrap();
        assert_eq!(state.source, DelayFolderSource::Default);
        assert_eq!(setup.preferences.delay_folder().unwrap(), None);
    }

    #[test]
    fn a_folder_that_fails_its_check_is_not_saved() {
        let refused = absolute("ReadOnly");
        let setup = setup(Check {
            refused: Some((refused.clone(), FolderProblem::ReadOnly)),
            ..Check::default()
        });
        assert_eq!(
            setup.service.choose(&refused),
            Err(DelayFolderError::Problem(FolderProblem::ReadOnly))
        );
        assert_eq!(setup.preferences.delay_folder().unwrap(), None);
        assert_eq!(
            setup.service.state().unwrap().source,
            DelayFolderSource::Default
        );
    }

    #[test]
    fn the_default_chosen_by_hand_stays_the_default() {
        let setup = setup(Check::default());
        let default = absolute("cache").join("delay");
        let state = setup.service.choose(&default).unwrap();
        assert_eq!(state.source, DelayFolderSource::Default);
        assert_eq!(setup.preferences.delay_folder().unwrap(), None);
        assert!(setup.check.asked.lock().unwrap().is_empty());
    }

    #[test]
    fn free_space_of_a_folder_not_made_yet_is_read_above_it() {
        let setup = setup(Check::default());
        setup.space.set(Err(VolumeSpaceError::Unavailable));
        assert_eq!(setup.service.state().unwrap().space, None);
        let asked = setup.space.asked();
        let default = absolute("cache").join("delay");
        // The folder, then each folder above it, up to the root.
        assert_eq!(asked.first(), Some(&default));
        assert_eq!(asked.len(), default.ancestors().count());
        setup.space.set(Ok(SPACE));
        assert_eq!(setup.service.state().unwrap().space, Some(SPACE));
    }

    #[test]
    fn no_cache_folder_and_no_choice_names_no_folder() {
        let preferences = Arc::new(InMemoryPreferencesStore::default());
        let service = DelayFolderService::new(
            preferences,
            None,
            Arc::new(Check::default()),
            Arc::new(InMemoryVolumeSpace::new(Ok(SPACE))),
        );
        let state = service.state().unwrap();
        assert_eq!((state.folder, state.space), (None, None));
        assert!(!format!("{service:?}").contains("cache"));
    }
}
