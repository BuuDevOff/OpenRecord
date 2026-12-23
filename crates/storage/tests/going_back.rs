//! After an update, the settings files of the version before are still
//! there for whoever goes back to it: the first save of an older format in
//! a newer one keeps the file as it was, beside itself, byte for byte.
//!
//! The files are the upgrade fixtures (`tests/fixtures/upgrade`), as the
//! builds of their versions wrote them, opened through the adapters the
//! app uses.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use openrecord_application::ports::audio_routing::AudioRoutingRepository;
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::workspace::WorkspaceStore;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::profile::DestinationProfile;
use openrecord_domain::stream::{Destination, Protocol};
use openrecord_storage::paths::{DESTINATIONS_FILE, PREFERENCES_FILE};
use openrecord_storage::workspace::{JsonWorkspaceStore, WORKSPACE_FILE};
use openrecord_storage::{
    JsonAudioRoutingRepository, JsonDestinationRepository, JsonPreferencesStore, AUDIO_ROUTING_FILE,
};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A folder of this test, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-going-back-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Save twice through `save` over the file `name` holding `old` in format
/// `version`, and check that the old file, and it alone, was kept.
fn kept_once(name: &str, version: u64, old: &[u8], save: impl Fn(&Path)) {
    let dir = TempDir::new();
    let path = dir.0.join(name);
    fs::write(&path, old).unwrap();
    save(&path);
    save(&path);
    assert_ne!(fs::read(&path).unwrap(), old, "{name} was saved again");
    let copy = format!("{name}.last-v{version}");
    assert_eq!(names(&dir.0), [name.to_owned(), copy.clone()]);
    assert!(fs::read(dir.0.join(copy)).unwrap() == old, "{name} changed");
}

/// The files in `dir`, in order.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The preferences fixture as this system can read it: its recordings
/// folder is a Windows path, and only an absolute path is a valid folder
/// (as in `upgrade.rs`).
fn preferences_here() -> Vec<u8> {
    let text = include_str!("fixtures/upgrade/preferences/v29.json");
    if cfg!(windows) {
        text.as_bytes().to_vec()
    } else {
        text.replace(r#""D:\\Recordings""#, r#""/srv/Recordings""#)
            .into_bytes()
    }
}

#[test]
fn the_settings_of_the_version_before_an_update_are_kept_beside_the_new_ones() {
    kept_once(PREFERENCES_FILE, 29, &preferences_here(), |path| {
        let store = JsonPreferencesStore::open(path).unwrap().store;
        store.save_checks_for_updates(false).unwrap();
    });
    kept_once(
        AUDIO_ROUTING_FILE,
        11,
        include_bytes!("fixtures/upgrade/audio-routing/v11.json"),
        |path| {
            let repository = JsonAudioRoutingRepository::open(path).unwrap().repository;
            let mut state = repository.load().unwrap();
            state.presets.pop();
            repository.save(&state).unwrap();
        },
    );
    kept_once(
        WORKSPACE_FILE,
        1,
        include_bytes!("fixtures/upgrade/workspace/v1.json"),
        |path| {
            let store = JsonWorkspaceStore::open(path).unwrap().store;
            store.save(&store.load().unwrap()).unwrap();
        },
    );
}

fn channel(name: &str) -> Destination {
    Destination {
        id: DestinationId::from_raw(1),
        platform: PlatformId::new("twitch"),
        channel: name.into(),
        protocol: Protocol::Rtmps,
        ingest_url: None,
        enabled: true,
    }
}

/// The list is written in version 1 until a channel has a stream profile,
/// then in version 2, so its version goes up and down with what the user
/// sets, with no update at all.
#[test]
fn a_profile_added_and_removed_at_every_start_leaves_one_copy() {
    let dir = TempDir::new();
    let path = dir.0.join(DESTINATIONS_FILE);
    let open = || JsonDestinationRepository::open(&path).unwrap().repository;
    let id = DestinationId::from_raw(1);

    // The first run made the file: no older version ever read one.
    let first = open();
    first.upsert(channel("first")).unwrap();
    for profile in [Some(DestinationProfile::default()), None] {
        first.set_profile(id, profile).unwrap();
    }
    drop(first);
    assert_eq!(names(&dir.0), [DESTINATIONS_FILE]);

    let mut last = Vec::new();
    for start in 0..12 {
        let store = open();
        for turn in 0..3 {
            store
                .upsert(channel(&format!("channel {start} {turn}")))
                .unwrap();
            last = fs::read(&path).unwrap();
            store
                .set_profile(id, Some(DestinationProfile::default()))
                .unwrap();
            store.set_profile(id, None).unwrap();
        }
    }
    let copy = format!("{DESTINATIONS_FILE}.last-v1");
    assert_eq!(names(&dir.0), [DESTINATIONS_FILE.to_owned(), copy.clone()]);

    // Whoever goes back to a version that reads only version 1 has the
    // channels as they were last in it, and nothing the file did not hold.
    let kept = dir.0.join(copy);
    assert!(fs::read(&kept).unwrap() == last, "the copy is the file");
    let back = JsonDestinationRepository::open(&kept).unwrap().repository;
    assert_eq!(back.list().unwrap(), [channel("channel 11 2")]);
}

/// A workspace file of a newer version, kept because this build cannot
/// read it, outlives every copy made of the files this build reads.
#[test]
fn the_file_of_a_newer_version_is_never_replaced() {
    let dir = TempDir::new();
    let path = dir.0.join(WORKSPACE_FILE);
    let newer = br#"{"format":"openrecord.workspace","version":99,"layout":"new"}"#;
    let old = include_bytes!("fixtures/upgrade/workspace/v1.json");
    let save = || {
        let store = JsonWorkspaceStore::open(&path).unwrap().store;
        store.save(&store.load().unwrap()).unwrap();
    };
    // Kept in version 1 too, as a build that could not read it would.
    let unread = dir.0.join(format!("{WORKSPACE_FILE}.v1"));
    fs::write(&unread, "not read by the build that kept it").unwrap();
    for _ in 0..2 {
        fs::write(&path, newer).unwrap();
        save();
        fs::write(&path, old).unwrap();
        save();
    }
    assert_eq!(
        names(&dir.0),
        ["", ".last-v1", ".v1", ".v99", ".v99-1"].map(|end| format!("{WORKSPACE_FILE}{end}"))
    );
    for end in [".v99", ".v99-1"] {
        let kept = fs::read(dir.0.join(format!("{WORKSPACE_FILE}{end}"))).unwrap();
        assert_eq!(kept, newer);
    }
    assert_eq!(
        fs::read(&unread).unwrap(),
        b"not read by the build that kept it"
    );
    let last = fs::read(dir.0.join(format!("{WORKSPACE_FILE}.last-v1"))).unwrap();
    assert!(last == old, "the last file of version 1 changed");
}
