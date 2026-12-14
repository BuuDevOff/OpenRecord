//! The file system implementation of [`RecoveryPort`] (ADR-0025).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use openrecord_application::cancellation::CancellationToken;
use openrecord_application::ports::recovery::{
    Discarded, RecoveryError, RecoveryPort, RecoveryScan, RepairExtent, RepairOutput, SessionScan,
    Validation,
};

use crate::repair::{repair, RepairSettings};
use crate::scanner::{scan, Limits};
use crate::space::{SpaceProbe, SystemSpace};
use crate::validate::{discard, validate, Registry};
use crate::walk::WalkLimits;

const MIB: u64 = 1024 * 1024;

/// Settings of [`FileRecovery`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoveryConfig {
    /// A recording or journal changed within this window is flagged as
    /// recently modified: another process may still be writing it, and it
    /// is never discarded. Zero disables the flag. Default: 15 s.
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
    /// Free space a repair leaves on the volume after its copy. Default:
    /// 256 MiB.
    pub free_space_margin: u64,
    /// Levels of subfolders a scan looks into below the folder it is
    /// given; 0 scans that folder alone. Links and junctions are never
    /// followed. Default: 3.
    pub max_depth: u32,
    /// Most folders one scan lists, the folder it is given included; the
    /// rest are left out. Default: 1 000.
    pub max_folders: usize,
}

impl Default for RecoveryConfig {
    fn default() -> Self {
        Self {
            recent_window: Duration::from_secs(15),
            max_journal: 64 * MIB,
            max_init_box: 16 * MIB,
            max_fragment_header: 16 * MIB,
            max_index: 16 * MIB,
            free_space_margin: 256 * MIB,
            max_depth: 3,
            max_folders: 1_000,
        }
    }
}

impl RecoveryConfig {
    fn walk_limits(&self) -> WalkLimits {
        WalkLimits {
            init_box: self.max_init_box,
            fragment_header: self.max_fragment_header,
            index: self.max_index,
        }
    }
}

/// Finds recordings left by a crash, copies what can be kept to new files
/// and checks the copies. It never writes to a recording or its journal,
/// and removes them only through [`RecoveryPort::discard`], after a
/// passing validation it made itself. Clones share their validations.
#[derive(Debug, Clone)]
pub struct FileRecovery {
    config: RecoveryConfig,
    space: Arc<dyn SpaceProbe>,
    validated: Arc<Registry>,
}

impl Default for FileRecovery {
    fn default() -> Self {
        Self::new(RecoveryConfig::default())
    }
}

impl FileRecovery {
    /// Recovery with these settings, asking the system for free space.
    #[must_use]
    pub fn new(config: RecoveryConfig) -> Self {
        Self {
            config,
            space: Arc::new(SystemSpace),
            validated: Arc::new(Registry::default()),
        }
    }

    /// The same, asking `space` for free space instead of the system.
    #[must_use]
    pub fn with_space_probe(mut self, space: Arc<dyn SpaceProbe>) -> Self {
        self.space = space;
        self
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
            walk: config.walk_limits(),
            max_depth: config.max_depth,
            max_folders: config.max_folders,
        };
        scan(&limits, directory, in_progress, SystemTime::now())
    }

    fn repair(
        &self,
        session: &SessionScan,
        extent: RepairExtent,
        cancel: &CancellationToken,
    ) -> Result<RepairOutput, RecoveryError> {
        let settings = RepairSettings {
            limits: self.config.walk_limits(),
            margin: self.config.free_space_margin,
            space: &*self.space,
        };
        repair(&settings, session, extent, cancel)
    }

    fn validate(
        &self,
        session: &SessionScan,
        output: &Path,
        cancel: &CancellationToken,
    ) -> Result<Validation, RecoveryError> {
        validate(
            &self.config.walk_limits(),
            &self.validated,
            session,
            output,
            cancel,
        )
    }

    fn discard(
        &self,
        session: &SessionScan,
        validation: &Validation,
    ) -> Result<Discarded, RecoveryError> {
        discard(
            &self.config.walk_limits(),
            &self.validated,
            self.config.recent_window,
            session,
            validation,
        )
    }
}
