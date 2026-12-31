//! The user's destinations in a JSON file (ADR-0014).
//!
//! [`JsonDestinationRepository`] implements the application's
//! [`DestinationRepository`] port over one file, normally
//! [`crate::paths::DESTINATIONS_FILE`] in [`crate::paths::config_dir`]. The
//! file holds no secret: stream keys live in the operating system's
//! credential store, under the file's profile identifier
//! ([`JsonDestinationRepository::profile_id`]).
//!
//! - **Writes** are atomic (temporary file, sync, rename) and happen under
//!   one lock. A change reaches memory only after it reached the disk, so
//!   what [`DestinationRepository::list`] returns is always what the file
//!   holds.
//! - **Opening** creates nothing: a missing file is an empty list, and the
//!   file and its directory are created by the first write.
//! - **A corrupt file** is moved aside to `destinations.json.corrupt-<unix
//!   seconds>` (with `-1`, `-2`... if that name is taken) and the list
//!   starts empty under a new profile; the caller is told where the file
//!   went. If it cannot be moved, opening fails, so it is never overwritten.
//! - **A newer format** makes opening fail and leaves the file untouched.
//! - **An older format** is read; the first save in a later one keeps the
//!   file as `destinations.json.last-v<version>` (`crate::original`).
//! - **One instance per file** in a process: opening a path that is already
//!   open fails. Two processes writing the same file are not coordinated;
//!   the last writer wins.
//!
//! Every write syncs the disk, so call the port from a background
//! executor, never from the UI thread.

mod schema;

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::metadata::StreamMetadata;
use openrecord_domain::stream::profile::DestinationProfile;
use openrecord_domain::stream::Destination;
use openrecord_domain::DomainError;
use thiserror::Error;

use crate::atomic::{create_private_dir_all, parent_dir, write_atomic};
use crate::claim::{set_aside, unix_seconds, PathClaim};
use crate::original::Original;
use schema::{Contents, DecodeError, Record};

/// Why a destination file could not be opened or written. The message
/// names the file, not its folder; `path` holds the whole path.
#[derive(Debug, Error)]
pub enum DestinationFileError {
    /// The file or its directory could not be read or written.
    #[error("cannot access {}: {source}", crate::paths::shown_name(path))]
    Io {
        /// The path involved.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: io::Error,
    },
    /// The file was written by a newer version of Open Record.
    #[error(
        "{} was written by a newer Open Record (format version {found}; this build reads version {supported})",
        crate::paths::shown_name(path)
    )]
    NewerSchema {
        /// The file.
        path: PathBuf,
        /// Format version found in the file.
        found: u64,
        /// Format version this build reads.
        supported: u64,
    },
    /// The file is not a valid destination list and could not be moved
    /// aside.
    #[error(
        "{} is not a valid destination list and could not be moved aside: {source}",
        crate::paths::shown_name(path)
    )]
    Corrupt {
        /// The file.
        path: PathBuf,
        /// Why it could not be moved.
        #[source]
        source: io::Error,
    },
    /// The file is already open in this process.
    #[error("{} is already open in this process", crate::paths::shown_name(path))]
    AlreadyOpen {
        /// The file.
        path: PathBuf,
    },
}

/// Result of [`JsonDestinationRepository::open`].
#[derive(Debug)]
pub struct Opened {
    /// The repository.
    pub repository: JsonDestinationRepository,
    /// Where a corrupt file was moved, if the file was corrupt. The list
    /// then starts empty under a new profile.
    pub set_aside: Option<PathBuf>,
}

/// The user's destinations, kept in a JSON file.
pub struct JsonDestinationRepository {
    path: PathBuf,
    profile: String,
    original: Original,
    destinations: Mutex<Vec<Record>>,
    _claim: PathClaim,
}

impl fmt::Debug for JsonDestinationRepository {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Channel names and URLs are left out: a URL may hold a key the
        // user pasted into its path.
        f.debug_struct("JsonDestinationRepository")
            .field("path", &self.path)
            .field("profile", &self.profile)
            .finish_non_exhaustive()
    }
}

/// The largest file read, in bytes.
const MAX_BYTES: u64 = 8 * 1024 * 1024;

impl JsonDestinationRepository {
    /// Open the destination list at `path`. See the module documentation
    /// for what happens to a missing, corrupt or newer file.
    pub fn open(path: impl AsRef<Path>) -> Result<Opened, DestinationFileError> {
        let path = path.as_ref();
        let path = std::path::absolute(path).map_err(|source| DestinationFileError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let claim = PathClaim::acquire(&path)
            .map_err(|_| DestinationFileError::AlreadyOpen { path: path.clone() })?;
        let mut original = Original::none();
        let (contents, set_aside) = match read_capped(&path) {
            Ok(bytes) => match schema::decode(&bytes) {
                Ok(contents) => {
                    original = Original::read(&bytes);
                    (contents, None)
                }
                Err(DecodeError::Newer(found)) => {
                    return Err(DestinationFileError::NewerSchema {
                        path,
                        found,
                        supported: schema::VERSION,
                    })
                }
                Err(DecodeError::Corrupt) => match set_aside(&path, unix_seconds()) {
                    Ok(aside) => (fresh(), Some(aside)),
                    Err(source) => return Err(DestinationFileError::Corrupt { path, source }),
                },
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => (fresh(), None),
            Err(source) => return Err(DestinationFileError::Io { path, source }),
        };
        Ok(Opened {
            repository: Self {
                path,
                profile: contents.profile,
                original,
                destinations: Mutex::new(contents.destinations),
                _claim: claim,
            },
            set_aside,
        })
    }

    /// The file, as an absolute path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Identifier of this destination list: 16 lower-case hex digits,
    /// stored in the file. Secrets of its destinations are kept under it in
    /// the credential store, so that two lists (two profiles, or a test
    /// directory) never share a key.
    pub fn profile_id(&self) -> &str {
        &self.profile
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Record>> {
        // Memory changes only after a successful write, so a panic while
        // the lock was held left the list consistent with the file.
        self.destinations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Write `destinations` to the file.
    fn persist(&self, destinations: &[Record]) -> Result<(), DestinationFileError> {
        let io_error = |source| DestinationFileError::Io {
            path: self.path.clone(),
            source,
        };
        let bytes = schema::encode(&self.profile, destinations)
            .map_err(|error| io_error(io::Error::other(error)))?;
        create_private_dir_all(parent_dir(&self.path)).map_err(io_error)?;
        self.original
            .keep_before(&self.path, &bytes)
            .map_err(io_error)?;
        write_atomic(&self.path, &bytes).map_err(io_error)
    }
}

fn adapter(error: &DestinationFileError) -> ApplicationError {
    ApplicationError::Adapter(error.to_string())
}

impl DestinationRepository for JsonDestinationRepository {
    fn list(&self) -> Result<Vec<Destination>, ApplicationError> {
        Ok(self.lock().iter().map(|(d, _, _)| d.clone()).collect())
    }

    fn upsert(&self, destination: Destination) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let mut next = current.clone();
        match next.iter_mut().find(|(d, _, _)| d.id == destination.id) {
            // The profile and metadata saved with it stay.
            Some((existing, _, _)) => *existing = destination,
            None => next.push((destination, None, None)),
        }
        self.persist(&next).map_err(|error| adapter(&error))?;
        *current = next;
        Ok(())
    }

    fn remove(&self, id: DestinationId) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        if !current.iter().any(|(d, _, _)| d.id == id) {
            return Ok(());
        }
        let next: Vec<Record> = current
            .iter()
            .filter(|(d, _, _)| d.id != id)
            .cloned()
            .collect();
        self.persist(&next).map_err(|error| adapter(&error))?;
        *current = next;
        Ok(())
    }

    /// Writes the file when there is none, so that its profile stays.
    fn keep(&self) -> Result<(), ApplicationError> {
        let current = self.lock();
        if self.path.exists() {
            return Ok(());
        }
        self.persist(&current).map_err(|error| adapter(&error))
    }

    fn profile(&self, id: DestinationId) -> Result<Option<DestinationProfile>, ApplicationError> {
        Ok(self
            .lock()
            .iter()
            .find(|(d, _, _)| d.id == id)
            .and_then(|(_, profile, _)| *profile))
    }

    fn set_profile(
        &self,
        id: DestinationId,
        profile: Option<DestinationProfile>,
    ) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let mut next = current.clone();
        let Some((_, saved, _)) = next.iter_mut().find(|(d, _, _)| d.id == id) else {
            return Err(not_found(id));
        };
        if *saved == profile {
            return Ok(());
        }
        *saved = profile;
        self.persist(&next).map_err(|error| adapter(&error))?;
        *current = next;
        Ok(())
    }

    fn metadata(&self, id: DestinationId) -> Result<Option<StreamMetadata>, ApplicationError> {
        Ok(self
            .lock()
            .iter()
            .find(|(d, _, _)| d.id == id)
            .and_then(|(_, _, metadata)| metadata.clone()))
    }

    fn set_metadata(
        &self,
        id: DestinationId,
        metadata: Option<StreamMetadata>,
    ) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let mut next = current.clone();
        let Some((_, _, saved)) = next.iter_mut().find(|(d, _, _)| d.id == id) else {
            return Err(not_found(id));
        };
        if *saved == metadata {
            return Ok(());
        }
        *saved = metadata;
        self.persist(&next).map_err(|error| adapter(&error))?;
        *current = next;
        Ok(())
    }
}

fn not_found(id: DestinationId) -> ApplicationError {
    ApplicationError::Domain(DomainError::NotFound(format!("destination {}", id.get())))
}

/// The profile identifier and the destinations of the list `bytes` hold,
/// read without opening it as a repository; `None` when this build cannot
/// read it.
pub(crate) fn read_list(bytes: &[u8]) -> Option<(String, Vec<Destination>)> {
    let contents = schema::decode(bytes).ok()?;
    let destinations = contents.destinations.into_iter().map(|(d, _, _)| d);
    Some((contents.profile, destinations.collect()))
}

/// The list `bytes` hold under a new profile identifier, so that no saved
/// secret is paired with it.
pub(crate) fn under_new_profile(bytes: &[u8]) -> io::Result<Vec<u8>> {
    let contents = schema::decode(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "not a destination list"))?;
    schema::encode(&new_profile_id(), &contents.destinations).map_err(io::Error::other)
}

/// An empty list under a new profile.
fn fresh() -> Contents {
    Contents {
        profile: new_profile_id(),
        destinations: Vec::new(),
    }
}

/// A new profile identifier. It only has to be unique, not secret, so it
/// hashes the process id and the time with std's `RandomState`, whose keys
/// are seeded from the operating system's random source.
fn new_profile_id() -> String {
    use std::hash::{BuildHasher, Hasher};

    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    hasher.write_u128(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos()),
    );
    format!("{:016x}", hasher.finish())
}

/// The bytes of the file, or none past [`MAX_BYTES`]: no list of channels is
/// that long, and it is then set aside like any other that cannot be read.
fn read_capped(path: &Path) -> io::Result<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    let file = fs::File::open(path)?;
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_BYTES {
        bytes.clear();
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_domain::platform::PlatformId;
    use openrecord_domain::stream::Protocol;

    use super::*;
    use crate::paths::DESTINATIONS_FILE;
    use crate::test_support::TempDir;

    fn destination(id: u64, channel: &str) -> Destination {
        Destination {
            id: DestinationId::from_raw(id),
            platform: PlatformId::new("twitch"),
            channel: channel.into(),
            protocol: Protocol::Rtmps,
            ingest_url: None,
            enabled: true,
        }
    }

    fn open(path: &Path) -> JsonDestinationRepository {
        let opened = JsonDestinationRepository::open(path).unwrap();
        assert_eq!(opened.set_aside, None);
        opened.repository
    }

    #[test]
    fn a_file_no_list_of_channels_fills_is_set_aside_and_not_read() {
        let dir = TempDir::new("repo-too-large");
        let path = dir.path().join("destinations.json");
        let size = usize::try_from(MAX_BYTES).unwrap() + 1;
        fs::write(&path, vec![b' '; size]).unwrap();
        let opened = JsonDestinationRepository::open(&path).unwrap();
        assert!(opened.set_aside.is_some());
        assert_eq!(opened.repository.list().unwrap(), []);
    }

    fn channels(repository: &JsonDestinationRepository) -> Vec<String> {
        repository
            .list()
            .unwrap()
            .into_iter()
            .map(|d| d.channel)
            .collect()
    }

    fn file_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_missing_file_is_an_empty_list_and_nothing_is_created_before_a_write() {
        let dir = TempDir::new("repo-missing");
        let path = dir.path().join("config").join(DESTINATIONS_FILE);
        let repository = open(&path);
        assert_eq!(repository.list().unwrap(), Vec::<Destination>::new());
        assert!(schema::is_profile_id(repository.profile_id()));
        assert!(repository.path().is_absolute());
        assert!(!dir.path().join("config").exists(), "open creates nothing");

        repository.remove(DestinationId::from_raw(3)).unwrap();
        assert!(!path.exists(), "removing an unknown id writes nothing");

        repository.upsert(destination(1, "a")).unwrap();
        assert!(path.is_file(), "the first write creates the directory");
    }

    #[test]
    fn destinations_round_trip_in_order_with_the_same_profile() {
        let dir = TempDir::new("repo-round-trip");
        let path = dir.path().join(DESTINATIONS_FILE);
        let profile = {
            let repository = open(&path);
            repository.upsert(destination(3, "c")).unwrap();
            repository.upsert(destination(1, "a")).unwrap();
            let mut custom = destination(2, "b");
            custom.platform = PlatformId::custom();
            custom.protocol = Protocol::Srt;
            custom.ingest_url = Some("srt://relay.example.com:9000".into());
            custom.enabled = false;
            repository.upsert(custom).unwrap();
            repository.profile_id().to_owned()
        };
        let reopened = open(&path);
        assert_eq!(reopened.profile_id(), profile);
        assert_eq!(channels(&reopened), ["c", "a", "b"]);
        let custom = &reopened.list().unwrap()[2];
        assert_eq!(custom.protocol, Protocol::Srt);
        assert_eq!(
            custom.ingest_url.as_deref(),
            Some("srt://relay.example.com:9000")
        );
        assert!(!custom.enabled);
        assert_eq!(file_names(dir.path()), [DESTINATIONS_FILE]);
    }

    #[test]
    fn upsert_replaces_in_place_and_remove_deletes() {
        let dir = TempDir::new("repo-upsert");
        let path = dir.path().join(DESTINATIONS_FILE);
        let repository = open(&path);
        repository.upsert(destination(1, "a")).unwrap();
        repository.upsert(destination(2, "b")).unwrap();
        repository.upsert(destination(1, "a2")).unwrap();
        assert_eq!(channels(&repository), ["a2", "b"]);
        repository.remove(DestinationId::from_raw(1)).unwrap();
        repository.remove(DestinationId::from_raw(9)).unwrap();
        assert_eq!(channels(&repository), ["b"]);
        drop(repository);
        assert_eq!(channels(&open(&path)), ["b"]);
    }

    #[test]
    fn the_file_carries_its_format_version_and_profile() {
        let dir = TempDir::new("repo-format");
        let path = dir.path().join(DESTINATIONS_FILE);
        let repository = open(&path);
        repository.upsert(destination(1, "a")).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.ends_with("}\n"));
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["format"], "openrecord.destinations");
        assert_eq!(value["version"], 1);
        assert_eq!(value["profile"], repository.profile_id());
        assert_eq!(value["destinations"][0]["protocol"], "rtmps");
        assert_eq!(
            value["destinations"][0]["ingest_url"],
            serde_json::Value::Null
        );
    }

    #[test]
    fn a_corrupt_file_is_kept_aside_byte_for_byte() {
        let dir = TempDir::new("repo-corrupt");
        let path = dir.path().join(DESTINATIONS_FILE);
        let garbage = b"\x00\xffnot a destination list{{".to_vec();
        fs::write(&path, &garbage).unwrap();

        let opened = JsonDestinationRepository::open(&path).unwrap();
        let aside = opened.set_aside.clone().expect("the file is set aside");
        let name = aside.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("destinations.json.corrupt-"), "{name}");
        assert_eq!(fs::read(&aside).unwrap(), garbage);
        assert!(!path.exists());
        assert_eq!(opened.repository.list().unwrap(), Vec::<Destination>::new());

        opened.repository.upsert(destination(1, "fresh")).unwrap();
        assert_eq!(fs::read(&aside).unwrap(), garbage, "never overwritten");
    }

    #[test]
    fn set_aside_never_clobbers_an_earlier_copy() {
        let dir = TempDir::new("repo-aside");
        let path = dir.path().join(DESTINATIONS_FILE);
        let mut kept = Vec::new();
        for content in [&b"first"[..], b"second", b"third"] {
            fs::write(&path, content).unwrap();
            kept.push(set_aside(&path, 1_700_000_000).unwrap());
        }
        let names: Vec<String> = kept
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            [
                "destinations.json.corrupt-1700000000",
                "destinations.json.corrupt-1700000000-1",
                "destinations.json.corrupt-1700000000-2",
            ]
        );
        assert_eq!(fs::read(&kept[0]).unwrap(), b"first");
        assert_eq!(fs::read(&kept[1]).unwrap(), b"second");
        assert_eq!(fs::read(&kept[2]).unwrap(), b"third");
    }

    #[test]
    fn duplicate_ids_are_corrupt() {
        let dir = TempDir::new("repo-duplicate");
        let path = dir.path().join(DESTINATIONS_FILE);
        let entry = "{\"id\":1,\"platform\":\"twitch\",\"channel\":\"c\",\"protocol\":\"rtmps\",\"ingest_url\":null,\"enabled\":true}";
        fs::write(
            &path,
            format!("{{\"format\":\"openrecord.destinations\",\"version\":1,\"profile\":\"0123456789abcdef\",\"destinations\":[{entry},{entry}]}}"),
        )
        .unwrap();
        let opened = JsonDestinationRepository::open(&path).unwrap();
        assert!(opened.set_aside.is_some());
        assert_ne!(opened.repository.profile_id(), "0123456789abcdef");
    }

    #[test]
    fn a_newer_format_is_refused_and_left_untouched() {
        let dir = TempDir::new("repo-newer");
        let path = dir.path().join(DESTINATIONS_FILE);
        let newer = b"{\"format\":\"openrecord.destinations\",\"version\":5,\"profile\":\"0123456789abcdef\",\"destinations\":[],\"groups\":[]}\n";
        fs::write(&path, newer).unwrap();
        let error = JsonDestinationRepository::open(&path).unwrap_err();
        assert!(
            matches!(
                error,
                DestinationFileError::NewerSchema {
                    found: 5,
                    supported: 4,
                    ..
                }
            ),
            "{error:?}"
        );
        assert_eq!(fs::read(&path).unwrap(), newer);
        assert_eq!(file_names(dir.path()), [DESTINATIONS_FILE]);
        // The failed open released its claim.
        fs::remove_file(&path).unwrap();
        assert!(JsonDestinationRepository::open(&path).is_ok());
    }

    #[test]
    fn a_path_opens_once_per_process() {
        let dir = TempDir::new("repo-claim");
        let path = dir.path().join(DESTINATIONS_FILE);
        let first = open(&path);
        let error = JsonDestinationRepository::open(&path).unwrap_err();
        assert!(matches!(error, DestinationFileError::AlreadyOpen { .. }));
        // Another file opens independently.
        let other = open(&dir.path().join("other.json"));
        drop(first);
        drop(other);
        assert!(JsonDestinationRepository::open(&path).is_ok());
    }

    #[test]
    fn a_failed_write_changes_nothing_in_memory_and_leaves_no_temporary_file() {
        let dir = TempDir::new("repo-write-fails");
        let path = dir.path().join(DESTINATIONS_FILE);
        let repository = open(&path);
        repository.upsert(destination(1, "kept")).unwrap();
        let before = fs::read(&path).unwrap();

        // A directory in place of the file makes the rename over it fail.
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        let error = repository.upsert(destination(2, "lost")).unwrap_err();
        assert!(error.to_string().contains("cannot access"), "{error}");
        // The file's name, never the folder: it names the user's account.
        assert!(error.to_string().contains(DESTINATIONS_FILE), "{error}");
        let folder = dir.path().to_string_lossy().into_owned();
        assert!(!error.to_string().contains(&folder), "{error}");
        assert_eq!(channels(&repository), ["kept"]);
        assert!(repository.remove(DestinationId::from_raw(1)).is_err());
        assert_eq!(channels(&repository), ["kept"]);

        fs::remove_dir(&path).unwrap();
        fs::write(&path, &before).unwrap();
        assert_eq!(file_names(dir.path()), [DESTINATIONS_FILE]);
    }

    #[test]
    fn concurrent_writers_lose_nothing() {
        const THREADS: u64 = 8;
        const PER_THREAD: u64 = 25;
        let dir = TempDir::new("repo-concurrent");
        let path = dir.path().join(DESTINATIONS_FILE);
        let repository = Arc::new(open(&path));
        let handles: Vec<_> = (0..THREADS)
            .map(|thread| {
                let repository = Arc::clone(&repository);
                std::thread::spawn(move || {
                    for i in 0..PER_THREAD {
                        let id = thread * 1000 + i + 1;
                        repository
                            .upsert(destination(id, &format!("t{thread}-{i}")))
                            .unwrap();
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        assert_eq!(repository.list().unwrap().len(), 200);
        drop(repository);

        let reopened = open(&path);
        let mut ids: Vec<u64> = reopened
            .list()
            .unwrap()
            .iter()
            .map(|d| d.id.get())
            .collect();
        ids.sort_unstable();
        let mut expected: Vec<u64> = (0..THREADS)
            .flat_map(|thread| (0..PER_THREAD).map(move |i| thread * 1000 + i + 1))
            .collect();
        expected.sort_unstable();
        assert_eq!(ids, expected);
        assert_eq!(file_names(dir.path()), [DESTINATIONS_FILE]);
    }

    #[test]
    fn the_file_never_holds_a_stream_key_written_through_the_service() {
        use openrecord_application::in_memory::InMemoryCredentialStore;
        use openrecord_application::ports::destinations::{
            CredentialKey, CredentialKind, CredentialStore, Secret,
        };
        use openrecord_application::services::destinations::{
            DestinationDraft, DestinationService, StreamKeyChange,
        };

        const FIRST: &str = "live_first_key_0001";
        const SECOND: &str = "live_second_key_0002";
        const STREAM_ID: &str = "srt_stream_id_0003";

        let dir = TempDir::new("repo-no-secret");
        let path = dir.path().join(DESTINATIONS_FILE);
        let credentials = Arc::new(InMemoryCredentialStore::default());
        let service = DestinationService::new(Arc::new(open(&path)), credentials.clone());

        let twitch = DestinationDraft {
            platform: PlatformId::new("twitch"),
            channel: "nova_plays".into(),
            protocol: Protocol::Rtmps,
            ingest_url: None,
            enabled: true,
        };
        let id = service.add(&twitch, Some(Secret::new(FIRST))).unwrap();
        service
            .update(id, &twitch, StreamKeyChange::Replace(Secret::new(SECOND)))
            .unwrap();
        let relay = DestinationDraft {
            platform: PlatformId::custom(),
            channel: "relay".into(),
            protocol: Protocol::Srt,
            ingest_url: Some("srt://relay.example.com:9000?latency=200".into()),
            enabled: false,
        };
        service.add(&relay, Some(Secret::new(STREAM_ID))).unwrap();
        // Dropping the service closes the file.
        drop(service);

        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("nova_plays"), "{text}");
        assert!(text.contains("srt://relay.example.com:9000?latency=200"));
        for secret in [FIRST, SECOND, STREAM_ID, "_key_000", "stream_id"] {
            assert!(!text.contains(secret), "{secret} reached the file");
        }
        assert_eq!(file_names(dir.path()), [DESTINATIONS_FILE]);

        // The keys stay in the credential store, the list on disk.
        assert_eq!(channels(&open(&path)), ["nova_plays", "relay"]);
        let stored = credentials
            .load(CredentialKey {
                destination: id,
                kind: CredentialKind::StreamKey,
            })
            .unwrap()
            .unwrap();
        assert_eq!(stored.expose(), SECOND);
    }

    #[test]
    fn profile_ids_differ_between_lists() {
        let a = new_profile_id();
        let b = new_profile_id();
        assert!(schema::is_profile_id(&a));
        assert_ne!(a, b);
    }

    #[test]
    fn errors_name_the_file_but_never_its_contents() {
        let dir = TempDir::new("repo-errors");
        let path = dir.path().join(DESTINATIONS_FILE);
        fs::write(
            &path,
            b"{\"format\":\"openrecord.destinations\",\"version\":9,\"live_secret\":1}",
        )
        .unwrap();
        let error = JsonDestinationRepository::open(&path).unwrap_err();
        let message = error.to_string();
        assert!(message.contains(DESTINATIONS_FILE), "{message}");
        assert!(!message.contains("live_secret"), "{message}");
    }

    fn version_on_disk(path: &Path) -> u64 {
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        value["version"].as_u64().unwrap()
    }

    #[test]
    fn a_profile_is_saved_with_its_destination_and_survives_a_reopen() {
        use openrecord_domain::stream::profile::{CanvasChoice, StreamCodec};

        let dir = TempDir::new("repo-profiles");
        let path = dir.path().join(DESTINATIONS_FILE);
        let profile = DestinationProfile {
            canvas: CanvasChoice::Canvas(openrecord_domain::ids::CanvasId::from_raw(2)),
            codec: Some(StreamCodec::H264),
            video_kbps: Some(4500),
            ..DestinationProfile::default()
        };
        let id = DestinationId::from_raw(1);
        {
            let repository = open(&path);
            repository.upsert(destination(1, "a")).unwrap();
            repository.upsert(destination(2, "b")).unwrap();
            assert_eq!(version_on_disk(&path), 1, "no profile yet");
            repository.set_profile(id, Some(profile)).unwrap();
            assert_eq!(version_on_disk(&path), 2);
            // A rename keeps the profile.
            repository.upsert(destination(1, "renamed")).unwrap();
            assert_eq!(repository.profile(id).unwrap(), Some(profile));
        }
        let reopened = open(&path);
        assert_eq!(channels(&reopened), ["renamed", "b"]);
        assert_eq!(reopened.profile(id).unwrap(), Some(profile));
        assert_eq!(reopened.profile(DestinationId::from_raw(2)).unwrap(), None);

        // Removing the destination forgets its profile: the file goes back
        // to version 1, and an identifier used again starts automatic.
        reopened.remove(id).unwrap();
        assert_eq!(version_on_disk(&path), 1);
        reopened.upsert(destination(1, "again")).unwrap();
        assert_eq!(reopened.profile(id).unwrap(), None);
        drop(reopened);
        assert_eq!(open(&path).profile(id).unwrap(), None);
    }

    #[test]
    fn a_profile_needs_its_destination_and_none_forgets_it() {
        let dir = TempDir::new("repo-profile-none");
        let path = dir.path().join(DESTINATIONS_FILE);
        let repository = open(&path);
        let id = DestinationId::from_raw(7);
        assert!(repository
            .set_profile(id, Some(DestinationProfile::default()))
            .is_err());
        assert!(!path.exists(), "nothing written");
        repository.upsert(destination(7, "g")).unwrap();
        repository
            .set_profile(id, Some(DestinationProfile::default()))
            .unwrap();
        assert_eq!(version_on_disk(&path), 2);
        repository.set_profile(id, None).unwrap();
        assert_eq!(repository.profile(id).unwrap(), None);
        assert_eq!(version_on_disk(&path), 1);
    }

    #[test]
    fn metadata_is_saved_with_its_destination_and_survives_a_reopen() {
        let dir = TempDir::new("repo-metadata");
        let path = dir.path().join(DESTINATIONS_FILE);
        let metadata = StreamMetadata::new("Speedrun night", "509658").unwrap();
        let id = DestinationId::from_raw(1);
        {
            let repository = open(&path);
            assert!(repository.set_metadata(id, Some(metadata.clone())).is_err());
            assert!(!path.exists(), "nothing written for an unknown destination");
            repository.upsert(destination(1, "a")).unwrap();
            repository.upsert(destination(2, "b")).unwrap();
            repository
                .set_profile(id, Some(DestinationProfile::default()))
                .unwrap();
            assert_eq!(version_on_disk(&path), 2);
            repository.set_metadata(id, Some(metadata.clone())).unwrap();
            assert_eq!(version_on_disk(&path), 3);
            // A rename keeps the metadata and the profile.
            repository.upsert(destination(1, "renamed")).unwrap();
            assert_eq!(repository.metadata(id).unwrap(), Some(metadata.clone()));
        }
        let reopened = open(&path);
        assert_eq!(reopened.metadata(id).unwrap(), Some(metadata));
        assert_eq!(
            reopened.profile(id).unwrap(),
            Some(DestinationProfile::default())
        );
        assert_eq!(reopened.metadata(DestinationId::from_raw(2)).unwrap(), None);
        // Forgetting it goes back to the version the profiles need.
        reopened.set_metadata(id, None).unwrap();
        assert_eq!(version_on_disk(&path), 2);
        reopened
            .set_metadata(id, Some(StreamMetadata::new("Again", "").unwrap()))
            .unwrap();
        // Removing the destination forgets its metadata.
        reopened.remove(id).unwrap();
        assert_eq!(version_on_disk(&path), 1);
        reopened.upsert(destination(1, "again")).unwrap();
        assert_eq!(reopened.metadata(id).unwrap(), None);
        drop(reopened);
        assert_eq!(open(&path).metadata(id).unwrap(), None);
    }

    #[test]
    fn a_version_2_file_still_opens_with_its_profiles() {
        let dir = TempDir::new("repo-version-2");
        let path = dir.path().join(DESTINATIONS_FILE);
        fs::write(
            &path,
            "{\"format\":\"openrecord.destinations\",\"version\":2,\"profile\":\"0123456789abcdef\",\"destinations\":[{\"id\":3,\"platform\":\"twitch\",\"channel\":\"c\",\"protocol\":\"rtmps\",\"ingest_url\":null,\"enabled\":true,\"stream\":{\"canvas\":null,\"codec\":null,\"video_kbps\":null,\"frame_rate\":null,\"audio_kbps\":160,\"audio_channels\":2}}]}\n",
        )
        .unwrap();
        let repository = open(&path);
        let id = DestinationId::from_raw(3);
        assert_eq!(repository.profile_id(), "0123456789abcdef");
        assert_eq!(
            repository.profile(id).unwrap(),
            Some(DestinationProfile::default())
        );
        assert_eq!(repository.metadata(id).unwrap(), None);
    }
}
