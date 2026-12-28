//! Real-time priority for audio threads on Linux (ADR-0384).
//!
//! Two ways, tried in this order:
//!
//! 1. Ask the kernel (`SCHED_RR`). It accepts when the user may, which
//!    distributions grant to an audio group.
//! 2. Ask RealtimeKit over the system D-Bus ([`rtkit`]), the service
//!    desktops run for this. It gives the priority to threads that can
//!    not take the computer over: the process must limit the time a
//!    real-time thread runs without ever waiting, past which the kernel
//!    ends the *process*. This program would rather lose the priority
//!    than a recording, so it asks for a warning first and gives the
//!    priority of its threads back when it comes ([`sched`]).
//!
//! When neither accepts, the thread keeps its usual priority and sound
//! goes on; [`promote_current_thread`](RealtimeThreads::promote_current_thread)
//! never fails.
//!
//! References:
//! <https://man7.org/linux/man-pages/man7/sched.7.html>,
//! <https://git.0pointer.net/rtkit.git/tree/README>.

mod rtkit;
mod sched;

use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, Ordering};

use openrecord_application::ports::audio::{RealtimeClass, RealtimeGuard, RealtimeThreads};

/// Priorities asked for, from 1 to 99. Below the sound server's own
/// threads and within what RealtimeKit grants (20).
const PRO_AUDIO: i32 = 10;
const AUDIO: i32 = 5;

/// Set once RealtimeKit did not answer: the next threads do not wait for
/// it again.
static RTKIT_SILENT: AtomicBool = AtomicBool::new(false);

/// Gives threads real-time priority where the system lets it.
#[derive(Debug, Clone, Copy, Default)]
pub struct LinuxRealtimeThreads;

/// Keeps the thread at its real-time priority.
#[derive(Debug)]
struct Promoted {
    registration: Option<sched::Registration>,
    /// The guard stays on its thread, whose priority it gives back.
    not_send: PhantomData<*const ()>,
}

impl RealtimeGuard for Promoted {}

impl Drop for Promoted {
    fn drop(&mut self) {
        sched::demote_current_thread();
        // Only then may its place be taken by another thread.
        drop(self.registration.take());
    }
}

impl RealtimeThreads for LinuxRealtimeThreads {
    fn promote_current_thread(&self, class: RealtimeClass) -> Option<Box<dyn RealtimeGuard>> {
        let priority = match class {
            RealtimeClass::ProAudio => PRO_AUDIO,
            RealtimeClass::Audio => AUDIO,
        };
        // Known to the overrun handler before it can overrun.
        let registration = sched::register_current_thread()?;
        let promoted = sched::promote_current_thread(priority) || ask_rtkit(priority);
        promoted.then(|| {
            Box::new(Promoted {
                registration: Some(registration),
                not_send: PhantomData,
            }) as Box<dyn RealtimeGuard>
        })
    }
}

fn ask_rtkit(priority: i32) -> bool {
    if RTKIT_SILENT.load(Ordering::Relaxed) || sched::has_overrun() {
        return false;
    }
    match rtkit::promote(sched::current_thread(), priority) {
        Ok(()) => sched::is_realtime(),
        Err(error) => {
            if matches!(
                error.kind(),
                std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
            ) {
                RTKIT_SILENT.store(true, Ordering::Relaxed);
            }
            tracing::debug!(%error, "no real-time priority for this audio thread");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_is_promoted_or_not_and_always_goes_back() {
        std::thread::spawn(|| {
            let guard = LinuxRealtimeThreads.promote_current_thread(RealtimeClass::ProAudio);
            println!("real-time priority available: {}", guard.is_some());
            assert_eq!(guard.is_some(), sched::is_realtime());
            drop(guard);
            assert!(!sched::is_realtime());
        })
        .join()
        .unwrap();
    }

    #[test]
    #[ignore = "needs RealtimeKit and a user who may not take the priority directly"]
    fn a_thread_that_never_waits_loses_its_priority_and_nothing_else_live() {
        std::thread::spawn(|| {
            assert!(!sched::promote_current_thread(PRO_AUDIO), "not directly");
            let guard = LinuxRealtimeThreads.promote_current_thread(RealtimeClass::ProAudio);
            assert!(guard.is_some(), "RealtimeKit gives it");
            assert!(sched::is_realtime());
            // Past the limit at which the kernel ends the process.
            let start = std::time::Instant::now();
            while start.elapsed() < std::time::Duration::from_millis(600) {
                std::hint::spin_loop();
            }
            assert!(!sched::is_realtime());
            assert!(sched::has_overrun());
            drop(guard);
        })
        .join()
        .unwrap();
    }
}
