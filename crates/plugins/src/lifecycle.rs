//! Where a plugin stands, and what a fault does to it (ADR-0215, after
//! ADR-0064's lifecycle).
//!
//! ```text
//!  Installed --enable--> Enabled --started--> Running
//!                          ^  |                  |
//!               restart    |  +------fault-------+
//!               when due   |  v
//!                        Crashed --fault, the 4th within 10 min--> Disabled(TooManyFaults)
//!  any state but Installed --disable--> Disabled(User)
//!  Disabled(any) --enable--> Enabled, with the fault history cleared
//! ```
//!
//! A fault stops the plugin; it is started again after 1, 5, then 30
//! seconds. The fourth fault within 10 minutes disables it until the user
//! enables it again. The machine is pure: the caller gives it the time,
//! and nothing here starts or stops a process.

use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_host::PluginStatus;
use openrecord_application::ports::plugin_process::LimitHit;
use thiserror::Error;

/// Why a running or starting plugin was stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fault {
    /// The process could not be started.
    Spawn,
    /// The process ended, or its pipe closed, without being asked to.
    Exited,
    /// The process did not answer the handshake or a heartbeat in time,
    /// or stopped reading what the host sends.
    Unresponsive,
    /// The handshake named another protocol, identifier or version.
    Handshake,
    /// The process sent a frame that is not a message of the protocol,
    /// or a message out of turn.
    Protocol,
    /// The plugin said that it cannot go on, and why (ADR-0454).
    Failed,
    /// The process went beyond a quota the host does not let it exceed.
    Quota,
    /// The process went beyond a limit the system enforces on it, its
    /// memory (ADR-0269). The host stopped it, if it had not ended.
    Limit(LimitHit),
}

/// Why a plugin is disabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DisabledBy {
    /// The user disabled it.
    User,
    /// It faulted too often; the user must enable it again.
    TooManyFaults,
}

/// Where a plugin stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginState {
    /// Installed and never enabled.
    Installed,
    /// Enabled, to be started.
    Enabled,
    /// Started and past the handshake.
    Running,
    /// Stopped by a fault, to be started again at `restart_at`.
    Crashed {
        /// The fault that stopped it.
        fault: Fault,
        /// Faults within the policy's window, this one included.
        faults: u32,
        /// When it may be started again.
        restart_at: Instant,
    },
    /// Not running until the user enables it.
    Disabled(DisabledBy),
}

impl PluginState {
    /// What the plugin host port reports.
    #[must_use]
    pub const fn status(self) -> PluginStatus {
        match self {
            Self::Installed | Self::Disabled(DisabledBy::User) => PluginStatus::Disabled,
            Self::Enabled => PluginStatus::Starting,
            Self::Running => PluginStatus::Running,
            Self::Crashed { faults, .. } => PluginStatus::Faulted { faults },
            Self::Disabled(DisabledBy::TooManyFaults) => PluginStatus::Quarantined,
        }
    }
}

/// When a faulted plugin is started again, and when it is given up on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestartPolicy {
    /// Wait before the first, second, third... restart; the last one
    /// repeats if faults stay under the limit.
    pub backoff: Vec<Duration>,
    /// Faults older than this are forgotten.
    pub window: Duration,
    /// Faults within the window that are restarted; one more disables.
    pub max_restarts: u32,
}

impl Default for RestartPolicy {
    /// ADR-0064: restarts after 1, 5 and 30 seconds; the fourth fault
    /// within 10 minutes disables.
    fn default() -> Self {
        Self {
            backoff: vec![
                Duration::from_secs(1),
                Duration::from_secs(5),
                Duration::from_secs(30),
            ],
            window: Duration::from_mins(10),
            max_restarts: 3,
        }
    }
}

/// A change the state does not allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum TransitionError {
    /// The plugin is already enabled, starting or running.
    #[error("the plugin is already enabled")]
    AlreadyEnabled,
    /// Only a plugin being started can finish starting.
    #[error("the plugin is not being started")]
    NotStarting,
    /// Only a plugin being started or running can fault.
    #[error("the plugin is not running")]
    NotRunning,
    /// Only a crashed plugin whose wait is over can be restarted.
    #[error("the plugin is not waiting for a restart that is due")]
    NotDue,
    /// A plugin never enabled cannot be disabled.
    #[error("the plugin was never enabled")]
    NeverEnabled,
}

/// One plugin's state with its fault history.
#[derive(Debug, Clone)]
pub struct Lifecycle {
    state: PluginState,
    policy: RestartPolicy,
    faults: Vec<Instant>,
}

impl Lifecycle {
    /// A plugin just installed, with `policy`.
    #[must_use]
    pub fn new(policy: RestartPolicy) -> Self {
        Self {
            state: PluginState::Installed,
            policy,
            faults: Vec::new(),
        }
    }

    /// Where the plugin stands.
    #[must_use]
    pub const fn state(&self) -> PluginState {
        self.state
    }

    /// The user enables it: from installed or disabled, with the fault
    /// history cleared.
    pub fn enable(&mut self) -> Result<PluginState, TransitionError> {
        match self.state {
            PluginState::Installed | PluginState::Disabled(_) => {
                self.faults.clear();
                Ok(self.set(PluginState::Enabled))
            }
            _ => Err(TransitionError::AlreadyEnabled),
        }
    }

    /// The process passed the handshake.
    pub fn started(&mut self) -> Result<PluginState, TransitionError> {
        match self.state {
            PluginState::Enabled => Ok(self.set(PluginState::Running)),
            _ => Err(TransitionError::NotStarting),
        }
    }

    /// The plugin faulted at `now`: crashed with its restart time, or
    /// disabled when this fault goes beyond the policy's restarts.
    pub fn fault(&mut self, fault: Fault, now: Instant) -> Result<PluginState, TransitionError> {
        if !matches!(self.state, PluginState::Enabled | PluginState::Running) {
            return Err(TransitionError::NotRunning);
        }
        let window = self.policy.window;
        self.faults
            .retain(|&at| now.saturating_duration_since(at) < window);
        self.faults.push(now);
        let faults = u32::try_from(self.faults.len()).unwrap_or(u32::MAX);
        if faults > self.policy.max_restarts {
            return Ok(self.set(PluginState::Disabled(DisabledBy::TooManyFaults)));
        }
        let wait = self
            .policy
            .backoff
            .get(self.faults.len() - 1)
            .or(self.policy.backoff.last())
            .copied()
            .unwrap_or_default();
        Ok(self.set(PluginState::Crashed {
            fault,
            faults,
            restart_at: now + wait,
        }))
    }

    /// Whether a crashed plugin may be started again at `now`.
    #[must_use]
    pub fn restart_due(&self, now: Instant) -> bool {
        matches!(self.state, PluginState::Crashed { restart_at, .. } if now >= restart_at)
    }

    /// Start a crashed plugin again, once its wait is over.
    pub fn restart(&mut self, now: Instant) -> Result<PluginState, TransitionError> {
        if self.restart_due(now) {
            Ok(self.set(PluginState::Enabled))
        } else {
            Err(TransitionError::NotDue)
        }
    }

    /// The user disables it.
    pub fn disable(&mut self) -> Result<PluginState, TransitionError> {
        match self.state {
            PluginState::Installed => Err(TransitionError::NeverEnabled),
            _ => Ok(self.set(PluginState::Disabled(DisabledBy::User))),
        }
    }

    fn set(&mut self, state: PluginState) -> PluginState {
        self.state = state;
        state
    }
}

impl Default for Lifecycle {
    fn default() -> Self {
        Self::new(RestartPolicy::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    fn running() -> (Lifecycle, Instant) {
        let mut lifecycle = Lifecycle::default();
        lifecycle.enable().unwrap();
        lifecycle.started().unwrap();
        (lifecycle, Instant::now())
    }

    #[test]
    fn a_plugin_goes_from_installed_to_running() {
        let mut lifecycle = Lifecycle::default();
        assert_eq!(lifecycle.state(), PluginState::Installed);
        assert_eq!(lifecycle.state().status(), PluginStatus::Disabled);
        assert_eq!(lifecycle.enable(), Ok(PluginState::Enabled));
        assert_eq!(lifecycle.state().status(), PluginStatus::Starting);
        assert_eq!(lifecycle.started(), Ok(PluginState::Running));
        assert_eq!(lifecycle.state().status(), PluginStatus::Running);
    }

    #[test]
    fn faults_restart_after_1_5_and_30_seconds_then_disable() {
        let (mut lifecycle, start) = running();
        for (index, wait) in [1, 5, 30].into_iter().enumerate() {
            let now = start + secs(60 * index as u64);
            let state = lifecycle.fault(Fault::Exited, now).unwrap();
            let faults = u32::try_from(index + 1).unwrap();
            assert_eq!(
                state,
                PluginState::Crashed {
                    fault: Fault::Exited,
                    faults,
                    restart_at: now + secs(wait),
                }
            );
            assert_eq!(state.status(), PluginStatus::Faulted { faults });
            assert!(!lifecycle.restart_due(
                (now + secs(wait))
                    .checked_sub(Duration::from_millis(1))
                    .unwrap()
            ));
            assert_eq!(
                lifecycle.restart(now),
                Err(TransitionError::NotDue),
                "not before the wait"
            );
            assert_eq!(
                lifecycle.restart(now + secs(wait)),
                Ok(PluginState::Enabled)
            );
            lifecycle.started().unwrap();
        }
        assert_eq!(
            lifecycle.fault(Fault::Unresponsive, start + secs(200)),
            Ok(PluginState::Disabled(DisabledBy::TooManyFaults))
        );
        assert_eq!(lifecycle.state().status(), PluginStatus::Quarantined);
        assert!(!lifecycle.restart_due(start + secs(10_000)));
    }

    #[test]
    fn a_fault_while_starting_counts_too() {
        let mut lifecycle = Lifecycle::default();
        lifecycle.enable().unwrap();
        let now = Instant::now();
        assert!(matches!(
            lifecycle.fault(Fault::Handshake, now),
            Ok(PluginState::Crashed { faults: 1, .. })
        ));
    }

    #[test]
    fn faults_older_than_the_window_are_forgotten() {
        let (mut lifecycle, start) = running();
        for minute in 0..3 {
            lifecycle
                .fault(Fault::Exited, start + secs(60 * minute))
                .unwrap();
            lifecycle.restart(start + secs(60 * minute + 30)).unwrap();
            lifecycle.started().unwrap();
        }
        // The first fault, at minute 0, is 10 minutes old at minute 10.
        let state = lifecycle.fault(Fault::Exited, start + secs(600)).unwrap();
        assert!(matches!(state, PluginState::Crashed { faults: 3, .. }));
    }

    #[test]
    fn enabling_again_clears_the_history() {
        let (mut lifecycle, start) = running();
        for second in 0..4 {
            if second > 0 {
                lifecycle.restart(start + secs(100 * second)).unwrap();
            }
            lifecycle
                .fault(Fault::Exited, start + secs(100 * second + 1))
                .unwrap();
        }
        assert_eq!(
            lifecycle.state(),
            PluginState::Disabled(DisabledBy::TooManyFaults)
        );
        assert_eq!(lifecycle.enable(), Ok(PluginState::Enabled));
        assert!(matches!(
            lifecycle.fault(Fault::Exited, start + secs(500)),
            Ok(PluginState::Crashed { faults: 1, .. })
        ));
    }

    #[test]
    fn the_user_disables_from_any_state_but_installed() {
        let mut lifecycle = Lifecycle::default();
        assert_eq!(lifecycle.disable(), Err(TransitionError::NeverEnabled));
        lifecycle.enable().unwrap();
        assert_eq!(
            lifecycle.disable(),
            Ok(PluginState::Disabled(DisabledBy::User))
        );
        assert_eq!(lifecycle.state().status(), PluginStatus::Disabled);
        let (mut crashed, now) = running();
        crashed.fault(Fault::Exited, now).unwrap();
        assert_eq!(
            crashed.disable(),
            Ok(PluginState::Disabled(DisabledBy::User))
        );
        assert!(!crashed.restart_due(now + secs(3600)));
    }

    #[test]
    fn transitions_out_of_turn_are_refused() {
        let mut lifecycle = Lifecycle::default();
        let now = Instant::now();
        assert_eq!(lifecycle.started(), Err(TransitionError::NotStarting));
        assert_eq!(
            lifecycle.fault(Fault::Exited, now),
            Err(TransitionError::NotRunning)
        );
        assert_eq!(lifecycle.restart(now), Err(TransitionError::NotDue));
        lifecycle.enable().unwrap();
        assert_eq!(lifecycle.enable(), Err(TransitionError::AlreadyEnabled));
        lifecycle.started().unwrap();
        assert_eq!(lifecycle.started(), Err(TransitionError::NotStarting));
        assert_eq!(lifecycle.enable(), Err(TransitionError::AlreadyEnabled));
        lifecycle.disable().unwrap();
        assert_eq!(
            lifecycle.fault(Fault::Exited, now),
            Err(TransitionError::NotRunning)
        );
    }

    #[test]
    fn a_policy_with_one_wait_repeats_it() {
        let mut lifecycle = Lifecycle::new(RestartPolicy {
            backoff: vec![secs(2)],
            window: secs(60),
            max_restarts: 5,
        });
        lifecycle.enable().unwrap();
        let now = Instant::now();
        for count in 1..=5 {
            let state = lifecycle.fault(Fault::Exited, now).unwrap();
            assert_eq!(
                state,
                PluginState::Crashed {
                    fault: Fault::Exited,
                    faults: count,
                    restart_at: now + secs(2),
                }
            );
            lifecycle.restart(now + secs(2)).unwrap();
        }
        assert_eq!(
            lifecycle.fault(Fault::Exited, now),
            Ok(PluginState::Disabled(DisabledBy::TooManyFaults))
        );
    }
}
