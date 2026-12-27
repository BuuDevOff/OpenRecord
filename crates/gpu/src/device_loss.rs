//! Device loss recovery (ADR-0060 section 4, ADR-0106).
//!
//! A GPU device can be removed, hung or reset at any time: a driver
//! update, a TDR, an external GPU unplugged. Every object made from it is
//! lost with it. [`DeviceSupervisor`] owns one device made by a
//! [`DeviceFactory`] and runs the recovery the user of a device needs:
//!
//! - **Detection.** A failed call is reported with
//!   [`DeviceSupervisor::observe_failure`]. The device is lost when the
//!   error says so ([`GpuError::is_device_lost`]) or when the device's own
//!   health check ([`DeviceHealth::check_health`], the removed reason on
//!   Direct3D 11) fails. Any other failure leaves the device in use.
//! - **Report once.** One loss gives one [`DeviceEvent::Lost`], however
//!   many calls fail on the lost device before the caller stops using it.
//! - **Rebuild.** The lost device and everything made from it are dropped
//!   at once. A new one is made by the factory on the next
//!   [`DeviceSupervisor::device`] call that comes after a retry delay,
//!   which doubles after each failed attempt up to a ceiling, so a GPU
//!   that stays gone costs one attempt every few seconds, then none once
//!   the attempts run out ([`DeviceEvent::GaveUp`]).
//!
//! The supervisor has no clock of its own: every call takes `now`, the
//! time since any fixed origin on a monotonic clock, so tests drive it
//! with a fake clock. It holds no lock and starts no thread; callers that
//! share it put it behind their own mutex.
//!
//! Device loss in a recording is not handled here: ADR-0060 ends that
//! pipeline instead of switching devices in the middle of a file. The
//! supervisor serves what writes nothing durable, such as the program
//! preview.

use std::time::Duration;

use crate::GpuError;

/// What a device says about its own state.
pub trait DeviceHealth {
    /// `Ok` while the device can be used; the reason it was lost
    /// otherwise.
    ///
    /// # Errors
    ///
    /// [`GpuError::DeviceRemoved`] once the device was removed, hung or
    /// reset.
    fn check_health(&self) -> Result<(), GpuError>;
}

impl<T: DeviceHealth + ?Sized> DeviceHealth for std::sync::Arc<T> {
    fn check_health(&self) -> Result<(), GpuError> {
        (**self).check_health()
    }
}

/// Makes the device a [`DeviceSupervisor`] owns, and everything that
/// belongs to it (a renderer, its pools and shaders).
pub trait DeviceFactory {
    /// The device, or the object that owns it.
    type Device: DeviceHealth;

    /// Make a new device.
    ///
    /// # Errors
    ///
    /// Whatever made the creation fail; the supervisor retries later.
    fn create(&mut self) -> Result<Self::Device, GpuError>;
}

/// When the supervisor tries again after a lost device or a failed
/// creation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoveryPolicy {
    /// Delay before the first attempt after a loss or a failed creation.
    pub first_retry: Duration,
    /// Ceiling of the delay, which doubles after each failed attempt.
    pub max_retry: Duration,
    /// Failed creations in a row after which the supervisor stops trying.
    /// `None`: never stop.
    pub max_attempts: Option<u32>,
}

impl RecoveryPolicy {
    /// Half a second, doubling up to eight seconds, six failed attempts in
    /// a row at most: about 24 s of retries before giving up.
    pub const DEFAULT: Self = Self {
        first_retry: Duration::from_millis(500),
        max_retry: Duration::from_secs(8),
        max_attempts: Some(6),
    };
}

impl Default for RecoveryPolicy {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Something the caller should log or show, at most once per occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceEvent {
    /// A device was made for the first time.
    Created,
    /// The device was lost. Reported once per loss.
    Lost {
        /// Why: the failing call's error or the device's removed reason.
        reason: GpuError,
    },
    /// An attempt to make a device failed.
    CreateFailed {
        /// The factory's error.
        error: GpuError,
        /// Failed attempts in a row, this one included.
        attempt: u32,
    },
    /// A new device replaced a lost one, or was made after failed
    /// attempts.
    Restored {
        /// Failed attempts before this one succeeded.
        failed_attempts: u32,
    },
    /// The attempts ran out: no device will be made again until
    /// [`DeviceSupervisor::reset`].
    GaveUp {
        /// Failed attempts in a row.
        attempts: u32,
    },
}

/// Counters of a [`DeviceSupervisor`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeviceLossStats {
    /// Devices made, the first one included.
    pub created: u64,
    /// Losses detected.
    pub losses: u64,
    /// Devices made after a loss or a failed attempt.
    pub restored: u64,
    /// Failed creations.
    pub failed_attempts: u64,
}

/// Where the supervisor is.
#[derive(Debug)]
enum State<D> {
    /// No device was asked for yet.
    Idle,
    /// The device in use.
    Ready(D),
    /// No device: the next attempt is due at `due`.
    Waiting {
        due: Duration,
        delay: Duration,
        failed: u32,
        /// A device was in use before, so a success is a restoration.
        after_loss: bool,
    },
    /// The attempts ran out.
    GaveUp,
}

/// Owns a device and recovers it when it is lost (see the module
/// documentation).
#[derive(Debug)]
pub struct DeviceSupervisor<F: DeviceFactory> {
    factory: F,
    policy: RecoveryPolicy,
    state: State<F::Device>,
    events: Vec<DeviceEvent>,
    stats: DeviceLossStats,
}

impl<F: DeviceFactory> DeviceSupervisor<F> {
    /// A supervisor that makes its first device on the first
    /// [`device`](Self::device) call.
    #[must_use]
    pub fn new(factory: F, policy: RecoveryPolicy) -> Self {
        Self {
            factory,
            policy,
            state: State::Idle,
            events: Vec::new(),
            stats: DeviceLossStats::default(),
        }
    }

    /// Counters so far.
    #[must_use]
    pub fn stats(&self) -> DeviceLossStats {
        self.stats
    }

    /// The factory, to read its configuration.
    #[must_use]
    pub fn factory(&self) -> &F {
        &self.factory
    }

    /// Whether a device is in use now.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        matches!(self.state, State::Ready(_))
    }

    /// Whether the attempts ran out.
    #[must_use]
    pub fn gave_up(&self) -> bool {
        matches!(self.state, State::GaveUp)
    }

    /// The events since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<DeviceEvent> {
        std::mem::take(&mut self.events)
    }

    /// The device, made now when none is in use and an attempt is due.
    /// `None` while waiting for the next attempt or after giving up: the
    /// caller uses its fallback meanwhile.
    pub fn device(&mut self, now: Duration) -> Option<&F::Device> {
        let attempt = match self.state {
            State::Idle => Some((0, false, Duration::ZERO)),
            State::Waiting {
                due,
                delay,
                failed,
                after_loss,
            } if now >= due => Some((failed, after_loss, delay)),
            _ => None,
        };
        if let Some((failed, after_loss, delay)) = attempt {
            self.attempt(now, failed, after_loss, delay);
        }
        match &self.state {
            State::Ready(device) => Some(device),
            _ => None,
        }
    }

    fn attempt(&mut self, now: Duration, failed: u32, after_loss: bool, delay: Duration) {
        match self.factory.create() {
            Ok(device) => {
                self.stats.created += 1;
                if after_loss || failed > 0 {
                    self.stats.restored += 1;
                    self.events.push(DeviceEvent::Restored {
                        failed_attempts: failed,
                    });
                } else {
                    self.events.push(DeviceEvent::Created);
                }
                self.state = State::Ready(device);
            }
            Err(error) => {
                let failed = failed.saturating_add(1);
                self.stats.failed_attempts += 1;
                self.events.push(DeviceEvent::CreateFailed {
                    error,
                    attempt: failed,
                });
                if self.policy.max_attempts.is_some_and(|max| failed >= max) {
                    self.events.push(DeviceEvent::GaveUp { attempts: failed });
                    self.state = State::GaveUp;
                    return;
                }
                // The first failure waits the first delay; each later one
                // doubles the delay it waited, up to the ceiling.
                let delay = if failed == 1 && delay.is_zero() {
                    self.policy.first_retry
                } else {
                    delay.saturating_mul(2).min(self.policy.max_retry)
                };
                self.state = State::Waiting {
                    due: now.saturating_add(delay),
                    delay,
                    failed,
                    after_loss,
                };
            }
        }
    }

    /// A call on the device failed with `error` (`None` when the caller
    /// only knows that it failed). Returns whether the device is lost; a
    /// lost device is dropped at once and [`DeviceEvent::Lost`] reported,
    /// once. Does nothing when no device is in use.
    pub fn observe_failure(&mut self, error: Option<&GpuError>, now: Duration) -> bool {
        let State::Ready(device) = &self.state else {
            return false;
        };
        let reason = match (error, device.check_health()) {
            (_, Err(removed)) => removed,
            (Some(error), Ok(())) if error.is_device_lost() => error.clone(),
            _ => return false,
        };
        self.lose(reason, now);
        true
    }

    /// Check the device's health without a failed call (for example once
    /// a second): a lost device is handled as in
    /// [`observe_failure`](Self::observe_failure).
    pub fn check(&mut self, now: Duration) -> bool {
        self.observe_failure(None, now)
    }

    fn lose(&mut self, reason: GpuError, now: Duration) {
        self.stats.losses += 1;
        self.events.push(DeviceEvent::Lost { reason });
        let delay = self.policy.first_retry;
        // Dropping the device here releases it and everything made from
        // it before the next one is made.
        self.state = State::Waiting {
            due: now.saturating_add(delay),
            delay,
            failed: 0,
            after_loss: true,
        };
    }

    /// Let go of the device in use: the next [`device`](Self::device) call
    /// makes one at once. A pending delay and a give-up are kept.
    pub fn release(&mut self) {
        if self.is_ready() {
            self.state = State::Idle;
        }
    }

    /// Forget a give-up or a pending delay: the next
    /// [`device`](Self::device) call tries at once. For a caller that
    /// starts again after a pause (a preview shown again, ADR-0060).
    /// A device in use is kept.
    pub fn reset(&mut self) {
        match &mut self.state {
            State::GaveUp => {
                self.state = State::Waiting {
                    due: Duration::ZERO,
                    delay: Duration::ZERO,
                    failed: 0,
                    after_loss: true,
                };
            }
            State::Waiting {
                due, delay, failed, ..
            } => {
                *due = Duration::ZERO;
                *delay = Duration::ZERO;
                *failed = 0;
            }
            State::Idle | State::Ready(_) => {}
        }
    }
}

/// Direct3D 11: the device's removed reason.
#[cfg(windows)]
impl DeviceHealth for crate::d3d11::D3d11Device {
    fn check_health(&self) -> Result<(), GpuError> {
        self.removed_reason()
    }
}

/// Makes a shared Direct3D 11 device on the adapter a preference picks.
#[cfg(windows)]
#[derive(Debug, Clone, Copy)]
pub struct D3d11DeviceFactory {
    /// Which adapter.
    pub preference: crate::d3d11::AdapterPreference,
}

#[cfg(windows)]
impl DeviceFactory for D3d11DeviceFactory {
    type Device = std::sync::Arc<crate::d3d11::D3d11Device>;

    fn create(&mut self) -> Result<Self::Device, GpuError> {
        crate::d3d11::D3d11Device::create(self.preference)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    use super::*;
    use crate::{DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED};

    /// A device whose removal the test sets.
    #[derive(Debug)]
    struct FakeDevice {
        id: u32,
        removed: Rc<Cell<Option<i32>>>,
    }

    impl DeviceHealth for FakeDevice {
        fn check_health(&self) -> Result<(), GpuError> {
            match self.removed.get() {
                None => Ok(()),
                Some(hresult) => Err(GpuError::DeviceRemoved {
                    call: "GetDeviceRemovedReason",
                    hresult,
                }),
            }
        }
    }

    /// Makes fake devices; each creation takes the next scripted outcome
    /// (success when the script is empty).
    #[derive(Debug, Default)]
    struct FakeFactory {
        script: VecDeque<bool>,
        made: u32,
        calls: u32,
        /// Removal flag of the last device made.
        last: Rc<Cell<Option<i32>>>,
    }

    impl FakeFactory {
        fn failing(times: usize) -> Self {
            Self {
                script: std::iter::repeat_n(false, times).collect(),
                ..Self::default()
            }
        }
    }

    impl DeviceFactory for FakeFactory {
        type Device = FakeDevice;

        fn create(&mut self) -> Result<FakeDevice, GpuError> {
            self.calls += 1;
            if self.script.pop_front() == Some(false) {
                return Err(GpuError::NoAdapter("fake".into()));
            }
            self.made += 1;
            self.last = Rc::new(Cell::new(None));
            Ok(FakeDevice {
                id: self.made,
                removed: Rc::clone(&self.last),
            })
        }
    }

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    const POLICY: RecoveryPolicy = RecoveryPolicy {
        first_retry: Duration::from_millis(100),
        max_retry: Duration::from_millis(400),
        max_attempts: Some(5),
    };

    fn lost_events(events: &[DeviceEvent]) -> usize {
        events
            .iter()
            .filter(|event| matches!(event, DeviceEvent::Lost { .. }))
            .count()
    }

    #[test]
    fn the_first_device_is_made_on_first_use_and_kept() {
        let mut supervisor = DeviceSupervisor::new(FakeFactory::default(), POLICY);
        assert!(!supervisor.is_ready());
        assert_eq!(supervisor.factory().calls, 0);
        assert_eq!(supervisor.device(ms(0)).map(|d| d.id), Some(1));
        assert_eq!(supervisor.device(ms(5)).map(|d| d.id), Some(1));
        assert_eq!(supervisor.factory().calls, 1);
        assert_eq!(supervisor.take_events(), vec![DeviceEvent::Created]);
        assert_eq!(supervisor.take_events(), Vec::new());
    }

    #[test]
    fn a_released_device_is_made_again_at_once_and_a_delay_stays() {
        let mut supervisor = DeviceSupervisor::new(FakeFactory::default(), POLICY);
        assert!(supervisor.device(ms(0)).is_some());
        supervisor.release();
        assert!(!supervisor.is_ready());
        assert_eq!(supervisor.device(ms(1)).map(|d| d.id), Some(2));
        supervisor.factory.last.set(Some(DXGI_ERROR_DEVICE_REMOVED));
        assert!(supervisor.check(ms(2)));
        supervisor.release();
        assert!(supervisor.device(ms(3)).is_none(), "the delay stays");
        assert!(supervisor.device(ms(102)).is_some());
    }

    #[test]
    fn a_removed_device_is_reported_once_and_rebuilt_after_the_delay() {
        let mut supervisor = DeviceSupervisor::new(FakeFactory::default(), POLICY);
        assert!(supervisor.device(ms(0)).is_some());
        supervisor.take_events();
        // The driver removes the device: the next call fails with an error
        // that does not say so (a mapped compositor error), but the health
        // check does.
        supervisor
            .factory()
            .last
            .set(Some(DXGI_ERROR_DEVICE_REMOVED));
        assert!(supervisor.observe_failure(None, ms(10)));
        // Later failures of calls made with the old device change nothing.
        assert!(!supervisor.observe_failure(None, ms(11)));
        let lost = GpuError::DeviceRemoved {
            call: "Draw",
            hresult: DXGI_ERROR_DEVICE_HUNG,
        };
        assert!(!supervisor.observe_failure(Some(&lost), ms(12)));
        let events = supervisor.take_events();
        assert_eq!(
            events,
            vec![DeviceEvent::Lost {
                reason: GpuError::DeviceRemoved {
                    call: "GetDeviceRemovedReason",
                    hresult: DXGI_ERROR_DEVICE_REMOVED,
                },
            }]
        );
        // No device during the delay; the fallback draws.
        assert!(supervisor.device(ms(50)).is_none());
        assert!(supervisor.device(ms(109)).is_none());
        assert_eq!(supervisor.factory().calls, 1);
        // The delay is over: a new device.
        assert_eq!(supervisor.device(ms(110)).map(|d| d.id), Some(2));
        assert_eq!(
            supervisor.take_events(),
            vec![DeviceEvent::Restored { failed_attempts: 0 }]
        );
        assert_eq!(
            supervisor.stats(),
            DeviceLossStats {
                created: 2,
                losses: 1,
                restored: 1,
                failed_attempts: 0,
            }
        );
    }

    #[test]
    fn a_lost_error_marks_the_device_lost_even_when_it_reports_healthy() {
        let mut supervisor = DeviceSupervisor::new(FakeFactory::default(), POLICY);
        assert!(supervisor.device(ms(0)).is_some());
        let lost = GpuError::from_hresult("Present", DXGI_ERROR_DEVICE_HUNG, "hung");
        assert!(supervisor.observe_failure(Some(&lost), ms(1)));
        assert!(!supervisor.is_ready());
        assert!(matches!(
            supervisor.take_events().last(),
            Some(DeviceEvent::Lost { reason }) if *reason == lost
        ));
    }

    #[test]
    fn other_failures_keep_the_device() {
        let mut supervisor = DeviceSupervisor::new(FakeFactory::default(), POLICY);
        assert!(supervisor.device(ms(0)).is_some());
        let pool = GpuError::PoolExhausted { in_use: 4, max: 4 };
        assert!(!supervisor.observe_failure(Some(&pool), ms(1)));
        assert!(!supervisor.observe_failure(None, ms(2)));
        assert!(!supervisor.check(ms(3)));
        assert_eq!(supervisor.device(ms(4)).map(|d| d.id), Some(1));
        assert_eq!(supervisor.stats().losses, 0);
    }

    #[test]
    fn failed_attempts_back_off_then_give_up_once() {
        let mut supervisor = DeviceSupervisor::new(FakeFactory::failing(10), POLICY);
        // Attempt 1 at 0 ms fails: wait 100, then 200, 400, 400 (ceiling).
        let mut now = ms(0);
        let mut attempts_at = Vec::new();
        while now <= ms(3_000) {
            let before = supervisor.factory().calls;
            assert!(supervisor.device(now).is_none());
            if supervisor.factory().calls > before {
                attempts_at.push(now.as_millis());
            }
            now += ms(10);
        }
        assert_eq!(attempts_at, vec![0, 100, 300, 700, 1_100]);
        assert!(supervisor.gave_up());
        let events = supervisor.take_events();
        let failures: Vec<u32> = events
            .iter()
            .filter_map(|event| match event {
                DeviceEvent::CreateFailed { attempt, .. } => Some(*attempt),
                _ => None,
            })
            .collect();
        assert_eq!(failures, vec![1, 2, 3, 4, 5]);
        assert_eq!(events.last(), Some(&DeviceEvent::GaveUp { attempts: 5 }));
        assert_eq!(supervisor.stats().failed_attempts, 5);
        // After giving up nothing is tried, until a reset.
        assert!(supervisor.device(ms(60_000)).is_none());
        assert_eq!(supervisor.factory().calls, 5);
        supervisor.reset();
        // The script still fails five more times; the reset tries at once.
        assert!(supervisor.device(ms(60_001)).is_none());
        assert_eq!(supervisor.factory().calls, 6);
    }

    #[test]
    fn a_device_made_after_failures_is_a_restoration() {
        let mut supervisor = DeviceSupervisor::new(FakeFactory::failing(2), POLICY);
        assert!(supervisor.device(ms(0)).is_none());
        assert!(supervisor.device(ms(100)).is_none());
        assert_eq!(supervisor.device(ms(300)).map(|d| d.id), Some(1));
        let events = supervisor.take_events();
        assert_eq!(
            events.last(),
            Some(&DeviceEvent::Restored { failed_attempts: 2 })
        );
        assert_eq!(lost_events(&events), 0);
    }

    #[test]
    fn each_loss_is_reported_once() {
        let mut supervisor = DeviceSupervisor::new(FakeFactory::default(), POLICY);
        let mut now = ms(0);
        let mut events = Vec::new();
        for _ in 0..3 {
            assert!(supervisor.device(now).is_some());
            supervisor
                .factory()
                .last
                .set(Some(DXGI_ERROR_DEVICE_REMOVED));
            for _ in 0..5 {
                supervisor.observe_failure(None, now);
            }
            events.extend(supervisor.take_events());
            now += ms(100);
        }
        assert_eq!(lost_events(&events), 3);
        assert_eq!(supervisor.stats().losses, 3);
        assert_eq!(supervisor.stats().restored, 2);
    }

    #[test]
    fn a_reset_cuts_a_pending_delay_short() {
        let mut supervisor = DeviceSupervisor::new(FakeFactory::default(), POLICY);
        assert!(supervisor.device(ms(0)).is_some());
        supervisor
            .factory()
            .last
            .set(Some(DXGI_ERROR_DEVICE_REMOVED));
        assert!(supervisor.check(ms(1)));
        assert!(supervisor.device(ms(2)).is_none());
        supervisor.reset();
        assert_eq!(supervisor.device(ms(3)).map(|d| d.id), Some(2));
    }

    #[test]
    fn unlimited_attempts_keep_trying_at_the_ceiling() {
        let policy = RecoveryPolicy {
            max_attempts: None,
            ..POLICY
        };
        let mut supervisor = DeviceSupervisor::new(FakeFactory::failing(50), policy);
        let mut now = ms(0);
        while now <= ms(10_000) {
            supervisor.device(now);
            now += ms(50);
        }
        assert!(!supervisor.gave_up());
        // 0, 100, 300, 700, then every 400 ms: 1100 ... 9900.
        assert_eq!(supervisor.factory().calls, 4 + 23);
    }

    #[cfg(windows)]
    #[test]
    fn a_warp_device_is_made_and_reports_healthy() {
        let factory = D3d11DeviceFactory {
            preference: crate::d3d11::AdapterPreference::Warp,
        };
        let mut supervisor = DeviceSupervisor::new(factory, POLICY);
        let device = supervisor.device(ms(0)).expect("WARP ships with Windows");
        assert!(device.adapter().software);
        assert!(!supervisor.check(ms(1)));
        assert!(supervisor.is_ready());
        assert_eq!(supervisor.take_events(), vec![DeviceEvent::Created]);
    }
}
