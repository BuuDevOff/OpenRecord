//! The upload a stream needs, the upload the computer has, and the
//! optional relay (TASK.md 9.6, ADR-0179).
//!
//! Before Go Live, [`GoLive::upload_check`](super::GoLive::upload_check)
//! sums what every destination will send and compares it with the upload
//! the user entered or an [`UploadMeter`] measured. The numbers are plain
//! data: the sentence the user reads is made from them, and never names a
//! URL or a key.
//!
//! [`UploadSettings`] also hold the relay: one RTMP or RTMPS server of the
//! user's that receives the stream once and forwards it, instead of Open
//! Record sending it to every channel itself. Its stream key is not here:
//! it lives in the credential store, beside the channels' keys
//! ([`RELAY_CREDENTIAL`]).

use std::fmt;
use std::sync::{Mutex, PoisonError};

use openrecord_domain::errors::DomainError;
use openrecord_domain::ids::DestinationId;

use crate::errors::ApplicationError;
use crate::ports::destinations::{CredentialKey, CredentialKind};

/// The identifier the relay's stream key is stored under in the
/// credential store, and the relay's lane reports its status under while
/// it streams. No channel gets it: the destination service numbers
/// channels from 1 (ADR-0014).
pub const RELAY_DESTINATION: DestinationId = DestinationId::from_raw(0);

/// Where the relay's stream key lives in the credential store.
pub const RELAY_CREDENTIAL: CredentialKey = CredentialKey {
    destination: RELAY_DESTINATION,
    kind: CredentialKind::StreamKey,
};

/// The largest upload the user can enter, in kilobits per second: 10
/// gigabits per second.
pub const MAX_UPLOAD_KBPS: u32 = 10_000_000;

/// The relay as the user set it. The URL was checked when it was saved
/// (RTMP or RTMPS, no user name, password or fragment); it may still hold
/// a path the user pasted a key into, so it is never logged.
#[derive(Clone, PartialEq, Eq)]
pub struct RelaySettings {
    /// Whether Go Live sends to the relay instead of to every channel.
    pub enabled: bool,
    /// The relay's server URL, without its stream key.
    pub url: String,
}

impl fmt::Debug for RelaySettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RelaySettings")
            .field("enabled", &self.enabled)
            .field("url", &"<redacted>")
            .finish()
    }
}

/// What the user set about the upload: the speed their connection
/// uploads at, if they entered it, and the relay, if they set one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UploadSettings {
    /// The upload speed the user entered, in kilobits per second, within
    /// `1..=MAX_UPLOAD_KBPS`.
    pub upload_kbps: Option<u32>,
    /// The relay, enabled or not.
    pub relay: Option<RelaySettings>,
}

impl UploadSettings {
    /// The relay, when it is set and enabled.
    #[must_use]
    pub fn active_relay(&self) -> Option<&RelaySettings> {
        self.relay.as_ref().filter(|relay| relay.enabled)
    }

    /// Whether the entered upload is within its range. An adapter refuses
    /// to store or return anything else.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.upload_kbps
            .is_none_or(|kbps| (1..=MAX_UPLOAD_KBPS).contains(&kbps))
    }
}

/// Where [`UploadSettings`] are kept.
pub trait UploadSettingsStore: Send + Sync {
    /// The settings; the defaults when none were saved.
    ///
    /// # Errors
    ///
    /// When the storage cannot be read.
    fn load(&self) -> Result<UploadSettings, ApplicationError>;

    /// Replace the settings.
    ///
    /// # Errors
    ///
    /// When the storage cannot be written, or `settings` are not valid.
    fn save(&self, settings: &UploadSettings) -> Result<(), ApplicationError>;
}

/// [`UploadSettings`] kept in memory, lost when the process ends. For
/// tests and development, and until a file adapter is wired.
#[derive(Debug, Default)]
pub struct InMemoryUploadSettings {
    settings: Mutex<UploadSettings>,
}

impl UploadSettingsStore for InMemoryUploadSettings {
    fn load(&self) -> Result<UploadSettings, ApplicationError> {
        Ok(self
            .settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }

    fn save(&self, settings: &UploadSettings) -> Result<(), ApplicationError> {
        if !settings.is_valid() {
            return Err(ApplicationError::Domain(DomainError::InvariantViolated(
                "the upload is out of range".into(),
            )));
        }
        *self.settings.lock().unwrap_or_else(PoisonError::into_inner) = settings.clone();
        Ok(())
    }
}

/// Why the upload could not be measured, in one sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeterError(pub String);

impl fmt::Display for MeterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for MeterError {}

/// Measures the upload of this computer's connection now. Optional: the
/// check works from the entered upload alone. A measurement sends data
/// over the network, so it blocks; call it off the UI thread.
pub trait UploadMeter: Send + Sync {
    /// The upload measured now, in kilobits per second.
    ///
    /// # Errors
    ///
    /// When nothing could be measured.
    fn measure(&self) -> Result<u32, MeterError>;
}

/// Where an upload figure came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapacitySource {
    /// Measured by an [`UploadMeter`] just before.
    Measured,
    /// Entered by the user ([`UploadSettings::upload_kbps`]).
    Entered,
}

/// The upload the stream may use, and where the figure came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UploadCapacity {
    /// Kilobits per second.
    pub kbps: u32,
    /// Where it came from.
    pub source: CapacitySource,
}

/// How a stream would send its packets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FanOut {
    /// One connection per channel: each sends its own copy of the
    /// packets, even those encoded once for all of them.
    Direct,
    /// One connection to the user's relay, which forwards the stream.
    Relay,
}

/// The upload a stream would need, as worked out before it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadNeed {
    /// The encoded video and audio every connection sends, summed, in
    /// kilobits per second.
    pub media_kbps: u32,
    /// The protocol overhead on top of it (RTMP chunks, FLV tags, TCP
    /// and IP headers, TLS records for RTMPS), in kilobits per second.
    pub overhead_kbps: u32,
    /// How many connections send it.
    pub connections: usize,
    /// How the stream would send.
    pub fan_out: FanOut,
    /// Whether the audio was assumed rather than read from the pipeline:
    /// before the first stream or recording, the pipeline is not open
    /// yet and the stream is assumed to carry its streaming mix alone.
    pub audio_assumed: bool,
}

impl UploadNeed {
    /// The total upload, overhead included, in kilobits per second.
    #[must_use]
    pub const fn total_kbps(&self) -> u32 {
        self.media_kbps.saturating_add(self.overhead_kbps)
    }
}

/// What the check before Go Live found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadCheck {
    /// Nothing to compare: the stream's bitrate is not known before it
    /// starts (a constant-quality encoder), no channel would send, or no
    /// upload is known. Go Live starts without a warning.
    Unknown {
        /// The need, when it is known.
        need: Option<UploadNeed>,
        /// The upload, when it is known.
        capacity: Option<UploadCapacity>,
    },
    /// The stream fits within the upload, with the margin kept free.
    Fits {
        /// What the stream needs.
        need: UploadNeed,
        /// The upload it was compared with.
        capacity: UploadCapacity,
    },
    /// The stream needs more than the upload less its margin: warn before
    /// starting.
    Warn(UploadWarning),
}

impl UploadCheck {
    /// The warning to show before going live, if any.
    #[must_use]
    pub const fn warning(&self) -> Option<&UploadWarning> {
        match self {
            Self::Warn(warning) => Some(warning),
            Self::Unknown { .. } | Self::Fits { .. } => None,
        }
    }
}

/// A stream that needs more upload than it should use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadWarning {
    /// What the stream needs.
    pub need: UploadNeed,
    /// The upload it was compared with.
    pub capacity: UploadCapacity,
    /// The share of the upload kept free, in percent.
    pub margin_percent: u32,
    /// The upload the stream may use: the capacity less the margin.
    pub usable_kbps: u32,
}

impl UploadWarning {
    /// Whether the stream needs more than the whole upload, margin aside.
    #[must_use]
    pub const fn exceeds_capacity(&self) -> bool {
        self.need.total_kbps() > self.capacity.kbps
    }
}

impl fmt::Display for UploadWarning {
    /// One English sentence with the numbers and the margin. Never names
    /// a channel, a URL or a key.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let need = &self.need;
        let connections = match (need.fan_out, need.connections) {
            (FanOut::Relay, _) => "the relay".to_owned(),
            (FanOut::Direct, 1) => "1 channel".to_owned(),
            (FanOut::Direct, n) => format!("{n} channels"),
        };
        let source = match self.capacity.source {
            CapacitySource::Measured => "measured",
            CapacitySource::Entered => "entered",
        };
        write!(
            f,
            "Streaming to {connections} needs about {} kb/s of upload ({} kb/s of video and \
             sound, {} kb/s of protocol overhead), ",
            need.total_kbps(),
            need.media_kbps,
            need.overhead_kbps,
        )?;
        if self.exceeds_capacity() {
            write!(
                f,
                "more than the {} kb/s {source} upload. ",
                self.capacity.kbps
            )?;
        } else {
            write!(
                f,
                "more than {} kb/s: the {} kb/s {source} upload less the {} % kept free for \
                 encoder peaks, resends and other traffic. ",
                self.usable_kbps, self.capacity.kbps, self.margin_percent
            )?;
        }
        f.write_str("The stream may stall or drop frames.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn need(media: u32, overhead: u32, connections: usize) -> UploadNeed {
        UploadNeed {
            media_kbps: media,
            overhead_kbps: overhead,
            connections,
            fan_out: FanOut::Direct,
            audio_assumed: false,
        }
    }

    #[test]
    fn the_relay_url_never_prints() {
        let relay = RelaySettings {
            enabled: true,
            url: "rtmp://relay.example/live/secret-path".into(),
        };
        let settings = UploadSettings {
            upload_kbps: Some(10_000),
            relay: Some(relay.clone()),
        };
        let printed = format!("{relay:?} {settings:?}");
        assert!(!printed.contains("secret-path"), "{printed}");
        assert!(!printed.contains("relay.example"), "{printed}");
    }

    #[test]
    fn the_relay_key_has_an_identifier_no_channel_gets() {
        assert_eq!(RELAY_CREDENTIAL.destination.get(), 0);
        assert_eq!(RELAY_CREDENTIAL.kind, CredentialKind::StreamKey);
    }

    #[test]
    fn only_an_enabled_relay_is_active_and_the_upload_has_a_range() {
        let mut settings = UploadSettings::default();
        assert!(settings.is_valid());
        assert_eq!(settings.active_relay(), None);
        settings.relay = Some(RelaySettings {
            enabled: false,
            url: "rtmp://127.0.0.1/live".into(),
        });
        assert_eq!(settings.active_relay(), None);
        settings.relay.as_mut().unwrap().enabled = true;
        assert!(settings.active_relay().is_some());
        for (kbps, valid) in [(0, false), (1, true), (MAX_UPLOAD_KBPS, true)] {
            settings.upload_kbps = Some(kbps);
            assert_eq!(settings.is_valid(), valid, "{kbps}");
        }
        settings.upload_kbps = Some(MAX_UPLOAD_KBPS + 1);
        assert!(!settings.is_valid());
    }

    #[test]
    fn the_warning_explains_the_numbers_and_the_margin() {
        let warning = UploadWarning {
            need: need(12_320, 493, 2),
            capacity: UploadCapacity {
                kbps: 15_000,
                source: CapacitySource::Entered,
            },
            margin_percent: 25,
            usable_kbps: 11_250,
        };
        assert!(!warning.exceeds_capacity());
        assert_eq!(
            warning.to_string(),
            "Streaming to 2 channels needs about 12813 kb/s of upload (12320 kb/s of video and \
             sound, 493 kb/s of protocol overhead), more than 11250 kb/s: the 15000 kb/s entered \
             upload less the 25 % kept free for encoder peaks, resends and other traffic. The \
             stream may stall or drop frames."
        );
        let over = UploadWarning {
            capacity: UploadCapacity {
                kbps: 5_000,
                source: CapacitySource::Measured,
            },
            usable_kbps: 3_750,
            need: UploadNeed {
                fan_out: FanOut::Relay,
                ..need(6_160, 247, 1)
            },
            ..warning
        };
        assert!(over.exceeds_capacity());
        assert_eq!(
            over.to_string(),
            "Streaming to the relay needs about 6407 kb/s of upload (6160 kb/s of video and \
             sound, 247 kb/s of protocol overhead), more than the 5000 kb/s measured upload. \
             The stream may stall or drop frames."
        );
    }

    #[test]
    fn only_a_warning_check_has_a_warning() {
        let capacity = UploadCapacity {
            kbps: 10_000,
            source: CapacitySource::Entered,
        };
        let fits = UploadCheck::Fits {
            need: need(1, 0, 1),
            capacity,
        };
        assert_eq!(fits.warning(), None);
        assert_eq!(
            UploadCheck::Unknown {
                need: None,
                capacity: None
            }
            .warning(),
            None
        );
    }
}
