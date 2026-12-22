//! The time a component's code may run (ADR-0064, ADR-0311).
//!
//! While a call into the component runs, a thread advances the engine's
//! epoch every [`TICK`], and compiled code checks the epoch at each loop
//! and call. Each tick is counted against the call's budget unless the
//! component waits for the host's answer. Counting ticks rather than
//! reading a clock keeps a machine too busy to run this thread from
//! failing a plugin that did nothing wrong. Between calls the thread
//! sleeps without waking.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use wasmtime::Engine;

/// How often the epoch advances while a component runs.
pub(super) const TICK: Duration = Duration::from_millis(10);

#[derive(Debug, Default)]
struct Watch {
    /// A call into the component runs.
    running: bool,
    /// The call waits for the host's answer, which costs it nothing.
    waiting: bool,
    /// The component was ended, or its thread is done: no call starts.
    ended: bool,
}

/// What a component's thread, its ticking thread and its supervisor
/// share.
#[derive(Debug, Default)]
pub(super) struct Shared {
    watch: Mutex<Watch>,
    changed: Condvar,
    ended: AtomicBool,
    over_memory: AtomicBool,
    over_time: AtomicBool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Watch> {
        self.watch.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A call starts, unless the component was ended.
    pub(super) fn begin(&self) -> bool {
        let mut watch = self.lock();
        if watch.ended {
            return false;
        }
        watch.running = true;
        watch.waiting = false;
        self.changed.notify_all();
        true
    }

    /// The call waits for the host's answer.
    pub(super) fn pause(&self) {
        self.lock().waiting = true;
    }

    /// The host answered: the call goes on, unless the component was
    /// ended meanwhile.
    pub(super) fn resume(&self) -> bool {
        let mut watch = self.lock();
        watch.waiting = false;
        !watch.ended
    }

    /// The call returned or was stopped.
    pub(super) fn finish(&self) {
        self.lock().running = false;
    }

    /// Start no other call. The one that runs is stopped at the next
    /// tick, or sooner if the caller advances the epoch, and the ticking
    /// thread ends with it.
    pub(super) fn end(&self) {
        self.lock().ended = true;
        self.ended.store(true, Ordering::Release);
        self.changed.notify_all();
    }

    pub(super) fn is_ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }

    pub(super) fn set_over_memory(&self) {
        self.over_memory.store(true, Ordering::Release);
    }

    pub(super) fn is_over_memory(&self) -> bool {
        self.over_memory.load(Ordering::Acquire)
    }

    pub(super) fn set_over_time(&self) {
        self.over_time.store(true, Ordering::Release);
    }

    pub(super) fn is_over_time(&self) -> bool {
        self.over_time.load(Ordering::Acquire)
    }
}

/// Advance `engine`'s epoch every [`TICK`] while a call runs, on a thread
/// that ends once `shared` is ended.
pub(super) fn start_ticking(engine: Engine, shared: Arc<Shared>) -> std::io::Result<()> {
    thread::Builder::new()
        .name("plugin-ticks".into())
        .spawn(move || {
            let mut watch = shared.lock();
            loop {
                while !watch.running {
                    if watch.ended {
                        return;
                    }
                    watch = shared
                        .changed
                        .wait(watch)
                        .unwrap_or_else(PoisonError::into_inner);
                }
                drop(watch);
                thread::sleep(TICK);
                watch = shared.lock();
                if watch.running && !watch.waiting {
                    engine.increment_epoch();
                }
            }
        })
        .map(drop)
}
