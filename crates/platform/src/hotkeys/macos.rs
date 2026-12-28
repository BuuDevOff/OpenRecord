//! Global hotkeys on macOS (ADR-0397): Carbon's `RegisterEventHotKey`,
//! which asks for no permission and hears nothing but the chords. This
//! module may use `unsafe`; each block states why it is sound (same policy
//! as ADR-0015).
//!
//! Carbon's events and keyboard layouts belong to the main thread, which
//! the window's run loop holds: the work is handed to it through the main
//! queue, and waited for except when a registration ends. A chord is asked
//! for alone (`kEventHotKeyExclusive`), so that one another program holds
//! that way reads as taken.
//!
//! A key is registered by its place on the keyboard: when the layout
//! changes, the chords are registered anew where their letters went.
//!
//! Source: `CarbonEvents.h` and `TextInputSources.h` of the macOS SDK.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

mod carbon;
mod keys;

use std::ffi::c_void;
use std::sync::mpsc;
use std::time::Duration;

use dispatch2::DispatchQueue;
use objc2::MainThreadMarker;
use openrecord_application::ports::global_hotkeys::{
    press_channel, HotkeyBinding, HotkeyError, HotkeyId, HotkeyPresses, HotkeyRegistration,
    HotkeyState,
};
use tracing::{info, warn};

use super::PRESS_QUEUE;
use carbon::{Handler, HotKey, LayoutWatch, Refusal};
use keys::Layout;

/// How long the main thread has to register the chords: it is busy with
/// the window, not stuck.
const ANSWER_WAIT: Duration = Duration::from_secs(10);

/// Register `bindings` on the main thread. `freed` runs as the
/// registration is dropped: the main thread takes its work in order, so
/// the next registration finds the chords free.
pub(super) fn register(
    bindings: &[HotkeyBinding],
    freed: impl FnOnce() + Send + 'static,
) -> Result<HotkeyRegistration, HotkeyError> {
    let (sender, queue) = press_channel(PRESS_QUEUE);
    let (registered, states) = if let Some(main) = MainThreadMarker::new() {
        Hotkeys::open(main, bindings.to_vec(), sender)?
    } else {
        let (ready, answer) = mpsc::sync_channel(1);
        let bindings = bindings.to_vec();
        DispatchQueue::main().exec_async(move || {
            let Some(main) = MainThreadMarker::new() else {
                return;
            };
            // Too late: what was not received is dropped, which gives the
            // chords back.
            let _ = ready.send(Hotkeys::open(main, bindings, sender));
        });
        answer.recv_timeout(ANSWER_WAIT).map_err(|_| {
            warn!("the main thread did not register the global shortcuts");
            HotkeyError::Failed
        })??
    };
    Ok(HotkeyRegistration::new(states, queue, move || {
        drop(registered);
        freed();
    }))
}

/// The chords registered. Made, changed and dropped on the main thread,
/// where Carbon calls back with its address.
struct Hotkeys {
    bindings: Vec<HotkeyBinding>,
    presses: HotkeyPresses,
    layout: Option<Layout>,
    held: Vec<HotKey>,
    /// Dropped first in [`Registered`]: nobody has the address after.
    handler: Option<Handler>,
    watch: Option<LayoutWatch>,
}

/// The address of a boxed [`Hotkeys`], given back to the main thread to
/// drop.
struct Registered(*mut Hotkeys);

// SAFETY: other threads only hold the address; it is read on the main
// thread alone.
unsafe impl Send for Registered {}

impl Drop for Registered {
    fn drop(&mut self) {
        let address = Registered(self.0);
        let end = move || {
            let address = std::mem::ManuallyDrop::new(address);
            // SAFETY: the address came from `Box::into_raw`, this runs once
            // for it, and on the main thread, where nothing else borrows it
            // between two callbacks.
            let mut hotkeys = unsafe { Box::from_raw(address.0) };
            hotkeys.handler = None;
            hotkeys.watch = None;
            hotkeys.held.clear();
        };
        if MainThreadMarker::new().is_some() {
            end();
        } else {
            DispatchQueue::main().exec_async(end);
        }
    }
}

impl Hotkeys {
    fn open(
        main: MainThreadMarker,
        bindings: Vec<HotkeyBinding>,
        presses: HotkeyPresses,
    ) -> Result<(Registered, Vec<(HotkeyId, HotkeyState)>), HotkeyError> {
        let hotkeys = Box::into_raw(Box::new(Self {
            bindings,
            presses,
            layout: None,
            held: Vec::new(),
            handler: None,
            watch: None,
        }));
        let registered = Registered(hotkeys);
        // SAFETY: just made, lives until `registered` is dropped, and is
        // borrowed on the main thread only, by one call at a time.
        let this = unsafe { &mut *hotkeys };
        this.handler = Some(
            Handler::install(main, pressed, hotkeys.cast()).map_err(|code| {
                warn!(code, "macOS did not say it would tell the global shortcuts");
                HotkeyError::Failed
            })?,
        );
        this.watch = Some(LayoutWatch::start(main, layout_changed, hotkeys.cast()));
        let states = this.take(main);
        Ok((registered, states))
    }

    /// Register every chord where the layout has it.
    fn take(&mut self, main: MainThreadMarker) -> Vec<(HotkeyId, HotkeyState)> {
        let layout = Layout::current(main);
        let mut places = Vec::new();
        let mut states = Vec::with_capacity(self.bindings.len());
        for binding in &self.bindings {
            let state = match layout.place(binding.chord) {
                None => HotkeyState::Refused,
                // A chord goes to one of them, as on Windows.
                Some(place) if places.contains(&place) => HotkeyState::Taken,
                Some(place) => match HotKey::register(main, binding.id.0, place) {
                    Ok(hotkey) => {
                        self.held.push(hotkey);
                        places.push(place);
                        HotkeyState::Active {
                            trigger: keys::trigger(binding.chord),
                        }
                    }
                    Err(Refusal::Exists) => HotkeyState::Taken,
                    Err(Refusal::Other(code)) => {
                        warn!(code, "macOS refused a global shortcut");
                        HotkeyState::Refused
                    }
                },
            };
            states.push((binding.id, state));
        }
        self.layout = Some(layout);
        states
    }
}

/// Carbon's call for each press, with the address of the [`Hotkeys`].
extern "C" fn pressed(id: u32, hotkeys: *mut c_void) {
    // SAFETY: the handler that calls was given this address and is removed
    // before what is there is dropped; both on the main thread.
    let hotkeys = unsafe { &*hotkeys.cast::<Hotkeys>() };
    if let Ok(id) = u16::try_from(id) {
        let _ = hotkeys.presses.press(HotkeyId(id));
    }
}

/// The call for each new layout, with the address of the [`Hotkeys`].
extern "C" fn layout_changed(hotkeys: *mut c_void) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    // SAFETY: as in `pressed`, with the watch.
    let hotkeys = unsafe { &mut *hotkeys.cast::<Hotkeys>() };
    if hotkeys.layout.as_ref() == Some(&Layout::current(main)) {
        return;
    }
    hotkeys.held.clear();
    let states = hotkeys.take(main);
    let lost = states
        .iter()
        .filter(|(_, state)| !matches!(state, HotkeyState::Active { .. }))
        .count();
    info!(
        lost,
        "the keyboard changed: global shortcuts were registered again"
    );
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    /// Tests run beside the main thread, which waits for them and serves no
    /// queue: the registration says so instead of waiting for ever.
    #[test]
    #[ignore = "waits ten seconds"]
    fn a_main_thread_that_does_not_answer_is_said_live() {
        let began = Instant::now();
        assert_eq!(register(&[], || {}).err(), Some(HotkeyError::Failed));
        assert!(began.elapsed() >= ANSWER_WAIT);
    }
}
