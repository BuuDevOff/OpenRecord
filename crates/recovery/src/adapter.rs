//! The file system implementation of [`RecoveryPort`] (ADR-0025).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use openrecord_application::cancellation::CancellationToken;
use openrecord_application::ports::recovery::{
    no_progress, Discarded, ProgressReport, RecoveryError, RecoveryPort, RecoveryScan,
    RepairExtent, RepairOutput, SessionScan, Validation,
};

use crate::dismissal;
use crate::repair::{copies_in, repair, RepairSettings};
use crate::scanner::{scan, scan_unknown, Known, KnownRecording, Limits};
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
    /// Read each fragment whole and check it against the checksum its
    /// journal recorded (version 2 journals, ADR-0073), in every recording
    /// not stopped cleanly. Off, fragments are checked by structure only.
    /// Default: on.
    pub verify_checksums: bool,
    /// Free space a repair leaves on the volume after its copy. Default:
    /// 256 MiB. A probe that keeps more free ([`SpaceProbe::keep_free`])
    /// is followed.
    pub free_space_margin: u64,
    /// Levels of subfolders a scan looks into below the folder it is
    /// given; 0 scans that folder alone. Links and junctions are never
    /// followed. Default: 3.
    pub max_depth: u32,
    /// Most folders one scan lists, the folder it is given included; the
    /// rest are left out. Default: 1 000.
    pub max_folders: usize,
    /// Progress reports one repair or one validation makes at most,
    /// besides its first and last: one per this fraction of its work.
    /// Default: 100.
    pub progress_steps: u32,
}

impl Default for RecoveryConfig {
    fn default() -> Self {
        Self {
            recent_window: Duration::from_secs(15),
            max_journal: 64 * MIB,
            max_init_box: 16 * MIB,
            max_fragment_header: 16 * MIB,
            max_index: 16 * MIB,
            verify_checksums: true,
            free_space_margin: 256 * MIB,
            max_depth: 3,
            max_folders: 1_000,
            progress_steps: 100,
        }
    }
}

impl RecoveryConfig {
    fn limits(&self) -> Limits {
        Limits {
            recent_window: self.recent_window,
            max_journal: self.max_journal,
            walk: self.walk_limits(),
            verify_checksums: self.verify_checksums,
            max_depth: self.max_depth,
            max_folders: self.max_folders,
            progress_steps: self.progress_steps,
        }
    }

    pub(crate) fn walk_limits(&self) -> WalkLimits {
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
    /// The copies written to or found in the folder chosen for them, each
    /// with its recording (ADR-0344).
    elsewhere: Arc<Mutex<BTreeMap<PathBuf, PathBuf>>>,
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
            elsewhere: Arc::default(),
        }
    }

    fn elsewhere(&self) -> MutexGuard<'_, BTreeMap<PathBuf, PathBuf>> {
        self.elsewhere
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn settings<'a>(&'a self, into: Option<&'a Path>) -> RepairSettings<'a> {
        RepairSettings {
            limits: self.config.limits(),
            margin: self.config.free_space_margin.max(self.space.keep_free()),
            space: &*self.space,
            progress_steps: self.config.progress_steps,
            into,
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

    /// A scan that does not read the recordings `known` says it knows,
    /// which are returned beside it (ADR-0322).
    pub(crate) fn scan_unknown(
        &self,
        directory: &Path,
        in_progress: &[PathBuf],
        now: SystemTime,
        known: Known<'_>,
    ) -> Result<(RecoveryScan, Vec<KnownRecording>), RecoveryError> {
        scan_unknown(&self.config.limits(), directory, in_progress, now, known)
    }
}

impl RecoveryPort for FileRecovery {
    fn scan(
        &self,
        directory: &Path,
        in_progress: &[PathBuf],
    ) -> Result<RecoveryScan, RecoveryError> {
        scan(
            &self.config.limits(),
            directory,
            in_progress,
            SystemTime::now(),
        )
    }

    fn repair(
        &self,
        session: &SessionScan,
        extent: RepairExtent,
        cancel: &CancellationToken,
    ) -> Result<RepairOutput, RecoveryError> {
        self.repair_reporting(session, extent, cancel, &no_progress)
    }

    fn validate(
        &self,
        session: &SessionScan,
        output: &Path,
        cancel: &CancellationToken,
    ) -> Result<Validation, RecoveryError> {
        self.validate_reporting(session, output, cancel, &no_progress)
    }

    fn repair_reporting(
        &self,
        session: &SessionScan,
        extent: RepairExtent,
        cancel: &CancellationToken,
        progress: ProgressReport<'_>,
    ) -> Result<RepairOutput, RecoveryError> {
        repair(&self.settings(None), session, extent, cancel, progress)
    }

    fn repair_into(
        &self,
        session: &SessionScan,
        extent: RepairExtent,
        folder: &Path,
        cancel: &CancellationToken,
    ) -> Result<RepairOutput, RecoveryError> {
        let settings = self.settings(Some(folder));
        let output = repair(&settings, session, extent, cancel, &no_progress)?;
        self.elsewhere()
            .insert(output.output.clone(), session.media.clone());
        Ok(output)
    }

    fn copies_in(&self, session: &SessionScan, folder: &Path) -> Vec<PathBuf> {
        let copies = copies_in(session, folder);
        self.elsewhere().extend(
            copies
                .iter()
                .map(|copy| (copy.clone(), session.media.clone())),
        );
        copies
    }

    fn validate_reporting(
        &self,
        session: &SessionScan,
        output: &Path,
        cancel: &CancellationToken,
        progress: ProgressReport<'_>,
    ) -> Result<Validation, RecoveryError> {
        let elsewhere = self.elsewhere().get(output) == Some(&session.media);
        validate(
            &self.config.limits(),
            &self.validated,
            session,
            (output, elsewhere),
            (cancel, progress),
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

    fn dismiss(&self, session: &SessionScan) -> Result<PathBuf, RecoveryError> {
        dismissal::dismiss(self.config.max_journal, session, SystemTime::now())
    }
}
