//! Limits of a routing document (ADR-0021).
//!
//! They bound what the engine preallocates and what one 10 ms block may
//! cost. The container and encoder limits of the recording tracks are
//! checked by the application layer, not here.

/// Tracks of the six-track document
/// ([`default_document`](super::default_document)).
pub const DEFAULT_TRACKS: usize = 6;

/// Tracks of the document a profile without a stored routing starts
/// with ([`single_track_document`](super::single_track_document),
/// ADR-0471).
pub const STARTING_TRACKS: usize = 1;

/// Most tracks a document may hold.
pub const MAX_TRACKS: usize = 32;

/// Most inputs a document may hold. Equal to the engine's source slots.
pub const MAX_INPUTS: usize = 64;

/// Most nodes (inputs, buses, tracks, processors) a document may hold.
pub const MAX_NODES: usize = 256;

/// Most connections a document may hold.
pub const MAX_CONNECTIONS: usize = 1024;

/// Most destination mixes a document may hold.
pub const MAX_DESTINATION_MIXES: usize = 64;

/// Most buses played on a device of their own. Each takes an engine tap
/// and a device stream (ADR-0323).
pub const MAX_DEVICE_OUTPUTS: usize = 4;

/// Most devices the monitoring bus plays on at once, the first included.
/// Each takes an engine tap and a device stream (ADR-0361).
pub const MAX_MONITOR_DEVICES: usize = 4;

/// Most editor groups.
pub const MAX_GROUPS: usize = 64;

/// Most presets kept next to the document.
pub const MAX_PRESETS: usize = 64;

/// Most effect presets kept next to the document.
pub const MAX_EFFECT_PRESETS: usize = 64;

/// Most effects in one node's chain. Equal to the engine's slots per
/// chain (ADR-0071).
pub const MAX_CHAIN_EFFECTS: usize = 16;

/// Most nodes that may carry an effect chain. Equal to the engine's
/// chain slots (ADR-0071).
pub const MAX_EFFECT_CHAINS: usize = 32;

/// Longest name, in characters.
pub const MAX_NAME_CHARS: usize = 64;

/// Most metadata entries of a track.
pub const MAX_METADATA: usize = 8;

/// Longest metadata value, in characters.
pub const MAX_METADATA_VALUE_CHARS: usize = 256;

/// Highest linear gain (+24 dB). The same bound as the engine's mix plan.
pub const MAX_GAIN: f32 = 15.848_932;

/// Longest sync offset of an input, in milliseconds (ADR-0155). The same
/// bound as the engine's mix plan.
pub const MAX_SYNC_OFFSET_MS: u32 = 1_000;

/// Channels of the largest layout (7.1).
pub const MAX_CHANNELS: u8 = 8;

/// Whether `gain` is a finite linear gain in `0..=MAX_GAIN`.
#[must_use]
pub fn is_valid_gain(gain: f32) -> bool {
    (0.0..=MAX_GAIN).contains(&gain)
}

/// Whether `pan` is a usable stereo pan: in `-1.0..=1.0`, not NaN.
#[must_use]
pub fn is_valid_pan(pan: f32) -> bool {
    (-1.0..=1.0).contains(&pan)
}

/// Whether `name` is usable: not blank, at most [`MAX_NAME_CHARS`]
/// characters, no control character.
#[must_use]
pub fn is_valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= MAX_NAME_CHARS
        && !name.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gains_and_names_are_bounded() {
        assert!(is_valid_gain(0.0));
        assert!(is_valid_gain(MAX_GAIN));
        assert!(!is_valid_gain(-0.1));
        assert!(!is_valid_gain(f32::NAN));
        assert!(!is_valid_gain(f32::INFINITY));
        assert!(is_valid_name("Track 1"));
        assert!(is_valid_name(&"é".repeat(MAX_NAME_CHARS)));
        assert!(!is_valid_name(&"a".repeat(MAX_NAME_CHARS + 1)));
        assert!(!is_valid_name("   "));
        assert!(!is_valid_name("tab\there"));
    }
}
