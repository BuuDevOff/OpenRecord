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
//! its free-space check, and refuses in words when it cannot. The policy
//! of the preferences (ADR-0302) says whether the content also waits in a
//! window of memory, or in memory only, and how much of each it may take.
//!
//! Neither the logs nor the words of a refusal name the folder: it holds
//! the account name.

mod effects;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::packet_store::{
    DelaySizing, DelayStorage, MediumError, PacketMedium, StorageEstimate,
};
use openrecord_application::ports::preferences::{
    DelayPolicyPreferences, DelayStorageMode, DiskSpaceLimits, PreferencesStore,
};
use openrecord_application::ports::volume_space::{SpaceThresholds, VolumeSpace, VolumeSpaceProbe};
use openrecord_application::services::clip_storage::{ReplayMedia, CLIPS_DISK_FAILED};
use openrecord_application::services::delay_folder::DelayFolderService;
use openrecord_application::services::disk_space_guard::StartDecision;
use openrecord_application::services::live::delay::clip::ClipSaver;
use openrecord_application::services::live::delay::{
    InstantDelay, SchedulerThread, SchedulerThreads,
};
use openrecord_application::services::packet_store::hook::{
    HookSettings, NamedThreads, StoreHook, WriterThreads,
};
use openrecord_application::services::packet_store::{MemoryMedium, StoreSettings};
use openrecord_application::services::program_output::ProgramOutputs;
use openrecord_media_core::MediaClock;
use openrecord_storage::delay_ring::{
    default_folder, estimate, ring_folders, space_decision, FsDelayRing, RingError, RingEstimate,
    RingIo, StreamRates, DEFAULT_BLOCK, DEFAULT_READ_BLOCKS,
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
const MIB: u64 = 1024 * 1024;

/// Why the folder cannot be named.
const NO_FOLDER: &str =
    "No folder can hold the delay: choose one on the Instant Delay page of Settings.";

/// Why the disk keeps no clips once it is full.
const CLIPS_DISK_FULL: &str = "The disk is full: clips stay in memory.";

/// Why the disk keeps no clips when the folder does not take files.
const CLIPS_NO_FOLDER: &str = "The folder of Instant Delay cannot be used: clips stay in memory. \
                               Choose another one on the Instant Delay page of Settings.";

/// Why the storage settings cannot be read.
const POLICY_UNREADABLE: &str = "The storage settings of the delay could not be read.";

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

/// `error`, for clips that stay in memory.
fn clip_words(error: &RingError) -> String {
    match error {
        RingError::Space { needed, available } => {
            #[allow(clippy::cast_precision_loss)] // shown to one decimal
            let (needed, available) = (*needed as f64 / GIB, *available as f64 / GIB);
            format!(
                "Clips need {needed:.1} GB on disk and {available:.1} GB are free: they stay \
                 in memory."
            )
        }
        RingError::Full => CLIPS_DISK_FULL.to_owned(),
        RingError::NotWritable | RingError::Unavailable | RingError::Unreadable => {
            CLIPS_NO_FOLDER.to_owned()
        }
        RingError::Layout(_) => CLIPS_DISK_FAILED.to_owned(),
    }
}

/// The Instant Delay's storage, and that of clips on the disk: a ring file in the folder of `folder`,
/// checked against the free space and the disk space levels of the
/// preferences.
pub struct RingStorage {
    folder: Arc<DelayFolderService>,
    preferences: Arc<dyn PreferencesStore>,
    space: Arc<dyn VolumeSpaceProbe>,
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

    fn policy(&self) -> Result<DelayPolicyPreferences, String> {
        // The error may name the preferences file: never logged.
        self.preferences
            .delay_policy()
            .map(Option::unwrap_or_default)
            .map_err(|_| POLICY_UNREADABLE.to_owned())
    }

    /// How the content of `sizing` waits by the policy saved now.
    fn plan(&self, sizing: &DelaySizing) -> Result<Planned, String> {
        let policy = self.policy()?;
        let of_window = |window| {
            estimate(
                &rates(sizing),
                sizing.delay,
                StoreSettings::DEFAULT_GOP_MARGIN,
                DEFAULT_BLOCK,
                DEFAULT_READ_BLOCKS,
                window,
            )
            .map_err(|error| words(&error))
        };
        let ring = of_window(0)?;
        let mode = policy.effective_storage();
        let ring = if mode == DelayStorageMode::Hybrid {
            // The window takes what the ring's own blocks leave of the
            // memory budget; more than the file holds is no use.
            let left = policy.memory_bytes().saturating_sub(ring.memory_bytes);
            of_window(left.min(ring.layout.capacity()))?
        } else {
            ring
        };
        Ok(Planned { policy, mode, ring })
    }
}

/// How a ring file made now goes to the disk (ADR-0414): one that is open
/// keeps the way it was made.
fn ring_io(policy: &DelayPolicyPreferences) -> RingIo {
    if policy.performance {
        RingIo::Unbuffered
    } else {
        RingIo::Cached
    }
}

/// How the content of a delay waits.
struct Planned {
    policy: DelayPolicyPreferences,
    mode: DelayStorageMode,
    /// The ring file, its memory and its window; for
    /// [`DelayStorageMode::Memory`], the content only.
    ring: RingEstimate,
}

impl Planned {
    /// Bytes on the disk.
    fn disk(&self) -> u64 {
        match self.mode {
            DelayStorageMode::Disk | DelayStorageMode::Hybrid => self.ring.file_bytes(),
            DelayStorageMode::Memory => 0,
        }
    }

    /// Bytes in memory.
    fn memory(&self) -> u64 {
        match self.mode {
            DelayStorageMode::Disk | DelayStorageMode::Hybrid => self.ring.memory_bytes,
            DelayStorageMode::Memory => self.ring.layout.capacity(),
        }
    }

    /// Whether the budgets of the policy hold it.
    ///
    /// # Errors
    ///
    /// Which one does not, in words.
    fn within_budget(&self) -> Result<(), String> {
        if let Some(most) = self.policy.disk_bytes().filter(|most| self.disk() > *most) {
            #[allow(clippy::cast_precision_loss)] // shown to one decimal
            let (needed, most) = (self.disk() as f64 / GIB, most as f64 / GIB);
            return Err(format!(
                "The delay needs {needed:.1} GB on disk, more than its limit of {most:.0} GB: \
                 choose a shorter delay or raise the limit on the Instant Delay page of Settings."
            ));
        }
        if self.mode == DelayStorageMode::Memory && self.memory() > self.policy.memory_bytes() {
            return Err(format!(
                "The delay needs {} MB of memory, more than its limit of {} MB: choose a \
                 shorter delay, raise the limit or keep it on disk on the Instant Delay page \
                 of Settings.",
                self.memory().div_ceil(MIB),
                self.policy.memory_mib
            ));
        }
        Ok(())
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
        let planned = self.plan(sizing)?;
        planned.within_budget()?;
        if planned.mode == DelayStorageMode::Memory {
            return Ok(());
        }
        let folder = self.folder()?;
        let space = space_above(self.space.as_ref(), &folder)
            .ok_or_else(|| words(&RingError::Unreadable))?;
        let needed = planned.ring.file_bytes();
        match space_decision(space, needed, 0, self.thresholds()) {
            StartDecision::Refuse => Err(words(&RingError::Space {
                needed,
                available: space.available,
            })),
            StartDecision::Start | StartDecision::StartAndWarn => Ok(()),
        }
    }

    fn estimate(&self, sizing: &DelaySizing) -> Option<StorageEstimate> {
        let planned = self.plan(sizing).ok()?;
        let writes = planned.mode != DelayStorageMode::Memory;
        let written = |bytes| if writes { bytes } else { 0 };
        Some(StorageEstimate {
            video_kbps: sizing.video_kbps,
            disk_bytes: planned.disk(),
            memory_bytes: planned.memory(),
            bytes_per_second: written(planned.ring.bytes_per_second()),
            bytes_per_hour: written(planned.ring.bytes_per_hour),
            within_budget: planned.within_budget().is_ok(),
        })
    }

    fn open(&self, sizing: &DelaySizing) -> Result<Box<dyn PacketMedium>, MediumError> {
        let planned = self.plan(sizing).map_err(MediumError::Failed)?;
        planned.within_budget().map_err(MediumError::Failed)?;
        let estimate = planned.ring;
        if planned.mode == DelayStorageMode::Memory {
            info!(bytes = planned.memory(), "the delay waits in memory");
            return Ok(Box::new(MemoryMedium::new(planned.memory())));
        }
        let folder = self.folder().map_err(MediumError::Failed)?;
        let active = FsDelayRing::new(ring_io(&planned.policy))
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
            window_bytes = estimate.window,
            unbuffered = active.unbuffered,
            "the delay ring file is ready"
        );
        Ok(active.medium)
    }

    /// Always the disk, whatever the delay's own storage and budgets are:
    /// the user asked for it on the page of clips.
    fn open_clips(&self, sizing: &DelaySizing) -> Result<Box<dyn PacketMedium>, MediumError> {
        let refused = |error: RingError| {
            warn!(kind = ?error, "the clips' file could not be made");
            MediumError::Failed(clip_words(&error))
        };
        let folder = self
            .folder()
            .map_err(|_| MediumError::Failed(CLIPS_NO_FOLDER.to_owned()))?;
        let ring = estimate(
            &rates(sizing),
            sizing.delay,
            StoreSettings::DEFAULT_GOP_MARGIN,
            DEFAULT_BLOCK,
            DEFAULT_READ_BLOCKS,
            0,
        )
        .map_err(refused)?;
        // Not worth refusing the clips when it cannot be read.
        let policy = self.policy().unwrap_or_default();
        let active = FsDelayRing::new(ring_io(&policy))
            .activate(&folder, &ring, self.space.as_ref(), self.thresholds(), 0)
            .map_err(refused)?;
        info!(
            file_bytes = ring.file_bytes(),
            low_space = active.low_space,
            unbuffered = active.unbuffered,
            "the clips wait on the disk"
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

/// A hook for the clips of a canvas beside the program (ADR-0404): its
/// content waits in memory, or on the disk in the folder of the delay.
pub fn clips_hook(preferences: &Arc<dyn PreferencesStore>) -> Arc<StoreHook> {
    let space: Arc<dyn VolumeSpaceProbe> = Arc::new(FsVolumeSpace);
    let storage = RingStorage::new(
        folder_service(preferences, &space),
        Arc::clone(preferences),
        space,
    );
    Arc::new(StoreHook::new(
        Arc::new(ReplayMedia::new(Arc::new(storage))),
        HookSettings::default(),
    ))
}

/// The folder of the rings, as `preferences` name it.
fn folder_service(
    preferences: &Arc<dyn PreferencesStore>,
    space: &Arc<dyn VolumeSpaceProbe>,
) -> Arc<DelayFolderService> {
    Arc::new(DelayFolderService::new(
        Arc::clone(preferences),
        default_folder(),
        Arc::new(FsFolderCheck),
        Arc::clone(space),
    ))
}

/// [`compose_with`] on named threads.
pub fn compose(
    services: &mut UiServices,
    outputs: &Arc<ProgramOutputs>,
    clock: Arc<dyn MediaClock>,
    clips: Arc<dyn ClipSaver>,
) -> Arc<InstantDelay> {
    compose_with(
        services,
        outputs,
        clock,
        clips,
        Arc::new(NamedThreads),
        Arc::new(SchedulerThread),
    )
}

/// Instant Delay in the app over the preferences of `services`, on the
/// media clock the capture stamps frames on: clear the rings a crash
/// left, give the views the ring file's folder and the Instant Delay,
/// and tap `outputs` into its dormant hook. Threads start through
/// `writers` and `schedulers` once a stream is delayed, and what the
/// viewers do not see is saved through `clips` when the user asks. The
/// emergency slate is encoded by `outputs`' own encoder when a stream is
/// first delayed. A channel added later drops the delay settings a removed
/// one left under its number.
pub fn compose_with(
    services: &mut UiServices,
    outputs: &Arc<ProgramOutputs>,
    clock: Arc<dyn MediaClock>,
    clips: Arc<dyn ClipSaver>,
    writers: Arc<dyn WriterThreads>,
    schedulers: Arc<dyn SchedulerThreads>,
) -> Arc<InstantDelay> {
    let preferences = Arc::clone(&services.preferences);
    clear_stale_rings(preferences.as_ref());
    services
        .destination_service
        .keep_delays_in(Arc::clone(&preferences));
    let space: Arc<dyn VolumeSpaceProbe> = Arc::new(FsVolumeSpace);
    let folder = folder_service(&preferences, &space);
    services.delay_folder = Arc::clone(&folder) as _;
    let storage = Arc::new(RingStorage::new(folder, Arc::clone(&preferences), space));
    let delay = Arc::new(
        InstantDelay::with_threads(storage, preferences, clock, writers, schedulers)
            .with_clips(clips)
            .with_channels(Arc::clone(&services.destinations))
            .with_slates(Arc::clone(outputs) as _)
            .with_effects(effects::ports(Arc::clone(&services.scenes.service))),
    );
    outputs.set_store_hook(Some(delay.hook()));
    services.instant_delay = Some(Arc::clone(&delay) as _);
    delay
}

#[cfg(test)]
#[path = "instant_delay_tests.rs"]
mod tests;
