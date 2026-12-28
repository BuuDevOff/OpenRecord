//! Secrets in the operating system's credential store (ADR-0014).
//!
//! [`OsCredentialStore`] implements the application's [`CredentialStore`]
//! port with [`keyring_core`] and one store crate per system:
//!
//! | System  | Store                                   | Crate                               |
//! | ------- | --------------------------------------- | ----------------------------------- |
//! | Windows | Credential Manager, generic credentials | `windows-native-keyring-store`      |
//! | macOS   | the login keychain                      | `apple-native-keyring-store`        |
//! | Linux   | Secret Service (GNOME Keyring, KWallet) | `zbus-secret-service-keyring-store` |
//!
//! Other systems have no store: every call fails with a fixed message and
//! nothing is written anywhere else. There is no plaintext fallback.
//!
//! # Naming
//!
//! Every secret is stored under the service `OpenRecord` and the user
//! `<profile>/destination-<id>/<kind>`, where `<profile>` is the profile
//! identifier of the destination list
//! ([`crate::JsonDestinationRepository::profile_id`]) and `<kind>` is
//! `stream-key`, `oauth-refresh-token` or `srt-passphrase`. On Windows the credential's
//! target name is `OpenRecord/<user>` and its persistence is
//! `CRED_PERSIST_LOCAL_MACHINE`, so it does not roam to other computers.
//! On Linux the item is labelled `Open Record stream key for destination
//! <id>`.
//!
//! # Errors and threading
//!
//! Errors are mapped by kind to fixed messages: the store's own error is
//! never formatted, because some variants carry the raw secret bytes.
//! The store is created on first use and retried after a failure (a Secret
//! Service may start after Open Record, or start anew while it runs). A
//! Linux session without one is told so: nothing is kept there. Every call holds one lock for its
//! whole duration and can block on an unlock prompt: call the port from a
//! background executor, never from the UI thread.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use keyring_core::{CredentialStore as Backend, Entry, Error as KeyringError};
use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::destinations::{
    CredentialKey, CredentialKind, CredentialStore, Secret,
};

/// Service name of every Open Record secret.
pub const SERVICE: &str = "OpenRecord";

/// How a store names entries and which modifiers it accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Naming {
    /// Windows Credential Manager: explicit target name, local persistence.
    WindowsCredentialManager,
    /// Secret Service: a readable label.
    SecretService,
    /// macOS keychain: no modifiers.
    Keychain,
    /// Stores that accept no modifiers (other systems, the test store).
    Plain,
}

impl Naming {
    /// The naming of this system's store.
    fn native() -> Self {
        if cfg!(windows) {
            Self::WindowsCredentialManager
        } else if cfg!(target_os = "macos") {
            Self::Keychain
        } else if cfg!(target_os = "linux") {
            Self::SecretService
        } else {
            Self::Plain
        }
    }
}

/// Where one secret lives in a store.
#[derive(Debug, Clone, PartialEq, Eq)]
struct EntryName {
    user: String,
    modifiers: Vec<(&'static str, String)>,
}

fn kind_slug(kind: CredentialKind) -> &'static str {
    match kind {
        CredentialKind::StreamKey => "stream-key",
        CredentialKind::OAuthRefreshToken => "oauth-refresh-token",
        CredentialKind::SrtPassphrase => "srt-passphrase",
        CredentialKind::OAuthClientId => "oauth-client-id",
    }
}

fn kind_label(kind: CredentialKind) -> &'static str {
    match kind {
        CredentialKind::StreamKey => "stream key",
        CredentialKind::OAuthRefreshToken => "OAuth refresh token",
        CredentialKind::SrtPassphrase => "SRT passphrase",
        CredentialKind::OAuthClientId => "OAuth client identifier",
    }
}

fn entry_name(naming: Naming, profile: &str, key: CredentialKey) -> EntryName {
    let id = key.destination.get();
    let user = format!("{profile}/destination-{id}/{}", kind_slug(key.kind));
    let modifiers = match naming {
        // Microsoft recommends a vendor prefix for generic target names;
        // Local persistence keeps the secret on this computer.
        Naming::WindowsCredentialManager => vec![
            ("target", format!("{SERVICE}/{user}")),
            ("persistence", "Local".to_owned()),
        ],
        // The Secret Service store reads `target` as a collection name, so
        // only the label is set.
        Naming::SecretService => vec![(
            "label",
            format!("Open Record {} for destination {id}", kind_label(key.kind)),
        )],
        Naming::Keychain | Naming::Plain => Vec::new(),
    };
    EntryName { user, modifiers }
}

/// Creates the backend of this system's store.
type Factory = fn() -> keyring_core::Result<Arc<Backend>>;

#[cfg(windows)]
fn native_backend() -> keyring_core::Result<Arc<Backend>> {
    let store: Arc<Backend> = windows_native_keyring_store::Store::new()?;
    Ok(store)
}

#[cfg(target_os = "macos")]
fn native_backend() -> keyring_core::Result<Arc<Backend>> {
    let store: Arc<Backend> = apple_native_keyring_store::keychain::Store::new()?;
    Ok(store)
}

#[cfg(target_os = "linux")]
fn native_backend() -> keyring_core::Result<Arc<Backend>> {
    let store: Arc<Backend> = zbus_secret_service_keyring_store::Store::new()?;
    Ok(store)
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn native_backend() -> keyring_core::Result<Arc<Backend>> {
    Err(KeyringError::NotSupportedByStore(
        "no credential store for this system".to_owned(),
    ))
}

const LOCKED: &str = "secure credential storage is locked or access was denied";
const FAILED: &str = "secure credential storage failed";
const UNREADABLE: &str = "the stored secret is unreadable";
const TOO_LONG: &str = "the secret exceeds the credential store limit";
const AMBIGUOUS: &str = "several stored credentials match this destination";
const UNAVAILABLE: &str = "secure credential storage is unavailable";
/// A Linux session in which nothing offers the Secret Service: the user can
/// start one.
const NO_SECRET_SERVICE: &str = "secure credential storage is unavailable: no Secret Service, \
                                 such as GNOME Keyring or KWallet, answers in this session";

/// Why a call on a secret failed.
enum Failure {
    /// The Secret Service could not be reached.
    NoSecretService,
    /// The store refused the call or failed.
    Call(KeyringError),
}

impl From<Failure> for ApplicationError {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::NoSecretService => Self::Adapter(NO_SECRET_SERVICE.to_owned()),
            Failure::Call(error) => map_error(error),
        }
    }
}

/// Map a store error to a fixed message. The error is never formatted:
/// `BadEncoding` and `BadDataFormat` carry the secret's bytes, which are
/// overwritten here on a best-effort basis before they are freed.
fn map_error(error: KeyringError) -> ApplicationError {
    let reason = match error {
        KeyringError::NoStorageAccess(_) => LOCKED,
        KeyringError::PlatformFailure(_) => FAILED,
        KeyringError::BadEncoding(mut bytes) | KeyringError::BadDataFormat(mut bytes, _) => {
            bytes.fill(0);
            UNREADABLE
        }
        KeyringError::TooLong(..) => TOO_LONG,
        KeyringError::Ambiguous(_) => AMBIGUOUS,
        // `Invalid`, `NoDefaultStore`, `NotSupportedByStore`,
        // `BadStoreFormat`, `NoEntry` where it is unexpected, and variants
        // added later (the enum is non-exhaustive).
        _ => UNAVAILABLE,
    };
    ApplicationError::Adapter(reason.to_owned())
}

/// Secrets in the operating system's credential store, namespaced by the
/// profile identifier of a destination list.
pub struct OsCredentialStore {
    profile: String,
    naming: Naming,
    factory: Factory,
    /// The backend, created on first use. Every operation runs under this
    /// lock, which also orders concurrent calls on the same entry.
    backend: Mutex<Option<Arc<Backend>>>,
}

impl fmt::Debug for OsCredentialStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OsCredentialStore")
            .field("profile", &self.profile)
            .field("naming", &self.naming)
            .finish_non_exhaustive()
    }
}

impl OsCredentialStore {
    /// The store of this system, for the destination list whose profile
    /// identifier is `profile`. Nothing is opened until the first call.
    #[must_use]
    pub fn new(profile: impl Into<String>) -> Self {
        Self {
            profile: profile.into(),
            naming: Naming::native(),
            factory: native_backend,
            backend: Mutex::new(None),
        }
    }

    /// Run `operation` on the entry of `key`, creating the backend if
    /// needed. A Secret Service that ended took its session with it, and
    /// the next one knows nothing of it: a failure there is tried once more
    /// with a new backend.
    fn with_entry<T>(
        &self,
        key: CredentialKey,
        operation: impl Fn(&Entry) -> keyring_core::Result<T>,
    ) -> Result<T, Failure> {
        let mut backend = self.backend.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(store) = backend.as_ref() {
            let done = self.on_entry(store, key, &operation);
            let ended = self.naming == Naming::SecretService
                && matches!(done, Err(KeyringError::PlatformFailure(_)));
            if !ended {
                return done.map_err(Failure::Call);
            }
            *backend = None;
        }
        let store = (self.factory)().map_err(|error| match self.naming {
            Naming::SecretService => Failure::NoSecretService,
            _ => Failure::Call(error),
        })?;
        let done = self.on_entry(&store, key, &operation);
        *backend = Some(store);
        done.map_err(Failure::Call)
    }

    fn on_entry<T>(
        &self,
        store: &Arc<Backend>,
        key: CredentialKey,
        operation: &impl Fn(&Entry) -> keyring_core::Result<T>,
    ) -> keyring_core::Result<T> {
        let name = entry_name(self.naming, &self.profile, key);
        let modifiers: HashMap<&str, &str> = name
            .modifiers
            .iter()
            .map(|(modifier, value)| (*modifier, value.as_str()))
            .collect();
        let entry = store.build(
            SERVICE,
            &name.user,
            (!modifiers.is_empty()).then_some(&modifiers),
        )?;
        operation(&entry)
    }
}

impl CredentialStore for OsCredentialStore {
    fn store(&self, key: CredentialKey, secret: &Secret) -> Result<(), ApplicationError> {
        self.with_entry(key, |entry| entry.set_password(secret.expose()))
            .map_err(ApplicationError::from)
    }

    fn load(&self, key: CredentialKey) -> Result<Option<Secret>, ApplicationError> {
        match self.with_entry(key, Entry::get_password) {
            Ok(password) => Ok(Some(Secret::new(password))),
            Err(Failure::Call(KeyringError::NoEntry)) => Ok(None),
            Err(failure) => Err(failure.into()),
        }
    }

    fn delete(&self, key: CredentialKey) -> Result<(), ApplicationError> {
        match self.with_entry(key, Entry::delete_credential) {
            Ok(()) | Err(Failure::Call(KeyringError::NoEntry)) => Ok(()),
            Err(failure) => Err(failure.into()),
        }
    }
}

/// The system's own store, on machines made for the test.
#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod live_tests;

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use keyring_core::mock;
    use openrecord_domain::ids::DestinationId;

    use super::*;

    const SECRET: &str = "live_test_secret_0123456789";

    fn key(id: u64, kind: CredentialKind) -> CredentialKey {
        CredentialKey {
            destination: DestinationId::from_raw(id),
            kind,
        }
    }

    fn stream_key(id: u64) -> CredentialKey {
        key(id, CredentialKind::StreamKey)
    }

    fn no_backend() -> keyring_core::Result<Arc<Backend>> {
        Err(KeyringError::NoDefaultStore)
    }

    /// A store over keyring-core's in-memory mock.
    fn mock_store(profile: &str) -> (OsCredentialStore, Arc<mock::Store>) {
        let mock = mock::Store::new().unwrap();
        let backend: Arc<Backend> = mock.clone();
        let store = OsCredentialStore {
            profile: profile.to_owned(),
            naming: Naming::Plain,
            factory: no_backend,
            backend: Mutex::new(Some(backend)),
        };
        (store, mock)
    }

    /// Make the next call on the mock entry of `key` fail with `error`.
    fn inject(mock: &mock::Store, profile: &str, key: CredentialKey, error: KeyringError) {
        let name = entry_name(Naming::Plain, profile, key);
        let entry =
            keyring_core::api::CredentialStoreApi::build(mock, SERVICE, &name.user, None).unwrap();
        let cred: &mock::Cred = entry.as_any().downcast_ref().unwrap();
        cred.set_error(error);
    }

    #[test]
    fn store_load_replace_and_delete() {
        let (store, _mock) = mock_store("0123456789abcdef");
        assert!(store.load(stream_key(1)).unwrap().is_none());
        store.store(stream_key(1), &Secret::new(SECRET)).unwrap();
        assert_eq!(store.load(stream_key(1)).unwrap().unwrap().expose(), SECRET);
        store
            .store(stream_key(1), &Secret::new("replaced"))
            .unwrap();
        assert_eq!(
            store.load(stream_key(1)).unwrap().unwrap().expose(),
            "replaced"
        );
        store.delete(stream_key(1)).unwrap();
        assert!(store.load(stream_key(1)).unwrap().is_none());
        store.delete(stream_key(1)).unwrap();
    }

    #[test]
    fn kinds_destinations_and_profiles_never_collide() {
        let (a, mock) = mock_store("aaaaaaaaaaaaaaaa");
        let backend: Arc<Backend> = mock.clone();
        let b = OsCredentialStore {
            profile: "bbbbbbbbbbbbbbbb".to_owned(),
            naming: Naming::Plain,
            factory: no_backend,
            backend: Mutex::new(Some(backend)),
        };
        a.store(stream_key(1), &Secret::new("a-key-1")).unwrap();
        a.store(
            key(1, CredentialKind::OAuthRefreshToken),
            &Secret::new("a-token-1"),
        )
        .unwrap();
        a.store(
            key(1, CredentialKind::SrtPassphrase),
            &Secret::new("a-passphrase-1"),
        )
        .unwrap();
        a.store(stream_key(2), &Secret::new("a-key-2")).unwrap();
        b.store(stream_key(1), &Secret::new("b-key-1")).unwrap();

        assert_eq!(a.load(stream_key(1)).unwrap().unwrap().expose(), "a-key-1");
        assert_eq!(
            a.load(key(1, CredentialKind::OAuthRefreshToken))
                .unwrap()
                .unwrap()
                .expose(),
            "a-token-1"
        );
        assert_eq!(
            a.load(key(1, CredentialKind::SrtPassphrase))
                .unwrap()
                .unwrap()
                .expose(),
            "a-passphrase-1"
        );
        assert_eq!(a.load(stream_key(2)).unwrap().unwrap().expose(), "a-key-2");
        assert_eq!(b.load(stream_key(1)).unwrap().unwrap().expose(), "b-key-1");
        b.delete(stream_key(1)).unwrap();
        assert_eq!(a.load(stream_key(1)).unwrap().unwrap().expose(), "a-key-1");
    }

    #[test]
    fn store_errors_become_fixed_messages_without_the_secret() {
        let profile = "0123456789abcdef";
        let (store, mock) = mock_store(profile);
        store.store(stream_key(1), &Secret::new(SECRET)).unwrap();
        let cases = [
            (
                KeyringError::NoStorageAccess(Box::new(std::io::Error::other(SECRET))),
                LOCKED,
            ),
            (
                KeyringError::PlatformFailure(Box::new(std::io::Error::other(SECRET))),
                FAILED,
            ),
            (
                KeyringError::BadEncoding(SECRET.as_bytes().to_vec()),
                UNREADABLE,
            ),
            (
                KeyringError::BadDataFormat(
                    SECRET.as_bytes().to_vec(),
                    Box::new(std::io::Error::other(SECRET)),
                ),
                UNREADABLE,
            ),
            (KeyringError::TooLong(SECRET.to_owned(), 5), TOO_LONG),
            (KeyringError::Ambiguous(Vec::new()), AMBIGUOUS),
            (
                KeyringError::Invalid(SECRET.to_owned(), SECRET.to_owned()),
                UNAVAILABLE,
            ),
            (KeyringError::BadStoreFormat(SECRET.to_owned()), UNAVAILABLE),
        ];
        for (error, expected) in cases {
            inject(&mock, profile, stream_key(1), error);
            let error = store.load(stream_key(1)).unwrap_err();
            for text in [error.to_string(), format!("{error:?}")] {
                assert!(text.contains(expected), "{text}");
                assert!(!text.contains("live_test"), "{text}");
            }
        }
        // The injected errors are consumed: the stored key is intact.
        assert_eq!(store.load(stream_key(1)).unwrap().unwrap().expose(), SECRET);
    }

    #[test]
    fn failed_writes_and_deletes_are_reported() {
        let profile = "0123456789abcdef";
        let (store, mock) = mock_store(profile);
        store.store(stream_key(1), &Secret::new(SECRET)).unwrap();

        inject(
            &mock,
            profile,
            stream_key(1),
            KeyringError::NoStorageAccess(Box::new(std::io::Error::other("locked"))),
        );
        let error = store
            .store(stream_key(1), &Secret::new("other"))
            .unwrap_err();
        assert!(error.to_string().contains(LOCKED), "{error}");
        assert_eq!(store.load(stream_key(1)).unwrap().unwrap().expose(), SECRET);

        inject(
            &mock,
            profile,
            stream_key(1),
            KeyringError::PlatformFailure(Box::new(std::io::Error::other("boom"))),
        );
        let error = store.delete(stream_key(1)).unwrap_err();
        assert!(error.to_string().contains(FAILED), "{error}");
        assert!(store.load(stream_key(1)).unwrap().is_some());
    }

    static FACTORY_CALLS: AtomicUsize = AtomicUsize::new(0);

    fn counting_unavailable_backend() -> keyring_core::Result<Arc<Backend>> {
        FACTORY_CALLS.fetch_add(1, Ordering::SeqCst);
        Err(KeyringError::PlatformFailure(Box::new(
            std::io::Error::other("no session bus"),
        )))
    }

    #[test]
    fn an_unavailable_store_fails_cleanly_and_is_retried() {
        let of = |naming| OsCredentialStore {
            profile: "0123456789abcdef".to_owned(),
            naming,
            factory: counting_unavailable_backend,
            backend: Mutex::new(None),
        };
        let linux = of(Naming::SecretService);
        let error = linux.load(stream_key(1)).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("adapter failure: {NO_SECRET_SERVICE}")
        );
        FACTORY_CALLS.store(0, Ordering::SeqCst);
        let store = of(Naming::Plain);
        let error = store.load(stream_key(1)).unwrap_err();
        assert_eq!(error.to_string(), format!("adapter failure: {FAILED}"));
        assert!(store.store(stream_key(1), &Secret::new(SECRET)).is_err());
        assert!(store.delete(stream_key(1)).is_err());
        assert_eq!(FACTORY_CALLS.load(Ordering::SeqCst), 3, "retried each call");
    }

    #[test]
    fn entry_names_are_stable_per_store() {
        let profile = "0123456789abcdef";
        let user = "0123456789abcdef/destination-7/stream-key";
        let windows = entry_name(Naming::WindowsCredentialManager, profile, stream_key(7));
        assert_eq!(windows.user, user);
        assert_eq!(
            windows.modifiers,
            [
                (
                    "target",
                    "OpenRecord/0123456789abcdef/destination-7/stream-key".to_owned()
                ),
                ("persistence", "Local".to_owned()),
            ]
        );

        let token = key(7, CredentialKind::OAuthRefreshToken);
        let linux = entry_name(Naming::SecretService, profile, token);
        assert_eq!(
            linux.user,
            "0123456789abcdef/destination-7/oauth-refresh-token"
        );
        assert_eq!(
            linux.modifiers,
            [(
                "label",
                "Open Record OAuth refresh token for destination 7".to_owned()
            )]
        );
        assert_eq!(
            entry_name(Naming::SecretService, profile, stream_key(7)).modifiers,
            [(
                "label",
                "Open Record stream key for destination 7".to_owned()
            )]
        );
        let passphrase = key(7, CredentialKind::SrtPassphrase);
        let linux = entry_name(Naming::SecretService, profile, passphrase);
        assert_eq!(linux.user, "0123456789abcdef/destination-7/srt-passphrase");
        assert_eq!(
            linux.modifiers,
            [(
                "label",
                "Open Record SRT passphrase for destination 7".to_owned()
            )]
        );

        for naming in [Naming::Keychain, Naming::Plain] {
            let name = entry_name(naming, profile, stream_key(7));
            assert_eq!(name.user, user);
            assert_eq!(name.modifiers, Vec::<(&str, String)>::new());
        }
    }

    #[test]
    fn the_native_naming_matches_the_system() {
        let expected = if cfg!(windows) {
            Naming::WindowsCredentialManager
        } else if cfg!(target_os = "macos") {
            Naming::Keychain
        } else if cfg!(target_os = "linux") {
            Naming::SecretService
        } else {
            Naming::Plain
        };
        assert_eq!(Naming::native(), expected);
        // Building the store opens nothing.
        let store = OsCredentialStore::new("0123456789abcdef");
        assert!(store.backend.lock().unwrap().is_none());
    }

    #[test]
    fn debug_output_shows_the_profile_only() {
        let (store, _mock) = mock_store("0123456789abcdef");
        store.store(stream_key(1), &Secret::new(SECRET)).unwrap();
        let text = format!("{store:?}");
        assert!(text.contains("0123456789abcdef"), "{text}");
        assert!(!text.contains(SECRET), "{text}");
    }
}
