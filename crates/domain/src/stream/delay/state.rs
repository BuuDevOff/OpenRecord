//! The state of an Instant Delay output (`TASK.md` 17.5a, ADR-0089 § 6
//! and § 7, `docs/architecture/instant-delay.md` § 7).
//!
//! The state is three independent parts, so that no state exists per
//! combination:
//!
//! - [`OutputState`]: what the destination's cursor plays;
//! - [`ProtectionState`]: whether the user asked for protection and
//!   whether every packet leaving satisfies it;
//! - [`StorageHealth`]: whether the store keeps what the cursor needs.
//!
//! [`OutputState::allows`] is the transition table of the output. Its
//! rule for live output: [`OutputState::Disabled`] while the stream is
//! live means the destination plays at no delay. It is reached only from
//! [`OutputState::Armed`] (the stream was not live), from
//! [`OutputState::ReturningToLive`] (the user's confirmed return) and
//! from [`OutputState::Stopping`]; no fault path leads there.

/// What the cursor of a destination plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OutputState {
    /// No delay: live output while the stream is live, nothing otherwise.
    Disabled,
    /// A delay is set and the stream is not live yet.
    Armed,
    /// The delay was turned on: filler plays until the target is built.
    Priming,
    /// Delayed content plays at the target, or up to one GOP more.
    Delayed,
    /// The target was raised: filler plays until it is built.
    IncreasingDelay,
    /// The target was lowered: an Instant Skip to a keyframe.
    DecreasingDelay,
    /// The target was lowered: GOP tails are dropped until it is reached.
    CatchingUp,
    /// The user confirmed a return to live, immediate or gradual.
    ReturningToLive,
    /// The destination's connection was lost.
    Reconnecting,
    /// The delayed data cannot be used: filler or the slate plays.
    ProtectedFallback,
    /// No fallback is left: the destination is suspended.
    Failed,
    /// The output is being stopped.
    Stopping,
}

impl OutputState {
    /// Every state, in the order of the specification's table.
    pub const ALL: [Self; 12] = [
        Self::Disabled,
        Self::Armed,
        Self::Priming,
        Self::Delayed,
        Self::IncreasingDelay,
        Self::DecreasingDelay,
        Self::CatchingUp,
        Self::ReturningToLive,
        Self::Reconnecting,
        Self::ProtectedFallback,
        Self::Failed,
        Self::Stopping,
    ];

    /// Whether the output may go from `self` to `next`. Staying in a
    /// state is not a transition and is not allowed here.
    ///
    /// Forbidden in particular: any state to [`Self::Disabled`] (live
    /// output) except from [`Self::Armed`], [`Self::ReturningToLive`] and
    /// [`Self::Stopping`]; [`Self::ReturningToLive`] from a state the
    /// user's command cannot come from; [`Self::Failed`] to anything but
    /// [`Self::Stopping`] (never back to [`Self::Delayed`] without new
    /// valid data); [`Self::Reconnecting`] to anything but stored data,
    /// the fallback or a stop.
    #[must_use]
    pub const fn allows(self, next: Self) -> bool {
        use OutputState as S;
        match self {
            S::Disabled => matches!(next, S::Armed | S::Priming | S::Stopping),
            S::Armed => matches!(next, S::Disabled | S::Priming),
            S::Priming => matches!(
                next,
                S::Delayed
                    | S::DecreasingDelay
                    | S::CatchingUp
                    | S::ReturningToLive
                    | S::Reconnecting
                    | S::ProtectedFallback
                    | S::Stopping
            ),
            S::Delayed | S::IncreasingDelay | S::CatchingUp => {
                !matches!(
                    (self, next),
                    (S::Delayed, S::Delayed)
                        | (S::IncreasingDelay, S::IncreasingDelay)
                        | (S::CatchingUp, S::CatchingUp)
                ) && matches!(
                    next,
                    S::Delayed
                        | S::IncreasingDelay
                        | S::DecreasingDelay
                        | S::CatchingUp
                        | S::ReturningToLive
                        | S::Reconnecting
                        | S::ProtectedFallback
                        | S::Stopping
                )
            }
            S::DecreasingDelay | S::Reconnecting => {
                matches!(next, S::Delayed | S::ProtectedFallback | S::Stopping)
            }
            S::ReturningToLive => matches!(
                next,
                S::Disabled | S::Priming | S::ProtectedFallback | S::Stopping
            ),
            S::ProtectedFallback => matches!(
                next,
                S::Delayed | S::ReturningToLive | S::Reconnecting | S::Failed | S::Stopping
            ),
            S::Failed => matches!(next, S::Stopping),
            S::Stopping => matches!(next, S::Disabled),
        }
    }

    /// Whether the output plays filler or the slate in place of delayed
    /// content while the delay builds or the data is unusable.
    #[must_use]
    pub const fn is_building(self) -> bool {
        matches!(self, Self::Priming | Self::IncreasingDelay)
    }
}

/// Whether the delay protects what leaves (ADR-0089 § 7). The UI never
/// shows protection as active while it is only requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProtectionState {
    /// No delay is asked for.
    Off,
    /// A delay is asked for and not built yet.
    Requested,
    /// Every packet leaving satisfies the leak guard.
    Active,
    /// The leak guard refused a packet.
    Violated,
}

/// Whether the store keeps what the cursor needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StorageHealth {
    /// Everything the cursor read was whole.
    Healthy,
    /// The cursor met a gap, an overrun or a corrupt record.
    Degraded,
    /// The store's medium failed.
    Failed,
}

/// The three parts of the state of one delayed output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DelayState {
    /// What the cursor plays.
    pub output: OutputState,
    /// Whether the delay protects what leaves.
    pub protection: ProtectionState,
    /// Whether the store keeps what the cursor needs.
    pub storage: StorageHealth,
}

impl DelayState {
    /// No delay, nothing asked, the store healthy.
    pub const OFF: Self = Self {
        output: OutputState::Disabled,
        protection: ProtectionState::Off,
        storage: StorageHealth::Healthy,
    };
}

impl Default for DelayState {
    fn default() -> Self {
        Self::OFF
    }
}

#[cfg(test)]
mod tests {
    use super::OutputState as S;
    use super::*;

    /// The allowed transitions, written out pair by pair from the
    /// specification's diagram and the controller's needs, independent of
    /// the `matches!` in [`OutputState::allows`].
    const ALLOWED: [(S, S); 50] = [
        (S::Disabled, S::Armed),
        (S::Disabled, S::Priming),
        (S::Disabled, S::Stopping),
        (S::Armed, S::Disabled),
        (S::Armed, S::Priming),
        (S::Priming, S::Delayed),
        (S::Priming, S::DecreasingDelay),
        (S::Priming, S::CatchingUp),
        (S::Priming, S::ReturningToLive),
        (S::Priming, S::Reconnecting),
        (S::Priming, S::ProtectedFallback),
        (S::Priming, S::Stopping),
        (S::Delayed, S::IncreasingDelay),
        (S::Delayed, S::DecreasingDelay),
        (S::Delayed, S::CatchingUp),
        (S::Delayed, S::ReturningToLive),
        (S::Delayed, S::Reconnecting),
        (S::Delayed, S::ProtectedFallback),
        (S::Delayed, S::Stopping),
        (S::IncreasingDelay, S::Delayed),
        (S::IncreasingDelay, S::DecreasingDelay),
        (S::IncreasingDelay, S::CatchingUp),
        (S::IncreasingDelay, S::ReturningToLive),
        (S::IncreasingDelay, S::Reconnecting),
        (S::IncreasingDelay, S::ProtectedFallback),
        (S::IncreasingDelay, S::Stopping),
        (S::DecreasingDelay, S::Delayed),
        (S::DecreasingDelay, S::ProtectedFallback),
        (S::DecreasingDelay, S::Stopping),
        (S::CatchingUp, S::Delayed),
        (S::CatchingUp, S::IncreasingDelay),
        (S::CatchingUp, S::DecreasingDelay),
        (S::CatchingUp, S::ReturningToLive),
        (S::CatchingUp, S::Reconnecting),
        (S::CatchingUp, S::ProtectedFallback),
        (S::CatchingUp, S::Stopping),
        (S::ReturningToLive, S::Disabled),
        (S::ReturningToLive, S::Priming),
        (S::ReturningToLive, S::ProtectedFallback),
        (S::ReturningToLive, S::Stopping),
        (S::Reconnecting, S::Delayed),
        (S::Reconnecting, S::ProtectedFallback),
        (S::Reconnecting, S::Stopping),
        (S::ProtectedFallback, S::Delayed),
        (S::ProtectedFallback, S::ReturningToLive),
        (S::ProtectedFallback, S::Reconnecting),
        (S::ProtectedFallback, S::Failed),
        (S::ProtectedFallback, S::Stopping),
        (S::Failed, S::Stopping),
        (S::Stopping, S::Disabled),
    ];

    fn listed(from: S, to: S) -> bool {
        ALLOWED.contains(&(from, to))
    }

    #[test]
    fn every_pair_is_allowed_or_forbidden_as_listed() {
        let mut allowed = 0;
        for from in S::ALL {
            for to in S::ALL {
                assert_eq!(from.allows(to), listed(from, to), "{from:?} -> {to:?}");
                allowed += usize::from(from.allows(to));
            }
        }
        assert_eq!(allowed, 50);
    }

    #[test]
    fn the_specification_diagram_is_allowed() {
        for (from, to) in [
            (S::Disabled, S::Armed),
            (S::Armed, S::Priming),
            (S::Disabled, S::Priming),
            (S::Priming, S::Delayed),
            (S::Delayed, S::IncreasingDelay),
            (S::IncreasingDelay, S::Delayed),
            (S::Delayed, S::DecreasingDelay),
            (S::Delayed, S::CatchingUp),
            (S::DecreasingDelay, S::Delayed),
            (S::CatchingUp, S::Delayed),
            (S::Delayed, S::ReturningToLive),
            (S::ReturningToLive, S::Disabled),
            (S::Delayed, S::Reconnecting),
            (S::Reconnecting, S::Delayed),
            (S::Delayed, S::ProtectedFallback),
            (S::ProtectedFallback, S::Delayed),
            (S::ProtectedFallback, S::Failed),
            (S::Failed, S::Stopping),
            (S::Delayed, S::Stopping),
            (S::Stopping, S::Disabled),
        ] {
            assert!(from.allows(to), "{from:?} -> {to:?}");
        }
    }

    #[test]
    fn live_output_only_follows_the_users_return_a_stop_or_an_unarmed_delay() {
        for from in S::ALL {
            let expected = matches!(from, S::Armed | S::ReturningToLive | S::Stopping);
            assert_eq!(from.allows(S::Disabled), expected, "{from:?}");
        }
    }

    #[test]
    fn faults_never_lead_to_live_and_failed_only_stops() {
        for to in S::ALL {
            assert_eq!(S::Failed.allows(to), to == S::Stopping, "Failed -> {to:?}");
            assert!(!S::ProtectedFallback.allows(S::Disabled));
            assert!(!S::Reconnecting.allows(S::Disabled));
        }
        // A return to live comes only from a state the user's command
        // reaches while a delay is asked for.
        let returning: Vec<S> = S::ALL
            .into_iter()
            .filter(|from| from.allows(S::ReturningToLive))
            .collect();
        assert_eq!(
            returning,
            [
                S::Priming,
                S::Delayed,
                S::IncreasingDelay,
                S::CatchingUp,
                S::ProtectedFallback
            ]
        );
        // Failed is reached only from the fallback.
        for from in S::ALL {
            assert_eq!(
                from.allows(S::Failed),
                from == S::ProtectedFallback,
                "{from:?}"
            );
        }
    }

    #[test]
    fn no_state_goes_to_itself_and_every_state_can_stop() {
        for state in S::ALL {
            assert!(!state.allows(state), "{state:?}");
            let stops = state.allows(S::Stopping) || state.allows(S::Disabled);
            assert!(stops || state == S::Stopping, "{state:?} cannot stop");
        }
        assert!(S::Priming.is_building() && S::IncreasingDelay.is_building());
        assert!(!S::Delayed.is_building() && !S::ProtectedFallback.is_building());
        assert_eq!(DelayState::default(), DelayState::OFF);
    }
}
