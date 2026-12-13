//! Keep the system awake while a recording or a stream runs (ADR-0065).
//!
//! [`StayAwake`] keeps at most one hold per [`AwakeReason`]: it takes it
//! when the reason becomes active and drops it when the reason ends, so
//! the system stays out of idle sleep until the last active reason ends. A
//! failure is logged once per activation and never stops a recording or a
//! stream; a later `set(reason, true)` while the reason is still active
//! tries again. The composition root calls [`StayAwake::set`] around the
//! recorder's start and stop and the streaming service's start and stop,
//! from a control thread, never a real-time one.
//!
//! Taking and releasing a hold may wait for the system (a D-Bus round
//! trip on Linux), so both happen with the lock released: a query, or
//! the other reason, never waits behind them.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::ports::keep_awake::{AwakeHold, AwakeReason, KeepAwake};

/// One reason's state. A reason that ended is back to the default.
#[derive(Default)]
struct Slot {
    /// The reason is active: a hold is wanted.
    wanted: bool,
    hold: Option<AwakeHold>,
    /// A refusal was logged since the reason started.
    failure_logged: bool,
}

/// Holds the system awake for each active reason.
pub struct StayAwake {
    keep_awake: Arc<dyn KeepAwake>,
    slots: Mutex<[Slot; 2]>,
}

impl fmt::Debug for StayAwake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StayAwake")
            .field("recording_held", &self.is_held(AwakeReason::Recording))
            .field("streaming_held", &self.is_held(AwakeReason::Streaming))
            .finish_non_exhaustive()
    }
}

fn index(reason: AwakeReason) -> usize {
    match reason {
        AwakeReason::Recording => 0,
        AwakeReason::Streaming => 1,
    }
}

impl StayAwake {
    /// Nothing held yet.
    #[must_use]
    pub fn new(keep_awake: Arc<dyn KeepAwake>) -> Self {
        Self {
            keep_awake,
            slots: Mutex::new([Slot::default(), Slot::default()]),
        }
    }

    /// `reason` started (`true`) or ended (`false`). Never fails: a hold
    /// the system refuses is logged and the caller goes on.
    pub fn set(&self, reason: AwakeReason, active: bool) {
        if !active {
            // Taken out under the lock and dropped after it: dropping the
            // hold releases it, which may wait for the system.
            let ended = std::mem::take(&mut self.slots()[index(reason)]);
            drop(ended);
            return;
        }
        {
            let mut slots = self.slots();
            let slot = &mut slots[index(reason)];
            slot.wanted = true;
            if slot.hold.is_some() {
                return;
            }
        }
        // Asked with the lock released: the system may take its time.
        let taken = self.keep_awake.hold(reason);
        let mut slots = self.slots();
        let slot = &mut slots[index(reason)];
        let surplus = match taken {
            Ok(hold) if slot.wanted && slot.hold.is_none() => {
                slot.hold = Some(hold);
                None
            }
            // The reason ended while the system answered, or a concurrent
            // start stored its hold first: this one is not needed.
            Ok(hold) => Some(hold),
            Err(error) => {
                if slot.wanted && !slot.failure_logged {
                    slot.failure_logged = true;
                    tracing::warn!(?reason, %error, "could not keep the system awake");
                }
                None
            }
        };
        drop(slots);
        drop(surplus);
    }

    /// Whether a hold is taken for `reason`.
    #[must_use]
    pub fn is_held(&self, reason: AwakeReason) -> bool {
        self.slots()[index(reason)].hold.is_some()
    }

    fn slots(&self) -> MutexGuard<'_, [Slot; 2]> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use std::time::Duration;

    use crossbeam_channel::{unbounded, Receiver, Sender};

    use super::*;
    use crate::ports::keep_awake::KeepAwakeError;
    use crate::stand_ins::InMemoryKeepAwake;

    fn rig() -> (Arc<InMemoryKeepAwake>, StayAwake) {
        let keep_awake = Arc::new(InMemoryKeepAwake::default());
        let stay = StayAwake::new(keep_awake.clone());
        (keep_awake, stay)
    }

    fn live(keep_awake: &InMemoryKeepAwake) -> usize {
        keep_awake.held(AwakeReason::Recording) + keep_awake.held(AwakeReason::Streaming)
    }

    #[test]
    fn overlapping_sessions_hold_until_the_last_one_ends() {
        let (keep_awake, stay) = rig();
        assert_eq!(live(&keep_awake), 0);

        stay.set(AwakeReason::Recording, true);
        assert!(stay.is_held(AwakeReason::Recording));
        assert_eq!(keep_awake.held(AwakeReason::Recording), 1);

        stay.set(AwakeReason::Streaming, true);
        assert_eq!(keep_awake.held(AwakeReason::Streaming), 1);
        assert_eq!(live(&keep_awake), 2);

        // The recording ends first: the stream still keeps the system up.
        stay.set(AwakeReason::Recording, false);
        assert!(!stay.is_held(AwakeReason::Recording));
        assert!(stay.is_held(AwakeReason::Streaming));
        assert_eq!(live(&keep_awake), 1);

        // A new recording while the stream runs.
        stay.set(AwakeReason::Recording, true);
        assert_eq!(live(&keep_awake), 2);
        stay.set(AwakeReason::Streaming, false);
        assert_eq!(live(&keep_awake), 1);

        // The last one ends: nothing is held.
        stay.set(AwakeReason::Recording, false);
        assert_eq!(live(&keep_awake), 0);
        assert!(!stay.is_held(AwakeReason::Recording));
        assert!(!stay.is_held(AwakeReason::Streaming));
        assert_eq!(keep_awake.taken(), 3);
    }

    #[test]
    fn a_repeated_start_takes_one_hold() {
        let (keep_awake, stay) = rig();
        for _ in 0..3 {
            stay.set(AwakeReason::Recording, true);
        }
        assert_eq!(keep_awake.held(AwakeReason::Recording), 1);
        assert_eq!(keep_awake.taken(), 1);
        for _ in 0..2 {
            stay.set(AwakeReason::Recording, false);
        }
        assert_eq!(live(&keep_awake), 0);
        // Ending a reason that never started does nothing.
        stay.set(AwakeReason::Streaming, false);
        assert_eq!(keep_awake.taken(), 1);
    }

    #[test]
    fn a_refused_hold_neither_panics_nor_stops_anything() {
        let (keep_awake, stay) = rig();
        for refusal in [KeepAwakeError::Refused, KeepAwakeError::Unavailable] {
            keep_awake.refuse(Some(refusal));
            stay.set(AwakeReason::Streaming, true);
            stay.set(AwakeReason::Streaming, true);
            assert!(!stay.is_held(AwakeReason::Streaming));
            assert_eq!(live(&keep_awake), 0);
            stay.set(AwakeReason::Streaming, false);
        }
        // Still active when the system accepts again: the next start
        // notice takes the hold.
        stay.set(AwakeReason::Streaming, true);
        keep_awake.refuse(None);
        stay.set(AwakeReason::Streaming, true);
        assert!(stay.is_held(AwakeReason::Streaming));
        assert_eq!(keep_awake.held(AwakeReason::Streaming), 1);
        stay.set(AwakeReason::Streaming, false);
        assert_eq!(live(&keep_awake), 0);
    }

    #[test]
    fn dropping_the_service_releases_every_hold() {
        let (keep_awake, stay) = rig();
        stay.set(AwakeReason::Recording, true);
        stay.set(AwakeReason::Streaming, true);
        assert!(format!("{stay:?}").contains("recording_held: true"));
        drop(stay);
        assert_eq!(live(&keep_awake), 0);
    }

    /// A system that answers a hold only when the test lets it.
    struct GatedKeepAwake {
        entered: Sender<()>,
        answer: Receiver<()>,
        live: Arc<AtomicUsize>,
        taken: AtomicUsize,
    }

    impl GatedKeepAwake {
        fn new() -> (Arc<Self>, Receiver<()>, Sender<()>) {
            let (entered, entries) = unbounded();
            let (go, answer) = unbounded();
            let gate = Arc::new(Self {
                entered,
                answer,
                live: Arc::default(),
                taken: AtomicUsize::new(0),
            });
            (gate, entries, go)
        }

        fn live(&self) -> usize {
            self.live.load(Ordering::SeqCst)
        }
    }

    impl KeepAwake for GatedKeepAwake {
        fn hold(&self, _reason: AwakeReason) -> Result<AwakeHold, KeepAwakeError> {
            self.entered.send(()).unwrap();
            self.answer
                .recv()
                .map_err(|_| KeepAwakeError::Unavailable)?;
            self.taken.fetch_add(1, Ordering::SeqCst);
            self.live.fetch_add(1, Ordering::SeqCst);
            let live = Arc::clone(&self.live);
            Ok(AwakeHold::new(move || {
                live.fetch_sub(1, Ordering::SeqCst);
            }))
        }
    }

    const WAIT: Duration = Duration::from_secs(10);

    #[test]
    fn a_slow_system_blocks_neither_queries_nor_the_end_of_the_reason() {
        let (gate, entries, go) = GatedKeepAwake::new();
        let stay = Arc::new(StayAwake::new(gate.clone()));
        let starter = {
            let stay = Arc::clone(&stay);
            thread::spawn(move || stay.set(AwakeReason::Recording, true))
        };
        entries.recv_timeout(WAIT).unwrap();

        // The system has not answered: a query, the other reason and the
        // end of this one go through meanwhile.
        let (done, finished) = unbounded();
        let other = {
            let stay = Arc::clone(&stay);
            thread::spawn(move || {
                let held = stay.is_held(AwakeReason::Recording);
                assert!(format!("{stay:?}").contains("recording_held: false"));
                stay.set(AwakeReason::Streaming, false);
                stay.set(AwakeReason::Recording, false);
                done.send(held).unwrap();
            })
        };
        let held = finished
            .recv_timeout(WAIT)
            .expect("waited behind the system's answer");
        assert!(!held);
        other.join().unwrap();

        // The answer comes after the reason ended: the hold is released,
        // not kept.
        go.send(()).unwrap();
        starter.join().unwrap();
        assert!(!stay.is_held(AwakeReason::Recording));
        assert_eq!(gate.taken.load(Ordering::SeqCst), 1);
        assert_eq!(gate.live(), 0);

        // A later start takes a hold again.
        go.send(()).unwrap();
        stay.set(AwakeReason::Recording, true);
        assert!(stay.is_held(AwakeReason::Recording));
        assert_eq!(gate.live(), 1);
    }

    #[test]
    fn two_starts_racing_keep_one_hold() {
        let (gate, entries, go) = GatedKeepAwake::new();
        let stay = Arc::new(StayAwake::new(gate.clone()));
        let starters: Vec<_> = (0..2)
            .map(|_| {
                let stay = Arc::clone(&stay);
                thread::spawn(move || stay.set(AwakeReason::Streaming, true))
            })
            .collect();
        // Both asked the system before either got an answer.
        for _ in 0..2 {
            entries.recv_timeout(WAIT).unwrap();
        }
        for _ in 0..2 {
            go.send(()).unwrap();
        }
        for starter in starters {
            starter.join().unwrap();
        }
        assert!(stay.is_held(AwakeReason::Streaming));
        assert_eq!(gate.taken.load(Ordering::SeqCst), 2);
        assert_eq!(gate.live(), 1, "the second hold is released");
        stay.set(AwakeReason::Streaming, false);
        assert_eq!(gate.live(), 0);
    }

    #[test]
    fn holds_may_be_taken_and_dropped_on_different_threads() {
        let (keep_awake, stay) = rig();
        let stay = Arc::new(stay);
        let starter = Arc::clone(&stay);
        std::thread::spawn(move || starter.set(AwakeReason::Recording, true))
            .join()
            .unwrap();
        assert_eq!(keep_awake.held(AwakeReason::Recording), 1);
        let stopper = Arc::clone(&stay);
        std::thread::spawn(move || stopper.set(AwakeReason::Recording, false))
            .join()
            .unwrap();
        assert_eq!(live(&keep_awake), 0);
    }
}
