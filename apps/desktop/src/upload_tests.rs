//! The upload settings and the relay (ADR-0179) as the composition root
//! builds them: one service, handed both to Go Live and to the section of
//! Settings > Destinations that edits them, so what the user saves there
//! is what the next Go Live reads, and is kept in `upload.json`.

use std::path::PathBuf;

use openrecord_application::ports::destinations::Secret;
use openrecord_application::services::destinations::StreamKeyChange;

use super::*;

/// An empty folder of its own under the system's temporary folder.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "openrecord-upload-wiring-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temporary folder");
    dir
}

#[test]
fn settings_and_go_live_share_one_upload_service() {
    let mut services = UiServices::in_memory().with_destination_service();
    assert!(services.upload.is_none(), "the in-memory services set none");
    let upload = shared_upload(&mut services, None);
    let shown = services
        .upload
        .clone()
        .expect("Settings is given the service");
    assert!(Arc::ptr_eq(&upload, &shown), "one service for both");
    // A speed saved through Settings' handle is what Go Live's reads.
    shown.set_upload(Some(4500)).expect("saved");
    assert_eq!(upload.settings().expect("readable").upload_kbps, Some(4500));
}

#[test]
fn a_relay_key_saved_before_any_channel_is_found_at_the_next_start() {
    let dir = folder("relay-key");
    let file = dir.join(DESTINATIONS_FILE);
    let open = || JsonDestinationRepository::open(&file).expect("the list opens");
    let repository = open().repository;
    // The credential store is named by this profile (`main`).
    let profile = repository.profile_id().to_owned();
    let mut services = UiServices {
        destinations: Arc::new(repository),
        ..UiServices::in_memory()
    }
    .with_destination_service();
    let upload = shared_upload(&mut services, Some(&dir));
    assert!(!file.exists(), "nothing is saved yet");
    let key = StreamKeyChange::Replace(Secret::new("relay-test-key".to_owned()));
    upload
        .set_relay("rtmp://127.0.0.1/relay", true, key)
        .expect("saved");
    drop((upload, services));
    assert_eq!(open().repository.profile_id(), profile);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_speed_saved_from_settings_is_kept_in_the_upload_file() {
    let dir = folder("kept");
    let mut services = UiServices::in_memory().with_destination_service();
    let _upload = shared_upload(&mut services, Some(&dir));
    services
        .upload
        .as_ref()
        .expect("Settings is given the service")
        .set_upload(Some(12_000))
        .expect("saved");
    let reopened =
        JsonUploadSettingsStore::open(dir.join(UPLOAD_SETTINGS_FILE)).expect("the file opens");
    assert_eq!(
        reopened.store.load().expect("readable").upload_kbps,
        Some(12_000)
    );
    let _ = std::fs::remove_dir_all(&dir);
}
