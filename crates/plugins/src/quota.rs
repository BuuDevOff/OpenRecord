//! Resource quotas the host checks on a plugin process (ADR-0215).
//!
//! The host cannot trust a plugin to limit itself, so every limit here is
//! checked on the host's side of the pipe:
//!
//! - **frame size**: [`MAX_FRAME_BYTES`](crate::protocol::MAX_FRAME_BYTES),
//!   checked by the frame reader before a body is read;
//! - **message rate**: at most [`Quotas::messages_per_second`] messages in
//!   any one-second window; more is a [`Fault::Quota`](crate::lifecycle::Fault)
//!   and the plugin is stopped;
//! - **log lines**: at most [`Quotas::log_lines_per_minute`] kept; the
//!   others are counted and dropped, never a fault;
//! - **notifications**: at most [`Quotas::notifications_per_minute`]; the
//!   others are refused, not a fault, so a plugin cannot push Open
//!   Record's own notices out of the user's sight;
//! - **storage**: the bytes kept under all keys, those of earlier runs
//!   included, stay within the quota the plugin was granted; a store
//!   beyond it is refused, not a fault;
//! - **time**: the handshake and every heartbeat are answered within
//!   their deadlines, or the plugin is stopped as unresponsive.
//!
//! Memory and processor time of the process are not limited here: that
//! needs a job object (ADR-0064), which needs `unsafe` and lives in a
//! later crate.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use thiserror::Error;

use crate::gate::CapabilityGate;

/// How long the settings a plugin offered stay before it may offer others:
/// each change may make every source draw anew.
const OFFER_EVERY: Duration = Duration::from_secs(1);

/// The limits of one plugin process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quotas {
    /// Messages a plugin may send in any one-second window: 200.
    pub messages_per_second: u32,
    /// Log lines kept per minute: 60. The others are counted and dropped.
    pub log_lines_per_minute: u32,
    /// Notifications shown per minute: 10. The others are refused.
    pub notifications_per_minute: u32,
    /// Bytes the plugin may keep in its storage, if it holds `storage`.
    pub storage_bytes: Option<u64>,
    /// Time from start to the plugin's welcome: 5 seconds.
    pub handshake_deadline: Duration,
    /// Time between heartbeats: 1 second.
    pub heartbeat_every: Duration,
    /// Time a heartbeat may wait for its answer: 2 seconds (ADR-0064).
    pub answer_deadline: Duration,
}

impl Quotas {
    /// The default limits, with the storage quota `gate` holds.
    #[must_use]
    pub fn for_gate(gate: &CapabilityGate) -> Self {
        Self {
            messages_per_second: 200,
            log_lines_per_minute: 60,
            notifications_per_minute: 10,
            storage_bytes: gate.storage_quota(),
            handshake_deadline: Duration::from_secs(5),
            heartbeat_every: Duration::from_secs(1),
            answer_deadline: Duration::from_secs(2),
        }
    }
}

/// A limit a plugin went beyond.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum QuotaExceeded {
    /// More messages in one second than allowed: the plugin is stopped.
    #[error("the plugin sent more messages per second than allowed")]
    MessageRate,
    /// More notifications in one minute than allowed: the notification is
    /// refused.
    #[error("the plugin asked for more notifications per minute than allowed")]
    Notifications,
    /// The settings of the plugin's sources offered twice in a second: the
    /// second offer is refused.
    #[error("the plugin offered its settings more often than allowed")]
    Offers,
    /// The plugin's actions offered twice in a second: the second offer is
    /// refused.
    #[error("the plugin offered its actions more often than allowed")]
    Actions,
    /// A store would keep more bytes than the plugin's quota, or the
    /// plugin holds no storage: the store is refused.
    #[error("the plugin's storage quota would be exceeded")]
    Storage,
}

/// What one running plugin used, checked against its [`Quotas`].
#[derive(Debug, Clone)]
pub struct QuotaMeter {
    quotas: Quotas,
    messages: Window,
    logs: Window,
    notifications: Window,
    offers: Window,
    actions: Window,
    logs_dropped: u64,
    stored: BTreeMap<String, u64>,
    stored_bytes: u64,
}

#[derive(Debug, Clone, Copy)]
struct Window {
    started: Option<Instant>,
    count: u32,
}

impl Window {
    /// Count one event at `now` in a window of `length`, and say whether
    /// it stays within `limit`.
    fn admit(&mut self, now: Instant, length: Duration, limit: u32) -> bool {
        match self.started {
            Some(started) if now.saturating_duration_since(started) < length => {}
            _ => {
                self.started = Some(now);
                self.count = 0;
            }
        }
        self.count = self.count.saturating_add(1);
        self.count <= limit
    }
}

impl QuotaMeter {
    /// Nothing used yet.
    #[must_use]
    pub fn new(quotas: Quotas) -> Self {
        let window = Window {
            started: None,
            count: 0,
        };
        Self {
            quotas,
            messages: window,
            logs: window,
            notifications: window,
            offers: window,
            actions: window,
            logs_dropped: 0,
            stored: BTreeMap::new(),
            stored_bytes: 0,
        }
    }

    /// Count `stored`, the bytes kept under each key by earlier runs, as
    /// used.
    #[must_use]
    pub fn with_stored(mut self, stored: BTreeMap<String, u64>) -> Self {
        self.stored_bytes = stored.values().copied().fold(0, u64::saturating_add);
        self.stored = stored;
        self
    }

    /// The limits checked.
    #[must_use]
    pub const fn quotas(&self) -> &Quotas {
        &self.quotas
    }

    /// Count one message received at `now`.
    pub fn admit_message(&mut self, now: Instant) -> Result<(), QuotaExceeded> {
        if self
            .messages
            .admit(now, Duration::from_secs(1), self.quotas.messages_per_second)
        {
            Ok(())
        } else {
            Err(QuotaExceeded::MessageRate)
        }
    }

    /// Whether a log line received at `now` is kept; one not kept is
    /// counted in [`Self::logs_dropped`].
    pub fn admit_log(&mut self, now: Instant) -> bool {
        let kept = self.logs.admit(
            now,
            Duration::from_secs(60),
            self.quotas.log_lines_per_minute,
        );
        if !kept {
            self.logs_dropped = self.logs_dropped.saturating_add(1);
        }
        kept
    }

    /// Whether a notification asked for at `now` is shown.
    pub fn admit_notification(&mut self, now: Instant) -> Result<(), QuotaExceeded> {
        if self.notifications.admit(
            now,
            Duration::from_secs(60),
            self.quotas.notifications_per_minute,
        ) {
            Ok(())
        } else {
            Err(QuotaExceeded::Notifications)
        }
    }

    /// Whether the settings offered at `now` are taken.
    pub fn admit_offer(&mut self, now: Instant) -> Result<(), QuotaExceeded> {
        if self.offers.admit(now, OFFER_EVERY, 1) {
            Ok(())
        } else {
            Err(QuotaExceeded::Offers)
        }
    }

    /// Whether the actions offered at `now` are taken.
    pub fn admit_actions(&mut self, now: Instant) -> Result<(), QuotaExceeded> {
        if self.actions.admit(now, OFFER_EVERY, 1) {
            Ok(())
        } else {
            Err(QuotaExceeded::Actions)
        }
    }

    /// Log lines dropped so far.
    #[must_use]
    pub const fn logs_dropped(&self) -> u64 {
        self.logs_dropped
    }

    /// Whether `bytes` may be kept under `key`, replacing what it held;
    /// if so, they are counted. What does not grow a key is always
    /// allowed: a plugin over its quota (an update may lower it) can still
    /// shrink what it keeps.
    pub fn admit_store(&mut self, key: &str, bytes: u64) -> Result<(), QuotaExceeded> {
        let quota = self.quotas.storage_bytes.ok_or(QuotaExceeded::Storage)?;
        let previous = self.stored.get(key).copied().unwrap_or(0);
        let total = self
            .stored_bytes
            .saturating_sub(previous)
            .checked_add(bytes)
            .filter(|&total| total <= quota || (previous > 0 && bytes <= previous))
            .ok_or(QuotaExceeded::Storage)?;
        self.stored.insert(key.to_owned(), bytes);
        self.stored_bytes = total;
        Ok(())
    }

    /// Bytes kept under all keys.
    #[must_use]
    pub const fn stored_bytes(&self) -> u64 {
        self.stored_bytes
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::plugin::{
        Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
    };

    use super::*;

    fn gate(capabilities: &[Capability]) -> CapabilityGate {
        let manifest = PluginManifest {
            id: PluginId::parse("org.example.meter").unwrap(),
            name: "Meter".into(),
            version: PluginVersion::new(1, 0, 0),
            publisher: "Example".into(),
            license: "MIT".into(),
            kind: PluginKind::MediaProcess,
            host_api: VersionRange::compatible_with(PluginVersion::new(0, 1, 0)),
            capabilities: capabilities.to_vec(),
            limits: PluginLimits::DEFAULT,
        };
        CapabilityGate::new(&manifest, capabilities).unwrap()
    }

    fn quotas(storage: Option<u64>) -> Quotas {
        Quotas {
            storage_bytes: storage,
            ..Quotas::for_gate(&gate(&[]))
        }
    }

    #[test]
    fn settings_are_offered_once_a_second() {
        let mut meter = QuotaMeter::new(quotas(None));
        let start = Instant::now();
        assert_eq!(meter.admit_offer(start), Ok(()));
        let soon = start + OFFER_EVERY / 2;
        assert_eq!(meter.admit_offer(soon), Err(QuotaExceeded::Offers));
        assert_eq!(meter.admit_offer(start + OFFER_EVERY), Ok(()));
        // The actions are counted apart: both are offered at the start.
        assert_eq!(meter.admit_actions(start), Ok(()));
        assert_eq!(meter.admit_actions(soon), Err(QuotaExceeded::Actions));
    }

    #[test]
    fn defaults_take_the_storage_quota_from_the_gate() {
        let with = Quotas::for_gate(&gate(&[Capability::Storage { quota_bytes: 10 }]));
        assert_eq!(with.storage_bytes, Some(10));
        assert_eq!(with.messages_per_second, 200);
        assert_eq!(with.answer_deadline, Duration::from_secs(2));
        assert_eq!(Quotas::for_gate(&gate(&[])).storage_bytes, None);
    }

    #[test]
    fn the_message_rate_is_counted_per_second() {
        let mut meter = QuotaMeter::new(Quotas {
            messages_per_second: 3,
            ..quotas(None)
        });
        let start = Instant::now();
        for _ in 0..3 {
            assert_eq!(meter.admit_message(start), Ok(()));
        }
        assert_eq!(
            meter.admit_message(start + Duration::from_millis(999)),
            Err(QuotaExceeded::MessageRate)
        );
        assert_eq!(meter.admit_message(start + Duration::from_secs(1)), Ok(()));
    }

    #[test]
    fn log_lines_beyond_the_rate_are_dropped_and_counted() {
        let mut meter = QuotaMeter::new(Quotas {
            log_lines_per_minute: 2,
            ..quotas(None)
        });
        let start = Instant::now();
        assert!(meter.admit_log(start));
        assert!(meter.admit_log(start));
        assert!(!meter.admit_log(start + Duration::from_secs(59)));
        assert!(!meter.admit_log(start + Duration::from_secs(59)));
        assert_eq!(meter.logs_dropped(), 2);
        assert!(meter.admit_log(start + Duration::from_secs(60)));
        assert_eq!(meter.logs_dropped(), 2);
    }

    #[test]
    fn notifications_are_counted_per_minute() {
        let mut meter = QuotaMeter::new(quotas(None));
        let start = Instant::now();
        for _ in 0..10 {
            assert_eq!(meter.admit_notification(start), Ok(()));
        }
        assert_eq!(
            meter.admit_notification(start + Duration::from_secs(59)),
            Err(QuotaExceeded::Notifications)
        );
        assert_eq!(
            meter.admit_notification(start + Duration::from_secs(60)),
            Ok(())
        );
    }

    #[test]
    fn stores_stay_within_the_quota_and_replace_their_key() {
        let mut meter = QuotaMeter::new(quotas(Some(10)));
        assert_eq!(meter.admit_store("a", 6), Ok(()));
        assert_eq!(meter.admit_store("b", 5), Err(QuotaExceeded::Storage));
        assert_eq!(meter.admit_store("b", 4), Ok(()));
        assert_eq!(meter.stored_bytes(), 10);
        assert_eq!(meter.admit_store("a", 1), Ok(()), "a replaces its 6 bytes");
        assert_eq!(meter.stored_bytes(), 5);
        assert_eq!(meter.admit_store("c", 5), Ok(()));
        assert_eq!(
            meter.admit_store("c", u64::MAX),
            Err(QuotaExceeded::Storage)
        );
        assert_eq!(meter.stored_bytes(), 10);
    }

    #[test]
    fn what_earlier_runs_stored_counts_and_can_only_shrink_over_the_quota() {
        let kept = BTreeMap::from([("old".to_owned(), 8), ("log".to_owned(), 4)]);
        let mut meter = QuotaMeter::new(quotas(Some(10))).with_stored(kept);
        assert_eq!(meter.stored_bytes(), 12);
        assert_eq!(meter.admit_store("new", 1), Err(QuotaExceeded::Storage));
        assert_eq!(meter.admit_store("new", 0), Err(QuotaExceeded::Storage));
        assert_eq!(meter.admit_store("old", 9), Err(QuotaExceeded::Storage));
        assert_eq!(meter.admit_store("old", 7), Ok(()));
        assert_eq!(meter.stored_bytes(), 11);
        assert_eq!(meter.admit_store("old", 0), Ok(()));
        assert_eq!(meter.admit_store("new", 6), Ok(()));
        assert_eq!(meter.stored_bytes(), 10);
    }

    #[test]
    fn no_storage_without_the_capability() {
        let mut meter = QuotaMeter::new(quotas(None));
        assert_eq!(meter.admit_store("a", 0), Err(QuotaExceeded::Storage));
        assert_eq!(meter.stored_bytes(), 0);
    }
}
