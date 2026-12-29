//! Settings kept by another program for this user (ADR-0428).
//!
//! An OBS Studio profile holds its recording and video settings in one
//! file and the key of its stream in another. An adapter reads the first
//! and never opens, lists or names the second. What it gives is only what
//! has a true equal here, by meanings OBS Studio publishes; the rest is
//! named in [`ProfileSettings::left_out`] when the profile holds it.
//!
//! The names of the profiles are the user's own: shown, never logged.

use std::path::PathBuf;

use openrecord_domain::canvas::{FrameRate, Size};
use thiserror::Error;

use super::recorder::RecordingContainer;

/// A profile of another program found on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundProfile {
    /// Its name, as its program shows it.
    pub name: String,
    /// Its settings file.
    pub path: PathBuf,
}

/// A setting that is not brought.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LeftOut {
    /// The container of the recordings: one Open Record does not write.
    Container,
    /// The quality of the recordings: Open Record sets it otherwise.
    RecordingQuality,
    /// The video bitrate: kept elsewhere, or one this encoder does not
    /// take.
    Bitrate,
    /// A picture size the canvas does not take.
    Size,
    /// A frame rate the canvas does not take, or given in a way whose
    /// meaning is not published.
    FrameRate,
    /// A length clips do not take.
    ClipLength,
    /// A stream delay above the largest one.
    Delay,
    /// The bitrate of the sound: set for each track here.
    SoundBitrate,
    /// Splitting the recordings: its units are not published.
    Splitting,
    /// Reconnecting: Open Record has no such setting.
    Reconnect,
}

impl LeftOut {
    /// Every one, in the order they are named.
    pub const ALL: [Self; 10] = [
        Self::Container,
        Self::RecordingQuality,
        Self::Bitrate,
        Self::Size,
        Self::FrameRate,
        Self::ClipLength,
        Self::Delay,
        Self::SoundBitrate,
        Self::Splitting,
        Self::Reconnect,
    ];
}

/// The settings of a profile that have an equal here. `None`: the profile
/// does not say, and nothing is assumed of its program's defaults.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileSettings {
    /// The container of the recordings.
    pub container: Option<RecordingContainer>,
    /// The bitrate of the video, in kbit/s.
    pub bitrate_kbps: Option<u32>,
    /// The size of the pictures recorded and streamed.
    pub size: Option<Size>,
    /// Their frame rate.
    pub frame_rate: Option<FrameRate>,
    /// The length of a replay, in seconds, when the replay buffer is on.
    pub clip_seconds: Option<u32>,
    /// The delay of the stream, in seconds, when it is on.
    pub delay_seconds: Option<u32>,
    /// What the profile holds and is not brought.
    pub left_out: Vec<LeftOut>,
}

/// Why a profile could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ProfileReadError {
    /// The file is gone or closed to this user.
    #[error("The settings of this profile could not be read.")]
    Unreadable,
    /// The file is far larger than settings are.
    #[error("The settings file of this profile is too large.")]
    TooLarge,
    /// The file holds no settings of a profile.
    #[error("This file does not hold the settings of a profile.")]
    NotProfile,
}

/// The profiles of other programs on this computer. Reads the disk: call
/// it from a background thread. Never writes.
pub trait OtherProgramProfiles: Send + Sync {
    /// The profiles found, by name.
    fn found(&self) -> Vec<FoundProfile>;

    /// The settings of `profile`.
    ///
    /// # Errors
    ///
    /// Why it could not be read.
    fn read(&self, profile: &FoundProfile) -> Result<ProfileSettings, ProfileReadError>;
}
