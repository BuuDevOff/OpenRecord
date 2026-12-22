//! Instant Delay in the shipped app (TASK.md 17.3e, 17.5, 17.10a;
//! ADR-0258, ADR-0242, ADR-0223).
//!
//! [`compose`] runs at start-up and makes nothing that runs: it removes
//! the ring files a crash left in the chosen and the default folder
//! (a folder read, no file made), gives the views the folder of the ring
//! file and the Instant Delay the quick control drives, and taps the
//! program pipeline into the delay's dormant store hook. No thread, no
//! memory and no file is used until a stream starts with a delay set:
//! then [`RingStorage`] makes the ring file in the chosen folder after
//! its free-space check, and refuses in words when it cannot.
//!
//! Neither the logs nor the words of a refusal name the folder: it holds
//! the account name.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::packet_store::{
    DelaySizing, DelayStorage, MediumError, PacketMedium,
};
use openrecord_application::ports::preferences::{DiskSpaceLimits, PreferencesStore};
use openrecord_application::ports::volume_space::{SpaceThresholds, VolumeSpace, VolumeSpaceProbe};
use openrecord_application::services::delay_folder::DelayFolderService;
use openrecord_application::services::disk_space_guard::StartDecision;
use openrecord_application::services::live::delay::{
    InstantDelay, SchedulerThread, SchedulerThreads,
};
use openrecord_application::services::packet_store::hook::{NamedThreads, WriterThreads};
use openrecord_application::services::packet_store::StoreSettings;
use openrecord_application::services::program_output::ProgramOutputs;
use openrecord_media_core::MediaClock;
use openrecord_storage::delay_ring::{
    default_folder, estimate, ring_folders, space_decision, FsDelayRing, RingError, RingEstimate,
    StreamRates, DEFAULT_BLOCK, DEFAULT_READ_BLOCKS,
};
use openrecord_storage::{FsFolderCheck, FsVolumeSpace};
use openrecord_ui::UiServices;
use tracing::{info, warn};

/// AAC packets per second of one 48 kHz track (1024 samples each).
const AAC_PACKETS_PER_SECOND: u32 = 47;

/// The audio tracks the ring is sized for, as
/// [`openrecord_application::services::live::delay::AUDIO_KBPS`] is.
const AUDIO_TRACKS: u32 = 4;

/// The longest time between two keyframes a stream encoder makes: the
/// platforms take at most four seconds.
const STREAM_GOP: Duration = Duration::from_secs(4);

/// The video buffer the ring is sized for, in seconds of the video rate:
/// the stream encoders keep two.
const BUFFER_SECONDS: u64 = 2;

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// Why the folder cannot be named.
const NO_FOLDER: &str =
    "No folder can hold the delay: choose one on the Instant Delay page of Settings.";

/// Why the folder setting cannot be read.
const FOLDER_UNREADABLE: &str = "The folder for the delay could not be read.";

/// What a stream of `sizing` writes, as the ring file is sized.
fn rates(sizing: &DelaySizing) -> StreamRates {
    let video = u64::from(sizing.video_kbps) * 1000;
    StreamRates {
        video_bits_per_second: video,
        audio_bits_per_second: u64::from(sizing.audio_kbps) * 1000,
        buffer_bits: video * BUFFER_SECONDS,
        packets_per_second: sizing
            .frames_per_second
            .saturating_add(AUDIO_TRACKS * AAC_PACKETS_PER_SECOND),
        gop: STREAM_GOP,
    }
}

/// `error` as a sentence for the user's screen; never a path.
fn words(error: &RingError) -> String {
    match error {
        RingError::Space { needed, available } => {
            #[allow(clippy::cast_precision_loss)] // shown to one decimal
            let (needed, available) = (*needed as f64 / GIB, *available as f64 / GIB);
            format!(
                "The delay needs {needed:.1} GB on disk and {available:.1} GB are free: \
                 choose a shorter delay or another folder on the Instant Delay page of Settings."
            )
        }
        RingError::Layout(_) => "The delay is too long for its file.".to_owned(),
        other => other.to_string(),
    }
}

/// The Instant Delay's storage: a ring file in the folder of `folder`,
/// checked against the free space and the disk space levels of the
/// preferences.
pub struct RingStorage {
    folder: Arc<DelayFolderService>,
    preferences: Arc<dyn PreferencesStore>,
    space: Arc<dyn VolumeSpaceProbe>,
    ring: FsDelayRing,
}

impl std::fmt::Debug for RingStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The folder names the account: never printed.
        f.debug_struct("RingStorage").finish_non_exhaustive()
    }
}

impl RingStorage {
    /// Ring files in the folder `folder` names, their space read through
    /// `space`.
    #[must_use]
    pub fn new(
        folder: Arc<DelayFolderService>,
        preferences: Arc<dyn PreferencesStore>,
        space: Arc<dyn VolumeSpaceProbe>,
    ) -> Self {
        Self {
            folder,
            preferences,
            space,
            ring: FsDelayRing::default(),
        }
    }

    fn folder(&self) -> Result<PathBuf, String> {
        match self.folder.folder() {
            Ok(Some(folder)) => Ok(folder),
            Ok(None) => Err(NO_FOLDER.to_owned()),
            Err(_) => Err(FOLDER_UNREADABLE.to_owned()),
        }
    }

    fn thresholds(&self) -> SpaceThresholds {
        self.preferences
            .disk_space_limits()
            .ok()
            .flatten()
            .unwrap_or(DiskSpaceLimits::DEFAULT)
            .thresholds()
    }

    fn estimate(sizing: &DelaySizing) -> Result<RingEstimate, String> {
        estimate(
            &rates(sizing),
            sizing.delay,
            StoreSettings::DEFAULT_GOP_MARGIN,
            DEFAULT_BLOCK,
            DEFAULT_READ_BLOCKS,
            0,
        )
        .map_err(|error| words(&error))
    }
}

/// Free space on `folder`'s volume, read on the nearest folder that
/// exists: the folder is made only when the delay starts.
fn space_above(probe: &dyn VolumeSpaceProbe, folder: &Path) -> Option<VolumeSpace> {
    folder
        .ancestors()
        .find_map(|folder| probe.space(folder).ok())
}

impl DelayStorage for RingStorage {
    fn check(&self, sizing: &DelaySizing) -> Result<(), String> {
        let folder = self.folder()?;
        let estimate = Self::estimate(sizing)?;
        let space = space_above(self.space.as_ref(), &folder)
            .ok_or_else(|| words(&RingError::Unreadable))?;
        let needed = estimate.file_bytes();
        match space_decision(space, needed, 0, self.thresholds()) {
            StartDecision::Refuse => Err(words(&RingError::Space {
                needed,
                available: space.available,
            })),
            StartDecision::Start | StartDecision::StartAndWarn => Ok(()),
        }
    }

    fn open(&self, sizing: &DelaySizing) -> Result<Box<dyn PacketMedium>, MediumError> {
        let folder = self.folder().map_err(MediumError::Failed)?;
        let estimate = Self::estimate(sizing).map_err(MediumError::Failed)?;
        let active = self
            .ring
            .activate(
                &folder,
                &estimate,
                self.space.as_ref(),
                self.thresholds(),
                0,
            )
            .map_err(|error| {
                warn!(kind = ?error, "the delay ring file could not be made");
                MediumError::Failed(words(&error))
            })?;
        if active.low_space {
            warn!("free space is low on the delay folder's drive");
        }
        info!(
            file_bytes = estimate.file_bytes(),
            removed_stale = active.removed_stale,
            unbuffered = active.unbuffered,
            "the delay ring file is ready"
        );
        Ok(active.medium)
    }
}

/// Remove the ring files a crash left in the chosen folder of
/// `preferences` and in the default folder. Reads the folders; makes
/// nothing.
pub fn clear_stale_rings(preferences: &dyn PreferencesStore) -> u32 {
    let chosen = preferences.delay_folder().ok().flatten();
    let removed = FsDelayRing::default().clear_stale_at_start(&ring_folders(chosen.as_deref()));
    if removed > 0 {
        info!(removed, "delay ring files a crash left were removed");
    }
    removed
}

/// [`compose_with`] on named threads.
pub fn compose(
    services: &mut UiServices,
    outputs: &ProgramOutputs,
    clock: Arc<dyn MediaClock>,
) -> Arc<InstantDelay> {
    compose_with(
        services,
        outputs,
        clock,
        Arc::new(NamedThreads),
        Arc::new(SchedulerThread),
    )
}

/// Instant Delay in the app over the preferences of `services`, on the
/// media clock the capture stamps frames on: clear the rings a crash
/// left, give the views the ring file's folder and the Instant Delay,
/// and tap `outputs` into its dormant hook. Threads start through
/// `writers` and `schedulers` once a stream starts delayed.
pub fn compose_with(
    services: &mut UiServices,
    outputs: &ProgramOutputs,
    clock: Arc<dyn MediaClock>,
    writers: Arc<dyn WriterThreads>,
    schedulers: Arc<dyn SchedulerThreads>,
) -> Arc<InstantDelay> {
    let preferences = Arc::clone(&services.preferences);
    clear_stale_rings(preferences.as_ref());
    let space: Arc<dyn VolumeSpaceProbe> = Arc::new(FsVolumeSpace);
    let folder = Arc::new(DelayFolderService::new(
        Arc::clone(&preferences),
        default_folder(),
        Arc::new(FsFolderCheck),
        Arc::clone(&space),
    ));
    services.delay_folder = Arc::clone(&folder) as _;
    let storage = Arc::new(RingStorage::new(folder, Arc::clone(&preferences), space));
    let delay = Arc::new(InstantDelay::with_threads(
        storage,
        preferences,
        clock,
        writers,
        schedulers,
    ));
    outputs.set_store_hook(Some(delay.hook()));
    services.instant_delay = Some(Arc::clone(&delay) as _);
    delay
}

#[cfg(test)]
#[path = "instant_delay_tests.rs"]
mod tests;
