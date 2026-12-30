//! Streaming-destination domain types and connection lifecycle
//! (TASK.md 2.7b.2, 9.2).

use std::fmt;
use std::time::Duration;

use crate::errors::DomainError;
use crate::ids::DestinationId;
use crate::platform::PlatformId;
use crate::plugin::PluginId;

pub mod delay;
pub mod metadata;
pub mod profile;
mod server_url;
pub mod simultaneous;
pub mod srt;

pub use server_url::ServerOrigin;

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
    /// No network protocol: the stream is handed to an installed plugin,
    /// whose address is `plugin://` and its identifier (ADR-0452).
    Plugin,
}

impl Protocol {
    /// Every protocol, in the order the UI lists them.
    pub const ALL: [Self; 5] = [Self::Rtmp, Self::Rtmps, Self::Srt, Self::Whip, Self::Plugin];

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
            Self::Plugin => "plugin",
        }
    }
}

/// The address of the plugin `plugin` as a destination.
#[must_use]
pub fn plugin_address(plugin: &PluginId) -> String {
    format!("{}://{plugin}", Protocol::Plugin.scheme())
}

/// The plugin `address` names, if it is the address of one.
#[must_use]
pub fn addressed_plugin(address: &str) -> Option<PluginId> {
    let (scheme, plugin) = address.split_once("://")?;
    (scheme == Protocol::Plugin.scheme())
        .then(|| PluginId::parse(plugin).ok())
        .flatten()
}

/// A channel the user configured to stream to. Credentials (stream keys,
/// tokens) are **not** part of it: they live in the credential store, keyed
/// by the destination's identifier. A key the user pasted into the server
/// URL is in it all the same, so `Debug` shows only the URL's origin
/// ([`ServerOrigin`]).
#[derive(Clone, PartialEq, Eq)]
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

impl fmt::Debug for Destination {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Destination")
            .field("id", &self.id)
            .field("platform", &self.platform)
            .field("channel", &self.channel)
            .field("protocol", &self.protocol)
            .field("ingest_url", &self.ingest_url.as_deref().map(ServerOrigin))
            .field("enabled", &self.enabled)
            .finish()
    }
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

    /// [`Self::delay_before`] with "equal jitter": half of the delay is
    /// kept and the other half is scaled by `unit / u16::MAX`, so the
    /// result lies in `[delay / 2, delay]`. It is never above
    /// [`Self::max_delay`], keeps a meaningful minimum, and is `None`
    /// exactly when [`Self::delay_before`] is. Spreading the delays keeps
    /// destinations that failed together from reconnecting in lockstep
    /// (capped backoff with jitter, as described in
    /// <https://builder.aws.com/content/3EumjoZascWd1oZiEgL8ORlv3qE/timeouts-retries-and-backoff-with-jitter>).
    ///
    /// `unit` comes from the caller's random source; 0 gives the shortest
    /// delay and `u16::MAX` the full one.
    #[must_use]
    pub fn jittered_delay_before(&self, attempt: u32, unit: u16) -> Option<Duration> {
        const NANOS_PER_SEC: u128 = 1_000_000_000;
        let delay = self.delay_before(attempt)?;
        let total = delay.as_nanos();
        let half = total / 2;
        let jitter = (total - half) * u128::from(unit) / u128::from(u16::MAX);
        let nanos = half + jitter;
        // `nanos <= total`, so the seconds fit in a `u64` like `delay`'s.
        let secs = u64::try_from(nanos / NANOS_PER_SEC).unwrap_or(u64::MAX);
        let subsec = u32::try_from(nanos % NANOS_PER_SEC).unwrap_or(0);
        Some(Duration::new(secs, subsec))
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
    /// The connection dropped or could not be established. From
    /// [`DestinationState::Live`] this starts the attempt count again:
    /// the connection stayed up long enough to count as recovered.
    ConnectionLost,
    /// A live connection dropped before it stayed up long enough to count
    /// as recovered. The count goes on from `after_attempt`, the attempt
    /// that made the connection (0 for the first connection), so a server
    /// that accepts and then drops cannot be retried forever.
    ConnectionLostEarly {
        /// The attempt that made the connection that dropped.
        after_attempt: u32,
    },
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
            (S::Reconnecting { attempt }, C::ConnectionLost)
            | (
                S::Live,
                C::ConnectionLostEarly {
                    after_attempt: attempt,
                },
            ) => retry(attempt.saturating_add(1)),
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
    fn a_key_pasted_into_the_server_url_is_not_printed() {
        let destination = Destination {
            id: DestinationId::from_raw(1),
            platform: PlatformId::new("custom"),
            channel: "nova_plays".into(),
            protocol: Protocol::Rtmp,
            ingest_url: Some("rtmp://relay.example.com/app/pasted_key_123".into()),
            enabled: true,
        };
        let printed = format!("{:?}", Some(&destination));
        assert!(!printed.contains("pasted_key_123"), "{printed}");
        assert!(printed.contains("rtmp://relay.example.com/<redacted>"));
        assert!(printed.contains("nova_plays"));
    }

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
        assert_eq!(seen.len(), 5);
        assert_eq!(Protocol::Rtmp.scheme(), "rtmp");
        assert_eq!(Protocol::Rtmps.scheme(), "rtmps");
        assert_eq!(Protocol::Srt.scheme(), "srt");
        assert_eq!(Protocol::Whip.scheme(), "https");
    }

    #[test]
    fn the_address_of_a_plugin_names_it_and_nothing_else_does() {
        let plugin = PluginId::parse("org.example.relay").unwrap();
        let address = plugin_address(&plugin);
        assert_eq!(address, "plugin://org.example.relay");
        assert_eq!(addressed_plugin(&address), Some(plugin));
        for other in [
            "org.example.relay",
            "rtmp://org.example.relay",
            "plugin://relay",
            "plugin://org.example.relay/key",
            "plugin://org.example.relay?key=1",
        ] {
            assert_eq!(addressed_plugin(other), None, "{other}");
        }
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
    fn jitter_keeps_between_half_and_the_full_delay() {
        let policy = ReconnectPolicy::DEFAULT;
        for attempt in 1..=10 {
            let full = policy.delay_before(attempt).unwrap();
            assert_eq!(policy.jittered_delay_before(attempt, 0), Some(full / 2));
            assert_eq!(policy.jittered_delay_before(attempt, u16::MAX), Some(full));
            for unit in [1, 1_000, 32_767, 32_768, 65_534] {
                let delay = policy.jittered_delay_before(attempt, unit).unwrap();
                assert!(delay >= full / 2 && delay <= full, "{attempt} {unit}");
                assert!(delay <= policy.max_delay);
            }
        }
        // Around the midpoint of the range, about 3/4 of the delay, rounded
        // down to the nanosecond: 2 s + 2 s * 32768 / 65535 for the 4 s
        // delay, and 15 s + 15 s * 32767 / 65535 for the capped 30 s one.
        assert_eq!(
            policy.jittered_delay_before(3, 32_768),
            Some(Duration::from_nanos(3_000_015_259))
        );
        assert_eq!(
            policy.jittered_delay_before(6, 32_767),
            Some(Duration::from_nanos(22_499_885_557))
        );
    }

    #[test]
    fn jitter_follows_the_attempt_budget() {
        let policy = ReconnectPolicy::DEFAULT;
        assert_eq!(policy.jittered_delay_before(0, u16::MAX), None);
        assert_eq!(policy.jittered_delay_before(11, 0), None);
        for attempt in 0..=12 {
            assert_eq!(
                policy.jittered_delay_before(attempt, 9).is_some(),
                policy.delay_before(attempt).is_some(),
                "attempt {attempt}"
            );
        }
        let millis = ReconnectPolicy {
            initial_delay: Duration::from_millis(10),
            max_delay: Duration::from_millis(40),
            max_attempts: 3,
        };
        let jittered: Vec<Option<Duration>> = (1..=4)
            .map(|attempt| millis.jittered_delay_before(attempt, 0))
            .collect();
        assert_eq!(
            jittered,
            [
                Some(Duration::from_millis(5)),
                Some(Duration::from_millis(10)),
                Some(Duration::from_millis(20)),
                None
            ]
        );
    }

    #[test]
    fn jitter_never_overflows() {
        let huge = ReconnectPolicy {
            initial_delay: Duration::MAX,
            max_delay: Duration::MAX,
            max_attempts: u32::MAX,
        };
        for attempt in [1, 2, 64, u32::MAX] {
            assert_eq!(
                huge.jittered_delay_before(attempt, u16::MAX),
                Some(Duration::MAX)
            );
            let shortest = huge.jittered_delay_before(attempt, 0).unwrap();
            assert_eq!(shortest, Duration::MAX / 2);
        }
        let zero = ReconnectPolicy {
            initial_delay: Duration::ZERO,
            ..ReconnectPolicy::DEFAULT
        };
        assert_eq!(
            zero.jittered_delay_before(1, u16::MAX),
            Some(Duration::ZERO)
        );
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
    fn early_drops_keep_counting_until_the_budget_runs_out() {
        let policy = ReconnectPolicy {
            max_attempts: 3,
            ..ReconnectPolicy::DEFAULT
        };
        let early = |after_attempt| C::ConnectionLostEarly { after_attempt };
        let mut state = S::Idle;
        for (command, expected) in [
            (C::Connect, S::Connecting),
            (C::Connected, S::Live),
            (early(0), S::Reconnecting { attempt: 1 }),
            (C::Connected, S::Live),
            (early(1), S::Reconnecting { attempt: 2 }),
            (C::ConnectionLost, S::Reconnecting { attempt: 3 }),
            (C::Connected, S::Live),
            (early(3), S::Failed),
        ] {
            state = state.apply(command, &policy).unwrap();
            assert_eq!(state, expected, "after {command:?}");
        }
        // A connection that stayed up starts the count again.
        assert_eq!(
            S::Live.apply(C::ConnectionLost, &policy),
            Ok(S::Reconnecting { attempt: 1 })
        );
        // Only a live connection can drop early.
        for state in [S::Idle, S::Connecting, S::Reconnecting { attempt: 1 }] {
            assert!(state.apply(early(1), &policy).is_err(), "{state:?}");
        }
        assert_eq!(
            S::Live.apply(early(u32::MAX), &ReconnectPolicy::DEFAULT),
            Ok(S::Failed)
        );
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
                C::ConnectionLostEarly { after_attempt: 1 },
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
