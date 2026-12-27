//! The settings backup at startup over temporary folders and an
//! in-memory credential store: what Settings > Advanced schedules through
//! the archive it is handed is applied before the stores open, and
//! nothing is opened when nothing waits.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use openrecord_application::in_memory::InMemoryCredentialStore;
use openrecord_application::ports::destinations::{
    CredentialKey, CredentialKind, CredentialStore, DestinationRepository, Secret,
};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::settings_archive::{PendingSettings, SettingsFile};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::{Destination, Protocol};
use openrecord_storage::paths::{DESTINATIONS_FILE, PREFERENCES_FILE};
use openrecord_storage::{JsonDestinationRepository, JsonPreferencesStore, PENDING_SETTINGS_FILE};

use super::*;

/// A folder under the system's temporary directory, removed on drop.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-desktop-backup-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The names in `dir`, sorted.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// What waits for the window.
fn told(services: &UiServices) -> String {
    services
        .notifications
        .as_ref()
        .map_or_else(String::new, |inbox| format!("{inbox:?}"))
}

/// A credential store source that counts the stores it gives.
struct Stores {
    store: Arc<InMemoryCredentialStore>,
    asked: Mutex<Vec<String>>,
}

impl Stores {
    fn new() -> Self {
        Self {
            store: Arc::new(InMemoryCredentialStore::default()),
            asked: Mutex::new(Vec::new()),
        }
    }

    fn of(&self, profile: &str) -> Arc<dyn CredentialStore> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(profile.to_owned());
        Arc::clone(&self.store) as _
    }

    fn asked(&self) -> Vec<String> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

fn stream_key(id: u64) -> CredentialKey {
    CredentialKey {
        destination: DestinationId::from_raw(id),
        kind: CredentialKind::StreamKey,
    }
}

/// Save preferences that check for no update in `dir`.
fn save_preferences(dir: &Path) {
    let opened = JsonPreferencesStore::open(dir.join(PREFERENCES_FILE)).unwrap();
    opened.store.save_checks_for_updates(false).unwrap();
}

#[test]
fn with_nothing_waiting_no_store_is_opened_and_no_file_changes() {
    let folder = Folder::new("nothing");
    save_preferences(folder.path());
    let before = fs::read(folder.path().join(PREFERENCES_FILE)).unwrap();
    let asked = AtomicUsize::new(0);
    let refuse = |_: &str| -> Arc<dyn CredentialStore> {
        asked.fetch_add(1, Ordering::SeqCst);
        Arc::new(InMemoryCredentialStore::default())
    };

    let services = applied_in(UiServices::in_memory(), Some(folder.path()), &refuse);

    assert_eq!(asked.load(Ordering::SeqCst), 0, "no credential store");
    assert_eq!(names(folder.path()), [PREFERENCES_FILE]);
    assert_eq!(
        fs::read(folder.path().join(PREFERENCES_FILE)).unwrap(),
        before
    );
    // The Settings backup section is handed the archive over the folder.
    assert_eq!(services.settings_archive.unavailable_reason(), None);
    assert_eq!(services.settings_archive.scheduled(), Ok(None));
}

#[test]
fn a_reset_scheduled_in_settings_applies_before_the_stores_open() {
    let folder = Folder::new("reset");
    save_preferences(folder.path());
    let profile = {
        let opened = JsonDestinationRepository::open(folder.path().join(DESTINATIONS_FILE))
            .unwrap()
            .repository;
        opened
            .upsert(Destination {
                id: DestinationId::from_raw(4),
                platform: PlatformId::new("twitch"),
                channel: "sample".into(),
                protocol: Protocol::Rtmps,
                ingest_url: None,
                enabled: true,
            })
            .unwrap();
        opened.profile_id().to_owned()
    };
    let stores = Stores::new();
    stores
        .store
        .store(stream_key(4), &Secret::new("sample-key"))
        .unwrap();
    // A channel removed while the routing was closed.
    let noted = FileRemovedDestinations::new(folder.path().join(REMOVED_DESTINATIONS_FILE));
    noted.save(&[DestinationId::from_raw(2)]).unwrap();
    let never = |_: &str| -> Arc<dyn CredentialStore> { unreachable!("nothing waits yet") };
    // The section schedules through the archive it was handed.
    let services = applied_in(UiServices::in_memory(), Some(folder.path()), &never);
    services
        .settings_archive
        .schedule(&PendingSettings::Reset(SettingsFile::ALL.to_vec()))
        .unwrap();
    assert!(folder.path().join(PENDING_SETTINGS_FILE).exists());

    // The next start.
    let services = applied_in(UiServices::in_memory(), Some(folder.path()), &|profile| {
        stores.of(profile)
    });

    assert!(told(&services).contains("Event(Settings(Reset))"));
    assert_eq!(stores.asked(), [profile]);
    assert_eq!(stores.store.load(stream_key(4)).unwrap(), None);
    assert!(!folder.path().join(PENDING_SETTINGS_FILE).exists());
    assert!(!folder.path().join(PREFERENCES_FILE).exists());
    assert!(!folder.path().join(DESTINATIONS_FILE).exists());
    assert_eq!(noted.list().unwrap(), [], "the routing it was noted for");
    // Each file is kept beside as a copy.
    let copies = names(folder.path());
    assert!(
        copies
            .iter()
            .any(|name| name.starts_with(&format!("{PREFERENCES_FILE}.reset-"))),
        "{copies:?}"
    );
    // The stores then open the defaults.
    let preferences = JsonPreferencesStore::open(folder.path().join(PREFERENCES_FILE)).unwrap();
    assert!(preferences.store.checks_for_updates().unwrap());
    let destinations =
        JsonDestinationRepository::open(folder.path().join(DESTINATIONS_FILE)).unwrap();
    assert_eq!(destinations.repository.list().unwrap(), []);
    assert_eq!(services.settings_archive.scheduled(), Ok(None));
}

#[test]
fn an_import_scheduled_in_settings_applies_at_the_next_start() {
    let source = Folder::new("import-from");
    let target = Folder::new("import-to");
    let out = Folder::new("import-out");
    save_preferences(source.path());
    let never = |_: &str| -> Arc<dyn CredentialStore> { unreachable!("an import keeps the keys") };
    let exported = applied_in(UiServices::in_memory(), Some(source.path()), &never);
    let archive = out.path().join("settings.json");
    exported.settings_archive.export(&archive).unwrap();

    let noted = FileRemovedDestinations::new(target.path().join(REMOVED_DESTINATIONS_FILE));
    noted.save(&[DestinationId::from_raw(2)]).unwrap();
    let services = applied_in(UiServices::in_memory(), Some(target.path()), &never);
    let preview = services.settings_archive.check_import(&archive).unwrap();
    assert_eq!(preview.files.len(), 1);
    services
        .settings_archive
        .schedule(&PendingSettings::Import { from: archive })
        .unwrap();
    // Nothing changes before the next start.
    assert!(!target.path().join(PREFERENCES_FILE).exists());

    let services = applied_in(UiServices::in_memory(), Some(target.path()), &never);
    assert!(told(&services).contains("Event(Settings(Imported))"));

    let preferences = JsonPreferencesStore::open(target.path().join(PREFERENCES_FILE)).unwrap();
    assert!(!preferences.store.checks_for_updates().unwrap());
    assert!(!target.path().join(PENDING_SETTINGS_FILE).exists());
    // The audio routing stayed as it was, and so what waits for it.
    assert_eq!(noted.list().unwrap(), [DestinationId::from_raw(2)]);
}

/// A change that cannot be applied leaves the settings as they were, and
/// the user is told why and what to do.
#[test]
fn a_change_that_is_damaged_or_newer_is_told_and_changes_nothing() {
    let never = |_: &str| -> Arc<dyn CredentialStore> { unreachable!("nothing is applied") };
    for (waiting, news) in [
        ("{ damaged", "ChangeUnreadable"),
        (
            r#"{"format":"openrecord.pending-settings","version":999}"#,
            "ChangeNewer",
        ),
    ] {
        let folder = Folder::new(news);
        save_preferences(folder.path());
        let before = fs::read(folder.path().join(PREFERENCES_FILE)).unwrap();
        fs::write(folder.path().join(PENDING_SETTINGS_FILE), waiting).unwrap();
        let services = applied_in(UiServices::in_memory(), Some(folder.path()), &never);
        assert!(
            told(&services).contains(&format!("Event(Settings({news}))")),
            "{news}: {}",
            told(&services)
        );
        let after = fs::read(folder.path().join(PREFERENCES_FILE)).unwrap();
        assert!(before == after, "{news}");
        // Nothing waits: nothing is told.
        fs::remove_file(folder.path().join(PENDING_SETTINGS_FILE)).ok();
        let services = applied_in(UiServices::in_memory(), Some(folder.path()), &never);
        assert_eq!(told(&services), "");
    }
}

#[test]
fn without_a_settings_folder_the_section_says_why() {
    let never = |_: &str| -> Arc<dyn CredentialStore> { unreachable!("no folder") };
    let services = applied_in(UiServices::in_memory(), None, &never);
    assert!(services.settings_archive.unavailable_reason().is_some());
}

#[test]
fn the_copies_of_settings_a_killed_check_left_go_at_the_next_start() {
    let folder = Folder::new("killed-check");
    // Named as this process names its own, with a number it never reaches.
    let left = std::env::temp_dir().join(format!(
        "openrecord-settings-check-{}-{}",
        std::process::id(),
        u64::MAX
    ));
    let lock = left.with_extension("lock");
    fs::create_dir_all(&left).unwrap();
    fs::write(left.join(DESTINATIONS_FILE), b"rtmp://host/app/key").unwrap();
    fs::write(&lock, b"").unwrap();

    let stores = Stores::new();
    let _services = applied_in(UiServices::in_memory(), Some(folder.path()), &|profile| {
        stores.of(profile)
    });

    // Another test's start may be the one removing it just now.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while (left.exists() || lock.exists()) && std::time::Instant::now() < until {
        std::thread::yield_now();
    }
    assert!(!left.exists() && !lock.exists());
}
