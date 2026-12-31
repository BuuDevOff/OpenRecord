//! The gamepads XInput knows: those of Xbox and those that pass for one.
//!
//! The library is loaded as the first watch needs it, from the folder of
//! the system: Open Record starts without it.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use openrecord_application::ports::input_watch::InputSink;
use windows::core::{s, w};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::UI::Input::XboxController::XINPUT_STATE;

use crate::inputs::pads::Pad;

/// `XInputGetState`.
type GetState = unsafe extern "system" fn(u32, *mut XINPUT_STATE) -> u32;

/// The four places of XInput.
pub(super) struct Pads {
    state: GetState,
    /// Each gamepad connected, with the number of its last state.
    connected: [Option<(u32, Pad)>; 4],
}

impl Pads {
    /// `None` where the system has no XInput.
    pub(super) fn load() -> Option<Self> {
        // SAFETY: a library of the system's folder, never unloaded; the
        // function has the signature its page gives.
        let state = unsafe {
            let library =
                LoadLibraryExW(w!("xinput1_4.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let function = GetProcAddress(library, s!("XInputGetState"))?;
            std::mem::transmute::<unsafe extern "system" fn() -> isize, GetState>(function)
        };
        Some(Self {
            state,
            connected: [None; 4],
        })
    }

    /// Look at every place, which is slow for an empty one: only as a device
    /// comes or goes. Whether one is connected.
    pub(super) fn look(&mut self, sink: &dyn InputSink) -> bool {
        for place in 0..4 {
            if self.connected[place].is_none() && self.now(place).is_some() {
                self.connected[place] = Some((0, Pad::default()));
            }
        }
        self.read(sink);
        self.connected.iter().any(Option::is_some)
    }

    /// Tell what changed on those connected. One that went lets go of all it
    /// held.
    pub(super) fn read(&mut self, sink: &dyn InputSink) {
        for place in 0..4 {
            let Some((number, mut told)) = self.connected[place] else {
                continue;
            };
            let state = self.now(place);
            if state.is_some_and(|(now, _)| now == number && number != 0) {
                continue;
            }
            let now = state.map_or_else(Pad::default, |(_, pad)| pad);
            let pad = u8::try_from(place).unwrap_or(0);
            for event in told.follow(pad, now) {
                sink.event(event);
            }
            self.connected[place] = state.map(|(number, _)| (number, told));
        }
    }

    /// The number of the state of `place`, which changes with it, and that
    /// state; `None` for an empty place.
    fn now(&self, place: usize) -> Option<(u32, Pad)> {
        let mut state = XINPUT_STATE::default();
        let place = u32::try_from(place).ok()?;
        // SAFETY: the function loaded above, a place it knows and a
        // structure to write to.
        let answer = unsafe { (self.state)(place, &raw mut state) };
        let pad = state.Gamepad;
        (answer == ERROR_SUCCESS.0).then(|| {
            let pad = Pad::new(
                pad.wButtons.0,
                (pad.sThumbLX, pad.sThumbLY),
                (pad.sThumbRX, pad.sThumbRY),
                [pad.bLeftTrigger, pad.bRightTrigger],
            );
            (state.dwPacketNumber, pad)
        })
    }
}
