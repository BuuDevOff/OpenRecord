//! Live tests of `OsCredentialStore` against this computer's real
//! credential store (ADR-0014).
//!
//! They write to the user's credential store, so every test is ignored.
//! The `credential-store` workflow runs them against Windows Credential
//! Manager on a machine made for the run and thrown away after it. Run
//! them by hand, on a logged-in desktop session, one at a time:
//!
//! ```text
//! cargo test -p openrecord-storage --test os_credential_store_live -- --ignored --test-threads=1
//! ```
//!
//! - **Windows:** while a test runs, its entries appear in Control Panel >
//!   Credential Manager > Windows Credentials as
//!   `OpenRecord/live-test-<random>/destination-<id>/stream-key`.
//! - **macOS:** the login keychain must be unlocked; macOS may ask for
//!   permission the first time.
//! - **Linux:** a Secret Service provider (GNOME Keyring or KWallet) must
//!   be running and unlocked on the session bus.
//!
//! Each test uses a fresh `live-test-<random>` profile and deletes its
//! entries when it ends, even when it fails.

#![forbid(unsafe_code)]

use std::hash::{BuildHasher, Hasher};

use openrecord_application::ports::destinations::{
    CredentialKey, CredentialKind, CredentialStore, Secret,
};
use openrecord_domain::ids::DestinationId;
use openrecord_storage::OsCredentialStore;

/// A store under a fresh profile that deletes the listed keys on drop.
struct LiveStore {
    store: OsCredentialStore,
    keys: Vec<CredentialKey>,
}

impl LiveStore {
    fn new(keys: Vec<CredentialKey>) -> Self {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u32(std::process::id());
        let profile = format!("live-test-{:016x}", hasher.finish());
        Self {
            store: OsCredentialStore::new(profile),
            keys,
        }
    }
}

impl Drop for LiveStore {
    fn drop(&mut self) {
        for key in &self.keys {
            let _ = self.store.delete(*key);
        }
    }
}

fn key(id: u64, kind: CredentialKind) -> CredentialKey {
    CredentialKey {
        destination: DestinationId::from_raw(id),
        kind,
    }
}

#[test]
#[ignore = "writes to the OS credential store; run manually, see the module docs"]
fn a_stream_key_round_trips_through_the_os_store() {
    let stream_key = key(1, CredentialKind::StreamKey);
    let live = LiveStore::new(vec![stream_key]);

    assert!(live.store.load(stream_key).unwrap().is_none());
    live.store
        .store(stream_key, &Secret::new("live_test_0123456789"))
        .unwrap();
    assert_eq!(
        live.store.load(stream_key).unwrap().unwrap().expose(),
        "live_test_0123456789"
    );
    live.store
        .store(stream_key, &Secret::new("live_test_replaced"))
        .unwrap();
    assert_eq!(
        live.store.load(stream_key).unwrap().unwrap().expose(),
        "live_test_replaced"
    );
    live.store.delete(stream_key).unwrap();
    assert!(live.store.load(stream_key).unwrap().is_none());
}

#[test]
#[ignore = "writes to the OS credential store; run manually, see the module docs"]
fn kinds_and_destinations_are_separate_and_missing_deletes_succeed() {
    let stream_key = key(1, CredentialKind::StreamKey);
    let token = key(1, CredentialKind::OAuthRefreshToken);
    let other = key(2, CredentialKind::StreamKey);
    let live = LiveStore::new(vec![stream_key, token, other]);

    live.store.delete(other).unwrap();
    live.store
        .store(stream_key, &Secret::new("live_test_key"))
        .unwrap();
    live.store
        .store(token, &Secret::new("live_test_token"))
        .unwrap();
    assert_eq!(
        live.store.load(token).unwrap().unwrap().expose(),
        "live_test_token"
    );
    assert!(live.store.load(other).unwrap().is_none());
    live.store.delete(token).unwrap();
    assert_eq!(
        live.store.load(stream_key).unwrap().unwrap().expose(),
        "live_test_key"
    );
}

#[test]
#[ignore = "writes to the OS credential store; run manually, see the module docs"]
fn a_key_of_the_longest_accepted_length_fits() {
    let stream_key = key(1, CredentialKind::StreamKey);
    let live = LiveStore::new(vec![stream_key]);
    // DestinationService accepts keys of up to 1024 bytes.
    let longest = "k".repeat(1024);
    live.store
        .store(stream_key, &Secret::new(longest.clone()))
        .unwrap();
    assert_eq!(
        live.store.load(stream_key).unwrap().unwrap().expose(),
        longest
    );
}
