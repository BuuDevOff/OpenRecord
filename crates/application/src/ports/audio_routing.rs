//! Persistence of the audio routing (ADR-0021, TASK.md 6.1o and 6.1x).
//!
//! The repository keeps one [`AudioRoutingState`]: the routing document
//! and the user's presets. The codec turns a single preset into bytes
//! that can be exported to a file and imported on another machine.
//! Adapters return only states whose document passes
//! [`openrecord_domain::audio_routing::validate`]; a stored state that
//! does not is treated as corrupt by the adapter.

use openrecord_domain::audio_routing::{AudioRoutingState, RoutingPreset};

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
