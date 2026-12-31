//! Open Record — persistence adapters.
//!
//! Stores versioned settings (atomic writes, migrations, backup, reset),
//! credentials (OS keystore: DPAPI, Secret Service / libsecret, Keychain)
//! and the recording library index.
//!
//! See `TASK.md` section 3 (Settings) and section 8 (library).
//!
//! Implemented so far:
//!
//! - [`paths`]: the per-user configuration directory (ADR-0014);
//! - [`destinations`]: the user's streaming destinations in a versioned
//!   JSON file, written atomically (ADR-0014);
//! - [`credentials`]: stream keys and tokens in the operating system's
//!   credential store (ADR-0014);
//! - [`preferences`]: the user's preferences (the window's appearance and
//!   the recordings folder) in a versioned JSON file, written atomically;
//! - [`folder_check`]: whether a folder can take recordings, made when
//!   missing and checked with a temporary file (ADR-0027);
//! - [`scenes`]: the user's scene collection in a versioned JSON file,
//!   with migrations, and the import and export of collection files
//!   (ADR-0026);
//! - [`audio_routing`]: the audio routing document and its presets in a
//!   versioned JSON file, and the preset export format (ADR-0021);
//! - [`volume_space`] and [`emergency_reserve`]: free space on the volume
//!   of an output folder and the reserve file held there while recording
//!   (ADR-0063);
//! - [`library_index`]: what the recordings library read of the finished
//!   recordings, in a versioned JSON file that can always be rebuilt
//!   (ADR-0063, ADR-0322);
//! - [`clip_book`]: the favourite clips, the clips saved and the programs
//!   seen in full screen, in a versioned JSON file (ADR-0389);
//! - [`profile_import`] and [`clip_import`]: the settings of OBS Studio
//!   profiles, never their stream key, and the copies of the clips of
//!   Medal (ADR-0428);
//! - [`png`], [`screenshot`] and [`screenshot_library`]: a minimal PNG
//!   encoder, the screenshot files written with it (`TASK.md` 8.7) and the
//!   list of those a folder holds (ADR-0354);
//! - [`settings_archive`]: export, import and reset of the settings, with
//!   import and reset applied at the next start (ADR-0063, ADR-0159);
//! - [`upload_settings`]: the upload the user entered and the optional
//!   stream relay in a versioned JSON file, written atomically (ADR-0179);
//! - [`audio_buffers`]: the buffer sizes chosen for the audio inputs in a
//!   versioned JSON file, written atomically (ADR-0285);
//! - [`automation`]: the rules of Advanced Automation in a versioned JSON
//!   file, and the files of rules the user shares (ADR-0466);
//! - [`removed_destinations`]: the destinations removed while the audio
//!   routing was closed, whose mixes the next start drops (ADR-0265);
//! - [`welcome`]: that the first steps were shown (ADR-0373);
//! - [`delay_ring`]: the ring file of Instant Delay, the packet store's
//!   medium on disk, with its RAM window, sizing, free-space check and
//!   removal at stop and after a crash (ADR-0223).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod atomic;
pub mod audio_buffers;
pub mod audio_routing;
pub mod automation;
pub mod browser_switch;
mod claim;
pub mod clip_book;
pub mod clip_import;
pub mod credentials;
pub mod delay_ring;
pub mod destinations;
pub mod emergency_reserve;
pub mod folder_check;
pub mod library_index;
pub mod oauth_providers;
mod original;
pub mod paths;
pub mod png;
pub mod preferences;
pub mod profile_import;
pub mod removed_destinations;
pub mod scenes;
pub mod screenshot;
pub mod screenshot_library;
pub mod settings_archive;
pub mod source_recordings;
pub mod studio_state;
pub mod upload_settings;
pub mod volume_space;
pub mod welcome;
pub mod workspace;

pub use audio_buffers::{JsonBufferSizeStore, AUDIO_BUFFERS_FILE};
pub use audio_routing::{
    AudioRoutingFileError, JsonAudioPresetCodec, JsonAudioRoutingRepository, JsonEffectPresetFiles,
    OpenedAudioRouting, AUDIO_ROUTING_FILE,
};
pub use automation::{JsonAutomationStore, JsonRulesFiles, OpenedAutomation, AUTOMATION_FILE};
pub use browser_switch::{JsonBrowserSwitch, BROWSER_SWITCH_FILE};
pub use clip_book::{FsClipBook, FsClipFiles, CLIP_BOOK_FILE};
pub use clip_import::FsOtherProgramClips;
pub use credentials::OsCredentialStore;
pub use destinations::{DestinationFileError, JsonDestinationRepository, Opened};
pub use emergency_reserve::FsEmergencyReserve;
pub use folder_check::FsFolderCheck;
pub use library_index::{FsLibraryIndex, LIBRARY_INDEX_FILE};
pub use oauth_providers::{load_oauth_providers, OAuthProvidersFileError, OAUTH_PROVIDERS_FILE};
pub use paths::config_dir;
pub use preferences::{JsonPreferencesStore, OpenedPreferences, PreferencesFileError};
pub use profile_import::ObsStudioProfiles;
pub use removed_destinations::{FileRemovedDestinations, REMOVED_DESTINATIONS_FILE};
pub use scenes::{JsonSceneFiles, JsonSceneRepository, OpenedScenes, SceneFileError};
pub use screenshot::FsScreenshotWriter;
pub use screenshot_library::FsScreenshotLibrary;
pub use settings_archive::{apply_pending, FsSettingsArchive, PENDING_SETTINGS_FILE};
pub use source_recordings::{JsonSourceRecordings, OpenedSourceRecordings, SOURCE_RECORDINGS_FILE};
pub use studio_state::{JsonStudioStateStore, OpenedStudioState, STUDIO_STATE_FILE};
pub use upload_settings::{JsonUploadSettingsStore, OpenedUploadSettings, UPLOAD_SETTINGS_FILE};
pub use volume_space::FsVolumeSpace;

/// Placeholder for the storage facade.
#[derive(Debug, Default)]
pub struct Storage;

#[cfg(test)]
mod test_support {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    /// A directory under the system temporary directory, unique to this
    /// process and test, removed when dropped.
    #[derive(Debug)]
    pub(crate) struct TempDir(PathBuf);

    impl TempDir {
        pub(crate) fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "openrecord-storage-{label}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            // A leftover from an earlier run with the same pid.
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        pub(crate) fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
