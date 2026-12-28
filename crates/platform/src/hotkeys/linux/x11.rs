//! Global hotkeys on an X11 desktop (ADR-0397): each chord is grabbed on
//! the root windows, over a connection and a thread of its own.
//!
//! X11 grabs a key with an exact set of modifiers, Caps Lock and Num Lock
//! included: each chord is grabbed once for each combination of the locks.
//! The server refuses a chord that another program holds (`BadAccess`).
//! A grab names a key by its place on the keyboard: when the layout
//! changes, the chords are grabbed anew where their letters went.

use std::collections::HashMap;
use std::sync::{mpsc, Arc};
use std::thread;

use openrecord_application::ports::global_hotkeys::{
    press_channel, Chord, ChordKey, HotkeyBinding, HotkeyError, HotkeyId, HotkeyPresses,
    HotkeyRegistration, HotkeyState,
};
use tracing::{debug, info, warn};
use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::xkb::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    ClientMessageEvent, ConnectionExt as _, CreateWindowAux, EventMask, GrabMode, KeyButMask,
    ModMask, Window, WindowClass,
};
use x11rb::protocol::{ErrorKind, Event};
use x11rb::rust_connection::RustConnection;

use super::super::{trigger, PRESS_QUEUE};

/// A key that says nothing for this long was let go, whatever was missed:
/// a held key repeats far sooner.
const LET_GO: u32 = 2_000;

/// Register `bindings` on the display named, `None` for the session's.
/// `freed` runs once they are given back, as the registration is dropped.
pub(super) fn register(
    display: Option<&str>,
    bindings: &[HotkeyBinding],
    freed: impl FnOnce() + Send + 'static,
) -> Result<HotkeyRegistration, HotkeyError> {
    let (x, _) = x11rb::connect(display).map_err(|_| {
        info!("no global shortcuts: the X server was not reached");
        HotkeyError::Unavailable
    })?;
    let x = Arc::new(x);
    let stop = prepare(&x).map_err(|error| failed(&error))?;
    let (sender, queue) = press_channel(PRESS_QUEUE);
    let (ready, states) = mpsc::sync_channel(1);
    let bindings = bindings.to_vec();
    let listener = Arc::clone(&x);
    let thread = thread::Builder::new()
        .name("openrecord-hotkeys".into())
        .spawn(move || {
            let mut grabs = Grabs::new(&listener, &bindings);
            match grabs.take() {
                Ok(states) => {
                    if ready.send(Ok(states)).is_ok() {
                        listen(&mut grabs, &sender, stop);
                    }
                }
                Err(error) => {
                    let _ = ready.send(Err(failed(&error)));
                }
            }
            grabs.release();
        })
        .map_err(|_| HotkeyError::Failed)?;
    let states = states.recv().unwrap_or(Err(HotkeyError::Failed))?;
    Ok(HotkeyRegistration::new(states, queue, move || {
        let woken = x
            .send_event(
                false,
                stop,
                EventMask::NO_EVENT,
                ClientMessageEvent::new(32, stop, x11rb::NONE, [0_u32; 5]),
            )
            .is_ok()
            && x.flush().is_ok();
        // An X server that is gone ended the thread already.
        if woken {
            let _ = thread.join();
        }
        freed();
    }))
}

fn failed(error: &ReplyError) -> HotkeyError {
    warn!(%error, "the X server did not take the global shortcuts");
    HotkeyError::Failed
}

/// Ask the server to say a held key's repeats without releases between
/// them and the changes of the keyboard, and make the window, never shown, whose message ends the thread.
fn prepare(x: &RustConnection) -> Result<Window, ReplyError> {
    let extension = x
        .xkb_use_extension(1, 0)
        .map_err(ReplyError::from)
        .and_then(x11rb::cookie::Cookie::reply)
        .and_then(|_| {
            let flag = xkb::PerClientFlag::DETECTABLE_AUTO_REPEAT;
            let none = xkb::BoolCtrl::default();
            let keyboard = u16::from(xkb::ID::USE_CORE_KBD);
            x.xkb_per_client_flags(keyboard, flag, flag, none, none, none)?
                .reply()?;
            // A client of the extension hears of a new layout through it.
            let changes = xkb::EventType::NEW_KEYBOARD_NOTIFY | xkb::EventType::MAP_NOTIFY;
            let parts = xkb::MapPart::KEY_SYMS | xkb::MapPart::MODIFIER_MAP;
            x.xkb_select_events(
                keyboard,
                xkb::EventType::default(),
                changes,
                parts,
                parts,
                &xkb::SelectEventsAux::new(),
            )?
            .check()
        });
    if let Err(error) = extension {
        debug!(%error, "the X server has no keyboard extension");
    }
    let window = x
        .generate_id()
        .map_err(|_| ReplyError::from(x11rb::errors::ConnectionError::UnknownError))?;
    x.create_window(
        0,
        window,
        x.setup().roots[0].root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        x11rb::COPY_FROM_PARENT,
        &CreateWindowAux::new(),
    )?
    .check()?;
    Ok(window)
}

/// The keysyms the keyboard's keys give and the bits of its modifiers.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Keyboard {
    first: u8,
    per_key: usize,
    keysyms: Vec<u32>,
    alt: u16,
    platform: u16,
    locks: Vec<u16>,
}

/// The keysyms of the keys looked for among the modifiers.
mod keysym {
    pub const ALT: [u32; 2] = [0xffe9, 0xffea];
    pub const SUPER: [u32; 2] = [0xffeb, 0xffec];
    pub const NUM_LOCK: u32 = 0xff7f;
    pub const SCROLL_LOCK: u32 = 0xff14;
    pub const F1: u32 = 0xffbe;
}

impl Keyboard {
    fn read(x: &RustConnection) -> Result<Self, ReplyError> {
        let (first, last) = (x.setup().min_keycode, x.setup().max_keycode);
        let keys = x.get_keyboard_mapping(first, last - first + 1)?;
        let modifiers = x.get_modifier_mapping()?.reply()?;
        let keys = keys.reply()?;
        Ok(Self::new(
            first,
            usize::from(keys.keysyms_per_keycode),
            keys.keysyms,
            &modifiers.keycodes,
        ))
    }

    /// `modifiers` is the answer of `GetModifierMapping`: as many keys for
    /// each of the eight modifiers, 0 for none.
    fn new(first: u8, per_key: usize, keysyms: Vec<u32>, modifiers: &[u8]) -> Self {
        let mut keyboard = Self {
            first,
            per_key: per_key.max(1),
            keysyms,
            alt: 0,
            platform: 0,
            locks: Vec::new(),
        };
        let per_modifier = (modifiers.len() / 8).max(1);
        let bit_of = |wanted: &[u32]| {
            modifiers
                .chunks(per_modifier)
                .take(8)
                .position(|keys| {
                    keys.iter()
                        .filter(|key| **key != 0)
                        .any(|key| keyboard.of(*key).iter().any(|sym| wanted.contains(sym)))
                })
                .map(|index| 1_u16 << index)
        };
        let alt = bit_of(&keysym::ALT).unwrap_or(ModMask::M1.into());
        let platform = bit_of(&keysym::SUPER).unwrap_or(ModMask::M4.into());
        let mut locks = vec![u16::from(ModMask::LOCK)];
        for lock in [keysym::NUM_LOCK, keysym::SCROLL_LOCK] {
            // Not the first three, Shift, Lock and Control, nor one asked for.
            let taken = u16::from(ModMask::SHIFT | ModMask::LOCK | ModMask::CONTROL);
            if let Some(bit) = bit_of(&[lock]) {
                if bit & (taken | alt | platform) == 0 && !locks.contains(&bit) {
                    locks.push(bit);
                }
            }
        }
        keyboard.alt = alt;
        keyboard.platform = platform;
        keyboard.locks = locks;
        keyboard
    }

    /// The keysyms of `key`, one for each of its levels.
    fn of(&self, key: u8) -> &[u32] {
        let start = usize::from(key.saturating_sub(self.first)) * self.per_key;
        self.keysyms.get(start..start + self.per_key).unwrap_or(&[])
    }

    /// The key that gives `key`, by itself before with Shift or another
    /// level: a French keyboard has its digits above the row's letters.
    fn key_of(&self, key: ChordKey) -> Option<u8> {
        let wanted = match key {
            ChordKey::Letter(letter) => {
                let letter = u32::from(letter);
                [letter + 0x20, letter]
            }
            ChordKey::Digit(digit) => [u32::from(b'0' + digit); 2],
            ChordKey::Function(number) => [keysym::F1 + u32::from(number) - 1; 2],
        };
        (0..self.per_key).find_map(|level| {
            let index = self
                .keysyms
                .chunks(self.per_key)
                .position(|levels| levels.get(level).is_some_and(|sym| wanted.contains(sym)))?;
            self.first.checked_add(u8::try_from(index).ok()?)
        })
    }

    /// The key and the modifiers to grab for `chord`.
    fn place(&self, chord: Chord) -> Option<(u8, u16)> {
        if !chord.is_allowed() {
            return None;
        }
        let held = chord.modifiers;
        let modifiers = [
            (held.control, u16::from(ModMask::CONTROL)),
            (held.shift, u16::from(ModMask::SHIFT)),
            (held.alt, self.alt),
            (held.platform, self.platform),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .fold(0, |all, (_, bit)| all | bit);
        Some((self.key_of(chord.key)?, modifiers))
    }

    /// Every combination of the locks, none included.
    fn lock_states(&self) -> Vec<u16> {
        self.locks.iter().fold(vec![0], |states, lock| {
            let with = states.iter().map(|state| state | lock);
            states.iter().copied().chain(with).collect()
        })
    }

    /// The modifiers of `state` that a chord can have.
    fn asked(&self, state: KeyButMask) -> u16 {
        u16::from(state) & (u16::from(ModMask::SHIFT | ModMask::CONTROL) | self.alt | self.platform)
    }
}

/// The chords grabbed on a connection.
struct Grabs<'a> {
    x: &'a RustConnection,
    bindings: &'a [HotkeyBinding],
    keyboard: Option<Keyboard>,
    held: HashMap<(u8, u16), HotkeyId>,
}

impl<'a> Grabs<'a> {
    fn new(x: &'a RustConnection, bindings: &'a [HotkeyBinding]) -> Self {
        Self {
            x,
            bindings,
            keyboard: None,
            held: HashMap::new(),
        }
    }

    /// Grab every chord where the keyboard has it.
    fn take(&mut self) -> Result<Vec<(HotkeyId, HotkeyState)>, ReplyError> {
        let keyboard = Keyboard::read(self.x)?;
        let mut states = Vec::with_capacity(self.bindings.len());
        for binding in self.bindings {
            let state = match keyboard.place(binding.chord) {
                None => HotkeyState::Refused,
                // A chord goes to one of them, as on Windows.
                Some(place) if self.held.contains_key(&place) => HotkeyState::Taken,
                Some(place) => match self.grab(&keyboard, place) {
                    Ok(()) => {
                        self.held.insert(place, binding.id);
                        HotkeyState::Active {
                            trigger: trigger(binding.chord),
                        }
                    }
                    Err(ReplyError::X11Error(error)) => {
                        self.ungrab(&keyboard, place)?;
                        if error.error_kind == ErrorKind::Access {
                            HotkeyState::Taken
                        } else {
                            HotkeyState::Refused
                        }
                    }
                    Err(error) => return Err(error),
                },
            };
            states.push((binding.id, state));
        }
        self.keyboard = Some(keyboard);
        Ok(states)
    }

    fn grab(&self, keyboard: &Keyboard, (key, modifiers): (u8, u16)) -> Result<(), ReplyError> {
        for screen in &self.x.setup().roots {
            for locks in keyboard.lock_states() {
                self.x
                    .grab_key(
                        false,
                        screen.root,
                        ModMask::from(modifiers | locks),
                        key,
                        GrabMode::ASYNC,
                        GrabMode::ASYNC,
                    )?
                    .check()?;
            }
        }
        Ok(())
    }

    /// Give back what this connection grabbed of a chord; what another
    /// program holds of it stays its own.
    fn ungrab(&self, keyboard: &Keyboard, (key, modifiers): (u8, u16)) -> Result<(), ReplyError> {
        for screen in &self.x.setup().roots {
            for locks in keyboard.lock_states() {
                self.x
                    .ungrab_key(key, screen.root, ModMask::from(modifiers | locks))?
                    .check()?;
            }
        }
        Ok(())
    }

    fn ungrab_all(&mut self) -> Result<(), ReplyError> {
        if let Some(keyboard) = self.keyboard.take() {
            for place in std::mem::take(&mut self.held).into_keys() {
                self.ungrab(&keyboard, place)?;
            }
        }
        Ok(())
    }

    /// Follow the keyboard: the chords go where their letters went.
    fn follow(&mut self) -> Result<(), ReplyError> {
        if self.keyboard.as_ref() == Some(&Keyboard::read(self.x)?) {
            return Ok(());
        }
        self.ungrab_all()?;
        let states = self.take()?;
        let lost = states
            .iter()
            .filter(|(_, state)| !matches!(state, HotkeyState::Active { .. }))
            .count();
        info!(
            lost,
            "the keyboard changed: global shortcuts were taken again"
        );
        Ok(())
    }

    /// Give everything back; the server did so by the return.
    fn release(&mut self) {
        // The server that is gone holds nothing.
        let _ = self.ungrab_all();
    }
}

/// Tells a press from the repeats of a held key.
#[derive(Debug, Default)]
struct Repeats {
    /// When each held key was last heard of, in the server's milliseconds.
    held: HashMap<u8, u32>,
    released: Option<(u8, u32)>,
}

impl Repeats {
    fn is_a_press(&mut self, key: u8, time: u32) -> bool {
        let held = self
            .held
            .insert(key, time)
            .is_some_and(|last| time.wrapping_sub(last) < LET_GO);
        // Without detectable repeats, one is a release and a press at once.
        let repeated = self.released.take() == Some((key, time));
        !held && !repeated
    }

    fn release(&mut self, key: u8, time: u32) {
        self.held.remove(&key);
        self.released = Some((key, time));
    }
}

/// Send the presses, until the message to `stop` or the server's end.
fn listen(grabs: &mut Grabs<'_>, presses: &HotkeyPresses, stop: Window) {
    let mut repeats = Repeats::default();
    loop {
        let event = match grabs.x.wait_for_event() {
            Ok(event) => event,
            Err(error) => {
                warn!(%error, "global shortcuts ended: the X server is gone");
                return;
            }
        };
        match event {
            Event::ClientMessage(message) if message.window == stop => return,
            Event::KeyPress(press) => {
                let Some(keyboard) = &grabs.keyboard else {
                    continue;
                };
                let place = (press.detail, keyboard.asked(press.state));
                let is_new = repeats.is_a_press(press.detail, press.time);
                if let Some(id) = grabs.held.get(&place).filter(|_| is_new) {
                    let _ = presses.press(*id);
                }
            }
            Event::KeyRelease(release) => repeats.release(release.detail, release.time),
            Event::MappingNotify(_) | Event::XkbMapNotify(_) | Event::XkbNewKeyboardNotify(_) => {
                if let Err(error) = grabs.follow() {
                    warn!(%error, "global shortcuts did not follow the keyboard");
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
