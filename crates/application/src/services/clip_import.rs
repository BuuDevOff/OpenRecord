//! Copying the clips of another program beside ours (ADR-0428): what
//! would be copied, then the copies, each into the folder of its game
//! below the one of the clips. The critical level of free space is left
//! alone, as every output beside a recording leaves it (ADR-0084).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tracing::info;

use crate::cancellation::CancellationToken;
use crate::ports::clip_import::{
    ClipImportError, ClipImporter, ClipsBrought, ClipsFound, OtherClip, OtherProgramClips,
};
use crate::ports::preferences::PreferencesStore;
use crate::ports::recorder::RecordingFolder;
use crate::ports::volume_space::VolumeSpaceProbe;

/// Brings the clips of another program.
pub struct ClipImport {
    files: Arc<dyn OtherProgramClips>,
    into: Arc<dyn RecordingFolder>,
    space: Arc<dyn VolumeSpaceProbe>,
    preferences: Arc<dyn PreferencesStore>,
}

impl std::fmt::Debug for ClipImport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipImport").finish_non_exhaustive()
    }
}

/// The clips of a folder, sorted into those to copy and those copied.
struct Plan {
    /// The clips to copy, each with its folder.
    pending: Vec<(OtherClip, PathBuf)>,
    /// Bytes to copy.
    bytes: u64,
    already: usize,
    more: bool,
    into: PathBuf,
}

impl ClipImport {
    /// Copies what `files` lists into the folder `into`, while `space`
    /// leaves the level the disk space settings of `preferences` keep.
    #[must_use]
    pub fn new(
        files: Arc<dyn OtherProgramClips>,
        into: Arc<dyn RecordingFolder>,
        space: Arc<dyn VolumeSpaceProbe>,
        preferences: Arc<dyn PreferencesStore>,
    ) -> Self {
        Self {
            files,
            into,
            space,
            preferences,
        }
    }

    fn plan(&self, folder: &Path) -> Result<Plan, ClipImportError> {
        let into = self
            .into
            .directory()
            .map_err(|_| ClipImportError::NoRecordingsFolder)?;
        if self.files.overlap(folder, &into) {
            return Err(ClipImportError::OwnFolder);
        }
        let listed = self.files.list(folder)?;
        let mut plan = Plan {
            pending: Vec::new(),
            bytes: 0,
            already: 0,
            more: listed.more,
            into: into.clone(),
        };
        // Two clips of the same name and length are two clips: a copy
        // answers for one of them only.
        let mut taken = HashSet::new();
        for clip in listed.clips {
            let folder = clip
                .game
                .as_ref()
                .map_or_else(|| into.clone(), |game| into.join(game));
            if let Some(copy) = self.files.copy_of(&clip, &folder, &taken) {
                taken.insert(copy);
                plan.already += 1;
            } else {
                plan.bytes = plan.bytes.saturating_add(clip.bytes);
                plan.pending.push((clip, folder));
            }
        }
        Ok(plan)
    }

    /// Whether `bytes` more leave the reserve on the disk of `folder`.
    fn fits(&self, folder: &Path, bytes: u64) -> bool {
        let reserve = self
            .preferences
            .disk_space_limits()
            .ok()
            .flatten()
            .unwrap_or_default()
            .thresholds()
            .critical_floor;
        self.space
            .space(folder)
            .is_ok_and(|space| space.available >= bytes.saturating_add(reserve))
    }
}

impl ClipImporter for ClipImport {
    fn found(&self) -> Option<PathBuf> {
        self.files.found()
    }

    fn look(&self, folder: &Path) -> Result<ClipsFound, ClipImportError> {
        let plan = self.plan(folder)?;
        if !plan.pending.is_empty() && !self.fits(&plan.into, plan.bytes) {
            return Err(ClipImportError::NoSpace);
        }
        Ok(ClipsFound {
            folder: folder.to_path_buf(),
            count: plan.pending.len(),
            bytes: plan.bytes,
            already: plan.already,
            more: plan.more,
        })
    }

    fn bring(
        &self,
        folder: &Path,
        progress: &(dyn Fn(u64, u64) + Sync),
        cancel: &CancellationToken,
    ) -> Result<ClipsBrought, ClipImportError> {
        let plan = self.plan(folder)?;
        if !plan.pending.is_empty() && !self.fits(&plan.into, plan.bytes) {
            return Err(ClipImportError::NoSpace);
        }
        let mut brought = ClipsBrought {
            already: plan.already,
            ..ClipsBrought::default()
        };
        // Bytes of the clips done with, copied or not.
        let mut done = 0_u64;
        progress(0, plan.bytes);
        for (clip, into) in &plan.pending {
            if cancel.is_cancelled() {
                brought.stopped = Some(ClipImportError::Cancelled);
                break;
            }
            // A recording may have filled the disk meanwhile.
            if !self.fits(&plan.into, clip.bytes) {
                brought.stopped = Some(ClipImportError::NoSpace);
                break;
            }
            let mut written = 0_u64;
            let copied = self.files.copy(
                clip,
                into,
                &mut |bytes| {
                    written = written.saturating_add(bytes);
                    let so_far = done.saturating_add(written.min(clip.bytes));
                    progress(so_far, plan.bytes);
                },
                cancel,
            );
            match copied {
                Ok(_) => brought.copied += 1,
                Err(stop @ (ClipImportError::Cancelled | ClipImportError::NoSpace)) => {
                    brought.stopped = Some(stop);
                    break;
                }
                Err(_) => brought.failed += 1,
            }
            done = done.saturating_add(clip.bytes);
            progress(done, plan.bytes);
        }
        info!(
            copied = brought.copied,
            already = brought.already,
            failed = brought.failed,
            stopped = brought.stopped.is_some(),
            "clips of another program copied"
        );
        Ok(brought)
    }
}

#[cfg(test)]
#[path = "clip_import_tests.rs"]
mod tests;
