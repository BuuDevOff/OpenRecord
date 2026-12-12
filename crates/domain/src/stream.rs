//! Streaming-destination domain types and connection lifecycle
//! (TASK.md 2.7b.2, 9.2).

use std::time::Duration;

use crate::errors::DomainError;
use crate::ids::DestinationId;
use crate::platform::PlatformId;

/// Supported transport protocols.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Protocol {
    /// RTMP.
    Rtmp,
    /// RTMPS (RTMP over TLS).
    Rtmps,
    /// SRT (Secure Reliable Transport).
    Srt,
    /// WHIP (WebRTC-HTTP Ingestion Protocol).
    Whip,
}

impl Protocol {
    /// Every protocol, in the order the UI lists them.
    pub const ALL: [Self; 4] = [Self::Rtmp, Self::Rtmps, Self::Srt, Self::Whip];

    /// URL scheme of the protocol's server URLs, lower case: `rtmp`,
    /// `rtmps`, `srt`, or `https` for WHIP (RFC 9725, section 5: "HTTPS
    /// SHALL be used"; <https://www.rfc-editor.org/rfc/rfc9725.html>).
    #[must_use]
    pub const fn scheme(self) -> &'static str {
        match self {
            Self::Rtmp => "rtmp",
            Self::Rtmps => "rtmps",
            Self::Srt => "srt",
            Self::Whip => "https",
        }
    }
}

/// A channel the user configured to stream to. Credentials (stream keys,
/// tokens) are **not** part of it: they live in the credential store, keyed
/// by the destination's identifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    /// Identifier.
    pub id: DestinationId,
    /// Catalog entry of the platform (see [`crate::platform`]).
    pub platform: PlatformId,
    /// The configured channel as the user knows it: a channel name or
    /// handle such as `nova_plays`. Shown in Production.
    pub channel: String,
    /// Transport protocol.
    pub protocol: Protocol,
    /// Ingest server URL without the stream key; `None` uses the
    /// platform's first documented endpoint for `protocol`.
    pub ingest_url: Option<String>,
    /// Whether the destination goes live with the next stream.
    pub enabled: bool,
}

/// Bounded exponential backoff between reconnection attempts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReconnectPolicy {
    /// Delay before the first attempt.
    pub initial_delay: Duration,
    /// Upper bound of any single delay.
    pub max_delay: Duration,
    /// Attempts allowed before the destination is declared failed.
    pub max_attempts: u32,
}

impl ReconnectPolicy {
    /// 1 s, doubling up to 30 s, at most 10 attempts.
    pub const DEFAULT: Self = Self {
        initial_delay: Duration::from_secs(1),
        max_delay: Duration::from_secs(30),
        max_attempts: 10,
    };

    /// Delay to wait before attempt `attempt` (1-based), or `None` once
    /// the attempts are exhausted.
    #[must_use]
    pub fn delay_before(&self, attempt: u32) -> Option<Duration> {
        if attempt == 0 || attempt > self.max_attempts {
            return None;
        }
        let doublings = attempt - 1;
        let delay = 2_u32
            .checked_pow(doublings)
            .and_then(|factor| self.initial_delay.checked_mul(factor))
            .unwrap_or(self.max_delay);
        Some(delay.min(self.max_delay))
    }
}

impl Default for ReconnectPolicy {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Connection lifecycle of one streaming destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DestinationState {
    /// Not started.
    Idle,
    /// First connection in progress.
    Connecting,
    /// Connected and sending.
    Live,
    /// Connection lost; waiting before reconnection attempt `attempt`.
    Reconnecting {
        /// 1-based attempt number.
        attempt: u32,
    },
    /// Flushing and closing the connection.
    Stopping,
    /// Closed on request. Terminal.
    Stopped,
    /// Gave up or hit an unrecoverable error. Terminal.
    Failed,
}

/// What can happen to a streaming destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DestinationCommand {
    /// The user started the destination.
    Connect,
    /// The transport handshake succeeded.
    Connected,
    /// The connection dropped or could not be established.
    ConnectionLost,
    /// The user stopped the destination.
    Stop,
    /// The connection is closed.
    Closed,
    /// An unrecoverable error occurred (for example, rejected credentials).
    Fail,
}

impl DestinationState {
    /// Whether no command can leave this state.
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Stopped | Self::Failed)
    }

    /// The state reached by applying `command` under `policy`. Losing the
    /// connection moves to the next reconnection attempt, or to
    /// [`DestinationState::Failed`] once the policy's attempts run out.
    pub fn apply(
        self,
        command: DestinationCommand,
        policy: &ReconnectPolicy,
    ) -> Result<Self, DomainError> {
        use DestinationCommand as C;
        use DestinationState as S;
        let retry = |attempt: u32| {
            if policy.delay_before(attempt).is_some() {
                S::Reconnecting { attempt }
            } else {
                S::Failed
            }
        };
        let next = match (self, command) {
            (S::Idle, C::Connect) => S::Connecting,
            (S::Connecting | S::Reconnecting { .. }, C::Connected) => S::Live,
            (S::Connecting | S::Live, C::ConnectionLost) => retry(1),
            (S::Reconnecting { attempt }, C::ConnectionLost) => retry(attempt.saturating_add(1)),
            (S::Connecting | S::Live | S::Reconnecting { .. }, C::Stop) => S::Stopping,
            (S::Stopping, C::Closed) => S::Stopped,
            (state, C::Fail) if !state.is_terminal() => S::Failed,
            (state, command) => {
                return Err(DomainError::InvalidStateTransition(format!(
                    "destination cannot handle {command:?} while {state:?}"
                )))
            }
        };
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use DestinationCommand as C;
    use DestinationState as S;

    #[test]
    fn protocol_schemes_are_lower_case_and_whip_is_https() {
        let mut seen = std::collections::HashSet::new();
        for protocol in Protocol::ALL {
            let scheme = protocol.scheme();
            assert!(seen.insert(protocol), "{protocol:?} listed twice");
            assert_ne!(scheme, "");
            assert!(
                scheme.chars().all(|c| c.is_ascii_lowercase()),
                "{protocol:?} has scheme {scheme}"
            );
        }
        assert_eq!(seen.len(), 4);
        assert_eq!(Protocol::Rtmp.scheme(), "rtmp");
        assert_eq!(Protocol::Rtmps.scheme(), "rtmps");
        assert_eq!(Protocol::Srt.scheme(), "srt");
        assert_eq!(Protocol::Whip.scheme(), "https");
    }

    #[test]
    fn backoff_doubles_up_to_the_cap_and_stops_after_max_attempts() {
        let policy = ReconnectPolicy::DEFAULT;
        let delays: Vec<u64> = (1..=10)
            .map(|attempt| policy.delay_before(attempt).unwrap().as_secs())
            .collect();
        assert_eq!(delays, vec![1, 2, 4, 8, 16, 30, 30, 30, 30, 30]);
        assert_eq!(policy.delay_before(0), None);
        assert_eq!(policy.delay_before(11), None);
    }

    #[test]
    fn backoff_never_overflows() {
        let policy = ReconnectPolicy {
            initial_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(60),
            max_attempts: u32::MAX,
        };
        assert_eq!(policy.delay_before(200), Some(Duration::from_secs(60)));
    }

    #[test]
    fn a_flaky_connection_recovers_then_fails_after_the_budget() {
        let policy = ReconnectPolicy {
            max_attempts: 2,
            ..ReconnectPolicy::DEFAULT
        };
        let mut state = S::Idle;
        for (command, expected) in [
            (C::Connect, S::Connecting),
            (C::Connected, S::Live),
            (C::ConnectionLost, S::Reconnecting { attempt: 1 }),
            (C::Connected, S::Live),
            (C::ConnectionLost, S::Reconnecting { attempt: 1 }),
            (C::ConnectionLost, S::Reconnecting { attempt: 2 }),
            (C::ConnectionLost, S::Failed),
        ] {
            state = state.apply(command, &policy).unwrap();
            assert_eq!(state, expected, "after {command:?}");
        }
    }

    #[test]
    fn stopping_is_allowed_from_every_active_state() {
        let policy = ReconnectPolicy::DEFAULT;
        for state in [S::Connecting, S::Live, S::Reconnecting { attempt: 3 }] {
            let stopping = state.apply(C::Stop, &policy).unwrap();
            assert_eq!(stopping, S::Stopping);
            assert_eq!(stopping.apply(C::Closed, &policy), Ok(S::Stopped));
        }
    }

    #[test]
    fn invalid_and_terminal_transitions_are_rejected() {
        let policy = ReconnectPolicy::DEFAULT;
        assert!(S::Idle.apply(C::Connected, &policy).is_err());
        assert!(S::Idle.apply(C::Stop, &policy).is_err());
        assert!(S::Live.apply(C::Connect, &policy).is_err());
        for terminal in [S::Stopped, S::Failed] {
            for command in [
                C::Connect,
                C::Connected,
                C::ConnectionLost,
                C::Stop,
                C::Closed,
                C::Fail,
            ] {
                assert!(terminal.apply(command, &policy).is_err());
            }
        }
        assert_eq!(S::Live.apply(C::Fail, &policy), Ok(S::Failed));
    }
}
