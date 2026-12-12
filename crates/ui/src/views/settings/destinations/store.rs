//! Writing destinations and their keys through the application ports.
//!
//! The order of the writes keeps a key from outliving its destination:
//! a new destination's key is stored first and deleted again if the
//! destination cannot be saved; a removed destination's secrets are
//! deleted before the destination itself, and a failure leaves the
//! destination in place. Keys arrive as [`Secret`]s, moved in and dropped
//! here, which overwrites them as far as the `Secret` type can.
//!
//! The ports are called synchronously, from click handlers. That is fine
//! for the in-memory adapters wired today; an adapter that blocks (disk,
//! keychain) would have to be fast or be called off the UI thread.

use std::fmt;

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::destinations::{
    CredentialKey, CredentialKind, CredentialStore, DestinationRepository, Secret,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::Destination;

/// The two ports a write goes through.
#[derive(Clone, Copy)]
pub(in crate::views::settings) struct Ports<'a> {
    /// The user's destinations.
    pub destinations: &'a dyn DestinationRepository,
    /// Their keys and tokens.
    pub credentials: &'a dyn CredentialStore,
}

impl fmt::Debug for Ports<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ports").finish_non_exhaustive()
    }
}

/// Why a write failed. Its text follows "could not save this
/// destination:" and never contains a key.
#[derive(Debug)]
pub(in crate::views::settings) enum StoreError {
    /// A port failed.
    Port(ApplicationError),
    /// The destination could not be saved, and the key stored for it
    /// could not be deleted again either.
    RollbackFailed {
        /// Why the destination could not be saved.
        save: ApplicationError,
        /// Why its key could not be deleted.
        rollback: ApplicationError,
    },
    /// The destination being edited was removed in the meantime.
    Missing,
    /// Every destination identifier is taken.
    OutOfIds,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Port(error) => write!(f, "{error}"),
            Self::RollbackFailed { save, rollback } => write!(
                f,
                "{save}; the stream key saved for it could not be deleted either: {rollback}"
            ),
            Self::Missing => f.write_str("it was removed in the meantime"),
            Self::OutOfIds => f.write_str("no destination identifier is left"),
        }
    }
}

impl From<ApplicationError> for StoreError {
    fn from(error: ApplicationError) -> Self {
        Self::Port(error)
    }
}

/// Mints destination identifiers: one more than the highest listed or
/// minted so far, so an identifier is not handed out twice in a session
/// even after the destination that had it is removed. Across sessions it
/// can be, if the highest destination was removed; a new destination
/// therefore never inherits a key left under its identifier (see
/// [`add`]).
#[derive(Debug, Default)]
pub(in crate::views::settings) struct IdMinter {
    high_water: u64,
}

impl IdMinter {
    /// A fresh identifier, or `None` once every one is taken.
    pub fn next(&mut self, listed: &[Destination]) -> Option<DestinationId> {
        let highest = listed
            .iter()
            .map(|destination| destination.id.get())
            .max()
            .unwrap_or(0)
            .max(self.high_water);
        let next = highest.checked_add(1)?;
        self.high_water = next;
        Some(DestinationId::from_raw(next))
    }
}

fn credential(destination: DestinationId, kind: CredentialKind) -> CredentialKey {
    CredentialKey { destination, kind }
}

/// Add the destination `make` builds for a fresh identifier, with `key`
/// if any, and return that identifier.
///
/// With a key, the key is stored first; if the destination then cannot
/// be saved, the key is deleted again. Without one, any secret left under
/// the identifier is deleted first, so the destination does not inherit
/// it.
pub(in crate::views::settings) fn add(
    ports: Ports<'_>,
    ids: &mut IdMinter,
    make: impl FnOnce(DestinationId) -> Destination,
    key: Option<Secret>,
) -> Result<DestinationId, StoreError> {
    let listed = ports.destinations.list()?;
    let id = ids.next(&listed).ok_or(StoreError::OutOfIds)?;
    let stream_key = credential(id, CredentialKind::StreamKey);
    ports
        .credentials
        .delete(credential(id, CredentialKind::OAuthRefreshToken))?;
    match &key {
        Some(secret) => ports.credentials.store(stream_key, secret)?,
        None => ports.credentials.delete(stream_key)?,
    }
    drop(key);
    if let Err(save) = ports.destinations.upsert(make(id)) {
        return Err(match ports.credentials.delete(stream_key) {
            Ok(()) => StoreError::Port(save),
            Err(rollback) => StoreError::RollbackFailed { save, rollback },
        });
    }
    Ok(id)
}

/// Apply `change` to the destination `id` as stored now, and replace its
/// key with `key` if one is given; without one the saved key stays.
///
/// The destination is read again first, so what `change` leaves alone
/// (whether it is enabled, changed meanwhile in Production) is kept.
///
/// The key is stored before the destination. If the destination then
/// cannot be saved, the new key stays in place of the old one, which is
/// not kept anywhere to restore: the destination keeps its old settings
/// with the new key, and the error says the save failed.
pub(in crate::views::settings) fn edit(
    ports: Ports<'_>,
    id: DestinationId,
    change: impl FnOnce(&mut Destination),
    key: Option<Secret>,
) -> Result<(), StoreError> {
    let mut destination = ports
        .destinations
        .list()?
        .into_iter()
        .find(|destination| destination.id == id)
        .ok_or(StoreError::Missing)?;
    change(&mut destination);
    destination.id = id;
    if let Some(secret) = key {
        ports
            .credentials
            .store(credential(id, CredentialKind::StreamKey), &secret)?;
    }
    ports.destinations.upsert(destination)?;
    Ok(())
}

/// Remove the destination `id` and its secrets. The secrets go first: if
/// they cannot be deleted, the destination stays, so no secret is left
/// without a destination.
pub(in crate::views::settings) fn remove(
    ports: Ports<'_>,
    id: DestinationId,
) -> Result<(), StoreError> {
    for kind in [CredentialKind::StreamKey, CredentialKind::OAuthRefreshToken] {
        ports.credentials.delete(credential(id, kind))?;
    }
    ports.destinations.remove(id)?;
    Ok(())
}

/// Switch the destination `id` on or off, as stored now: only `enabled`
/// changes. A destination removed meanwhile is left alone.
pub(in crate::views::settings) fn toggle(
    ports: Ports<'_>,
    id: DestinationId,
) -> Result<(), StoreError> {
    let current = ports
        .destinations
        .list()?
        .into_iter()
        .find(|destination| destination.id == id);
    if let Some(mut destination) = current {
        destination.enabled = !destination.enabled;
        ports.destinations.upsert(destination)?;
    }
    Ok(())
}

/// Whether a stream key is saved for `id`. The key is loaded to find out
/// (the port has no cheaper question) and dropped at once.
pub(in crate::views::settings) fn has_saved_key(
    credentials: &dyn CredentialStore,
    id: DestinationId,
) -> Result<bool, ApplicationError> {
    Ok(credentials
        .load(credential(id, CredentialKind::StreamKey))?
        .is_some())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use openrecord_application::in_memory::{
        InMemoryCredentialStore, InMemoryDestinationRepository,
    };
    use openrecord_domain::platform::PlatformId;
    use openrecord_domain::stream::Protocol;

    use super::*;

    const MARKER: &str = "live_9f3k_MARKER";

    fn sample(id: DestinationId, channel: &str) -> Destination {
        Destination {
            id,
            platform: PlatformId::custom(),
            channel: channel.to_owned(),
            protocol: Protocol::Rtmps,
            ingest_url: Some("rtmps://live.example.invalid/app".to_owned()),
            enabled: true,
        }
    }

    fn key(id: u64, kind: CredentialKind) -> CredentialKey {
        credential(DestinationId::from_raw(id), kind)
    }

    /// Records every call to the ports, in order, and fails the calls it
    /// was told to.
    #[derive(Default)]
    struct Recorder {
        calls: Mutex<Vec<String>>,
        destinations: InMemoryDestinationRepository,
        credentials: InMemoryCredentialStore,
        fail_upsert: bool,
        /// Deletes of this kind fail.
        fail_delete: Option<CredentialKind>,
        fail_store: bool,
    }

    impl Recorder {
        fn log(&self, call: String) {
            self.calls.lock().unwrap().push(call);
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }

        fn ports(&self) -> Ports<'_> {
            Ports {
                destinations: self,
                credentials: self,
            }
        }
    }

    fn failure() -> ApplicationError {
        ApplicationError::Adapter("disk full".to_owned())
    }

    impl DestinationRepository for Recorder {
        fn list(&self) -> Result<Vec<Destination>, ApplicationError> {
            self.destinations.list()
        }

        fn upsert(&self, destination: Destination) -> Result<(), ApplicationError> {
            self.log(format!("upsert {}", destination.id.get()));
            if self.fail_upsert {
                return Err(failure());
            }
            self.destinations.upsert(destination)
        }

        fn remove(&self, id: DestinationId) -> Result<(), ApplicationError> {
            self.log(format!("remove {}", id.get()));
            self.destinations.remove(id)
        }
    }

    impl CredentialStore for Recorder {
        fn store(&self, key: CredentialKey, secret: &Secret) -> Result<(), ApplicationError> {
            self.log(format!("store {} {:?}", key.destination.get(), key.kind));
            if self.fail_store {
                return Err(failure());
            }
            self.credentials.store(key, secret)
        }

        fn load(&self, key: CredentialKey) -> Result<Option<Secret>, ApplicationError> {
            self.credentials.load(key)
        }

        fn delete(&self, key: CredentialKey) -> Result<(), ApplicationError> {
            self.log(format!("delete {} {:?}", key.destination.get(), key.kind));
            if self.fail_delete == Some(key.kind) {
                return Err(failure());
            }
            self.credentials.delete(key)
        }
    }

    #[test]
    fn identifiers_follow_the_highest_and_are_never_reused_in_a_session() {
        let mut ids = IdMinter::default();
        assert_eq!(ids.next(&[]), Some(DestinationId::from_raw(1)));
        let listed = [sample(DestinationId::from_raw(7), "a")];
        assert_eq!(ids.next(&listed), Some(DestinationId::from_raw(8)));
        // Destination 8 was removed: 8 is not handed out again.
        assert_eq!(ids.next(&listed), Some(DestinationId::from_raw(9)));
        assert_eq!(ids.next(&[]), Some(DestinationId::from_raw(10)));
        let full = [sample(DestinationId::from_raw(u64::MAX), "z")];
        assert_eq!(IdMinter::default().next(&full), None);
    }

    #[test]
    fn adding_stores_the_key_then_the_destination() {
        let recorder = Recorder::default();
        let mut ids = IdMinter::default();
        let id = add(
            recorder.ports(),
            &mut ids,
            |id| sample(id, "nova"),
            Some(Secret::new(MARKER)),
        )
        .unwrap();
        assert_eq!(id, DestinationId::from_raw(1));
        assert_eq!(
            recorder.calls(),
            [
                "delete 1 OAuthRefreshToken",
                "store 1 StreamKey",
                "upsert 1"
            ]
        );
        let stored = recorder.credentials.load(key(1, CredentialKind::StreamKey));
        assert_eq!(stored.unwrap().unwrap().expose(), MARKER);
        assert_eq!(recorder.destinations.list().unwrap()[0].channel, "nova");
    }

    #[test]
    fn adding_without_a_key_deletes_any_secret_left_under_the_new_identifier() {
        let recorder = Recorder::default();
        // A key left behind by a destination 1 of an earlier session.
        recorder
            .credentials
            .store(key(1, CredentialKind::StreamKey), &Secret::new("stale"))
            .unwrap();
        recorder
            .credentials
            .store(
                key(1, CredentialKind::OAuthRefreshToken),
                &Secret::new("old"),
            )
            .unwrap();
        add(
            recorder.ports(),
            &mut IdMinter::default(),
            |id| sample(id, "x"),
            None,
        )
        .unwrap();
        assert_eq!(
            recorder.calls(),
            [
                "delete 1 OAuthRefreshToken",
                "delete 1 StreamKey",
                "upsert 1"
            ]
        );
        for kind in [CredentialKind::StreamKey, CredentialKind::OAuthRefreshToken] {
            assert!(recorder.credentials.load(key(1, kind)).unwrap().is_none());
        }
    }

    #[test]
    fn a_destination_that_cannot_be_saved_takes_its_key_with_it() {
        let recorder = Recorder {
            fail_upsert: true,
            ..Recorder::default()
        };
        let error = add(
            recorder.ports(),
            &mut IdMinter::default(),
            |id| sample(id, "nova"),
            Some(Secret::new(MARKER)),
        )
        .unwrap_err();
        assert!(matches!(error, StoreError::Port(_)));
        assert_eq!(
            recorder.calls(),
            [
                "delete 1 OAuthRefreshToken",
                "store 1 StreamKey",
                "upsert 1",
                "delete 1 StreamKey"
            ]
        );
        assert!(recorder
            .credentials
            .load(key(1, CredentialKind::StreamKey))
            .unwrap()
            .is_none());
        assert_eq!(
            recorder.destinations.list().unwrap(),
            Vec::<Destination>::new()
        );
    }

    #[test]
    fn a_failed_rollback_is_reported_with_both_causes() {
        let recorder = Recorder {
            fail_upsert: true,
            fail_delete: Some(CredentialKind::StreamKey),
            ..Recorder::default()
        };
        let error = add(
            recorder.ports(),
            &mut IdMinter::default(),
            |id| sample(id, "nova"),
            Some(Secret::new(MARKER)),
        )
        .unwrap_err();
        assert!(matches!(error, StoreError::RollbackFailed { .. }));
        assert_eq!(
            error.to_string(),
            "adapter failure: disk full; the stream key saved for it could not be deleted \
             either: adapter failure: disk full"
        );
        assert!(!format!("{error:?}").contains(MARKER));
    }

    #[test]
    fn a_secret_that_cannot_be_cleared_stops_an_add_before_any_write() {
        let recorder = Recorder {
            fail_delete: Some(CredentialKind::OAuthRefreshToken),
            ..Recorder::default()
        };
        let error = add(
            recorder.ports(),
            &mut IdMinter::default(),
            |id| sample(id, "nova"),
            Some(Secret::new(MARKER)),
        )
        .unwrap_err();
        assert!(matches!(error, StoreError::Port(_)));
        assert_eq!(recorder.calls(), ["delete 1 OAuthRefreshToken"]);
        assert_eq!(
            recorder.destinations.list().unwrap(),
            Vec::<Destination>::new()
        );
    }

    #[test]
    fn editing_reads_the_destination_again_and_keeps_what_it_does_not_change() {
        let recorder = Recorder::default();
        let id = DestinationId::from_raw(3);
        let mut stored = sample(id, "old");
        stored.enabled = false;
        recorder.destinations.upsert(stored).unwrap();
        edit(
            recorder.ports(),
            id,
            |destination| destination.channel = "new".to_owned(),
            None,
        )
        .unwrap();
        assert_eq!(recorder.calls(), ["upsert 3"]);
        let saved = &recorder.destinations.list().unwrap()[0];
        assert_eq!(saved.channel, "new");
        assert!(!saved.enabled);
    }

    #[test]
    fn editing_with_a_key_replaces_the_saved_one_and_empty_keeps_it() {
        let recorder = Recorder::default();
        let id = DestinationId::from_raw(3);
        recorder.destinations.upsert(sample(id, "a")).unwrap();
        recorder
            .credentials
            .store(key(3, CredentialKind::StreamKey), &Secret::new("first"))
            .unwrap();
        edit(recorder.ports(), id, |_| {}, None).unwrap();
        assert!(has_saved_key(&recorder.credentials, id).unwrap());
        let loaded = recorder.credentials.load(key(3, CredentialKind::StreamKey));
        assert_eq!(loaded.unwrap().unwrap().expose(), "first");
        edit(recorder.ports(), id, |_| {}, Some(Secret::new(MARKER))).unwrap();
        let loaded = recorder.credentials.load(key(3, CredentialKind::StreamKey));
        assert_eq!(loaded.unwrap().unwrap().expose(), MARKER);
    }

    #[test]
    fn an_edit_that_cannot_save_the_destination_keeps_the_new_key() {
        let recorder = Recorder {
            fail_upsert: true,
            ..Recorder::default()
        };
        let id = DestinationId::from_raw(3);
        recorder.destinations.upsert(sample(id, "old")).unwrap();
        recorder
            .credentials
            .store(key(3, CredentialKind::StreamKey), &Secret::new("first"))
            .unwrap();
        let error = edit(
            recorder.ports(),
            id,
            |destination| destination.channel = "new".to_owned(),
            Some(Secret::new(MARKER)),
        )
        .unwrap_err();
        assert!(matches!(error, StoreError::Port(_)));
        assert_eq!(recorder.calls(), ["store 3 StreamKey", "upsert 3"]);
        let loaded = recorder.credentials.load(key(3, CredentialKind::StreamKey));
        assert_eq!(loaded.unwrap().unwrap().expose(), MARKER);
        assert_eq!(recorder.destinations.list().unwrap()[0].channel, "old");
    }

    #[test]
    fn editing_a_removed_destination_does_not_bring_it_back() {
        let recorder = Recorder::default();
        let error = edit(
            recorder.ports(),
            DestinationId::from_raw(5),
            |_| {},
            Some(Secret::new(MARKER)),
        )
        .unwrap_err();
        assert!(matches!(error, StoreError::Missing));
        assert_eq!(recorder.calls(), Vec::<String>::new());
        assert_eq!(
            recorder.destinations.list().unwrap(),
            Vec::<Destination>::new()
        );
    }

    #[test]
    fn removing_deletes_both_secrets_before_the_destination() {
        let recorder = Recorder::default();
        let id = DestinationId::from_raw(2);
        recorder.destinations.upsert(sample(id, "a")).unwrap();
        recorder
            .credentials
            .store(key(2, CredentialKind::StreamKey), &Secret::new(MARKER))
            .unwrap();
        remove(recorder.ports(), id).unwrap();
        assert_eq!(
            recorder.calls(),
            [
                "delete 2 StreamKey",
                "delete 2 OAuthRefreshToken",
                "remove 2"
            ]
        );
        assert!(!has_saved_key(&recorder.credentials, id).unwrap());
        assert_eq!(
            recorder.destinations.list().unwrap(),
            Vec::<Destination>::new()
        );
    }

    #[test]
    fn a_destination_whose_secrets_cannot_be_deleted_stays() {
        let recorder = Recorder {
            fail_delete: Some(CredentialKind::StreamKey),
            ..Recorder::default()
        };
        let id = DestinationId::from_raw(2);
        recorder.destinations.upsert(sample(id, "a")).unwrap();
        assert!(remove(recorder.ports(), id).is_err());
        assert_eq!(recorder.calls(), ["delete 2 StreamKey"]);
        assert_eq!(recorder.destinations.list().unwrap().len(), 1);
    }

    #[test]
    fn toggling_flips_only_enabled_on_a_fresh_read() {
        let recorder = Recorder::default();
        let id = DestinationId::from_raw(4);
        recorder.destinations.upsert(sample(id, "a")).unwrap();
        // Production renamed it meanwhile; the toggle keeps that.
        recorder.destinations.upsert(sample(id, "renamed")).unwrap();
        toggle(recorder.ports(), id).unwrap();
        let saved = &recorder.destinations.list().unwrap()[0];
        assert!(!saved.enabled);
        assert_eq!(saved.channel, "renamed");
        toggle(recorder.ports(), id).unwrap();
        assert!(recorder.destinations.list().unwrap()[0].enabled);
        // Gone meanwhile: nothing happens.
        toggle(recorder.ports(), DestinationId::from_raw(99)).unwrap();
    }

    #[test]
    fn failures_print_the_port_error_and_never_a_key() {
        let recorder = Recorder {
            fail_store: true,
            ..Recorder::default()
        };
        let error = add(
            recorder.ports(),
            &mut IdMinter::default(),
            |id| sample(id, "nova"),
            Some(Secret::new(MARKER)),
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "adapter failure: disk full");
        assert!(!format!("{error:?}").contains(MARKER));
        assert_eq!(
            recorder.destinations.list().unwrap(),
            Vec::<Destination>::new()
        );
    }
}
