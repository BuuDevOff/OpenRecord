//! The upload settings and the relay over in-memory and failing stores.
//! Nothing here opens a socket: the meter is a fake.

use std::sync::atomic::{AtomicBool, Ordering};

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::Destination;

use super::*;
use crate::in_memory::{InMemoryCredentialStore, InMemoryDestinationRepository};
use crate::ports::destinations::{CredentialKey, DestinationRepository, Secret};
use crate::ports::live::upload::{CapacitySource, InMemoryUploadSettings, MeterError};

/// A credential store whose writes fail while `fail` is set.
#[derive(Default)]
struct FlakyCredentials {
    inner: InMemoryCredentialStore,
    fail: AtomicBool,
}

impl CredentialStore for FlakyCredentials {
    fn store(&self, key: CredentialKey, secret: &Secret) -> Result<(), ApplicationError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(ApplicationError::Adapter("the store is locked".into()));
        }
        self.inner.store(key, secret)
    }

    fn load(&self, key: CredentialKey) -> Result<Option<Secret>, ApplicationError> {
        self.inner.load(key)
    }

    fn delete(&self, key: CredentialKey) -> Result<(), ApplicationError> {
        self.inner.delete(key)
    }
}

/// A meter that answers what it is given, without any network.
struct FakeMeter(Result<u32, MeterError>);

impl UploadMeter for FakeMeter {
    fn measure(&self) -> Result<u32, MeterError> {
        self.0.clone()
    }
}

struct Rig {
    repository: Arc<InMemoryDestinationRepository>,
    credentials: Arc<FlakyCredentials>,
    settings: Arc<InMemoryUploadSettings>,
    service: UploadService,
}

fn rig() -> Rig {
    let repository = Arc::new(InMemoryDestinationRepository::default());
    let credentials = Arc::new(FlakyCredentials::default());
    let settings = Arc::new(InMemoryUploadSettings::default());
    let destinations = Arc::new(DestinationService::new(
        Arc::clone(&repository) as Arc<dyn DestinationRepository>,
        Arc::clone(&credentials) as Arc<dyn CredentialStore>,
    ));
    let service = UploadService::new(
        Arc::clone(&settings) as Arc<dyn UploadSettingsStore>,
        Arc::clone(&credentials) as Arc<dyn CredentialStore>,
        destinations,
    );
    Rig {
        repository,
        credentials,
        settings,
        service,
    }
}

fn stored_key(rig: &Rig) -> Option<String> {
    rig.credentials
        .load(RELAY_CREDENTIAL)
        .unwrap()
        .map(|secret| secret.expose().to_owned())
}

#[test]
fn a_relay_is_an_rtmp_or_rtmps_server() {
    assert_eq!(
        validate_relay_url("rtmp://127.0.0.1:1935/live"),
        Ok(Protocol::Rtmp)
    );
    assert_eq!(
        validate_relay_url("RTMPS://relay.example:443/app"),
        Ok(Protocol::Rtmps)
    );
    for (url, problem) in [
        (
            "srt://relay.example:9000",
            UrlProblem::WrongScheme { expected: "rtmp" },
        ),
        (
            "https://relay.example/whip",
            UrlProblem::WrongScheme { expected: "rtmp" },
        ),
        ("relay.example/live", UrlProblem::MissingScheme),
        ("rtmp://user:pass@relay.example/live", UrlProblem::UserInfo),
        ("rtmp:///live", UrlProblem::MissingHost),
        ("rtmp://relay.example:0/live", UrlProblem::InvalidPort),
        ("rtmp://relay.example", UrlProblem::MissingPath),
        ("rtmp://relay.example/live#key", UrlProblem::Fragment),
        ("rtmp://relay.example/live key", UrlProblem::Whitespace),
    ] {
        assert_eq!(validate_relay_url(url), Err(problem), "{url}");
    }
}

#[test]
fn a_relay_resolves_to_one_target_with_its_key_from_the_credential_store() {
    let rig = rig();
    assert!(rig.service.resolve().unwrap().is_none(), "no relay yet");
    rig.service
        .set_relay(
            "rtmps://127.0.0.1:4443/live",
            true,
            StreamKeyChange::Replace(Secret::new("  relay-key  ")),
        )
        .unwrap();
    // The key is trimmed and kept in the credential store only.
    assert_eq!(stored_key(&rig).as_deref(), Some("relay-key"));
    assert!(rig.service.has_relay_key().unwrap());
    let settings = rig.settings.load().unwrap();
    assert!(!format!("{settings:?}").contains("relay-key"));

    let target = rig.service.resolve().unwrap().unwrap().unwrap();
    assert_eq!(target.destination, RELAY_DESTINATION);
    assert_eq!(target.platform, PlatformId::custom());
    assert_eq!(target.protocol, Protocol::Rtmps);
    assert_eq!(target.server_url, "rtmps://127.0.0.1:4443/live");
    assert_eq!(
        target.stream_key.as_ref().map(Secret::expose),
        Some("relay-key")
    );
    let printed = format!("{target:?}");
    assert!(!printed.contains("relay-key"), "{printed}");
    assert!(!printed.contains("/live"), "{printed}");

    // Off: Go Live sends to the channels again; the key stays.
    rig.service.set_relay_enabled(false).unwrap();
    assert!(rig.service.resolve().unwrap().is_none());
    assert_eq!(stored_key(&rig).as_deref(), Some("relay-key"));
}

#[test]
fn a_relay_without_a_key_is_resolved_without_one() {
    let rig = rig();
    rig.service
        .set_relay("rtmp://127.0.0.1/live", true, StreamKeyChange::Keep)
        .unwrap();
    let target = rig.service.resolve().unwrap().unwrap().unwrap();
    assert!(target.stream_key.is_none());
    assert_eq!(target.protocol, Protocol::Rtmp);
}

#[test]
fn the_key_can_be_kept_replaced_and_removed() {
    let rig = rig();
    let url = "rtmp://127.0.0.1/live";
    rig.service
        .set_relay(url, true, StreamKeyChange::Replace(Secret::new("first")))
        .unwrap();
    rig.service
        .set_relay("rtmp://127.0.0.1/other", true, StreamKeyChange::Keep)
        .unwrap();
    assert_eq!(stored_key(&rig).as_deref(), Some("first"));
    rig.service
        .set_relay(url, true, StreamKeyChange::Replace(Secret::new("second")))
        .unwrap();
    assert_eq!(stored_key(&rig).as_deref(), Some("second"));
    rig.service
        .set_relay(url, true, StreamKeyChange::Remove)
        .unwrap();
    assert_eq!(stored_key(&rig), None);
    assert!(!rig.service.has_relay_key().unwrap());
}

#[test]
fn removing_the_relay_deletes_its_key_and_its_settings() {
    let rig = rig();
    rig.service.set_upload(Some(20_000)).unwrap();
    rig.service
        .set_relay(
            "rtmp://127.0.0.1/live",
            true,
            StreamKeyChange::Replace(Secret::new("relay-key")),
        )
        .unwrap();
    rig.service.remove_relay().unwrap();
    assert_eq!(stored_key(&rig), None);
    let settings = rig.service.settings().unwrap();
    assert_eq!(settings.relay, None);
    assert_eq!(settings.upload_kbps, Some(20_000), "the upload stays");
    // Removing none is not an error.
    rig.service.remove_relay().unwrap();
    assert!(matches!(
        rig.service.set_relay_enabled(true),
        Err(RelayError::NoRelay)
    ));
}

#[test]
fn refused_urls_and_keys_change_nothing() {
    let rig = rig();
    assert!(matches!(
        rig.service
            .set_relay("srt://127.0.0.1:9000", true, StreamKeyChange::Keep),
        Err(RelayError::InvalidUrl(UrlProblem::WrongScheme { .. }))
    ));
    assert!(matches!(
        rig.service.set_relay(
            "rtmp://127.0.0.1/live",
            true,
            StreamKeyChange::Replace(Secret::new("two words"))
        ),
        Err(RelayError::InvalidKey(KeyProblem::Whitespace))
    ));
    assert_eq!(rig.service.settings().unwrap(), UploadSettings::default());
    assert_eq!(stored_key(&rig), None);
}

#[test]
fn a_key_that_cannot_be_stored_puts_the_settings_back() {
    let rig = rig();
    rig.service
        .set_relay("rtmp://127.0.0.1/old", false, StreamKeyChange::Keep)
        .unwrap();
    let before = rig.service.settings().unwrap();
    rig.credentials.fail.store(true, Ordering::SeqCst);
    let error = rig
        .service
        .set_relay(
            "rtmp://127.0.0.1/new",
            true,
            StreamKeyChange::Replace(Secret::new("relay-key")),
        )
        .unwrap_err();
    assert!(matches!(error, RelayError::Storage(_)));
    assert!(!error.to_string().contains("127.0.0.1"));
    assert_eq!(rig.service.settings().unwrap(), before);
    assert_eq!(stored_key(&rig), None);
}

#[test]
fn a_channel_holding_the_reserved_identifier_blocks_the_relay_key() {
    let rig = rig();
    rig.service
        .set_relay(
            "rtmp://127.0.0.1/live",
            true,
            StreamKeyChange::Replace(Secret::new("relay-key")),
        )
        .unwrap();
    // Only a hand-edited destinations file can give a channel id 0.
    rig.repository
        .upsert(Destination {
            id: DestinationId::from_raw(0),
            platform: PlatformId::custom(),
            channel: "edited".into(),
            protocol: Protocol::Rtmp,
            ingest_url: Some("rtmp://127.0.0.1/edited".into()),
            enabled: true,
        })
        .unwrap();
    assert!(matches!(
        rig.service.set_relay(
            "rtmp://127.0.0.1/live",
            true,
            StreamKeyChange::Replace(Secret::new("other"))
        ),
        Err(RelayError::IdentifierTaken)
    ));
    assert_eq!(stored_key(&rig).as_deref(), Some("relay-key"));
    // Nor is the key deleted: it may be that channel's.
    assert!(matches!(
        rig.service
            .set_relay("rtmp://127.0.0.1/live", true, StreamKeyChange::Remove),
        Err(RelayError::IdentifierTaken)
    ));
    assert!(matches!(
        rig.service.remove_relay(),
        Err(RelayError::IdentifierTaken)
    ));
    assert_eq!(stored_key(&rig).as_deref(), Some("relay-key"));
    // The stream does not use a key a channel may share.
    let resolved = rig.service.resolve().unwrap().unwrap();
    assert!(matches!(resolved, Err(DestinationError::Storage(_))));
}

#[test]
fn a_hand_edited_relay_url_is_checked_again_at_the_start() {
    let rig = rig();
    rig.settings
        .save(&UploadSettings {
            upload_kbps: None,
            relay: Some(RelaySettings {
                enabled: true,
                url: "http://127.0.0.1/live".into(),
            }),
        })
        .unwrap();
    assert!(matches!(
        rig.service.resolve().unwrap().unwrap(),
        Err(DestinationError::InvalidIngestUrl(
            UrlProblem::WrongScheme { .. }
        ))
    ));
}

#[test]
fn the_upload_is_kept_within_its_range() {
    let rig = rig();
    assert!(matches!(
        rig.service.set_upload(Some(0)),
        Err(RelayError::UploadOutOfRange)
    ));
    assert!(matches!(
        rig.service.set_upload(Some(MAX_UPLOAD_KBPS + 1)),
        Err(RelayError::UploadOutOfRange)
    ));
    rig.service.set_upload(Some(MAX_UPLOAD_KBPS)).unwrap();
    assert_eq!(
        rig.service.settings().unwrap().upload_kbps,
        Some(MAX_UPLOAD_KBPS)
    );
    rig.service.set_upload(None).unwrap();
    assert_eq!(rig.service.settings().unwrap().upload_kbps, None);
}

#[test]
fn the_measured_upload_counts_when_lower_and_a_failed_measure_counts_as_none() {
    assert_eq!(rig().service.capacity(None), None);
    let measured = |result| rig().service.with_meter(Arc::new(FakeMeter(result)));
    let low = measured(Ok(4_000));
    assert_eq!(
        low.capacity(Some(20_000)),
        Some(UploadCapacity {
            kbps: 4_000,
            source: CapacitySource::Measured
        })
    );
    let failed = measured(Err(MeterError("No answer from the test server.".into())));
    assert_eq!(
        failed.capacity(Some(20_000)),
        Some(UploadCapacity {
            kbps: 20_000,
            source: CapacitySource::Entered
        })
    );
    assert_eq!(failed.capacity(None), None);
}
