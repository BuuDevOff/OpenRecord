//! Malformed and randomized pending settings requests
//! (`docs/security/fuzzing.md`): [`apply_pending`], which runs at every
//! start before any repository opens a file, with a damaged request and
//! damaged settings files beside it.
//!
//! The seeds are the requests Settings schedules through the app's
//! adapter: an import of the oldest settings export fixture, and a reset
//! of every kind. The cases are those requests cut at every length and
//! mutated in their JSON (values of another type, huge numbers, long
//! strings with `..`, `/` and control characters, keys removed or
//! renamed, entries repeated), next to a destination list that is one of
//! the upgrade fixtures, whole or cut in half: a reset of the
//! destinations reads it to delete their secrets from the credential
//! store (here the in-memory store, never the system's).
//!
//! Each case must apply, refuse or set the request aside without a panic,
//! a hang or more than a cap of memory, and:
//!
//! - nothing is written outside the settings folder, whatever file names
//!   the request holds;
//! - a request set aside as damaged, or refused as newer, changes no
//!   settings file;
//! - a request applied is removed, so the next start does not apply it
//!   again.

#[path = "../../../tests/fuzz/alloc.rs"]
mod alloc;
#[path = "../../../tests/fuzz/harness.rs"]
mod harness;
#[path = "../../../tests/fuzz/json.rs"]
mod json;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

use openrecord_application::in_memory::InMemoryCredentialStore;
use openrecord_application::ports::destinations::CredentialStore;
use openrecord_application::ports::settings_archive::{
    PendingSettings, SettingsArchive, SettingsFile,
};
use openrecord_storage::settings_archive::PendingSettingsError;
use openrecord_storage::{apply_pending, FsSettingsArchive, PENDING_SETTINGS_FILE};

#[global_allocator]
static ALLOCATOR: alloc::Counting = alloc::Counting;

/// Random requests unless `OPENRECORD_FUZZ_ITERATIONS` says otherwise.
/// Each case writes a folder of files and applies the request.
const ITERATIONS: usize = 400;

/// Most bytes one case may hold at once beyond a few times its request:
/// the request is read whole, decoded into a JSON value, and its files
/// written one after the other.
const CAP: usize = 64 << 20;

/// The settings folder's own name inside each case's folder.
const CONFIG: &str = "config";

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Cases applied and cases set aside, so the run shows it reached both.
static APPLIED: AtomicUsize = AtomicUsize::new(0);
static SET_ASIDE: AtomicUsize = AtomicUsize::new(0);

/// A folder of its own under the system's temporary folder, removed when
/// dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-fuzz-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// The folder emptied, for the next case.
    fn emptied(&self) -> &Path {
        let _ = fs::remove_dir_all(&self.0);
        fs::create_dir_all(&self.0).unwrap();
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fixture_dir(kind: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/upgrade")
        .join(kind)
}

/// Every fixture of `kind`, in name order.
fn fixtures(kind: &str) -> Vec<Vec<u8>> {
    let mut paths: Vec<PathBuf> = fs::read_dir(fixture_dir(kind))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    paths.iter().map(|path| fs::read(path).unwrap()).collect()
}

/// The request file the adapter writes for `request`.
fn scheduled(request: &PendingSettings) -> Vec<u8> {
    let config = TempDir::new("pending-seed");
    let scratch = TempDir::new("pending-seed-scratch");
    FsSettingsArchive::with_scratch(&config.0, &scratch.0)
        .schedule(request)
        .unwrap();
    fs::read(config.0.join(PENDING_SETTINGS_FILE)).unwrap()
}

fn seeds() -> Vec<Vec<u8>> {
    let mut archives: Vec<PathBuf> = fs::read_dir(fixture_dir("settings-export"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    archives.sort();
    let mut seeds: Vec<Vec<u8>> = archives
        .into_iter()
        .map(|from| scheduled(&PendingSettings::Import { from }))
        .collect();
    seeds.push(scheduled(&PendingSettings::Reset(
        SettingsFile::ALL.to_vec(),
    )));
    seeds
}

/// Every file under `dir`, by its path relative to `dir`, with its bytes.
fn files_under(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let bytes = fs::read(&path).unwrap_or_default();
                out.insert(path.strip_prefix(dir).unwrap().to_path_buf(), bytes);
            }
        }
    }
    out
}

/// The settings files of a case: a preferences file and one of the
/// destination fixtures, cut in half when the case says so.
fn settings_files(config: &Path, input: &[u8], destinations: &[Vec<u8>]) {
    fs::create_dir_all(config).unwrap();
    fs::write(config.join("preferences.json"), b"{\"before\":true}\n").unwrap();
    let list = &destinations[input.len() % destinations.len()];
    let list = if input.len().is_multiple_of(3) {
        &list[..list.len() / 2]
    } else {
        &list[..]
    };
    fs::write(config.join("destinations.json"), list).unwrap();
}

#[test]
fn fuzz_pending_settings() {
    let destinations = fixtures("destinations");
    let case_dir = TempDir::new("pending");
    json::check("pending settings", seeds(), ITERATIONS, move |input| {
        let outer = case_dir.emptied();
        let config = outer.join(CONFIG);
        settings_files(&config, input, &destinations);
        let before = files_under(&config);
        fs::write(config.join(PENDING_SETTINGS_FILE), input).unwrap();

        let store: Arc<dyn CredentialStore> = Arc::new(InMemoryCredentialStore::default());
        let secrets = move |_: &str| Arc::clone(&store);
        let result = alloc::bounded("apply_pending", CAP + 8 * input.len(), || {
            apply_pending(&config, &secrets)
        });

        let outside: Vec<String> = fs::read_dir(outer)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name != CONFIG)
            .collect();
        assert!(
            outside.is_empty(),
            "files written outside the settings folder"
        );

        let request_left = config.join(PENDING_SETTINGS_FILE).exists();
        match result {
            Ok(applied) => {
                assert!(applied.is_some(), "a request was there");
                assert!(!request_left, "an applied request was kept");
                APPLIED.fetch_add(1, Ordering::Relaxed);
            }
            Err(PendingSettingsError::Corrupt { .. }) => {
                assert!(!request_left, "a damaged request was not set aside");
                let mut after = files_under(&config);
                after.retain(|path, _| before.contains_key(path));
                assert_eq!(after, before, "a damaged request changed the settings");
                SET_ASIDE.fetch_add(1, Ordering::Relaxed);
            }
            Err(PendingSettingsError::Newer { .. }) => {
                let mut after = files_under(&config);
                after.remove(Path::new(PENDING_SETTINGS_FILE));
                assert_eq!(after, before, "a newer request changed the settings");
            }
            Err(PendingSettingsError::Io(error)) => {
                panic!("a request in a writable folder failed: {error}")
            }
        }
    });
    assert!(APPLIED.load(Ordering::Relaxed) > 0, "no case was applied");
    assert!(
        SET_ASIDE.load(Ordering::Relaxed) > 0,
        "no case was set aside"
    );
}
