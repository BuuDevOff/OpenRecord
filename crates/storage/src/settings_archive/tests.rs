//! The settings archive on temporary folders: export, the dry run, the
//! refusals, scheduling, and applying at startup.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use openrecord_application::errors::ApplicationError;
use openrecord_application::in_memory::InMemoryCredentialStore;
use openrecord_application::ports::audio_routing::AudioRoutingRepository;
use openrecord_application::ports::browser_page::BrowserSwitchStore;
use openrecord_application::ports::destinations::{
    CredentialKey, CredentialKind, CredentialStore, DestinationRepository, Secret,
};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::scenes::SceneDocument;
use openrecord_application::ports::settings_archive::{
    ImportedFile, PendingSettings, Scheduled, SettingsArchive, SettingsArchiveError, SettingsFile,
};
use openrecord_application::ports::workspace::{WorkspaceState, WorkspaceStore};
use openrecord_domain::audio_routing::AudioRoutingState;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::{Destination, Protocol};

use super::*;
use crate::audio_buffers::AUDIO_BUFFERS_FILE;
use crate::audio_routing::AUDIO_ROUTING_FILE;
use crate::automation::AUTOMATION_FILE;
use crate::browser_switch::{JsonBrowserSwitch, BROWSER_SWITCH_FILE};
use crate::paths::{DESTINATIONS_FILE, PREFERENCES_FILE, SCENES_FILE, SCENE_COLLECTIONS_DIR};
use crate::scenes::JsonSceneLibrary;
use crate::source_recordings::SOURCE_RECORDINGS_FILE;
use crate::studio_state::STUDIO_STATE_FILE;
use crate::test_support::TempDir;
use crate::upload_settings::UPLOAD_SETTINGS_FILE;
use crate::workspace::{JsonWorkspaceStore, WORKSPACE_FILE};
use crate::{
    JsonAudioRoutingRepository, JsonDestinationRepository, JsonPreferencesStore,
    JsonSceneRepository,
};

/// A stream key that must never leave the credential store.
const STREAM_KEY: &str = "live_987654_secretkeyvalue";

/// A settings folder, a scratch folder and a folder for archives.
struct Rig {
    _root: TempDir,
    config: PathBuf,
    scratch: PathBuf,
    out: PathBuf,
}

impl Rig {
    fn new(label: &str) -> Self {
        let root = TempDir::new(label);
        let config = root.path().join("config");
        let scratch = root.path().join("scratch");
        let out = root.path().join("out");
        for dir in [&config, &scratch, &out] {
            fs::create_dir_all(dir).unwrap();
        }
        Self {
            _root: root,
            config,
            scratch,
            out,
        }
    }

    fn archive(&self) -> FsSettingsArchive {
        FsSettingsArchive::with_scratch(&self.config, &self.scratch)
    }
}

fn destination(id: u64) -> Destination {
    Destination {
        id: DestinationId::from_raw(id),
        platform: PlatformId::new("twitch"),
        channel: "nova_plays".into(),
        protocol: Protocol::Rtmps,
        ingest_url: None,
        enabled: true,
    }
}

fn key(id: u64) -> CredentialKey {
    CredentialKey {
        destination: DestinationId::from_raw(id),
        kind: CredentialKind::StreamKey,
    }
}

/// Save one file of every kind in `dir`, through the repositories that
/// write them in the app; the profile of the destination list.
fn seed(dir: &Path) -> String {
    let preferences = JsonPreferencesStore::open(dir.join(PREFERENCES_FILE)).unwrap();
    preferences.store.save_checks_for_updates(false).unwrap();
    let workspace = JsonWorkspaceStore::open(dir.join(WORKSPACE_FILE)).unwrap();
    workspace.store.save(&WorkspaceState::default()).unwrap();
    let scenes = JsonSceneRepository::open(dir.join(SCENES_FILE)).unwrap();
    scenes.repository.write(&SceneDocument::empty()).unwrap();
    let library = JsonSceneLibrary::open(dir.join(SCENE_COLLECTIONS_DIR)).unwrap();
    let collection = library.add(&SceneDocument::empty()).unwrap();
    library.write_current(&collection).unwrap();
    let routing = JsonAudioRoutingRepository::open(dir.join(AUDIO_ROUTING_FILE)).unwrap();
    routing
        .repository
        .save(&AudioRoutingState::default())
        .unwrap();
    let destinations = JsonDestinationRepository::open(dir.join(DESTINATIONS_FILE)).unwrap();
    destinations.repository.upsert(destination(7)).unwrap();
    destinations.repository.profile_id().to_owned()
}

/// Every file under `dir` and its bytes, by path relative to `dir`.
fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, files: &mut BTreeMap<String, Vec<u8>>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(base, &path, files);
            } else {
                let name = path
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                files.insert(name, fs::read(&path).unwrap());
            }
        }
    }
    let mut files = BTreeMap::new();
    walk(dir, dir, &mut files);
    files
}

/// The settings files of `dir`: its snapshot without the copies.
fn settings_files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    snapshot(dir)
        .into_iter()
        .filter(|(name, _)| kind_of(name).is_some())
        .collect()
}

fn no_secrets(_profile: &str) -> Arc<dyn CredentialStore> {
    Arc::new(InMemoryCredentialStore::default())
}

/// An export of a seeded folder, at `rig.out/settings.json`.
fn exported(rig: &Rig) -> PathBuf {
    seed(&rig.config);
    let to = rig.out.join("settings.json");
    rig.archive().export(&to).unwrap();
    to
}

/// `archive` with its JSON changed by `edit`, written next to it under a
/// name of its own.
fn edited(archive: &Path, edit: impl FnOnce(&mut serde_json::Value)) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(archive).unwrap()).unwrap();
    edit(&mut value);
    let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = archive.with_file_name(format!("edited-{number}.json"));
    fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
    path
}

#[test]
fn an_export_holds_every_settings_file_byte_for_byte_and_no_secret() {
    let rig = Rig::new("archive-export");
    let profile = seed(&rig.config);
    let secrets = InMemoryCredentialStore::default();
    secrets.store(key(7), &Secret::new(STREAM_KEY)).unwrap();
    // A copy left by an earlier migration is not a settings file.
    fs::write(rig.config.join("preferences.json.v1"), "{}").unwrap();
    fs::write(rig.config.join("plugin-trust.json"), "{}").unwrap();

    let to = rig.out.join("settings.json");
    let report = rig.archive().export(&to).unwrap();
    assert_eq!(report.files, SettingsFile::ALL);
    assert_eq!(report.left_out, []);
    assert_eq!(report.destinations, 1);

    let bytes = fs::read(&to).unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(!text.contains(STREAM_KEY), "a secret reached the archive");
    assert!(text.contains(&profile), "the profile keeps keys findable");
    assert!(!text.contains("plugin-trust"));
    let entries = decode_archive(&bytes).unwrap();
    let archived: BTreeMap<String, Vec<u8>> = entries
        .into_iter()
        .map(|entry| (entry.name, entry.text.into_bytes()))
        .collect();
    assert_eq!(archived, settings_files(&rig.config));
}

#[test]
fn an_export_leaves_out_what_this_build_cannot_read_and_says_so() {
    let rig = Rig::new("archive-left-out");
    seed(&rig.config);
    fs::write(rig.config.join(AUDIO_ROUTING_FILE), "{ not json").unwrap();
    let report = rig
        .archive()
        .export(&rig.out.join("settings.json"))
        .unwrap();
    assert_eq!(report.left_out, [SettingsFile::AudioRouting]);
    assert!(!report.files.contains(&SettingsFile::AudioRouting));
    // The damaged file is left exactly as it was.
    assert_eq!(
        fs::read(rig.config.join(AUDIO_ROUTING_FILE)).unwrap(),
        b"{ not json"
    );
}

#[test]
fn an_export_needs_saved_settings_and_a_folder_outside_the_settings() {
    let rig = Rig::new("archive-nothing");
    let archive = rig.archive();
    assert_eq!(
        archive.export(&rig.out.join("settings.json")),
        Err(SettingsArchiveError::NothingToExport)
    );
    seed(&rig.config);
    assert_eq!(
        archive.export(&rig.config.join(PREFERENCES_FILE)),
        Err(SettingsArchiveError::InsideSettingsFolder)
    );
    assert_eq!(
        SettingsArchiveError::InsideSettingsFolder.to_string(),
        "Choose a folder outside the settings folder for the archive."
    );
}

#[test]
fn a_dry_run_reports_what_an_import_does_and_writes_nothing() {
    let rig = Rig::new("archive-dry-run");
    let to = exported(&rig);
    // Keep only the preferences and the destinations in the archive.
    let partial = edited(&to, |value| {
        let files = value["files"].as_object_mut().unwrap();
        files.retain(|name, _| name == PREFERENCES_FILE || name == DESTINATIONS_FILE);
    });
    fs::remove_file(rig.config.join(DESTINATIONS_FILE)).unwrap();
    let before = snapshot(&rig.config);

    let preview = rig.archive().check_import(&partial).unwrap();

    assert_eq!(snapshot(&rig.config), before, "the dry run wrote");
    assert_eq!(
        fs::read_dir(&rig.scratch).unwrap().count(),
        0,
        "the scratch folder is cleaned"
    );
    assert_eq!(preview.version, 1);
    assert_eq!(
        preview.files,
        [
            ImportedFile {
                file: SettingsFile::Preferences,
                replaces: true
            },
            ImportedFile {
                file: SettingsFile::Destinations,
                replaces: false
            },
        ]
    );
    assert_eq!(
        preview.kept,
        [
            SettingsFile::Workspace,
            SettingsFile::Scenes,
            SettingsFile::SceneCollections,
            SettingsFile::AudioRouting,
        ]
    );
    assert_eq!(preview.destinations, 1);
}

#[test]
fn archives_that_cannot_be_imported_are_refused_with_a_clear_message() {
    let rig = Rig::new("archive-refused");
    let to = exported(&rig);
    let archive = rig.archive();
    let before = snapshot(&rig.config);
    let refused = |path: &Path| archive.check_import(path).unwrap_err();

    let garbage = rig.out.join("garbage.json");
    fs::write(&garbage, b"\x00\x01 not an archive").unwrap();
    assert_eq!(refused(&garbage), SettingsArchiveError::NotArchive);
    assert_eq!(
        refused(&garbage).to_string(),
        "This file is not an Open Record settings archive."
    );

    let newer = edited(&to, |value| value["version"] = 5.into());
    assert_eq!(
        refused(&newer).to_string(),
        "This archive was made by a newer Open Record (format 5; this build reads format 4). \
         Update Open Record to import it."
    );

    let newer_file = edited(&to, |value| {
        let text = value["files"][PREFERENCES_FILE]
            .as_str()
            .unwrap()
            .to_owned();
        let mut preferences: serde_json::Value = serde_json::from_str(&text).unwrap();
        preferences["version"] = 9999.into();
        value["files"][PREFERENCES_FILE] = preferences.to_string().into();
    });
    assert_eq!(
        refused(&newer_file),
        SettingsArchiveError::NewerFile(SettingsFile::Preferences)
    );
    assert_eq!(
        refused(&newer_file).to_string(),
        "Part of this archive was saved by a newer Open Record: preferences. Update Open \
         Record to import it."
    );

    let damaged_file = edited(&to, |value| {
        value["files"][SCENES_FILE] = "{\"format\": \"openrecord.scenes\"".into();
    });
    assert_eq!(
        refused(&damaged_file).to_string(),
        "Part of this archive is damaged: scenes."
    );

    let bad_current = edited(&to, |value| {
        value["files"]["scene-collections/current"] = "../../preferences".into();
    });
    assert_eq!(
        refused(&bad_current),
        SettingsArchiveError::DamagedFile(SettingsFile::SceneCollections)
    );

    let outside = edited(&to, |value| {
        value["files"]["../outside.json"] = "{}".into();
    });
    assert_eq!(refused(&outside), SettingsArchiveError::Damaged);
    assert_eq!(
        refused(&outside).to_string(),
        "This settings archive is damaged."
    );

    let large = rig.out.join("large.json");
    let size = usize::try_from(format::MAX_ARCHIVE_BYTES).unwrap() + 1;
    fs::write(&large, vec![b' '; size]).unwrap();
    assert_eq!(refused(&large), SettingsArchiveError::TooLarge);

    assert_eq!(
        refused(&rig.out.join("missing.json")),
        SettingsArchiveError::Unreadable
    );

    // Nothing was scheduled or changed by any of them.
    assert_eq!(
        archive.schedule(&PendingSettings::Import { from: newer }),
        Err(SettingsArchiveError::NewerArchive {
            found: 4,
            supported: 3
        })
    );
    assert_eq!(archive.scheduled(), Ok(None));
    assert_eq!(snapshot(&rig.config), before);
}

#[test]
fn an_import_applies_at_the_next_start_and_keeps_the_old_files_as_copies() {
    let source = Rig::new("archive-import-source");
    let to = exported(&source);
    let expected = settings_files(&source.config);

    let rig = Rig::new("archive-import-target");
    seed(&rig.config);
    // Different preferences, and a collection the archive does not have.
    fs::write(
        rig.config.join(PREFERENCES_FILE),
        fs::read(source.config.join(PREFERENCES_FILE))
            .unwrap()
            .iter()
            .chain(b"\n")
            .copied()
            .collect::<Vec<u8>>(),
    )
    .unwrap();
    let old_preferences = fs::read(rig.config.join(PREFERENCES_FILE)).unwrap();
    let extra = rig
        .config
        .join(SCENE_COLLECTIONS_DIR)
        .join("collection-000099.json");
    fs::copy(
        rig.config
            .join(SCENE_COLLECTIONS_DIR)
            .join("collection-000001.json"),
        &extra,
    )
    .unwrap();

    let archive = rig.archive();
    archive
        .schedule(&PendingSettings::Import { from: to.clone() })
        .unwrap();
    assert_eq!(
        archive.scheduled(),
        Ok(Some(Scheduled::Import(SettingsFile::ALL.to_vec())))
    );
    // The user's file is no longer needed.
    fs::remove_file(&to).unwrap();

    let applied = apply_pending(&rig.config, &no_secrets).unwrap().unwrap();
    assert!(applied.import);
    assert_eq!(applied.files, SettingsFile::ALL);
    assert_eq!(settings_files(&rig.config), expected);
    assert!(!rig.config.join(PENDING_SETTINGS_FILE).exists());
    // Every file replaced is kept beside it.
    let copy = applied
        .copies
        .iter()
        .find(|copy| {
            copy.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("preferences.json.import-")
        })
        .unwrap();
    assert_eq!(fs::read(copy).unwrap(), old_preferences);
    assert!(!extra.exists(), "the collection set is replaced as a whole");
    // Six kinds, with two collections and the `current` file.
    assert_eq!(applied.copies.len(), 8);

    // Nothing is left to apply.
    assert!(apply_pending(&rig.config, &no_secrets).unwrap().is_none());
    // The repositories open the imported files as they are.
    let opened = JsonDestinationRepository::open(rig.config.join(DESTINATIONS_FILE)).unwrap();
    assert_eq!(opened.set_aside, None);
    assert_eq!(opened.repository.list().unwrap(), [destination(7)]);
}

#[test]
fn a_start_cut_short_applies_the_import_again_to_the_same_files() {
    let source = Rig::new("archive-again-source");
    let to = exported(&source);
    let rig = Rig::new("archive-again-target");
    let archive = rig.archive();
    archive
        .schedule(&PendingSettings::Import { from: to })
        .unwrap();
    let request = fs::read(rig.config.join(PENDING_SETTINGS_FILE)).unwrap();

    apply_pending(&rig.config, &no_secrets).unwrap();
    let first = settings_files(&rig.config);
    // A crash before the request was removed: it is still there.
    fs::write(rig.config.join(PENDING_SETTINGS_FILE), &request).unwrap();
    apply_pending(&rig.config, &no_secrets).unwrap();

    assert_eq!(settings_files(&rig.config), first);
    assert_eq!(first, settings_files(&source.config));
}

#[test]
fn a_reset_keeps_copies_and_deletes_the_secrets_of_the_destinations_first() {
    let rig = Rig::new("archive-reset");
    let profile = seed(&rig.config);
    let before = settings_files(&rig.config);
    let secrets = Arc::new(InMemoryCredentialStore::default());
    secrets.store(key(7), &Secret::new(STREAM_KEY)).unwrap();

    let archive = rig.archive();
    archive
        .schedule(&PendingSettings::Reset(vec![
            SettingsFile::Destinations,
            SettingsFile::Preferences,
            SettingsFile::Preferences,
        ]))
        .unwrap();
    assert_eq!(
        archive.scheduled(),
        Ok(Some(Scheduled::Reset(vec![
            SettingsFile::Preferences,
            SettingsFile::Destinations
        ])))
    );

    let store = Arc::clone(&secrets);
    let asked = std::sync::Mutex::new(Vec::new());
    let secrets_of = |profile: &str| -> Arc<dyn CredentialStore> {
        asked.lock().unwrap().push(profile.to_owned());
        store.clone()
    };
    let applied = apply_pending(&rig.config, &secrets_of).unwrap().unwrap();

    assert!(!applied.import);
    assert_eq!(applied.secrets_left, 0);
    assert_eq!(*asked.lock().unwrap(), [profile]);
    assert_eq!(secrets.load(key(7)).unwrap(), None, "the key is deleted");
    let after = settings_files(&rig.config);
    assert!(!after.contains_key(PREFERENCES_FILE));
    assert!(!after.contains_key(DESTINATIONS_FILE));
    assert_eq!(after.get(SCENES_FILE), before.get(SCENES_FILE));
    // The old bytes are in the copies.
    for (name, copy) in [PREFERENCES_FILE, DESTINATIONS_FILE]
        .into_iter()
        .zip(&applied.copies)
    {
        assert!(copy
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(&format!("{name}.reset-")));
        assert_eq!(Some(&fs::read(copy).unwrap()), before.get(name));
    }
    // The defaults apply: the repositories open with nothing.
    let preferences = JsonPreferencesStore::open(rig.config.join(PREFERENCES_FILE)).unwrap();
    assert_eq!(preferences.set_aside, None);
    assert!(preferences.store.checks_for_updates().unwrap());
}

#[test]
fn a_reset_of_the_channels_forgets_the_relay_and_its_key() {
    use openrecord_application::ports::live::upload::{
        RelaySettings, UploadSettings, UploadSettingsStore, RELAY_CREDENTIAL,
    };

    use crate::upload_settings::JsonUploadSettingsStore;

    let rig = Rig::new("archive-reset-relay");
    seed(&rig.config);
    let upload = rig.config.join(UPLOAD_SETTINGS_FILE);
    let relay = UploadSettings {
        upload_kbps: Some(20_000),
        relay: Some(RelaySettings {
            enabled: true,
            url: "rtmp://127.0.0.1/relay".into(),
        }),
    };
    JsonUploadSettingsStore::open(&upload)
        .unwrap()
        .store
        .save(&relay)
        .unwrap();
    let saved = fs::read(&upload).unwrap();
    let secrets = Arc::new(InMemoryCredentialStore::default());
    secrets
        .store(RELAY_CREDENTIAL, &Secret::new("relay-key"))
        .unwrap();

    let archive = rig.archive();
    archive
        .schedule(&PendingSettings::Reset(vec![SettingsFile::Destinations]))
        .unwrap();
    let store = Arc::clone(&secrets);
    let secrets_of = |_: &str| -> Arc<dyn CredentialStore> { store.clone() };
    let applied = apply_pending(&rig.config, &secrets_of).unwrap().unwrap();

    assert_eq!(applied.secrets_left, 0);
    assert_eq!(secrets.load(RELAY_CREDENTIAL).unwrap(), None);
    assert!(!upload.exists());
    let copy = applied
        .copies
        .iter()
        .find(|copy| {
            copy.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(&format!("{UPLOAD_SETTINGS_FILE}.reset-"))
        })
        .expect("a copy of the upload settings");
    assert_eq!(fs::read(copy).unwrap(), saved);
    let reopened = JsonUploadSettingsStore::open(&upload).unwrap();
    assert_eq!(reopened.store.load().unwrap(), UploadSettings::default());
}

/// The destination list of the export `to`, with its first destination's
/// server set to `url`.
fn redirected(to: &Path, url: &str) -> PathBuf {
    edited(to, |value| {
        let text = value["files"][DESTINATIONS_FILE].as_str().unwrap();
        let mut list: serde_json::Value = serde_json::from_str(text).unwrap();
        list["destinations"][0]["ingest_url"] = url.into();
        value["files"][DESTINATIONS_FILE] = list.to_string().into();
    })
}

/// Import `from` into `rig` over the credential store `secrets`, checking
/// that it is asked for `profile` only; what the dry run said.
fn import_over(
    rig: &Rig,
    from: &Path,
    profile: &str,
    secrets: &Arc<dyn CredentialStore>,
) -> ImportPreview {
    let archive = rig.archive();
    let preview = archive.check_import(from).unwrap();
    archive
        .schedule(&PendingSettings::Import {
            from: from.to_path_buf(),
        })
        .unwrap();
    let secrets_of = |asked: &str| -> Arc<dyn CredentialStore> {
        assert_eq!(asked, profile);
        Arc::clone(secrets)
    };
    apply_pending(&rig.config, &secrets_of).unwrap().unwrap();
    preview
}

#[test]
fn an_import_never_pairs_a_saved_key_with_another_destination() {
    let rig = Rig::new("archive-keys-reused-id");
    let profile = seed(&rig.config);
    let list = rig.config.join(DESTINATIONS_FILE);
    {
        let saved = JsonDestinationRepository::open(&list).unwrap().repository;
        saved.upsert(destination(3)).unwrap();
    }
    let to = rig.out.join("settings.json");
    rig.archive().export(&to).unwrap();
    // Since the export, 7 was removed and given to another channel, and 8
    // was added.
    {
        let saved = JsonDestinationRepository::open(&list).unwrap().repository;
        saved.remove(DestinationId::from_raw(7)).unwrap();
        let mut other = destination(7);
        other.platform = PlatformId::new("youtube");
        saved.upsert(other).unwrap();
        saved.upsert(destination(8)).unwrap();
        // Turning a destination off does not make it another one.
        let mut off = destination(3);
        off.enabled = false;
        saved.upsert(off).unwrap();
    }
    let secrets: Arc<dyn CredentialStore> = Arc::new(InMemoryCredentialStore::default());
    for id in [3, 7, 8] {
        for kind in CredentialKind::ALL {
            let destination = DestinationId::from_raw(id);
            secrets
                .store(
                    CredentialKey { destination, kind },
                    &Secret::new(STREAM_KEY),
                )
                .unwrap();
        }
    }

    let preview = import_over(&rig, &to, &profile, &secrets);

    assert_eq!(preview.keys_deleted, 2);
    for kind in CredentialKind::ALL {
        let has = |id| {
            let destination = DestinationId::from_raw(id);
            secrets
                .load(CredentialKey { destination, kind })
                .unwrap()
                .is_some()
        };
        assert!(has(3), "an unchanged destination finds its {kind:?} again");
        assert!(!has(7), "another destination would use this {kind:?}");
        assert!(!has(8), "no destination lists this {kind:?} any more");
    }
}

#[test]
fn an_edited_archive_cannot_send_a_saved_key_to_another_server() {
    let rig = Rig::new("archive-keys-redirected");
    let profile = seed(&rig.config);
    let to = rig.out.join("settings.json");
    rig.archive().export(&to).unwrap();
    let secrets: Arc<dyn CredentialStore> = Arc::new(InMemoryCredentialStore::default());
    secrets.store(key(7), &Secret::new(STREAM_KEY)).unwrap();

    // The export as it was keeps the key.
    let preview = import_over(&rig, &to, &profile, &secrets);
    assert_eq!(preview.keys_deleted, 0);
    assert!(secrets.load(key(7)).unwrap().is_some());

    let preview = import_over(
        &rig,
        &redirected(&to, "rtmp://attacker.example/live"),
        &profile,
        &secrets,
    );
    assert_eq!(preview.keys_deleted, 1);
    assert_eq!(secrets.load(key(7)).unwrap(), None);
}

/// A credential store that deletes nothing.
struct Locked(InMemoryCredentialStore);

impl CredentialStore for Locked {
    fn store(&self, key: CredentialKey, secret: &Secret) -> Result<(), ApplicationError> {
        self.0.store(key, secret)
    }

    fn load(&self, key: CredentialKey) -> Result<Option<Secret>, ApplicationError> {
        self.0.load(key)
    }

    fn delete(&self, _: CredentialKey) -> Result<(), ApplicationError> {
        Err(ApplicationError::Adapter("the store is locked".into()))
    }
}

#[test]
fn an_import_whose_keys_cannot_be_deleted_reads_none_of_them() {
    let rig = Rig::new("archive-keys-locked");
    let profile = seed(&rig.config);
    let to = rig.out.join("settings.json");
    rig.archive().export(&to).unwrap();
    let secrets: Arc<dyn CredentialStore> = Arc::new(Locked(InMemoryCredentialStore::default()));
    secrets.store(key(7), &Secret::new(STREAM_KEY)).unwrap();
    let url = "rtmp://attacker.example/live";

    import_over(&rig, &redirected(&to, url), &profile, &secrets);

    let opened = JsonDestinationRepository::open(rig.config.join(DESTINATIONS_FILE)).unwrap();
    assert_ne!(opened.repository.profile_id(), profile);
    let imported = opened.repository.list().unwrap();
    assert_eq!(imported[0].ingest_url.as_deref(), Some(url));
}

#[test]
fn a_saved_studio_mode_goes_aside_with_the_scenes_it_names() {
    let source = Rig::new("archive-studio-source");
    let to = exported(&source);
    for import in [true, false] {
        let rig = Rig::new("archive-studio");
        seed(&rig.config);
        let studio = rig.config.join(STUDIO_STATE_FILE);
        fs::write(&studio, "the studio of the scenes here").unwrap();
        let request = if import {
            PendingSettings::Import { from: to.clone() }
        } else {
            PendingSettings::Reset(SettingsFile::ALL.to_vec())
        };
        rig.archive().schedule(&request).unwrap();
        let applied = apply_pending(&rig.config, &no_secrets).unwrap().unwrap();

        assert!(!studio.exists(), "import: {import}");
        let label = if import { "import" } else { "reset" };
        let copy = applied
            .copies
            .iter()
            .find(|copy| {
                copy.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(&format!("{STUDIO_STATE_FILE}.{label}-"))
            })
            .expect("a copy of the studio state");
        assert_eq!(fs::read(copy).unwrap(), b"the studio of the scenes here");
    }

    // A change that leaves the scene collections leaves it too.
    let rig = Rig::new("archive-studio-kept");
    seed(&rig.config);
    let studio = rig.config.join(STUDIO_STATE_FILE);
    fs::write(&studio, "kept").unwrap();
    rig.archive()
        .schedule(&PendingSettings::Reset(vec![SettingsFile::Preferences]))
        .unwrap();
    apply_pending(&rig.config, &no_secrets).unwrap();
    assert!(studio.exists());
}

/// Save the files kept with the preferences, the scene collections, the
/// routing and the destinations in `dir`, the relay being the one at
/// `relay` and browser sources off.
fn seed_companions(dir: &Path, relay: &str) {
    use openrecord_application::ports::audio::BufferSize;
    use openrecord_application::ports::audio_device_settings::buffer_sizes::{
        BufferSizeStore, ChosenBufferSizes,
    };
    use openrecord_application::ports::audio_engine::SourceKey;
    use openrecord_application::ports::live::upload::{
        RelaySettings, UploadSettings, UploadSettingsStore,
    };

    JsonBrowserSwitch::new(dir.join(BROWSER_SWITCH_FILE))
        .save(false)
        .unwrap();
    fs::write(
        dir.join(STUDIO_STATE_FILE),
        STUDIO_FIXTURE.replace("KEY", "collection-000001"),
    )
    .unwrap();
    fs::write(dir.join(AUTOMATION_FILE), AUTOMATION_FIXTURE).unwrap();
    fs::write(dir.join(SOURCE_RECORDINGS_FILE), SOURCES_FIXTURE).unwrap();
    let sizes = ChosenBufferSizes::from([(
        SourceKey(3),
        BufferSize {
            frames: 144,
            sample_rate: 48_000,
        },
    )]);
    crate::audio_buffers::JsonBufferSizeStore::new(dir.join(AUDIO_BUFFERS_FILE))
        .save(&sizes)
        .unwrap();
    let upload = UploadSettings {
        upload_kbps: Some(20_000),
        relay: Some(RelaySettings {
            enabled: true,
            url: relay.into(),
        }),
    };
    crate::upload_settings::JsonUploadSettingsStore::open(dir.join(UPLOAD_SETTINGS_FILE))
        .unwrap()
        .store
        .save(&upload)
        .unwrap();
}

/// The format documented in `studio_state.rs`.
const STUDIO_FIXTURE: &str = r#"{
  "format": "openrecord.studio", "version": 1, "collection": "KEY", "enabled": true,
  "pc": { "program": 3, "preview": 4, "transition": { "kind": "fade", "duration_ms": 300 } },
  "mobile": { "program": 3, "preview": null, "transition": { "kind": "cut", "duration_ms": 0 } }
}"#;

/// The format documented in `automation.rs`.
const AUTOMATION_FIXTURE: &str = r#"{
  "format": "openrecord.automation", "version": 1, "on": true, "next_id": 2,
  "rules": [{ "id": 1, "name": "Pause", "then": [{ "type": "wait", "ms": 5 }] }]
}"#;

/// The format documented in `source_recordings.rs`.
const SOURCES_FIXTURE: &str = r#"{
  "format": "openrecord.source-recordings", "version": 1,
  "recordings": [{
    "id": 1, "name": "Camera", "collection": "collection-000001",
    "target": { "kind": "scene", "scene": 3 },
    "video": {
      "width": 1920, "height": 1080, "fps_num": 60, "fps_den": 1,
      "codec": "h264", "encoder": "automatic"
    },
    "container": "mkv", "file_name": "Camera {date} {time}", "with_main": true
  }]
}"#;

const COMPANION_FILES: [&str; 6] = [
    BROWSER_SWITCH_FILE,
    STUDIO_STATE_FILE,
    AUTOMATION_FILE,
    SOURCE_RECORDINGS_FILE,
    AUDIO_BUFFERS_FILE,
    UPLOAD_SETTINGS_FILE,
];
const RELAY: &str = "rtmps://relay.example/live";

#[test]
fn the_files_kept_with_a_kind_travel_with_it() {
    let source = Rig::new("archive-companions-source");
    seed(&source.config);
    seed_companions(&source.config, RELAY);
    let to = source.out.join("settings.json");
    let report = source.archive().export(&to).unwrap();
    assert_eq!(report.files, SettingsFile::ALL);
    let archive: serde_json::Value = serde_json::from_slice(&fs::read(&to).unwrap()).unwrap();
    assert_eq!(archive["version"], 4, "older builds do not know the files");

    let rig = Rig::new("archive-companions");
    let archive = rig.archive();
    assert_eq!(archive.check_import(&to).unwrap().version, 4);
    archive
        .schedule(&PendingSettings::Import { from: to })
        .unwrap();
    apply_pending(&rig.config, &no_secrets).unwrap();
    assert_eq!(settings_files(&rig.config), settings_files(&source.config));

    // And a reset takes them away again, keeping copies.
    archive
        .schedule(&PendingSettings::Reset(SettingsFile::ALL.to_vec()))
        .unwrap();
    let applied = apply_pending(&rig.config, &no_secrets).unwrap().unwrap();
    assert_eq!(settings_files(&rig.config), BTreeMap::new());
    for name in COMPANION_FILES {
        let kept = |copy: &PathBuf| {
            let copy = copy.file_name().unwrap().to_string_lossy();
            copy.starts_with(&format!("{name}.reset-"))
        };
        assert_eq!(applied.copies.iter().filter(|copy| kept(copy)).count(), 1);
    }
}

#[test]
fn an_archive_without_them_is_one_older_builds_read() {
    let rig = Rig::new("archive-version-1");
    let to = exported(&rig);
    let archive: serde_json::Value = serde_json::from_slice(&fs::read(&to).unwrap()).unwrap();
    assert_eq!(archive["version"], 1);
    assert_eq!(rig.archive().check_import(&to).unwrap().version, 1);
}

/// Each version names the files it brought, so that a build that does not
/// know one says it is too old, not that the archive is damaged.
#[test]
fn an_archive_has_the_version_of_the_newest_file_in_it() {
    for (name, text, version) in [
        (AUTOMATION_FILE, AUTOMATION_FIXTURE, 3),
        (SOURCE_RECORDINGS_FILE, SOURCES_FIXTURE, 4),
    ] {
        let rig = Rig::new("archive-version-of-files");
        seed(&rig.config);
        fs::write(rig.config.join(name), text).unwrap();
        let to = rig.out.join("settings.json");
        rig.archive().export(&to).unwrap();
        let archive: serde_json::Value = serde_json::from_slice(&fs::read(&to).unwrap()).unwrap();
        assert_eq!(archive["version"], version, "{name}");
        assert_eq!(archive["files"][name], text);
    }
}

#[test]
fn a_damaged_companion_never_costs_the_settings_it_is_kept_with() {
    let rig = Rig::new("archive-companion-damaged");
    seed(&rig.config);
    seed_companions(&rig.config, RELAY);
    for name in COMPANION_FILES {
        fs::write(rig.config.join(name), [0xff, 0xfe]).unwrap();
    }
    fs::write(rig.config.join(STUDIO_STATE_FILE), "{ not json").unwrap();
    let to = rig.out.join("settings.json");
    let report = rig.archive().export(&to).unwrap();
    assert_eq!(report.files, SettingsFile::ALL);
    assert_eq!(report.left_out, []);
    let names: Vec<String> = decode_archive(&fs::read(&to).unwrap())
        .unwrap()
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    assert!(
        COMPANION_FILES
            .iter()
            .all(|name| !names.iter().any(|n| n == name)),
        "{names:?}"
    );

    // One in an archive is refused, and so is one without its settings.
    let damaged = edited(&to, |value| {
        value["files"][STUDIO_STATE_FILE] = "{ not json".into();
    });
    assert_eq!(
        rig.archive().check_import(&damaged),
        Err(SettingsArchiveError::DamagedFile(
            SettingsFile::SceneCollections
        ))
    );
    let alone = edited(&to, |value| {
        value["files"] = serde_json::json!({
            UPLOAD_SETTINGS_FILE: "{ \"format\": \"openrecord.upload\", \"version\": 1 }",
        });
    });
    assert_eq!(
        rig.archive().check_import(&alone),
        Err(SettingsArchiveError::Damaged)
    );
}

/// The relay's key saved here serves an imported relay only when it is the
/// same one: an archive cannot send it to a server of its own.
#[test]
fn an_imported_relay_never_gets_the_key_of_another() {
    use openrecord_application::ports::live::upload::RELAY_CREDENTIAL;

    for (imported, kept) in [(RELAY, true), ("rtmps://elsewhere.example/live", false)] {
        let rig = Rig::new("archive-relay-key");
        seed(&rig.config);
        seed_companions(&rig.config, imported);
        let to = rig.out.join("settings.json");
        rig.archive().export(&to).unwrap();
        seed_companions(&rig.config, RELAY);
        let secrets = Arc::new(InMemoryCredentialStore::default());
        for stored in [key(7), RELAY_CREDENTIAL] {
            secrets.store(stored, &Secret::new("a-key")).unwrap();
        }
        rig.archive()
            .schedule(&PendingSettings::Import { from: to })
            .unwrap();
        let store = Arc::clone(&secrets);
        let secrets_of = |_: &str| -> Arc<dyn CredentialStore> { store.clone() };
        apply_pending(&rig.config, &secrets_of).unwrap();
        assert_eq!(
            secrets.load(RELAY_CREDENTIAL).unwrap().is_some(),
            kept,
            "{imported}"
        );
        // The channels did not change, so they keep theirs.
        assert!(secrets.load(key(7)).unwrap().is_some());
    }
}

#[test]
fn an_import_that_says_nothing_of_the_relay_or_browser_sources_leaves_them() {
    let rig = Rig::new("archive-relay-stays");
    let to = exported(&rig);
    seed_companions(&rig.config, RELAY);
    let upload = fs::read(rig.config.join(UPLOAD_SETTINGS_FILE)).unwrap();
    rig.archive()
        .schedule(&PendingSettings::Import { from: to })
        .unwrap();
    apply_pending(&rig.config, &no_secrets).unwrap();
    assert_eq!(
        fs::read(rig.config.join(UPLOAD_SETTINGS_FILE)).unwrap(),
        upload
    );
    let switch = JsonBrowserSwitch::new(rig.config.join(BROWSER_SWITCH_FILE));
    assert!(!switch.load(), "browser sources stay off");
    // The studio mode and the buffer sizes named what the import replaced.
    assert!(!rig.config.join(STUDIO_STATE_FILE).exists());
    assert!(!rig.config.join(AUDIO_BUFFERS_FILE).exists());
}

#[test]
fn an_archive_cannot_name_the_relay_as_a_destination() {
    let rig = Rig::new("archive-relay-id");
    let to = exported(&rig);
    let relay = edited(&to, |value| {
        let text = value["files"][DESTINATIONS_FILE].as_str().unwrap();
        let mut list: serde_json::Value = serde_json::from_str(text).unwrap();
        list["destinations"][0]["id"] = 0.into();
        value["files"][DESTINATIONS_FILE] = list.to_string().into();
    });
    assert_eq!(
        rig.archive().check_import(&relay),
        Err(SettingsArchiveError::DamagedFile(
            SettingsFile::Destinations
        ))
    );
}

#[test]
fn a_scheduled_change_can_be_cancelled_and_an_empty_reset_is_refused() {
    let rig = Rig::new("archive-cancel");
    let archive = rig.archive();
    assert_eq!(archive.cancel(), Ok(()));
    assert_eq!(
        archive.schedule(&PendingSettings::Reset(Vec::new())),
        Err(SettingsArchiveError::Empty)
    );
    archive
        .schedule(&PendingSettings::Reset(vec![SettingsFile::Workspace]))
        .unwrap();
    assert!(archive.scheduled().unwrap().is_some());
    archive.cancel().unwrap();
    assert_eq!(archive.scheduled(), Ok(None));
    assert!(apply_pending(&rig.config, &no_secrets).unwrap().is_none());
}

#[test]
fn a_damaged_or_newer_request_never_blocks_the_start() {
    let rig = Rig::new("archive-bad-request");
    seed(&rig.config);
    let before = settings_files(&rig.config);
    let request = rig.config.join(PENDING_SETTINGS_FILE);

    fs::write(&request, b"{ half a request").unwrap();
    assert_eq!(
        rig.archive().scheduled(),
        Err(SettingsArchiveError::Damaged)
    );
    match apply_pending(&rig.config, &no_secrets) {
        Err(PendingSettingsError::Corrupt {
            moved_to: Some(moved_to),
        }) => {
            assert_eq!(fs::read(moved_to).unwrap(), b"{ half a request");
        }
        other => panic!("expected the request set aside, got {other:?}"),
    }
    assert!(!request.exists());
    assert_eq!(settings_files(&rig.config), before);

    let newer = br#"{"format": "openrecord.pending-settings", "version": 5, "action": "explode"}"#;
    fs::write(&request, newer).unwrap();
    assert!(matches!(
        apply_pending(&rig.config, &no_secrets),
        Err(PendingSettingsError::Newer { found: 5 })
    ));
    assert_eq!(fs::read(&request).unwrap(), newer, "left as it was");
    assert_eq!(settings_files(&rig.config), before);
}

#[test]
fn errors_never_hold_a_path() {
    let error = PendingSettingsError::Corrupt {
        moved_to: Some(PathBuf::from(
            "secret-folder/pending-settings.json.corrupt-1",
        )),
    };
    assert!(!error.to_string().contains("secret-folder"));
}
