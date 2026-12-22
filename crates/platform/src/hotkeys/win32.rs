//! `RegisterHotKey` on a thread of its own (ADR-0065, ADR-0248).
//!
//! The thread makes its message queue, registers every planned chord with
//! no window (`WM_HOTKEY` then goes to the thread's queue), says what
//! became of each, and waits in `GetMessageW`. A `WM_HOTKEY` becomes a
//! press; `WM_QUIT`, posted when the registration is dropped, makes it
//! unregister what it registered and exit. Hot keys belong to the thread
//! that registered them, so both calls run there.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::sync::mpsc;
use std::thread;

use openrecord_application::ports::global_hotkeys::{
    press_channel, HotkeyBinding, HotkeyError, HotkeyId, HotkeyPresses, HotkeyRegistration,
    HotkeyState,
};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, PeekMessageW, PostThreadMessageW, MSG, PM_NOREMOVE, WM_HOTKEY, WM_QUIT, WM_USER,
};

use super::{plan, Planned, PRESS_QUEUE};

/// What the thread reports once its chords are registered.
struct Ready {
    thread_id: u32,
    states: Vec<(HotkeyId, HotkeyState)>,
}

/// Register `bindings` on a new thread. `freed` runs once the thread has
/// unregistered them and exited, as the registration is dropped.
pub(super) fn register(
    bindings: &[HotkeyBinding],
    freed: impl FnOnce() + Send + 'static,
) -> Result<HotkeyRegistration, HotkeyError> {
    let planned: Vec<(HotkeyId, Option<Planned>)> = bindings
        .iter()
        .map(|binding| (binding.id, plan(binding)))
        .collect();
    let (sender, queue) = press_channel(PRESS_QUEUE);
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let thread = thread::Builder::new()
        .name("openrecord-hotkeys".into())
        .spawn(move || run(&planned, &sender, &ready_tx))
        .map_err(|_| HotkeyError::Failed)?;
    let Ok(Ready { thread_id, states }) = ready_rx.recv() else {
        // The thread ended before it said anything.
        let _ = thread.join();
        return Err(HotkeyError::Failed);
    };
    Ok(HotkeyRegistration::new(states, queue, move || {
        // SAFETY: plain values; the thread made its queue before it
        // reported its id, so the message is not lost. A failure means
        // the thread is gone already.
        let _ = unsafe { PostThreadMessageW(thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = thread.join();
        freed();
    }))
}

/// The thread: register, report, pump until `WM_QUIT`, unregister.
fn run(
    planned: &[(HotkeyId, Option<Planned>)],
    sender: &HotkeyPresses,
    ready: &mpsc::SyncSender<Ready>,
) {
    let mut message = MSG::default();
    // SAFETY: `message` is a valid MSG to write to. Peeking makes the
    // thread's message queue, so that `PostThreadMessageW` reaches it.
    let _ = unsafe { PeekMessageW(&raw mut message, None, WM_USER, WM_USER, PM_NOREMOVE) };
    // SAFETY: no arguments.
    let thread_id = unsafe { GetCurrentThreadId() };
    let mut registered = Vec::new();
    let states = planned
        .iter()
        .map(|(id, chord)| {
            let state = match chord {
                None => HotkeyState::Refused,
                Some(chord) => {
                    // SAFETY: no window: `WM_HOTKEY` goes to this thread's
                    // queue. The identifier is within 0..=0xBFFF (`plan`).
                    let done = unsafe {
                        RegisterHotKey(
                            None,
                            i32::from(chord.id.0),
                            HOT_KEY_MODIFIERS(chord.modifiers),
                            chord.key,
                        )
                    };
                    if done.is_ok() {
                        registered.push(chord.id);
                        HotkeyState::Active {
                            trigger: chord.trigger.clone(),
                        }
                    } else {
                        HotkeyState::Taken
                    }
                }
            };
            (*id, state)
        })
        .collect();
    if ready.send(Ready { thread_id, states }).is_ok() {
        loop {
            // SAFETY: `message` is a valid MSG to write to; no window
            // filter, so thread messages arrive.
            let got = unsafe { GetMessageW(&raw mut message, None, 0, 0) };
            // 0 is WM_QUIT, -1 an error: stop either way.
            if got.0 <= 0 {
                break;
            }
            if message.message == WM_HOTKEY {
                if let Ok(id) = u16::try_from(message.wParam.0) {
                    let _ = sender.press(HotkeyId(id));
                }
            }
        }
    }
    for id in registered {
        // SAFETY: registered above by this same thread, with no window.
        let _ = unsafe { UnregisterHotKey(None, i32::from(id.0)) };
    }
}
