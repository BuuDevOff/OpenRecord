//! The file system implementation of [`RecoveryPort`] (ADR-0025).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use openrecord_application::ports::recovery::{RecoveryError, RecoveryPort, RecoveryScan};

use crate::scanner::{scan, Limits};
use crate::walk::WalkLimits;

const MIB: u64 = 1024 * 1024;

/// Settings of [`FileRecovery`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoveryConfig {
    /// A recording or journal changed within this window is flagged as
    /// recently modified: another process may still be writing it. Zero
    /// disables the flag. Default: 15 s.
    pub recent_window: Duration,
    /// Journals larger than this are reported as unreadable instead of
    /// being read. Default: 64 MiB.
    pub max_journal: u64,
    /// Largest `ftyp` or `moov` box read. Default: 16 MiB.
    pub max_init_box: u64,
    /// Largest `moof` box read. Default: 16 MiB.
    pub max_fragment_header: u64,
    /// Largest `mfra` box read. Default: 16 MiB.
    pub max_index: u64,
}

impl Default for RecoveryConfig {
    fn default() -> Self {
        Self {
            recent_window: Duration::from_secs(15),
            max_journal: 64 * MIB,
            max_init_box: 16 * MIB,
            max_fragment_header: 16 * MIB,
            max_index: 16 * MIB,
        }
    }
}

/// Finds and checks recordings left by a crash, reading files and never
/// changing them.
#[derive(Debug, Clone, Default)]
pub struct FileRecovery {
    config: RecoveryConfig,
}

impl FileRecovery {
    /// A scanner with these settings.
    #[must_use]
    pub fn new(config: RecoveryConfig) -> Self {
        Self { config }
    }

    /// Its settings.
    #[must_use]
    pub fn config(&self) -> &RecoveryConfig {
        &self.config
    }
}

impl RecoveryPort for FileRecovery {
    fn scan(
        &self,
        directory: &Path,
        in_progress: &[PathBuf],
    ) -> Result<RecoveryScan, RecoveryError> {
        let config = &self.config;
        let limits = Limits {
            recent_window: config.recent_window,
            max_journal: config.max_journal,
            walk: WalkLimits {
                init_box: config.max_init_box,
                fragment_header: config.max_fragment_header,
                index: config.max_index,
            },
        };
        scan(&limits, directory, in_progress, SystemTime::now())
    }
}
