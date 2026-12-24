//! Playing a recording or a replay inside Open Record (ADR-0354).
//!
//! The Library tab drives a [`ClipPlayer`]: it opens one file at a time,
//! plays, pauses and seeks, and reads the newest picture and the state,
//! which it never waits for. The service behind it
//! ([`crate::services::clip_player`]) decodes the pictures with a
//! [`VideoFileReader`](super::program::VideoFileReader) and hears the
//! sound through [`ClipSounds`].
//!
//! The sound goes straight to the listening device, never through the
//! audio engine: nothing played here enters a mix, a track or a stream.
//! Paths are user data: none reaches a `Debug` output or a log.

use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use super::program::PreviewFrame;

/// Where the file of a player stands.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ClipPhase {
    /// No file is open.
    #[default]
    Closed,
    /// The file is being opened.
    Opening,
    /// Its pictures can be shown.
    Ready,
    /// It cannot be played, or its reading stopped, for this reason: one
    /// sentence for the user without the path.
    Failed(String),
}

/// The sound of the file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ClipSoundState {
    /// The file has none.
    #[default]
    Silent,
    /// It is heard while the file plays.
    Heard,
    /// The file has one that cannot be heard, for this reason; the
    /// pictures play without it.
    Unheard(String),
}

/// What a player shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClipState {
    /// Where the file stands.
    pub phase: ClipPhase,
    /// Whether it plays.
    pub playing: bool,
    /// Whether it played to its end.
    pub ended: bool,
    /// Where in the file it is.
    pub position: Duration,
    /// How long the file is, when it says.
    pub duration: Option<Duration>,
    /// Width and height of its pictures, in pixels; zero before it is
    /// open.
    pub pixels: (u32, u32),
    /// Its sound.
    pub sound: ClipSoundState,
}

/// Plays one file at a time. Every call but
/// [`wait_closed`](Self::wait_closed) returns at once: the work happens on
/// the player's own threads.
pub trait ClipPlayer: Send + Sync {
    /// Open the file at `path` at its start, paused, in place of the one
    /// open. Its pictures are made to fit `room`, in physical pixels, and
    /// are never enlarged.
    fn open(&self, path: &Path, room: (u32, u32));

    /// Play from where it is, or from the start once it ended.
    fn play(&self);

    /// Stay on the picture shown.
    fn pause(&self);

    /// Go to `at` from the start of the file, playing or paused as before.
    fn seek(&self, at: Duration);

    /// How loud the sound is heard, from 0 to 100. Kept for the files
    /// opened next.
    fn set_volume(&self, percent: u8);

    /// The room for the pictures changed.
    fn set_room(&self, room: (u32, u32));

    /// Close the file. A thread may hold it a moment longer: see
    /// [`wait_closed`](Self::wait_closed).
    fn close(&self);

    /// Wait until no thread holds a file that was closed, or left for
    /// another, so that it can be moved or deleted. Call it from a
    /// background thread. The file open now, if any, stays open.
    fn wait_closed(&self);

    /// What it shows now.
    fn state(&self) -> ClipState;

    /// The newest picture; its sequence number changes with each one.
    fn picture(&self) -> Option<Arc<PreviewFrame>>;
}

/// Opens the sound of files to be heard on the listening device.
pub trait ClipSounds: Send + Sync {
    /// Open the first audio track of the file at `path`. No device is
    /// opened yet.
    ///
    /// # Errors
    ///
    /// Why it cannot be heard, in one sentence for the user that does not
    /// repeat the path.
    fn open(&self, path: &Path) -> Result<Box<dyn ClipSound>, String>;
}

/// What the ear is at, in the sound of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundClock {
    /// The device starts: nothing is heard yet.
    Starting,
    /// This many nanoseconds from the start of the file.
    At(u64),
    /// Nothing more is heard: it is paused, the sound is over, or the
    /// device went away.
    Over,
}

/// The sound of one file.
pub trait ClipSound: Send + fmt::Debug {
    /// Open the default listening device and play from `from_ns`
    /// nanoseconds of the file. Playing already, it starts again from
    /// there.
    ///
    /// # Errors
    ///
    /// Why nothing is heard, in one sentence for the user.
    fn play(&mut self, from_ns: u64) -> Result<(), String>;

    /// Stop, and close the device.
    fn pause(&mut self);

    /// How loud, from 0 to 1.
    fn set_volume(&mut self, volume: f32);

    /// Where the ear is.
    fn clock(&self) -> SoundClock;
}
