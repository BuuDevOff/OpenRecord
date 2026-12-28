//! The real store of a Linux or macOS session. Only on a machine or in a
//! container made for the run, which says so with
//! `OPENRECORD_THROWAWAY_DESKTOP=1`: never the keyring of a person.

use openrecord_domain::ids::DestinationId;

use super::*;

const SECRET: &str = "live_test_secret_0123456789";

fn key(kind: CredentialKind) -> CredentialKey {
    CredentialKey {
        destination: DestinationId::from_raw(1),
        kind,
    }
}

/// A store with a profile of the test's own.
fn throwaway(profile: &str) -> OsCredentialStore {
    assert_eq!(
        std::env::var("OPENRECORD_THROWAWAY_DESKTOP").as_deref(),
        Ok("1"),
        "this session is not made for the test"
    );
    OsCredentialStore::new(profile)
}

fn text(store: &OsCredentialStore, kind: CredentialKind) -> Option<String> {
    let secret = store.load(key(kind)).unwrap();
    secret.map(|secret| secret.expose().to_owned())
}

#[test]
#[ignore = "writes to the session's credential store; a throwaway machine only"]
fn a_secret_is_kept_replaced_and_deleted_live() {
    use CredentialKind::{OAuthRefreshToken, StreamKey};
    let store = throwaway("live-test-kept");
    assert_eq!(text(&store, StreamKey), None);
    store.store(key(StreamKey), &Secret::new("first")).unwrap();
    store.store(key(StreamKey), &Secret::new(SECRET)).unwrap();
    // Longer than a line, with the letters of any language.
    let token = "é漢~\"'\n".repeat(300);
    store
        .store(key(OAuthRefreshToken), &Secret::new(token.as_str()))
        .unwrap();
    // As the next start of the app finds them.
    let next = throwaway("live-test-kept");
    assert_eq!(text(&next, StreamKey).as_deref(), Some(SECRET));
    assert_eq!(text(&next, OAuthRefreshToken), Some(token));
    assert_eq!(text(&throwaway("live-test-other"), StreamKey), None);
    for kind in [StreamKey, OAuthRefreshToken] {
        next.delete(key(kind)).unwrap();
        next.delete(key(kind)).unwrap();
        assert_eq!(text(&store, kind), None);
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs a throwaway session without a Secret Service"]
fn a_session_without_a_secret_service_says_so_and_keeps_nothing_live() {
    let store = throwaway("live-test-none");
    let kind = CredentialKind::StreamKey;
    for error in [
        store.store(key(kind), &Secret::new(SECRET)).unwrap_err(),
        store.load(key(kind)).unwrap_err(),
        store.delete(key(kind)).unwrap_err(),
    ] {
        assert_eq!(
            error.to_string(),
            format!("adapter failure: {NO_SECRET_SERVICE}")
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "starts GNOME Keyring anew; a throwaway session only"]
fn a_secret_service_that_starts_anew_is_found_live() {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    let kind = CredentialKind::StreamKey;
    let store = throwaway("live-test-anew");
    store.store(key(kind), &Secret::new(SECRET)).unwrap();
    let mut anew = Command::new("gnome-keyring-daemon")
        .args(["--replace", "--unlock", "--components=secrets"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("GNOME Keyring is installed");
    anew.stdin.take().unwrap().write_all(b"throwaway").unwrap();
    anew.wait().unwrap();
    std::thread::sleep(std::time::Duration::from_secs(1));
    assert_eq!(text(&store, kind).as_deref(), Some(SECRET));
    store.delete(key(kind)).unwrap();
}
