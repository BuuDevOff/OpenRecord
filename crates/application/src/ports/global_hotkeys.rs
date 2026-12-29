//! Global hotkeys: shortcuts that work while another application has the
//! focus (ADR-0065).
//!
//! Presses only: no release is reported, so push-to-talk is not covered.
//! Which hotkey does what, and where the chords are saved, belong to the
//! Hotkeys page of Settings (`TASK.md` 11.7). [`GlobalHotkeys::register`]
//! may wait for the user in a system dialog: background executor only,
//! never the UI thread.

use std::fmt;
use std::ops::Deref;
use std::sync::{Arc, Mutex, PoisonError};

use crossbeam_channel::{bounded, Receiver, Sender};
use futures::channel::mpsc;
use futures::StreamExt;
use thiserror::Error;

/// Identifies one binding in a registration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct HotkeyId(pub u16);

/// Modifier keys held with the key.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Modifiers {
    /// Control.
    pub control: bool,
    /// Alt, or Option on macOS.
    pub alt: bool,
    /// Shift.
    pub shift: bool,
    /// The Windows key, or Command on macOS.
    pub platform: bool,
}

/// The key pressed with the modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChordKey {
    /// b'A'..=b'Z'
    Letter(u8),
    /// 0..=9
    Digit(u8),
    /// 1..=24
    Function(u8),
}

/// Modifiers and a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Chord {
    /// Modifier keys held.
    pub modifiers: Modifiers,
    /// The key pressed.
    pub key: ChordKey,
}

impl Chord {
    /// At least one of control, alt or platform, or a function key, so
    /// that a plain letter is never taken from every application. The key
    /// must also be within its documented range. Adapters may refuse more:
    /// on Windows, chords with the Windows key and F12, which the system
    /// reserves (ADR-0065).
    #[must_use]
    pub fn is_allowed(&self) -> bool {
        let key_in_range = match self.key {
            ChordKey::Letter(letter) => letter.is_ascii_uppercase(),
            ChordKey::Digit(digit) => digit <= 9,
            ChordKey::Function(number) => (1..=24).contains(&number),
        };
        let guarded = self.modifiers.control
            || self.modifiers.alt
            || self.modifiers.platform
            || matches!(self.key, ChordKey::Function(_));
        key_in_range && guarded
    }
}

/// One hotkey to register.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HotkeyBinding {
    /// Its identifier in the registration.
    pub id: HotkeyId,
    /// What the hotkey does, for the system's own dialogs.
    pub description: String,
    /// The keys.
    pub chord: Chord,
}

/// What became of one binding.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum HotkeyState {
    /// Registered; `trigger` is the chord as the system shows it.
    Active {
        /// The chord as the system shows it, for example "Ctrl+Shift+R".
        trigger: String,
    },
    /// Another application holds the chord.
    Taken,
    /// The system, or the user in a system dialog, refused it.
    Refused,
}

/// Live hotkeys. Dropping it unregisters every one.
pub struct HotkeyRegistration {
    /// What became of each binding, in the order given.
    pub states: Vec<(HotkeyId, HotkeyState)>,
    /// One message per press; bounded, presses past the bound are
    /// dropped.
    pub pressed: PressedHotkeys,
    release: Option<Box<dyn FnOnce() + Send>>,
}

impl HotkeyRegistration {
    /// A registration that runs `release` once, when dropped.
    pub fn new(
        states: Vec<(HotkeyId, HotkeyState)>,
        pressed: PressedHotkeys,
        release: impl FnOnce() + Send + 'static,
    ) -> Self {
        Self {
            states,
            pressed,
            release: Some(Box::new(release)),
        }
    }
}

impl Drop for HotkeyRegistration {
    fn drop(&mut self) {
        if let Some(release) = self.release.take() {
            release();
        }
    }
}

impl fmt::Debug for HotkeyRegistration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HotkeyRegistration")
            .field("states", &self.states)
            .finish_non_exhaustive()
    }
}

/// The sending end of a registration's presses, kept by the adapter
/// while [`HotkeyRegistration::pressed`] holds the other end.
#[derive(Debug, Clone)]
pub struct HotkeyPresses {
    sender: Sender<HotkeyId>,
    wake: Arc<Mutex<mpsc::Sender<()>>>,
}

impl HotkeyPresses {
    /// Queue a press of `id`. `false` when the queue is full, the press
    /// then being dropped, or when the registration is gone.
    pub fn press(&self, id: HotkeyId) -> bool {
        let queued = self.sender.try_send(id).is_ok();
        if queued {
            // After the press is queued, so that the reader finds it. Full:
            // a wake is pending already, and its reader finds this one too.
            let mut wake = self.wake.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = wake.try_send(());
        }
        queued
    }
}

/// The receiving end of a registration's presses: the queue, and what
/// tells that it holds one.
#[derive(Debug)]
pub struct PressedHotkeys {
    queue: Receiver<HotkeyId>,
    wake: Option<PressWake>,
}

impl PressedHotkeys {
    /// What wakes the one reader of the queue; `None` once taken.
    pub fn take_wake(&mut self) -> Option<PressWake> {
        self.wake.take()
    }
}

impl Deref for PressedHotkeys {
    type Target = Receiver<HotkeyId>;

    fn deref(&self) -> &Self::Target {
        &self.queue
    }
}

/// Wakes the reader of the presses, without the registration at hand.
#[derive(Debug)]
pub struct PressWake {
    receiver: mpsc::Receiver<()>,
}

impl PressWake {
    /// Wait until a press was queued since the last call; presses close
    /// together may share one wake. `false` once the adapter gives no more.
    pub async fn next(&mut self) -> bool {
        self.receiver.next().await.is_some()
    }
}

/// A queue of at most `bound` presses: the adapter keeps the sending end,
/// a [`HotkeyRegistration`] the receiving end. An adapter outside this
/// crate makes its channel here.
#[must_use]
pub fn press_channel(bound: usize) -> (HotkeyPresses, PressedHotkeys) {
    let (sender, queue) = bounded(bound);
    // No buffer: the one sender has one slot, where wakes merge.
    let (wake, receiver) = mpsc::channel(0);
    (
        HotkeyPresses {
            sender,
            wake: Arc::new(Mutex::new(wake)),
        },
        PressedHotkeys {
            queue,
            wake: Some(PressWake { receiver }),
        },
    )
}

/// Why hotkeys could not be registered at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum HotkeyError {
    /// This system or session has no way to do it.
    #[error("Global shortcuts are not available here.")]
    Unavailable,
    /// The user must grant a permission first.
    #[error("Global shortcuts need a permission.")]
    NeedsPermission,
    /// A registration is already alive.
    #[error("Global shortcuts are already registered.")]
    Busy,
    /// The system failed.
    #[error("Global shortcuts could not be registered.")]
    Failed,
}

/// Registers hotkeys with the system.
pub trait GlobalHotkeys: Send + Sync {
    /// Register `bindings`. One registration at a time: a second call
    /// while one is alive returns `Busy`.
    fn register(&self, bindings: &[HotkeyBinding]) -> Result<HotkeyRegistration, HotkeyError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(modifiers: Modifiers, key: ChordKey) -> Chord {
        Chord { modifiers, key }
    }

    #[test]
    fn a_chord_needs_a_guarding_modifier_or_a_function_key() {
        let none = Modifiers::default();
        let shift = Modifiers {
            shift: true,
            ..none
        };
        let control = Modifiers {
            control: true,
            ..none
        };
        let alt = Modifiers { alt: true, ..none };
        let platform = Modifiers {
            platform: true,
            ..none
        };
        assert!(!chord(none, ChordKey::Letter(b'R')).is_allowed());
        assert!(!chord(shift, ChordKey::Letter(b'R')).is_allowed());
        assert!(!chord(shift, ChordKey::Digit(1)).is_allowed());
        for guarded in [control, alt, platform] {
            assert!(chord(guarded, ChordKey::Letter(b'R')).is_allowed());
            assert!(chord(guarded, ChordKey::Digit(0)).is_allowed());
        }
        assert!(chord(none, ChordKey::Function(9)).is_allowed());
        assert!(chord(shift, ChordKey::Function(24)).is_allowed());
    }

    #[test]
    fn keys_outside_their_range_are_not_allowed() {
        let control = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        for key in [
            ChordKey::Letter(b'r'),
            ChordKey::Letter(b'@'),
            ChordKey::Letter(b'['),
            ChordKey::Digit(10),
            ChordKey::Function(0),
            ChordKey::Function(25),
        ] {
            assert!(!chord(control, key).is_allowed(), "{key:?}");
        }
        assert!(chord(control, ChordKey::Letter(b'A')).is_allowed());
        assert!(chord(control, ChordKey::Letter(b'Z')).is_allowed());
        assert!(chord(control, ChordKey::Function(1)).is_allowed());
    }

    #[test]
    fn presses_queue_up_to_the_bound_then_drop() {
        let (sender, queue) = press_channel(2);
        assert!(sender.press(HotkeyId(1)));
        assert!(sender.press(HotkeyId(2)));
        assert!(!sender.press(HotkeyId(3)), "past the bound");
        assert_eq!(queue.try_recv(), Ok(HotkeyId(1)));
        assert_eq!(queue.try_recv(), Ok(HotkeyId(2)));
        assert!(queue.try_recv().is_err());
        drop(queue);
        assert!(!sender.press(HotkeyId(1)), "no one listens any more");
    }

    #[test]
    fn a_press_wakes_the_reader_and_every_press_is_there() {
        use std::future::Future;
        use std::pin::pin;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::task::{Context, Poll, Wake, Waker};

        struct Woken(AtomicUsize);
        impl Wake for Woken {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }

        let woken = Arc::new(Woken(AtomicUsize::new(0)));
        let waker = Waker::from(Arc::clone(&woken));
        let mut context = Context::from_waker(&waker);
        let (sender, mut pressed) = press_channel(32);
        let mut wake = pressed.take_wake().unwrap();
        assert!(pressed.take_wake().is_none());
        {
            let mut next = pin!(wake.next());
            assert!(next.as_mut().poll(&mut context).is_pending());
            assert_eq!(woken.0.load(Ordering::SeqCst), 0);
            let clone = sender.clone();
            for id in 0..32 {
                assert!(clone.press(HotkeyId(id)));
            }
            assert_eq!(woken.0.load(Ordering::SeqCst), 1);
            assert_eq!(next.as_mut().poll(&mut context), Poll::Ready(true));
        }
        assert_eq!(pressed.try_iter().count(), 32);
        // A press after the wake was taken wakes again.
        sender.press(HotkeyId(7));
        assert_eq!(pin!(wake.next()).poll(&mut context), Poll::Ready(true));
        assert_eq!(pressed.try_recv(), Ok(HotkeyId(7)));
        drop(sender);
        assert_eq!(pin!(wake.next()).poll(&mut context), Poll::Ready(false));
    }

    #[test]
    fn dropping_a_registration_releases_it() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let released = Arc::new(AtomicBool::new(false));
        let flag = released.clone();
        let (_sender, pressed) = press_channel(1);
        let registration = HotkeyRegistration::new(
            vec![(HotkeyId(1), HotkeyState::Taken)],
            pressed,
            move || flag.store(true, Ordering::SeqCst),
        );
        assert!(format!("{registration:?}").contains("Taken"));
        assert!(!released.load(Ordering::SeqCst));
        drop(registration);
        assert!(released.load(Ordering::SeqCst));
    }
}
