//! Where the keyboard has each letter, digit and function key, and how
//! macOS writes a chord.

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2::MainThreadMarker;
use objc2_core_foundation::{CFData, CFRetained, CFString, CFType};
use openrecord_application::ports::global_hotkeys::{Chord, ChordKey};

/// The keys of the main block have the first codes; the keypad's follow,
/// which are other keys.
const MAIN_KEYS: u16 = 51;

/// `kVK_F1` to `kVK_F20`. Apple keyboards have no more.
const FUNCTIONS: [u16; 20] = [
    0x7a, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6d, 0x67, 0x6f, 0x69, 0x6b, 0x71, 0x6a,
    0x40, 0x4f, 0x50, 0x5a,
];

/// `cmdKey`, `shiftKey`, `optionKey` and `controlKey` of Carbon.
mod modifier {
    pub const COMMAND: u32 = 1 << 8;
    pub const SHIFT: u32 = 1 << 9;
    pub const OPTION: u32 = 1 << 11;
    pub const CONTROL: u32 = 1 << 12;
}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: &'static CFString;
    fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> Option<NonNull<CFType>>;
    fn TISGetInputSourceProperty(source: &CFType, key: &CFString) -> *const CFData;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const c_void,
        key: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead_keys: *mut u32,
        room: usize,
        length: *mut usize,
        text: *mut u16,
    ) -> i32;
}

/// What each key of the main block types, by itself and with Shift.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Layout([Vec<Option<char>>; 2]);

impl Layout {
    /// The user's layout, or the last one with Latin letters when it has
    /// none, as macOS itself does for its menus.
    pub(super) fn current(_main: MainThreadMarker) -> Self {
        let nothing = Self([Vec::new(), Vec::new()]);
        // SAFETY: on the main thread, as this call needs; it gives a
        // reference to release, or null.
        let source = unsafe { TISCopyCurrentASCIICapableKeyboardLayoutInputSource() };
        let Some(source) = source else {
            return nothing;
        };
        // SAFETY: the reference just given is ours.
        let source: CFRetained<CFType> = unsafe { CFRetained::from_raw(source) };
        // SAFETY: a valid source and a property of it, whose value is data
        // or null and lives as long as the source.
        let data = unsafe {
            TISGetInputSourceProperty(&source, kTISPropertyUnicodeKeyLayoutData).as_ref()
        };
        let Some(data) = data else {
            return nothing;
        };
        let layout = data.byte_ptr();
        // SAFETY: no arguments.
        let keyboard = u32::from(unsafe { LMGetKbdType() });
        // `(shiftKey >> 8) & 0xff`, as `UCKeyTranslate` takes modifiers.
        Self([0, modifier::SHIFT >> 8].map(|modifiers| {
            (0..MAIN_KEYS)
                .map(|key| typed(layout.cast(), keyboard, key, modifiers))
                .collect()
        }))
    }

    /// The key and Carbon's modifiers of `chord`.
    pub(super) fn place(&self, chord: Chord) -> Option<(u16, u32)> {
        if !chord.is_allowed() {
            return None;
        }
        let held = chord.modifiers;
        let modifiers = [
            (held.platform, modifier::COMMAND),
            (held.shift, modifier::SHIFT),
            (held.alt, modifier::OPTION),
            (held.control, modifier::CONTROL),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .fold(0, |all, (_, bit)| all | bit);
        let key = match chord.key {
            ChordKey::Letter(letter) => self.key_of(char::from(letter.to_ascii_lowercase()))?,
            ChordKey::Digit(digit) => self.key_of(char::from(b'0' + digit))?,
            ChordKey::Function(number) => *FUNCTIONS.get(usize::from(number) - 1)?,
        };
        Some((key, modifiers))
    }

    /// The key that types `wanted`, by itself before with Shift: a French
    /// keyboard has its digits there.
    fn key_of(&self, wanted: char) -> Option<u16> {
        let key = self
            .0
            .iter()
            .find_map(|keys| keys.iter().position(|typed| *typed == Some(wanted)))?;
        u16::try_from(key).ok()
    }
}

/// The one character `key` types with `modifiers`, if it is one.
fn typed(layout: *const c_void, keyboard: u32, key: u16, modifiers: u32) -> Option<char> {
    /// `kUCKeyActionDown`.
    const DOWN: u16 = 0;
    /// `kUCKeyTranslateNoDeadKeysMask`.
    const NO_DEAD_KEYS: u32 = 1;
    let mut dead_keys = 0;
    let mut text = [0_u16; 4];
    let mut length = 0;
    // SAFETY: `layout` is the data of a keyboard layout, alive through the
    // caller; the rest are valid places, `text` of the length given.
    let code = unsafe {
        UCKeyTranslate(
            layout,
            key,
            DOWN,
            modifiers,
            keyboard,
            NO_DEAD_KEYS,
            &raw mut dead_keys,
            text.len(),
            &raw mut length,
            text.as_mut_ptr(),
        )
    };
    if code != 0 || length != 1 {
        return None;
    }
    char::from_u32(u32::from(text[0]))
}

/// The chord as macOS writes it in its menus, for example "⌃⇧R".
pub(super) fn trigger(chord: Chord) -> String {
    let held = chord.modifiers;
    let signs: String = [
        (held.control, '⌃'),
        (held.alt, '⌥'),
        (held.shift, '⇧'),
        (held.platform, '⌘'),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, sign)| sign)
    .collect();
    match chord.key {
        ChordKey::Letter(letter) => format!("{signs}{}", char::from(letter)),
        ChordKey::Digit(digit) => format!("{signs}{digit}"),
        ChordKey::Function(number) => format!("{signs}F{number}"),
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::global_hotkeys::Modifiers;

    use super::*;

    const CONTROL_SHIFT: Modifiers = Modifiers {
        control: true,
        alt: false,
        shift: true,
        platform: false,
    };

    fn chord(modifiers: Modifiers, key: ChordKey) -> Chord {
        Chord { modifiers, key }
    }

    #[test]
    fn a_chord_is_where_the_layout_has_its_letter_or_digit() {
        let typed = |text: &str| text.chars().map(Some).collect::<Vec<_>>();
        let french = Layout([typed("q&a"), typed("Q1A")]);
        let place = |key| french.place(chord(CONTROL_SHIFT, key));
        let both = 0x1000 | 0x200;
        assert_eq!(place(ChordKey::Letter(b'A')), Some((2, both)));
        assert_eq!(place(ChordKey::Digit(1)), Some((1, both)));
        assert_eq!(place(ChordKey::Function(5)), Some((0x60, both)));
        assert_eq!(place(ChordKey::Letter(b'Z')), None);
        assert_eq!(place(ChordKey::Function(21)), None, "no such key");
        let plain = chord(Modifiers::default(), ChordKey::Letter(b'A'));
        assert_eq!(french.place(plain), None);
    }

    #[test]
    fn a_chord_is_written_as_in_the_menus() {
        assert_eq!(trigger(chord(CONTROL_SHIFT, ChordKey::Letter(b'R'))), "⌃⇧R");
        let all = Modifiers {
            alt: true,
            platform: true,
            ..CONTROL_SHIFT
        };
        assert_eq!(trigger(chord(all, ChordKey::Function(9))), "⌃⌥⇧⌘F9");
    }
}
