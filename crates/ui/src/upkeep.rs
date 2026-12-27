//! What the interface is told of the files Open Record writes besides
//! recordings (ADR-0344): the folder of repaired copies, on Settings >
//! Recovery, and the crash logs and other files it writes for itself, on
//! Settings > Privacy.

use std::sync::Arc;

use openrecord_application::ports::copies_folder::{CopiesFolderSettings, UnavailableCopiesFolder};
use openrecord_application::ports::own_files::{NoOwnFiles, OwnFilesSettings};

/// The two ports, whose every call reads the disk: the pages make them on
/// the background executor.
#[derive(Clone)]
pub struct UpkeepServices {
    /// The folder of repaired copies.
    pub copies: Arc<dyn CopiesFolderSettings>,
    /// The files Open Record writes for itself.
    pub own_files: Arc<dyn OwnFilesSettings>,
}

impl UpkeepServices {
    /// No folder to choose and no file kept: both pages leave the controls
    /// out.
    #[must_use]
    pub fn none() -> Self {
        Self {
            copies: Arc::new(UnavailableCopiesFolder),
            own_files: Arc::new(NoOwnFiles),
        }
    }
}

impl std::fmt::Debug for UpkeepServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpkeepServices").finish_non_exhaustive()
    }
}
