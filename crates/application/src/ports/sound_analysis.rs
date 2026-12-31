//! Port over the analysis of the sounds of the mixer (ADR-0459): what a
//! plugin that draws them is told, without the sound itself.
//!
//! Whoever listens gives a [`SoundListener`] and keeps the [`Listening`]
//! handed back: dropping it stops. A listener that is not ready is passed
//! by; nothing waits for it and nothing is kept for later.

use std::fmt;
use std::sync::Arc;

use thiserror::Error;

use super::sound_choices::SoundChoice;

/// What is asked of a sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnalysisWanted {
    /// The sound.
    pub sound: SoundChoice,
    /// How many bands for each side.
    pub bands: u16,
    /// How many points of the wave.
    pub wave: u16,
    /// How many times a second at most, 1 or more.
    pub per_second: u8,
}

/// What was heard of a sound. Sides are left then right; a level is 0 to
/// 65535 for full scale.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SoundHeard {
    /// When its last sample was heard, in microseconds of the media clock.
    pub time_us: u64,
    /// The highest sample since what was heard before, clipped at full
    /// scale.
    pub peak: [u16; 2],
    /// The level (RMS) over the last 50 ms.
    pub rms: [u16; 2],
    /// The bands of the left, low to high, then those of the right: 0 for
    /// -90 dBFS or less, 65535 for full scale, evenly in decibels.
    pub bands: Vec<u16>,
    /// The wave, both sides mixed: 32768 is silence.
    pub wave: Vec<u16>,
}

/// Is told what was heard, on the thread of the analysis.
pub trait SoundListener: Send + Sync + fmt::Debug {
    /// Take `heard`, or return `false` when what came before is not taken
    /// yet: something newer comes at the next turn. Must not wait.
    fn heard(&self, heard: SoundHeard) -> bool;
}

/// A sound being listened to, until dropped.
pub trait Listening: Send + fmt::Debug {}

/// Why a sound is not listened to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum AnalysisError {
    /// As many different sounds as there may be are listened to already.
    #[error("too many different sounds are listened to")]
    TooManySounds,
    /// This build analyses no sound, or its thread did not start.
    #[error("no sound can be analysed")]
    Unavailable,
}

/// Analyses the sounds of the mixer for whoever listens.
pub trait SoundAnalysis: Send + Sync + fmt::Debug {
    /// Tell `listener` what is heard, until the handle is dropped. A sound
    /// the mixer has not, or not yet, is listened to as soon as it has it.
    ///
    /// # Errors
    ///
    /// Why it is not.
    fn listen(
        &self,
        wanted: AnalysisWanted,
        listener: Arc<dyn SoundListener>,
    ) -> Result<Box<dyn Listening>, AnalysisError>;
}

/// Hears nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoSoundAnalysis;

impl SoundAnalysis for NoSoundAnalysis {
    fn listen(
        &self,
        _: AnalysisWanted,
        _: Arc<dyn SoundListener>,
    ) -> Result<Box<dyn Listening>, AnalysisError> {
        Err(AnalysisError::Unavailable)
    }
}
