//! Persistence of the audio routing (ADR-0021, TASK.md 6.1o and 6.1x).
//!
//! The repository keeps one [`AudioRoutingState`]: the routing document
//! and the user's presets. The codec turns a single preset into bytes
//! that can be exported to a file and imported on another machine.
//! Adapters return only states whose document passes
//! [`openrecord_domain::audio_routing::validate`]; a stored state that
//! does not is treated as corrupt by the adapter.

use std::path::{Path, PathBuf};

use openrecord_domain::audio_routing::{AudioRoutingState, EffectPreset, RoutingPreset};

use crate::errors::ApplicationError;

/// Storage of the audio routing state.
pub trait AudioRoutingRepository: Send + Sync {
    /// The stored state. With nothing stored, the default state
    /// ([`AudioRoutingState::default`]): six tracks, Desktop Audio into
    /// the Master bus, the Master bus into track 1.
    fn load(&self) -> Result<AudioRoutingState, ApplicationError>;

    /// Replace the stored state. Either the whole state is stored or the
    /// previous one is kept.
    fn save(&self, state: &AudioRoutingState) -> Result<(), ApplicationError>;
}

/// Export format of one routing preset.
pub trait AudioPresetCodec: Send + Sync {
    /// The bytes of `preset`.
    fn encode(&self, preset: &RoutingPreset) -> Result<Vec<u8>, ApplicationError>;

    /// The preset in `bytes`. Its document may still fail validation;
    /// the caller checks it.
    fn decode(&self, bytes: &[u8]) -> Result<RoutingPreset, ApplicationError>;
}

/// Effect preset files the user picks, for export and import (TASK.md
/// 6.7g, ADR-0071).
///
/// `read` treats every file as untrusted: it checks the size, the format,
/// the version and that the preset is well formed
/// ([`EffectPreset::is_well_formed`]), and never changes the file. Calls
/// may block on the disk.
pub trait EffectPresetFiles: Send + Sync {
    /// Read the effect preset file at `path`.
    fn read(&self, path: &Path) -> Result<EffectPreset, ApplicationError>;

    /// Write `preset` to `path`, replacing it atomically.
    fn write(&self, path: &Path, preset: &EffectPreset) -> Result<(), ApplicationError>;

    /// The directory a file dialog should open in, if any.
    fn suggested_directory(&self) -> Option<PathBuf>;

    /// Why export and import are unavailable in this build, or `None`
    /// when they work.
    fn unavailable_reason(&self) -> Option<String> {
        None
    }
}
