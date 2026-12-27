//! The folder of repaired copies chosen in Settings > Recovery
//! (ADR-0344), over the preferences. A repair reads it as it starts, so a
//! change applies to the next one; when the folder cannot take the copy
//! then, it goes next to its recording
//! ([`crate::services::startup_recovery`]).
//!
//! Logs say what happened, never the path: it holds the account name.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tracing::{info, warn};

use crate::ports::copies_folder::{CopiesFolderError, CopiesFolderSettings, CopiesFolderState};
use crate::ports::preferences::PreferencesStore;
use crate::ports::recordings_folder::FolderCheck;
use crate::ports::volume_space::VolumeSpaceProbe;

/// The folder of repaired copies, over the preferences, a folder check
/// and a free-space probe.
pub struct CopiesFolderService {
    preferences: Arc<dyn PreferencesStore>,
    check: Arc<dyn FolderCheck>,
    space: Arc<dyn VolumeSpaceProbe>,
}

impl std::fmt::Debug for CopiesFolderService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CopiesFolderService")
            .finish_non_exhaustive()
    }
}

impl CopiesFolderService {
    /// The folder kept in `preferences`, with `check` for a folder the
    /// user picks and `space` for the free-space line.
    #[must_use]
    pub fn new(
        preferences: Arc<dyn PreferencesStore>,
        check: Arc<dyn FolderCheck>,
        space: Arc<dyn VolumeSpaceProbe>,
    ) -> Self {
        Self {
            preferences,
            check,
            space,
        }
    }

    fn state_with(&self, folder: Option<PathBuf>) -> CopiesFolderState {
        let space = folder
            .as_deref()
            .and_then(|folder| self.space.space(folder).ok());
        CopiesFolderState { folder, space }
    }

    fn save(&self, folder: Option<&Path>) -> Result<CopiesFolderState, CopiesFolderError> {
        self.preferences
            .save_repaired_copies_folder(folder)
            .map_err(|error| {
                // The error names the preferences file: shown, not logged.
                warn!("the folder of repaired copies could not be saved");
                CopiesFolderError::NotSaved(error.to_string())
            })?;
        Ok(self.state_with(folder.map(Path::to_path_buf)))
    }
}

impl CopiesFolderSettings for CopiesFolderService {
    fn state(&self) -> Result<CopiesFolderState, CopiesFolderError> {
        let folder = self.preferences.repaired_copies_folder().map_err(|error| {
            warn!("the folder of repaired copies could not be read");
            CopiesFolderError::NotSaved(error.to_string())
        })?;
        Ok(self.state_with(folder))
    }

    fn choose(&self, folder: &Path) -> Result<CopiesFolderState, CopiesFolderError> {
        if let Err(problem) = self.check.prepare(folder) {
            warn!(
                ?problem,
                "the folder chosen for repaired copies was refused"
            );
            return Err(CopiesFolderError::Problem(problem));
        }
        let state = self.save(Some(folder))?;
        info!("a folder was chosen for repaired copies");
        Ok(state)
    }

    fn reset(&self) -> Result<CopiesFolderState, CopiesFolderError> {
        let state = self.save(None)?;
        info!("repaired copies go next to their recording again");
        Ok(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::in_memory::InMemoryPreferencesStore;
    use crate::ports::recordings_folder::FolderProblem;
    use crate::ports::volume_space::{VolumeSpace, VolumeSpaceError};
    use crate::stand_ins::InMemoryVolumeSpace;

    /// A check that refuses every folder, or none.
    struct Check(Option<FolderProblem>);

    impl FolderCheck for Check {
        fn prepare(&self, _folder: &Path) -> Result<(), FolderProblem> {
            self.0.map_or(Ok(()), Err)
        }
    }

    const SPACE: VolumeSpace = VolumeSpace {
        available: 300_000_000_000,
        total: 2_000_000_000_000,
    };

    fn folder() -> PathBuf {
        PathBuf::from(if cfg!(windows) {
            r"Z:\Repaired"
        } else {
            "/mnt/Repaired"
        })
    }

    fn service(
        refused: Option<FolderProblem>,
        space: Result<VolumeSpace, VolumeSpaceError>,
    ) -> (CopiesFolderService, Arc<InMemoryPreferencesStore>) {
        let preferences = Arc::new(InMemoryPreferencesStore::default());
        let service = CopiesFolderService::new(
            Arc::clone(&preferences) as _,
            Arc::new(Check(refused)),
            Arc::new(InMemoryVolumeSpace::new(space)),
        );
        (service, preferences)
    }

    #[test]
    fn a_folder_is_kept_once_checked_and_given_up_again() {
        let (service, preferences) = service(None, Ok(SPACE));
        assert_eq!(service.state().unwrap(), CopiesFolderState::default());
        let state = service.choose(&folder()).unwrap();
        assert_eq!(state.folder, Some(folder()));
        assert_eq!(state.space, Some(SPACE));
        assert_eq!(service.state().unwrap(), state);
        assert_eq!(
            preferences.repaired_copies_folder().unwrap(),
            Some(folder())
        );
        assert_eq!(service.reset().unwrap(), CopiesFolderState::default());
        assert_eq!(preferences.repaired_copies_folder().unwrap(), None);
    }

    #[test]
    fn a_folder_that_cannot_take_copies_is_refused_and_not_kept() {
        let (service, preferences) = service(Some(FolderProblem::ReadOnly), Ok(SPACE));
        assert_eq!(
            service.choose(&folder()),
            Err(CopiesFolderError::Problem(FolderProblem::ReadOnly))
        );
        assert_eq!(preferences.repaired_copies_folder().unwrap(), None);
    }

    #[test]
    fn a_folder_that_went_away_is_kept_and_shown_without_its_space() {
        let (service, preferences) = service(None, Err(VolumeSpaceError::Unavailable));
        preferences
            .save_repaired_copies_folder(Some(&folder()))
            .unwrap();
        assert_eq!(
            service.state().unwrap(),
            CopiesFolderState {
                folder: Some(folder()),
                space: None
            }
        );
    }
}
