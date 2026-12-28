//! Real-time threads through the time-constraint policy of macOS, the one
//! Core Audio's own threads run with.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use openrecord_application::ports::audio::{RealtimeClass, RealtimeGuard, RealtimeThreads};

use super::clock::host_ticks;

/// `THREAD_STANDARD_POLICY` and `THREAD_TIME_CONSTRAINT_POLICY`.
const STANDARD_POLICY: u32 = 1;
const TIME_CONSTRAINT_POLICY: u32 = 2;

/// `thread_time_constraint_policy_data_t`, in host time.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct TimeConstraint {
    period: u32,
    computation: u32,
    constraint: u32,
    preemptible: u32,
}

/// 32-bit words in [`TimeConstraint`].
const TIME_CONSTRAINT_COUNT: u32 = 4;

unsafe extern "C" {
    static mach_task_self_: u32;
    fn mach_thread_self() -> u32;
    fn mach_port_deallocate(task: u32, name: u32) -> i32;
    fn thread_policy_set(thread: u32, flavor: u32, policy: *const u32, count: u32) -> i32;
}

/// Gives threads the time-constraint policy. Only the calling thread
/// changes, and its guard gives it the standard policy back.
#[derive(Debug, Clone, Copy, Default)]
pub struct TimeConstraintThreads;

/// The calling thread's port, released on drop.
struct ThisThread(u32);

impl ThisThread {
    fn new() -> Self {
        // SAFETY: no arguments; the reference it adds is released on drop.
        Self(unsafe { mach_thread_self() })
    }

    fn set(&self, flavor: u32, policy: &TimeConstraint, count: u32) -> bool {
        // SAFETY: `count` words of a live policy at most.
        let status =
            unsafe { thread_policy_set(self.0, flavor, (&raw const *policy).cast(), count) };
        status == 0
    }
}

impl Drop for ThisThread {
    fn drop(&mut self) {
        // SAFETY: the reference `new` took, released once.
        unsafe { mach_port_deallocate(mach_task_self_, self.0) };
    }
}

/// Keeps the thread real time. Not `Send`: it reverts the thread it is
/// dropped on, which must be the one it promoted.
#[derive(Debug)]
struct Guard(std::marker::PhantomData<*const ()>);

impl RealtimeGuard for Guard {}

impl Drop for Guard {
    fn drop(&mut self) {
        ThisThread::new().set(STANDARD_POLICY, &TimeConstraint::default(), 0);
    }
}

/// The policy of `class`: every 10 ms, the engine's block, a few
/// milliseconds of work, done before the next one. The scheduler may still
/// interrupt it.
fn policy(class: RealtimeClass) -> TimeConstraint {
    let (computation_ms, constraint_ms) = match class {
        RealtimeClass::ProAudio => (4, 8),
        RealtimeClass::Audio => (2, 10),
    };
    let ticks = |ms: u64| u32::try_from(host_ticks(ms * 1_000_000)).unwrap_or(u32::MAX);
    TimeConstraint {
        period: ticks(10),
        computation: ticks(computation_ms),
        constraint: ticks(constraint_ms),
        preemptible: 1,
    }
}

impl RealtimeThreads for TimeConstraintThreads {
    fn promote_current_thread(&self, class: RealtimeClass) -> Option<Box<dyn RealtimeGuard>> {
        ThisThread::new()
            .set(
                TIME_CONSTRAINT_POLICY,
                &policy(class),
                TIME_CONSTRAINT_COUNT,
            )
            .then(|| Box::new(Guard(std::marker::PhantomData)) as Box<dyn RealtimeGuard>)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" {
        fn thread_policy_get(
            thread: u32,
            flavor: u32,
            policy: *mut u32,
            count: *mut u32,
            get_default: *mut u32,
        ) -> i32;
    }

    /// The time constraint of this thread, `None` when it has the
    /// default.
    fn current() -> Option<TimeConstraint> {
        let thread = ThisThread::new();
        let mut policy = TimeConstraint::default();
        let mut count = TIME_CONSTRAINT_COUNT;
        let mut default = 0;
        // SAFETY: room for the policy, its count and the flag.
        let status = unsafe {
            thread_policy_get(
                thread.0,
                TIME_CONSTRAINT_POLICY,
                (&raw mut policy).cast(),
                &raw mut count,
                &raw mut default,
            )
        };
        (status == 0 && default == 0).then_some(policy)
    }

    #[test]
    fn a_thread_is_promoted_and_given_back() {
        std::thread::spawn(|| {
            assert_eq!(current(), None);
            for class in [RealtimeClass::ProAudio, RealtimeClass::Audio] {
                let guard = TimeConstraintThreads
                    .promote_current_thread(class)
                    .expect("macOS lets any thread ask for it");
                let set = current().expect("promoted");
                let asked = policy(class);
                assert_eq!(
                    (set.period, set.constraint),
                    (asked.period, asked.constraint)
                );
                // The system rounds a short computation up.
                assert!(set.computation >= asked.computation, "{set:?}");
                drop(guard);
                assert_eq!(current(), None);
            }
        })
        .join()
        .unwrap();
    }
}
