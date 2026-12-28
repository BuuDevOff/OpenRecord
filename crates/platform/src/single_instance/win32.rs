//! The names of the running instance as Windows kernel objects. This
//! module may use `unsafe`; each block states why it is sound (ADR-0314,
//! same policy as ADR-0015).
//!
//! Sources:
//! - "Kernel object namespaces",
//!   <https://learn.microsoft.com/en-us/windows/win32/termserv/kernel-object-namespaces>:
//!   `Local\` names belong to the client session.
//! - `CreateMutexW`,
//!   <https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createmutexw>,
//!   and `CreateEventW`: open the object of that name when it exists.
//! - "Mutex objects",
//!   <https://learn.microsoft.com/en-us/windows/win32/sync/mutex-objects>:
//!   a mutex belongs to the thread that waited for it; when that thread
//!   ends without releasing it, the next waiter gets it as abandoned.
//! - `WaitForMultipleObjects`,
//!   <https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-waitformultipleobjects>:
//!   the lowest index signalled is returned.
//! - `AllowSetForegroundWindow`,
//!   <https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-allowsetforegroundwindow>:
//!   the process the user just started may let another one take the
//!   foreground, until the next input.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::marker::PhantomData;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use openrecord_application::ports::second_start::{SecondStart, SecondStartSender, SecondStarts};
use tracing::{info, warn};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, HANDLE, WAIT_ABANDONED_0, WAIT_EVENT, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, ReleaseMutex, ResetEvent, SetEvent, WaitForMultipleObjects,
    INFINITE,
};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

use super::{Claim, Instance, Waits};

/// The most instances found by name: one, and those that go on beside
/// others that hang.
const SLOTS: u32 = 4;

/// How often a start waiting for an instance to end looks again at
/// whether it still says so: another start may have taken its place.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// Name of the thread that hears the second starts.
const THREAD: &str = "openrecord-second-starts";

/// See [`super::claim`].
pub(super) fn claim(name: &str, safe_mode: bool, waits: Waits) -> Claim {
    for slot in 0..SLOTS {
        match Names::open(&format!("Local\\{name}.{slot}")) {
            Ok(names) => match names.claim(safe_mode, waits) {
                Ok(Taken::Ours(held, sender, starts)) => {
                    return Claim::Ours(Instance {
                        held: Some(held),
                        sender,
                        starts: Arc::new(starts),
                    })
                }
                Ok(Taken::HandedOver) => return Claim::HandedOver,
                Ok(Taken::NoAnswer) => {
                    warn!("another Open Record runs and does not answer; going on beside it");
                }
                Err(error) => {
                    warn!(code = error.code().0, "the running instance was not asked");
                    break;
                }
            },
            // Held by another user's or an elevated instance, which cannot
            // be asked from here.
            Err(error) => {
                warn!(code = error.code().0, "the instance name was refused");
                break;
            }
        }
    }
    Claim::Ours(Instance::unnamed())
}

/// What became of a claim on one name.
enum Taken {
    Ours(Held, SecondStartSender, SecondStarts),
    HandedOver,
    NoAnswer,
}

/// The objects of one name, shared with the other processes that use it.
struct Names {
    /// Held by the instance as long as it runs.
    alive: Object,
    /// Held by the start that asks: one at a time, so that an answer goes
    /// to the start that asked.
    asking: Object,
    /// Set by a start: bring the window forward.
    show: Object,
    /// Set by a start that asked for safe mode.
    show_safe: Object,
    /// Set by the instance once it did.
    shown: Object,
    /// Set by the instance when its window closed, until the next one
    /// takes its place.
    ending: Object,
}

impl Names {
    fn open(name: &str) -> windows::core::Result<Self> {
        Ok(Self {
            alive: Object::mutex(&format!("{name}.alive"))?,
            asking: Object::mutex(&format!("{name}.asking"))?,
            show: Object::event(&format!("{name}.show"), Resets::ByTheWaiter)?,
            show_safe: Object::event(&format!("{name}.show-safe"), Resets::ByTheWaiter)?,
            shown: Object::event(&format!("{name}.shown"), Resets::ByTheWaiter)?,
            ending: Object::event(&format!("{name}.ending"), Resets::ByHand)?,
        })
    }

    fn claim(self, safe_mode: bool, waits: Waits) -> windows::core::Result<Taken> {
        if wait(&[&self.alive], Some(Duration::ZERO))?.is_some() {
            return self.hold(waits);
        }
        // The start before this one waits for its answer at most as long;
        // past that, this one asks all the same.
        let asking = wait(&[&self.asking], Some(waits.answer * 2))?.is_some();
        let answer = self.ask(safe_mode, waits);
        if matches!(answer, Ok(Answer::Ended)) {
            // The one that ended may not have heard this start, which must
            // not hear itself: it would tell the user to close it first.
            self.show.reset();
            self.show_safe.reset();
        }
        if asking {
            self.asking.release();
        }
        match answer? {
            Answer::Ended => self.hold(waits),
            Answer::Shown => Ok(Taken::HandedOver),
            Answer::None => Ok(Taken::NoAnswer),
        }
    }

    /// Ask the instance that runs to bring its window forward, and wait
    /// for its answer or its end.
    fn ask(&self, safe_mode: bool, waits: Waits) -> windows::core::Result<Answer> {
        let mut ending_since = None;
        loop {
            // An answer to a start that no longer waits is not ours.
            self.shown.reset();
            let_others_come_forward();
            if safe_mode {
                &self.show_safe
            } else {
                &self.show
            }
            .set();
            match wait(
                &[&self.alive, &self.ending, &self.shown],
                Some(waits.answer),
            )? {
                Some(0) => return Ok(Answer::Ended),
                Some(1) => {}
                Some(_) => return Ok(Answer::Shown),
                None => return Ok(Answer::None),
            }
            let since = *ending_since.get_or_insert_with(Instant::now);
            info!("another Open Record is ending; waiting for its end");
            while wait(&[&self.ending], Some(Duration::ZERO))?.is_some() {
                if wait(&[&self.alive], Some(LOOK_AGAIN))?.is_some() {
                    return Ok(Answer::Ended);
                }
                if since.elapsed() >= waits.ending {
                    return Ok(Answer::None);
                }
            }
            // No longer ending: another start took its place. Ask that one.
        }
    }

    /// The name is this thread's: tell the starts after it from now on.
    fn hold(self, waits: Waits) -> windows::core::Result<Taken> {
        // What an instance that is gone left.
        self.ending.reset();
        self.shown.reset();
        let stop = Arc::new(Object::unnamed_event()?);
        let names = Arc::new(self);
        let (sender, starts) = SecondStarts::channel();
        let hears = {
            let (names, stop) = (Arc::clone(&names), Arc::clone(&stop));
            let sender = sender.clone();
            std::thread::Builder::new()
                .name(THREAD.into())
                .spawn(move || names.hear(&sender, &stop, waits.starting))
        };
        let hears = match hears {
            Ok(thread) => Some(thread),
            Err(error) => {
                warn!(%error, "no thread to hear later starts: they will go on by themselves");
                None
            }
        };
        let held = Held {
            names,
            stop,
            hears,
            _thread: PhantomData,
        };
        Ok(Taken::Ours(held, sender, starts))
    }

    /// Hand each start that asks over to the window until `stop` is set.
    /// Until the window takes them, this answers for it: the window opens
    /// in front by itself, unless it takes longer than `starting`.
    fn hear(self: &Arc<Self>, sender: &SecondStartSender, stop: &Object, starting: Duration) {
        let began = Instant::now();
        loop {
            let safe_mode = match wait(&[stop, &self.show, &self.show_safe], None) {
                Ok(Some(1)) => false,
                Ok(Some(2)) => true,
                Ok(_) => return,
                Err(error) => {
                    warn!(code = error.code().0, "later starts are no longer heard");
                    return;
                }
            };
            info!("another start of Open Record: bringing the window forward");
            let opening = !sender.is_taken() && began.elapsed() < starting;
            let names = Arc::clone(self);
            sender.post(SecondStart::new(safe_mode, move || names.shown.set()));
            if opening {
                self.shown.set();
            }
        }
    }
}

/// What the instance that runs answered.
enum Answer {
    /// It ended: its name is this thread's.
    Ended,
    /// It brought its window forward.
    Shown,
    /// Nothing, in the time it had.
    None,
}

/// The name, held by the thread that claimed it until dropped there.
pub(super) struct Held {
    names: Arc<Names>,
    stop: Arc<Object>,
    hears: Option<JoinHandle<()>>,
    /// The mutex belongs to its thread: neither `Send` nor `Sync`.
    _thread: PhantomData<*const ()>,
}

impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Held").finish_non_exhaustive()
    }
}

impl Held {
    /// See [`Instance::ending`].
    pub(super) fn ending(&self) {
        self.names.ending.set();
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // A start that asks while the name goes must not take this
        // instance for hung.
        self.ending();
        self.stop.set();
        if let Some(thread) = self.hears.take() {
            let _ = thread.join();
        }
        self.names.alive.release();
    }
}

/// Who resets an event once it is set.
#[derive(Clone, Copy)]
enum Resets {
    /// The one waiter it releases.
    ByTheWaiter,
    /// [`Object::reset`] only.
    ByHand,
}

/// A mutex or an event, closed when dropped.
struct Object(HANDLE);

// SAFETY: the handle of a mutex or an event is not bound to a thread: any
// thread of the process may wait on it, set it or close it. The ownership
// of the `alive` mutex is, and `Held` keeps that on its thread.
unsafe impl Send for Object {}
// SAFETY: as for `Send`; the system synchronizes calls on one object.
unsafe impl Sync for Object {}

impl Object {
    /// The mutex called `name`, opened when it exists, not owned yet.
    fn mutex(name: &str) -> windows::core::Result<Self> {
        let name = wide(name);
        // SAFETY: `name` is null-terminated and outlives the call; no
        // security attributes: the object is the user's.
        unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }.map(Self)
    }

    /// The event called `name`, opened as it is when it exists, else not
    /// set.
    fn event(name: &str, resets: Resets) -> windows::core::Result<Self> {
        let name = wide(name);
        let by_hand = matches!(resets, Resets::ByHand);
        // SAFETY: as in `mutex`.
        unsafe { CreateEventW(None, by_hand, false, PCWSTR(name.as_ptr())) }.map(Self)
    }

    /// An event of this process, reset by hand.
    fn unnamed_event() -> windows::core::Result<Self> {
        // SAFETY: a null name makes an unnamed event.
        unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map(Self)
    }

    /// Set this event.
    fn set(&self) {
        // SAFETY: the handle is open until `self` is dropped.
        if let Err(error) = unsafe { SetEvent(self.0) } {
            warn!(code = error.code().0, "an instance event was not set");
        }
    }

    /// Reset this event.
    fn reset(&self) {
        // SAFETY: as in `set`.
        if let Err(error) = unsafe { ResetEvent(self.0) } {
            warn!(code = error.code().0, "an instance event was not reset");
        }
    }

    /// Give this mutex up, on the thread that owns it.
    fn release(&self) {
        // SAFETY: as in `set`; from another thread the call fails and
        // changes nothing.
        if let Err(error) = unsafe { ReleaseMutex(self.0) } {
            warn!(code = error.code().0, "an instance name was not released");
        }
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this value and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Wait until one of `objects` is signalled and give its index, the lowest
/// of several, or `None` after `limit`. A mutex got this way is this
/// thread's, also when the thread that had it ended without releasing it.
fn wait(objects: &[&Object], limit: Option<Duration>) -> windows::core::Result<Option<usize>> {
    let handles: Vec<HANDLE> = objects.iter().map(|object| object.0).collect();
    let limit = limit.map_or(INFINITE, |limit| {
        u32::try_from(limit.as_millis())
            .unwrap_or(INFINITE - 1)
            .min(INFINITE - 1)
    });
    // SAFETY: every handle is open for the call: `objects` borrows them.
    let result = unsafe { WaitForMultipleObjects(&handles, false, limit) };
    if result == WAIT_TIMEOUT {
        return Ok(None);
    }
    let index = |first: WAIT_EVENT| {
        let index = result.0.checked_sub(first.0)? as usize;
        (index < handles.len()).then_some(index)
    };
    match index(WAIT_OBJECT_0).or_else(|| index(WAIT_ABANDONED_0)) {
        Some(index) => Ok(Some(index)),
        None => Err(windows::core::Error::from_thread()),
    }
}

/// Let the instance that runs take the foreground: the user started this
/// process just now, so it may give that right away. The right lasts until
/// the next input; without it the taskbar button flashes instead.
fn let_others_come_forward() {
    // SAFETY: takes a process id, or the value for any process; no memory
    // is involved. It fails when this process has no such right itself.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

#[cfg(test)]
mod tests {
    use futures::executor::block_on;

    use super::*;

    const LONG: Duration = Duration::from_secs(120);
    const PATIENT: Waits = Waits {
        answer: LONG,
        ending: LONG,
        starting: LONG,
    };

    #[test]
    fn a_start_does_not_hear_itself_when_the_one_it_asked_ended_without_hearing_it() {
        let name = format!("OpenRecord.test.{}.unheard", std::process::id());
        // An instance that crashes: it has the name and hears nothing.
        let crashing = Names::open(&format!("Local\\{name}.0")).unwrap();
        assert!(wait(&[&crashing.alive], Some(LONG)).unwrap().is_some());
        let (claimed, went_on) = std::sync::mpsc::channel();
        let (end, ends) = std::sync::mpsc::channel::<()>();
        let next = {
            let name = name.clone();
            std::thread::spawn(move || {
                let Claim::Ours(instance) = claim(&name, false, PATIENT) else {
                    panic!("handed over to an instance that crashed");
                };
                claimed.send(instance.second_starts()).unwrap();
                let _ = ends.recv();
            })
        };
        // It asked: the event is seen, and set again as nobody heard it.
        assert!(wait(&[&crashing.show], Some(LONG)).unwrap().is_some());
        crashing.show.set();
        crashing.alive.release();
        let starts = went_on.recv().unwrap();
        let mut queue = starts.take().expect("not taken yet");

        // The first start it hears is another one, which asks for safe
        // mode.
        let other =
            std::thread::spawn(move || matches!(claim(&name, true, PATIENT), Claim::HandedOver));
        let heard = block_on(queue.next()).expect("a second start");
        assert!(heard.asked_for_safe_mode(), "not the start that runs");
        heard.answer();
        assert!(other.join().unwrap());
        drop(end);
        next.join().unwrap();
    }
}
