//! The sound an audio source gives, block by block (ADR-0342).
//!
//! Open Record asks ahead of time with [`PluginMedia::want_sound`] and
//! takes each block with [`PluginMedia::take_sound`] when it is due.
//! Neither waits for the plugin. At most [`MAX_SOUNDS`] blocks are asked
//! or kept, so a plugin that is late fills nothing: whoever needed a
//! block plays silence and counts it with [`PluginMedia::missed_sound`].

use std::time::Instant;

use super::{send, MediaError, PluginMedia, State};
use crate::protocol::media::{samples_from_bytes, sound_bytes};
use crate::protocol::{HostMessage, ProtocolError};

/// Blocks a plugin may have to give before the next is not asked, and
/// blocks given that may wait to be taken.
pub const MAX_SOUNDS: usize = 8;

/// The loudest sample kept, +12 dB above full scale: what a mix may send
/// is kept, a plugin's mistake does not deafen anybody.
const LOUDEST: f32 = 4.0;

/// One block of a plugin's sound.
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    /// Samples per second.
    pub sample_rate: u32,
    /// Channels, interleaved in `samples`.
    pub channels: u8,
    /// The samples, all finite and within 12 dB of full scale; none when
    /// the block is silent.
    pub samples: Vec<f32>,
}

impl PluginMedia {
    /// Ask for the next `ms` milliseconds of the plugin's sound. The
    /// number to take them with.
    ///
    /// # Errors
    ///
    /// [`MediaError::Behind`] while [`MAX_SOUNDS`] blocks are asked and
    /// not given: nothing more is asked then.
    pub fn want_sound(&self, ms: u32) -> Result<u64, MediaError> {
        let mut state = self.state();
        let wire = state.wire.as_ref().ok_or(MediaError::NotRunning)?;
        if !wire.roles.sounds {
            return Err(MediaError::NotTaken);
        }
        if state.sounds.len() >= MAX_SOUNDS {
            return Err(MediaError::Behind);
        }
        let seq = state.seq + 1;
        send(&wire.outbound, HostMessage::MakeSound { seq, ms }.into())?;
        state.seq = seq;
        state.sounds.push_back((seq, ms, Instant::now()));
        Ok(seq)
    }

    /// The block asked for as `seq`, forgetting those given before it;
    /// `None` while the plugin makes it.
    ///
    /// # Errors
    ///
    /// [`MediaError::NotRunning`] when it will not come: the plugin that
    /// was asked stopped, or the block was taken or left too long.
    pub fn take_sound(&self, seq: u64) -> Result<Option<Sound>, MediaError> {
        let mut state = self.state();
        if let Some(at) = state.given.iter().position(|(given, _)| *given == seq) {
            // Those before it were late: whoever takes this one went on.
            return Ok(state.given.drain(..=at).next_back().map(|(_, sound)| sound));
        }
        if state.sounds.iter().any(|(asked, _, _)| *asked == seq) {
            Ok(None)
        } else {
            Err(MediaError::NotRunning)
        }
    }

    /// Count a block that had not come when it was due.
    pub fn missed_sound(&self) {
        self.state().missed += 1;
    }

    /// How many blocks had not come when they were due, over every
    /// process of the plugin since Open Record started.
    #[must_use]
    pub fn missed_sounds(&self) -> u64 {
        self.state().missed
    }
}

/// The bytes of a block that answers `seq`: exactly what was asked, or
/// none for a silent one.
pub(super) fn payload_of(
    state: &State,
    seq: u64,
    sample_rate: u32,
    channels: u8,
    bytes: u32,
) -> Result<u32, ProtocolError> {
    state
        .sounds
        .front()
        .filter(|(asked, _, _)| *asked == seq)
        .and_then(|(_, ms, _)| sound_bytes(sample_rate, channels, *ms))
        .filter(|&whole| bytes == whole || bytes == 0)
        .map(|_| bytes)
        .ok_or(ProtocolError::Malformed)
}

/// Keep the block that answers `seq`, unless its process was stopped
/// meanwhile.
pub(super) fn deliver(state: &mut State, seq: u64, sample_rate: u32, channels: u8, payload: &[u8]) {
    if state
        .sounds
        .front()
        .is_none_or(|(asked, _, _)| *asked != seq)
    {
        return;
    }
    state.sounds.pop_front();
    let mut samples = samples_from_bytes(payload);
    for sample in &mut samples {
        *sample = sample.clamp(-LOUDEST, LOUDEST);
    }
    state.given.push_back((
        seq,
        Sound {
            sample_rate,
            channels,
            samples,
        },
    ));
    // Blocks nobody took: they were late.
    while state.given.len() > MAX_SOUNDS {
        state.given.pop_front();
    }
}

#[cfg(test)]
#[path = "sound_tests.rs"]
mod tests;
