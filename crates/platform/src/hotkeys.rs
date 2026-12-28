//! Global hotkeys: shortcuts that work while another application has the
//! focus (ADR-0065, ADR-0248).
//!
//! On Windows, [`SystemGlobalHotkeys`] registers each chord with
//! `RegisterHotKey` on a thread of its own that runs a message loop. The
//! hot keys are bound to that thread's message queue, not to a window:
//! nothing is shown, not even a message-only window. A chord with the
//! Windows key, or F12, is refused without asking the system, which
//! reserves them; a chord the system refuses reads as taken by another
//! program, the cause `RegisterHotKey`'s page gives. Dropping the
//! registration posts `WM_QUIT` to the thread, which unregisters every
//! chord and exits before the drop returns, so the next registration
//! finds the chords free.
//!
//! On Linux (ADR-0397), an X11 desktop grabs the chords and a Wayland one
//! is asked for them through its portal, where it has one. On macOS, Carbon
//! registers them on the main thread. The errors and the states mean the
//! same everywhere; which chords are refused is each system's own.

#![cfg_attr(not(windows), allow(dead_code))]

use std::sync::{Arc, Mutex, PoisonError};

use openrecord_application::ports::global_hotkeys::{
    Chord, ChordKey, GlobalHotkeys, HotkeyBinding, HotkeyError, HotkeyId, HotkeyRegistration,
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod win32;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(target_os = "macos")]
use macos as system;
#[cfg(windows)]
use win32 as system;

/// Presses queued before the oldest is read; later ones are dropped.
const PRESS_QUEUE: usize = 32;

/// The highest identifier an application may give `RegisterHotKey`.
const LAST_APPLICATION_ID: u16 = 0xBFFF;

/// `MOD_ALT`, `MOD_CONTROL`, `MOD_SHIFT` and `MOD_NOREPEAT` of
/// `RegisterHotKey`.
mod modifier {
    pub const ALT: u32 = 0x0001;
    pub const CONTROL: u32 = 0x0002;
    pub const SHIFT: u32 = 0x0004;
    pub const NO_REPEAT: u32 = 0x4000;
}

// The plan of a registration on Windows; the tests run it everywhere.

/// One chord as `RegisterHotKey` takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Planned {
    id: HotkeyId,
    /// `MOD_*` flags, with `MOD_NOREPEAT` so that a held key fires once.
    modifiers: u32,
    /// The virtual-key code.
    key: u32,
    /// The chord as Windows users read it.
    trigger: String,
}

/// What the adapter does with `binding`: the chord to register, or `None`
/// when it refuses it without asking the system. Refused: a chord the
/// port does not allow, one with the Windows key, F12 with any modifiers
/// and an identifier above `0xBFFF`.
fn plan(binding: &HotkeyBinding) -> Option<Planned> {
    let chord = binding.chord;
    if !chord.is_allowed()
        || chord.modifiers.platform
        || chord.key == ChordKey::Function(12)
        || binding.id.0 > LAST_APPLICATION_ID
    {
        return None;
    }
    let held = chord.modifiers;
    let modifiers = [
        (held.alt, modifier::ALT),
        (held.control, modifier::CONTROL),
        (held.shift, modifier::SHIFT),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .fold(modifier::NO_REPEAT, |flags, (_, flag)| flags | flag);
    Some(Planned {
        id: binding.id,
        modifiers,
        key: virtual_key(chord.key),
        trigger: trigger(chord),
    })
}

/// The virtual-key code of `key`: `'A'` to `'Z'` and `'0'` to `'9'` are
/// their ASCII codes, `VK_F1` (0x70) to `VK_F24` (0x87) follow on.
fn virtual_key(key: ChordKey) -> u32 {
    match key {
        ChordKey::Letter(letter) => u32::from(letter),
        ChordKey::Digit(digit) => u32::from(b'0') + u32::from(digit),
        ChordKey::Function(number) => 0x70 + u32::from(number) - 1,
    }
}

/// The chord as Windows and Linux users read it, for example
/// "Ctrl+Shift+R".
fn trigger(chord: Chord) -> String {
    let held = chord.modifiers;
    let mut parts: Vec<String> = [
        (held.platform, "Super"),
        (held.control, "Ctrl"),
        (held.alt, "Alt"),
        (held.shift, "Shift"),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, name)| name.to_owned())
    .collect();
    parts.push(match chord.key {
        ChordKey::Letter(letter) => char::from(letter).to_string(),
        ChordKey::Digit(digit) => digit.to_string(),
        ChordKey::Function(number) => format!("F{number}"),
    });
    parts.join("+")
}

/// Registers hotkeys with the system. One registration at a time.
#[derive(Debug, Clone, Default)]
pub struct SystemGlobalHotkeys {
    /// Whether a registration is alive.
    busy: Arc<Mutex<bool>>,
}

impl SystemGlobalHotkeys {
    /// The adapter; it registers nothing until asked.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl GlobalHotkeys for SystemGlobalHotkeys {
    fn register(&self, bindings: &[HotkeyBinding]) -> Result<HotkeyRegistration, HotkeyError> {
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        {
            {
                let mut busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
                if *busy {
                    return Err(HotkeyError::Busy);
                }
                *busy = true;
            }
            // Not locked meanwhile: a desktop may wait for its user.
            let free = |busy: &Mutex<bool>| {
                *busy.lock().unwrap_or_else(PoisonError::into_inner) = false;
            };
            let freed = Arc::clone(&self.busy);
            let registration = system::register(bindings, move || free(&freed));
            if registration.is_err() {
                free(&self.busy);
            }
            registration
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            let _ = bindings;
            Err(HotkeyError::Unavailable)
        }
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::global_hotkeys::Modifiers;

    use super::*;

    fn binding(id: u16, modifiers: Modifiers, key: ChordKey) -> HotkeyBinding {
        HotkeyBinding {
            id: HotkeyId(id),
            description: "Start or stop recording".into(),
            chord: Chord { modifiers, key },
        }
    }

    const CONTROL_SHIFT: Modifiers = Modifiers {
        control: true,
        alt: false,
        shift: true,
        platform: false,
    };

    #[test]
    fn a_chord_becomes_its_flags_and_virtual_key_without_repeat() {
        let planned = plan(&binding(3, CONTROL_SHIFT, ChordKey::Letter(b'R'))).unwrap();
        assert_eq!(planned.id, HotkeyId(3));
        assert_eq!(planned.modifiers, 0x0002 | 0x0004 | 0x4000);
        assert_eq!(planned.key, u32::from(b'R'));
        assert_eq!(planned.trigger, "Ctrl+Shift+R");

        let alt = Modifiers {
            alt: true,
            ..Modifiers::default()
        };
        let digit = plan(&binding(4, alt, ChordKey::Digit(7))).unwrap();
        assert_eq!(digit.modifiers, 0x0001 | 0x4000);
        assert_eq!(digit.key, 0x37);
        assert_eq!(digit.trigger, "Alt+7");

        let f1 = plan(&binding(5, Modifiers::default(), ChordKey::Function(1))).unwrap();
        assert_eq!(
            (f1.modifiers, f1.key, f1.trigger.as_str()),
            (0x4000, 0x70, "F1")
        );
        let f24 = plan(&binding(6, CONTROL_SHIFT, ChordKey::Function(24))).unwrap();
        assert_eq!(f24.key, 0x87);
        assert_eq!(f24.trigger, "Ctrl+Shift+F24");
    }

    #[test]
    fn reserved_and_unguarded_chords_are_refused_without_asking_the_system() {
        let win_alt = Modifiers {
            alt: true,
            platform: true,
            ..Modifiers::default()
        };
        for refused in [
            binding(1, win_alt, ChordKey::Letter(b'R')),
            binding(2, CONTROL_SHIFT, ChordKey::Function(12)),
            binding(3, Modifiers::default(), ChordKey::Function(12)),
            binding(4, Modifiers::default(), ChordKey::Letter(b'R')),
            binding(5, CONTROL_SHIFT, ChordKey::Letter(b'r')),
            binding(0xC000, CONTROL_SHIFT, ChordKey::Letter(b'R')),
        ] {
            assert_eq!(plan(&refused), None, "{refused:?}");
        }
        assert!(plan(&binding(0xBFFF, CONTROL_SHIFT, ChordKey::Letter(b'R'))).is_some());
    }

    /// Registers Ctrl+Alt+Shift+F11 with the real system and drops it,
    /// twice. Not run by default: it takes a system-wide chord for a
    /// moment. Run with `cargo test -p openrecord-platform -- --ignored
    /// live_registration`.
    #[cfg(windows)]
    #[test]
    #[ignore = "registers a real system-wide hotkey"]
    fn live_registration_registers_and_releases() {
        use openrecord_application::ports::global_hotkeys::HotkeyState;

        let hotkeys = SystemGlobalHotkeys::new();
        let all = Modifiers {
            control: true,
            alt: true,
            shift: true,
            platform: false,
        };
        let bindings = [binding(1, all, ChordKey::Function(11))];
        for _ in 0..2 {
            let registration = hotkeys.register(&bindings).expect("a registration");
            assert!(matches!(
                hotkeys.register(&bindings),
                Err(HotkeyError::Busy)
            ));
            assert!(matches!(
                registration.states[0].1,
                HotkeyState::Active { .. } | HotkeyState::Taken
            ));
            drop(registration);
        }
    }
}
