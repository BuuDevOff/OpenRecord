//! A clip's notification and sound on macOS (ADR-0397): Notification
//! Center, and `AVAudioPlayer`, which needs no run loop. This module may use
//! `unsafe`; each block states why it is sound (same policy as ADR-0015).

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use objc2::rc::autoreleasepool;
use objc2::AnyThread as _;
use objc2_avf_audio::AVAudioPlayer;
use objc2_foundation::NSData;
use openrecord_application::ports::clip_notice::ClipNews;
use tracing::debug;

use super::notification::Notification;
use super::on_a_thread;
use crate::toast::macos::{allowed, ask, NotificationCenter};
use crate::toast::ToastsUnavailable;

/// The identifier of the clips' one notification.
const ID: &str = "clip";

/// How long the user has to answer macOS; the answer counts either way.
const ANSWER_WAIT: Duration = Duration::from_secs(60);

/// How long the output may take to start, beside the sound itself.
const MARGIN: Duration = Duration::from_millis(500);

/// Whether macOS shows Open Record's notifications. The first time it was
/// not asked yet, it asks the user, in a notification of its own: this
/// clip is told in the window.
pub(super) fn can_show() -> bool {
    static ASKED: AtomicBool = AtomicBool::new(false);
    match allowed() {
        Ok(()) => true,
        Err(ToastsUnavailable::NotAsked) => {
            if !ASKED.swap(true, Ordering::Relaxed) {
                on_a_thread(|| {
                    let _ = ask(ANSWER_WAIT);
                });
            }
            false
        }
        Err(_) => false,
    }
}

/// The clips' notification.
pub(super) struct Card(NotificationCenter);

impl Card {
    pub(super) fn open() -> Option<Self> {
        NotificationCenter::open().ok().map(Self)
    }
}

impl Notification for Card {
    fn show(&mut self, news: &ClipNews) -> bool {
        self.0.notify(ID, &news.title, &news.detail);
        true
    }

    fn clear(&mut self) {
        self.0.close(ID);
    }
}

/// Play `sound`, a WAV file, on the default output.
pub(super) fn play(sound: &'static [u8]) {
    on_a_thread(move || {
        if !play_to_the_end(sound) {
            debug!("the sound of a clip was not played");
        }
    });
}

fn play_to_the_end(sound: &[u8]) -> bool {
    autoreleasepool(|_| {
        let file = NSData::with_bytes(sound);
        // SAFETY: a new player over a copy of the file, used on this thread
        // only.
        let player = unsafe { AVAudioPlayer::initWithData_error(AVAudioPlayer::alloc(), &file) };
        let Ok(player) = player else {
            return false;
        };
        // SAFETY: as above.
        let (playing, seconds) = unsafe { (player.play(), player.duration()) };
        if playing {
            // The sound ends with its player.
            let length = Duration::try_from_secs_f64(seconds).unwrap_or_default();
            std::thread::sleep(length + MARGIN);
        }
        playing
    })
}

#[cfg(test)]
mod tests {
    use super::super::sound;
    use super::*;

    #[test]
    fn a_program_without_a_bundle_shows_nothing_and_lives() {
        assert!(!can_show());
        assert!(Card::open().is_none());
    }

    #[test]
    #[ignore = "plays a sound on the default output"]
    fn macos_reads_and_plays_the_sound_live() {
        for saved in [true, false] {
            assert!(play_to_the_end(sound(saved)));
        }
    }
}
