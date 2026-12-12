//! Open Record — persistence adapters.
//!
//! Stores versioned settings (atomic writes, migrations, backup, reset),
//! credentials (OS keystore: DPAPI, Secret Service / libsecret, Keychain)
//! and the recording library index.
//!
//! See `TASK.md` section 3 (Settings) and section 8 (library).
//!
//! Implemented so far (ADR-0014):
//!
//! - [`paths`]: the per-user configuration directory;
//! - [`destinations`]: the user's streaming destinations in a versioned
//!   JSON file, written atomically;
//! - [`credentials`]: stream keys and tokens in the operating system's
//!   credential store;
//! - [`audio_routing`]: the audio routing document and its presets in a
//!   versioned JSON file, and the preset export format (ADR-0021).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod atomic;
pub mod audio_routing;
pub mod credentials;
pub mod destinations;
mod file_claim;
pub mod paths;

pub use audio_routing::{
    AudioRoutingFileError, JsonAudioPresetCodec, JsonAudioRoutingRepository, OpenedAudioRouting,
    AUDIO_ROUTING_FILE,
};
pub use credentials::OsCredentialStore;
pub use destinations::{DestinationFileError, JsonDestinationRepository, Opened};
pub use paths::config_dir;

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
