//! The scheduling calls of the kernel, and the overrun handler.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::io;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::Once;

/// Real-time threads at once: device threads and the mixer.
const MAX_THREADS: usize = 64;

/// The kernel ids of the threads registered, 0 for a free place.
static THREADS: [AtomicI32; MAX_THREADS] = [const { AtomicI32::new(0) }; MAX_THREADS];

/// Set when a real-time thread ran too long without waiting.
static OVERRUN: AtomicBool = AtomicBool::new(false);

/// The place of a thread among those the overrun handler gives back.
#[derive(Debug)]
pub(super) struct Registration(usize);

impl Drop for Registration {
    fn drop(&mut self) {
        THREADS[self.0].store(0, Ordering::Release);
    }
}

/// The kernel's id of this thread.
pub(super) fn current_thread() -> i32 {
    // SAFETY: takes nothing and cannot fail.
    unsafe { libc::gettid() }
}

/// Register this thread, `None` when there is no place left.
pub(super) fn register_current_thread() -> Option<Registration> {
    let thread = current_thread();
    THREADS
        .iter()
        .position(|place| {
            place
                .compare_exchange(0, thread, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
        })
        .map(Registration)
}

fn set_policy(thread: i32, policy: i32, priority: i32) -> bool {
    // SAFETY: `sched_param` is plain integers, for which zero is valid.
    let mut parameters: libc::sched_param = unsafe { std::mem::zeroed() };
    parameters.sched_priority = priority;
    // SAFETY: `parameters` is valid for the call; an id that is not a
    // thread of this user only makes it fail.
    unsafe { libc::sched_setscheduler(thread, policy, &raw const parameters) == 0 }
}

/// Give this thread the real-time `priority`, if the user may. A process
/// it starts does not inherit it.
pub(super) fn promote_current_thread(priority: i32) -> bool {
    set_policy(0, libc::SCHED_RR | libc::SCHED_RESET_ON_FORK, priority)
}

/// Give this thread the usual priority back, which is always allowed.
pub(super) fn demote_current_thread() {
    // The flag may not be taken back without a privilege, so it stays.
    if !set_policy(0, libc::SCHED_OTHER | libc::SCHED_RESET_ON_FORK, 0) {
        set_policy(0, libc::SCHED_OTHER, 0);
    }
}

/// Whether this thread runs in real time.
pub(super) fn is_realtime() -> bool {
    // SAFETY: takes the id 0, this thread, and only reads.
    let policy = unsafe { libc::sched_getscheduler(0) };
    policy >= 0
        && matches!(
            policy & !libc::SCHED_RESET_ON_FORK,
            libc::SCHED_RR | libc::SCHED_FIFO
        )
}

/// Whether a real-time thread ran too long. None is limited again then.
pub(super) fn has_overrun() -> bool {
    OVERRUN.load(Ordering::Relaxed)
}

/// Called by the kernel, on any thread, when a real-time thread ran for
/// the first limit without waiting: every registered thread goes back to
/// the usual priority, before the second limit would end the process.
extern "C" fn give_back_all(_signal: libc::c_int) {
    OVERRUN.store(true, Ordering::Relaxed);
    for place in &THREADS {
        let thread = place.load(Ordering::Acquire);
        if thread != 0 {
            set_policy(thread, libc::SCHED_OTHER | libc::SCHED_RESET_ON_FORK, 0);
        }
    }
}

/// Limit the time a real-time thread of this process may run without
/// waiting to `limit_usec`, with a warning at half of it that is handled.
/// A stricter limit already there is kept.
pub(super) fn limit_realtime(limit_usec: u64) -> io::Result<()> {
    handle_overruns()?;
    let mut current = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `current` is a valid out pointer.
    if unsafe { libc::getrlimit(libc::RLIMIT_RTTIME, &raw mut current) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let hard = current.rlim_max.min(limit_usec);
    let wanted = libc::rlimit {
        rlim_cur: current.rlim_cur.min(hard / 2),
        rlim_max: hard,
    };
    // SAFETY: `wanted` is valid for the call.
    if unsafe { libc::setrlimit(libc::RLIMIT_RTTIME, &raw const wanted) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Handle the kernel's warning, unless something in the process already
/// does.
fn handle_overruns() -> io::Result<()> {
    static HANDLED: AtomicBool = AtomicBool::new(false);
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        // SAFETY: `sigaction` is plain data, for which zero is valid: no
        // flags, an empty mask and the default action.
        let mut previous: libc::sigaction = unsafe { std::mem::zeroed() };
        // SAFETY: only reads the current action into a valid pointer.
        let read =
            unsafe { libc::sigaction(libc::SIGXCPU, std::ptr::null(), &raw mut previous) } == 0;
        if !read || previous.sa_sigaction != libc::SIG_DFL {
            return;
        }
        // SAFETY: as above.
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        action.sa_sigaction = give_back_all as extern "C" fn(libc::c_int) as libc::sighandler_t;
        action.sa_flags = libc::SA_RESTART;
        // SAFETY: the handler has the signature of a handler without
        // `SA_SIGINFO`, lives as long as the program, and only stores to
        // atomics and makes a system call, both safe in a signal handler.
        let installed =
            unsafe { libc::sigaction(libc::SIGXCPU, &raw const action, std::ptr::null_mut()) } == 0;
        HANDLED.store(installed, Ordering::Relaxed);
    });
    if HANDLED.load(Ordering::Relaxed) {
        Ok(())
    } else {
        Err(io::Error::other("the overrun warning cannot be handled"))
    }
}
