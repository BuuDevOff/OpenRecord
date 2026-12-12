//! In-memory stand-ins for the destination, credential, preferences,
//! resource and virtual camera ports.
//!
//! The composition root uses them until the real adapters are wired, and
//! tests use them everywhere. They keep nothing on disk: the in-memory
//! credential store is for tests and development only and must never back
//! a release build.

use std::sync::Mutex;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::Destination;
use openrecord_media_core::VideoFrame;

use crate::errors::ApplicationError;
use crate::ports::destinations::{CredentialKey, CredentialStore, DestinationRepository, Secret};
use crate::ports::preferences::{AppearancePreferences, PreferencesStore};
use crate::ports::resources::{ResourceMonitor, ResourceSnapshot};
use crate::ports::virtual_camera::{VirtualCameraPort, VirtualCameraStatus};

fn poisoned() -> ApplicationError {
    ApplicationError::Adapter("in-memory store lock poisoned".into())
}

/// Destinations kept in memory, in insertion order.
#[derive(Debug, Default)]
pub struct InMemoryDestinationRepository {
    destinations: Mutex<Vec<Destination>>,
}

impl InMemoryDestinationRepository {
    /// A repository holding `destinations`.
    #[must_use]
    pub fn with(destinations: Vec<Destination>) -> Self {
        Self {
            destinations: Mutex::new(destinations),
        }
    }
}

impl DestinationRepository for InMemoryDestinationRepository {
    fn list(&self) -> Result<Vec<Destination>, ApplicationError> {
        Ok(self.destinations.lock().map_err(|_| poisoned())?.clone())
    }

    fn upsert(&self, destination: Destination) -> Result<(), ApplicationError> {
        let mut destinations = self.destinations.lock().map_err(|_| poisoned())?;
        match destinations.iter_mut().find(|d| d.id == destination.id) {
            Some(existing) => *existing = destination,
            None => destinations.push(destination),
        }
        Ok(())
    }

    fn remove(&self, id: DestinationId) -> Result<(), ApplicationError> {
        self.destinations
            .lock()
            .map_err(|_| poisoned())?
            .retain(|d| d.id != id);
        Ok(())
    }
}

/// Secrets kept in memory. For tests and development only.
#[derive(Debug, Default)]
pub struct InMemoryCredentialStore {
    secrets: Mutex<Vec<(CredentialKey, Secret)>>,
}

impl CredentialStore for InMemoryCredentialStore {
    fn store(&self, key: CredentialKey, secret: &Secret) -> Result<(), ApplicationError> {
        let mut secrets = self.secrets.lock().map_err(|_| poisoned())?;
        secrets.retain(|(k, _)| *k != key);
        secrets.push((key, secret.clone()));
        Ok(())
    }

    fn load(&self, key: CredentialKey) -> Result<Option<Secret>, ApplicationError> {
        Ok(self
            .secrets
            .lock()
            .map_err(|_| poisoned())?
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, secret)| secret.clone()))
    }

    fn delete(&self, key: CredentialKey) -> Result<(), ApplicationError> {
        self.secrets
            .lock()
            .map_err(|_| poisoned())?
            .retain(|(k, _)| *k != key);
        Ok(())
    }
}

/// Preferences kept in memory, lost when the process ends.
#[derive(Debug, Default)]
pub struct InMemoryPreferencesStore {
    appearance: Mutex<Option<AppearancePreferences>>,
}

impl PreferencesStore for InMemoryPreferencesStore {
    fn appearance(&self) -> Result<Option<AppearancePreferences>, ApplicationError> {
        Ok(*self.appearance.lock().map_err(|_| poisoned())?)
    }

    fn save_appearance(&self, appearance: AppearancePreferences) -> Result<(), ApplicationError> {
        if !appearance.is_valid() {
            return Err(ApplicationError::Adapter(
                "an appearance percentage is above 100".into(),
            ));
        }
        *self.appearance.lock().map_err(|_| poisoned())? = Some(appearance);
        Ok(())
    }
}

/// A monitor that measures nothing: every value is `None`.
#[derive(Debug, Default, Clone, Copy)]
pub struct UnavailableResourceMonitor;

impl ResourceMonitor for UnavailableResourceMonitor {
    fn sample(&self) -> ResourceSnapshot {
        ResourceSnapshot::default()
    }
}

/// A virtual camera that is not available on this build.
#[derive(Debug, Clone)]
pub struct UnavailableVirtualCamera {
    reason: String,
}

impl UnavailableVirtualCamera {
    /// A camera reporting `reason` as why it is unsupported.
    #[must_use]
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl VirtualCameraPort for UnavailableVirtualCamera {
    fn status(&self) -> VirtualCameraStatus {
        VirtualCameraStatus::Unsupported {
            reason: self.reason.clone(),
        }
    }

    fn start(&self) -> Result<(), ApplicationError> {
        Err(ApplicationError::NotImplemented("virtual camera"))
    }

    fn stop(&self) -> Result<(), ApplicationError> {
        Ok(())
    }

    fn push_frame(&self, _frame: &VideoFrame) -> Result<(), ApplicationError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::platform::PlatformId;
    use openrecord_domain::stream::Protocol;

    use super::*;
    use crate::ports::destinations::CredentialKind;

    fn destination(id: u64, channel: &str) -> Destination {
        Destination {
            id: DestinationId::from_raw(id),
            platform: PlatformId::custom(),
            channel: channel.into(),
            protocol: Protocol::Rtmps,
            ingest_url: None,
            enabled: true,
        }
    }

    #[test]
    fn the_repository_keeps_order_and_replaces_in_place() {
        let repository = InMemoryDestinationRepository::default();
        repository.upsert(destination(1, "a")).unwrap();
        repository.upsert(destination(2, "b")).unwrap();
        repository.upsert(destination(1, "a2")).unwrap();
        let channels: Vec<_> = repository
            .list()
            .unwrap()
            .into_iter()
            .map(|d| d.channel)
            .collect();
        assert_eq!(channels, ["a2", "b"]);
        repository.remove(DestinationId::from_raw(1)).unwrap();
        repository.remove(DestinationId::from_raw(9)).unwrap();
        assert_eq!(repository.list().unwrap().len(), 1);
    }

    #[test]
    fn the_credential_store_replaces_and_deletes() {
        let store = InMemoryCredentialStore::default();
        let key = CredentialKey {
            destination: DestinationId::from_raw(1),
            kind: CredentialKind::StreamKey,
        };
        store.store(key, &Secret::new("one")).unwrap();
        store.store(key, &Secret::new("two")).unwrap();
        assert_eq!(store.load(key).unwrap().unwrap().expose(), "two");
        store.delete(key).unwrap();
        assert!(store.load(key).unwrap().is_none());
    }
}
