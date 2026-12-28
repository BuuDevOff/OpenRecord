//! The notice and the sound of a saved clip, over the game (`TASK.md`
//! 18.1b, ADR-0364).
//!
//! [`SystemClipSignals`] implements [`ClipSignals`]: a thread of its own
//! draws a small card with the logo in a window above the others, which
//! takes neither the focus nor a click, on the display of the window in
//! front. The card slides in and fades, stands still, and leaves the same
//! way, [`SHOWN_FOR`] in all; it only shows and goes when the system asks
//! for no animations. It is drawn on the processor, and only while it
//! moves. The window is destroyed at its end: nothing runs and no picture
//! is held between two clips. The sound is made here once, two short notes, and played on
//! the default output.
//!
//! A game in exclusive full screen can hide the window. A screen capture
//! holds both like anything else on the display: the caller decides when
//! they may show and play.
//!
//! On Linux and macOS a window of Open Record above a full-screen game is
//! not something a program can count on: Wayland and macOS leave that to
//! the desktop, which has its own way to say something over what is in
//! front. The card is there a notification ([`crate::toast`], ADR-0397),
//! muted, that takes neither the focus nor the keys and is taken back
//! after [`SHOWN_FOR`]. The desktop decides where it shows, and whether:
//! "do not disturb" hides it. Where there is no notification service, or
//! macOS was not allowed to show any, [`ClipSignals::show`] says so and the
//! window tells it. The same sound is played through the sound server
//! (PulseAudio or PipeWire), or AVFoundation on macOS.

use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::OnceLock;
use std::time::Duration;

use openrecord_application::ports::clip_notice::{ClipNews, ClipSignals};
use tracing::warn;

#[cfg(any(windows, test))]
mod card;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(test, target_os = "linux", target_os = "macos"))]
mod notification;
#[cfg(windows)]
mod win32;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(target_os = "macos")]
use macos as system;

/// How long a notice shows, with its entrance and its exit.
pub const SHOWN_FOR: Duration = Duration::from_millis(2_500);

/// Notices waiting for the thread; one more is dropped.
const QUEUE: usize = 4;

/// Samples per second of the sound.
const RATE: u32 = 44_100;

/// Length of each of its two notes.
const NOTE: f32 = 0.11;

/// Peak of the sound: quiet beside a game.
const LEVEL: f32 = 0.18;

/// The notice and the sound of a saved clip.
#[derive(Debug, Default)]
pub struct SystemClipSignals {
    queue: OnceLock<Option<SyncSender<ClipNews>>>,
}

impl SystemClipSignals {
    /// Shows and plays nothing yet, and starts no thread until the first
    /// notice.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn queue(&self) -> Option<&SyncSender<ClipNews>> {
        self.queue
            .get_or_init(|| {
                if !cfg!(any(windows, target_os = "linux", target_os = "macos")) {
                    return None;
                }
                let (send, receive) = sync_channel(QUEUE);
                std::thread::Builder::new()
                    .name("openrecord-clip-notice".into())
                    .spawn(move || show_each(&receive))
                    .map_err(|error| warn!(%error, "no thread for the clip notices"))
                    .ok()
                    .map(|_| send)
            })
            .as_ref()
    }
}

impl ClipSignals for SystemClipSignals {
    fn show(&self, news: &ClipNews) -> bool {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if !system::can_show() {
            return false;
        }
        self.queue()
            .is_some_and(|queue| queue.try_send(news.clone()).is_ok())
    }

    fn play(&self, saved: bool) {
        #[cfg(windows)]
        win32::play(sound(saved));
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        system::play(sound(saved));
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        let _ = sound(saved);
    }
}

/// Show each notice of `queue`, a newer one in place of the one shown,
/// until its sender goes.
fn show_each(queue: &Receiver<ClipNews>) {
    while let Ok(news) = queue.recv() {
        #[cfg(windows)]
        win32::show(news, SHOWN_FOR, queue);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Some(mut card) = system::Card::open() {
            notification::show(&mut card, news, SHOWN_FOR, queue);
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        drop(news);
    }
}

/// The sound of a clip that was `saved` (two rising notes) or was not (two
/// falling ones), as a WAV file. Made once.
fn sound(saved: bool) -> &'static [u8] {
    static SAVED: OnceLock<Vec<u8>> = OnceLock::new();
    static FAILED: OnceLock<Vec<u8>> = OnceLock::new();
    if saved {
        SAVED.get_or_init(|| wav(&notes([880.0, 1_318.5])))
    } else {
        FAILED.get_or_init(|| wav(&notes([440.0, 311.1])))
    }
}

/// `pitches` one after the other, each coming in fast and dying away.
fn notes(pitches: [f32; 2]) -> Vec<i16> {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let (rate, count) = (RATE as f32, (RATE as f32 * NOTE) as u16);
    pitches
        .into_iter()
        .flat_map(|pitch| {
            (0..count).map(move |at| {
                let time = f32::from(at) / rate;
                let attack = (time / 0.004).min(1.0);
                let fade = 1.0 - f32::from(at) / f32::from(count);
                let wave = (std::f32::consts::TAU * pitch * time).sin();
                #[allow(clippy::cast_possible_truncation)]
                let sample = (wave * attack * fade * fade * LEVEL * f32::from(i16::MAX)) as i16;
                sample
            })
        })
        .collect()
}

/// Length of the header [`wav`] writes.
const HEADER: usize = 44;

/// Run `play` on a thread of its own: playing takes as long as the sound.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn on_a_thread(play: impl FnOnce() + Send + 'static) {
    let started = std::thread::Builder::new()
        .name("openrecord-clip-sound".into())
        .spawn(play);
    if let Err(error) = started {
        warn!(%error, "no thread for the sound of a clip");
    }
}

/// `samples` as a mono 16-bit WAV file.
fn wav(samples: &[i16]) -> Vec<u8> {
    let bytes = u32::try_from(samples.len() * 2).unwrap_or(0);
    let mut file = Vec::with_capacity(HEADER + samples.len() * 2);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(36 + bytes).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    file.extend_from_slice(&16_u32.to_le_bytes());
    // PCM, one channel.
    file.extend_from_slice(&1_u16.to_le_bytes());
    file.extend_from_slice(&1_u16.to_le_bytes());
    file.extend_from_slice(&RATE.to_le_bytes());
    file.extend_from_slice(&(RATE * 2).to_le_bytes());
    file.extend_from_slice(&2_u16.to_le_bytes());
    file.extend_from_slice(&16_u16.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&bytes.to_le_bytes());
    for sample in samples {
        file.extend_from_slice(&sample.to_le_bytes());
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sounds_are_short_quiet_wav_files() {
        for saved in [true, false] {
            let file = sound(saved);
            assert_eq!((&file[..4], &file[8..16]), (&b"RIFF"[..], &b"WAVEfmt "[..]));
            let length = u32::from_le_bytes(file[40..44].try_into().unwrap());
            assert_eq!(file.len(), 44 + length as usize);
            let seconds = f64::from(length) / f64::from(RATE * 2);
            assert!((0.1..0.5).contains(&seconds), "{seconds}");
            let samples: Vec<i16> = file[44..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| i16::from_le_bytes(*pair))
                .collect();
            let peak = samples.iter().map(|sample| sample.unsigned_abs()).max();
            assert!(peak.is_some_and(|peak| (1_000..8_000).contains(&peak)));
            // No click at either end.
            assert_eq!(samples[0], 0);
            assert!(samples.last().unwrap().unsigned_abs() < 50);
        }
        assert_ne!(sound(true), sound(false));
    }
}
