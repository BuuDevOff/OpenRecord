//! The audio routing in a JSON file (ADR-0021, TASK.md 6.1o and 6.1x).
//!
//! [`JsonAudioRoutingRepository`] implements the application's
//! [`AudioRoutingRepository`] port over one file, normally
//! [`AUDIO_ROUTING_FILE`] in [`crate::paths::config_dir`]: the routing
//! document and the user's presets. [`JsonAudioPresetCodec`] implements
//! [`AudioPresetCodec`]: one preset per file, for export and import.
//! [`JsonEffectPresetFiles`] implements [`EffectPresetFiles`]: one effect
//! preset per file (`openrecord.effect-preset`), for export and import.
//!
//! The rules are those of the destination list (ADR-0014):
//!
//! - **Writes** are atomic (temporary file, sync, rename) and happen
//!   under one lock. The state in memory changes only after the file did.
//!   A state that would not read back the same (an invalid routing, a
//!   number that is not finite) is refused, never written.
//! - **Opening** creates nothing: a missing file is the starting state
//!   (ADR-0471: one track, Desktop Audio into the Master bus, the Master
//!   bus into that track), and the file and its directory are created by
//!   the first write. A file that exists is never changed to it: a
//!   routing stored with several tracks keeps every one of them.
//! - **A corrupt file**, including one whose routing does not validate,
//!   is moved aside to `audio-routing.json.corrupt-<unix seconds>` (with
//!   `-1`, `-2`... if that name is taken) and the starting state is used;
//!   the caller is told where the file went. If it cannot be moved,
//!   opening fails, so it is never overwritten.
//! - **A newer format** makes opening fail and leaves the file untouched:
//!   this build neither reads nor writes it.
//! - **An older format** is read; the first save over it keeps the file as
//!   `audio-routing.json.last-v<version>` (`crate::original`).
//! - **One instance per file** in a process.
//!
//! The file holds no secret: device identifiers, names and gains only.
//! Every write syncs the disk, so call the port from a background
//! executor, never from the UI thread.

mod schema;

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::audio_routing::{
    AudioPresetCodec, AudioRoutingRepository, EffectPresetFiles,
};
use openrecord_domain::audio_routing::{AudioRoutingState, EffectPreset, RoutingPreset};
use thiserror::Error;

use crate::atomic::{create_private_dir_all, parent_dir, write_atomic};
use crate::claim::{set_aside, unix_seconds, PathClaim};
use crate::original::Original;
use schema::DecodeError;

/// Name of the routing file in the configuration directory.
pub const AUDIO_ROUTING_FILE: &str = "audio-routing.json";

/// Extension suggested for exported presets.
pub const PRESET_EXTENSION: &str = "orpreset.json";

/// Why a routing file could not be opened or written. The message names
/// the file, not its folder; `path` holds the whole path.
#[derive(Debug, Error)]
pub enum AudioRoutingFileError {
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
        "{} was written by a newer Open Record (format version {found}; this build reads versions up to {supported})",
        crate::paths::shown_name(path)
    )]
    NewerSchema {
        /// The file.
        path: PathBuf,
        /// Format version found in the file.
        found: u64,
        /// Newest format version this build reads.
        supported: u64,
    },
    /// The file is not a valid routing file and could not be moved aside.
    #[error(
        "{} is not a valid audio routing file and could not be moved aside: {source}",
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
    /// The state cannot be stored in this format version.
    #[error("the audio routing {0}")]
    Unrepresentable(String),
}

/// Result of [`JsonAudioRoutingRepository::open`].
#[derive(Debug)]
pub struct OpenedAudioRouting {
    /// The repository.
    pub repository: JsonAudioRoutingRepository,
    /// Where a corrupt file was moved, if the file was corrupt. The
    /// starting state is then used.
    pub set_aside: Option<PathBuf>,
}

/// The audio routing state, kept in a JSON file.
pub struct JsonAudioRoutingRepository {
    path: PathBuf,
    original: Original,
    state: Mutex<AudioRoutingState>,
    _claim: PathClaim,
}

impl fmt::Debug for JsonAudioRoutingRepository {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JsonAudioRoutingRepository")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl JsonAudioRoutingRepository {
    /// Open the routing file at `path`. See the module documentation for
    /// what happens to a missing, corrupt or newer file.
    pub fn open(path: impl AsRef<Path>) -> Result<OpenedAudioRouting, AudioRoutingFileError> {
        let path = path.as_ref();
        let path = std::path::absolute(path).map_err(|source| AudioRoutingFileError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let claim = PathClaim::acquire(&path)
            .map_err(|_| AudioRoutingFileError::AlreadyOpen { path: path.clone() })?;
        let mut original = Original::none();
        let (state, set_aside_to) = match fs::read(&path) {
            Ok(bytes) => match schema::decode(&bytes) {
                Ok(state) => {
                    original = Original::read(&bytes);
                    (state, None)
                }
                Err(DecodeError::Newer(found)) => {
                    return Err(AudioRoutingFileError::NewerSchema {
                        path,
                        found,
                        supported: schema::VERSION,
                    })
                }
                Err(DecodeError::Corrupt) => match set_aside(&path, unix_seconds()) {
                    Ok(aside) => (AudioRoutingState::first_run(), Some(aside)),
                    Err(source) => return Err(AudioRoutingFileError::Corrupt { path, source }),
                },
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                (AudioRoutingState::first_run(), None)
            }
            Err(source) => return Err(AudioRoutingFileError::Io { path, source }),
        };
        Ok(OpenedAudioRouting {
            repository: Self {
                path,
                original,
                state: Mutex::new(state),
                _claim: claim,
            },
            set_aside: set_aside_to,
        })
    }

    /// The file, as an absolute path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn lock(&self) -> MutexGuard<'_, AudioRoutingState> {
        // Memory changes only after a successful write, so a panic while
        // the lock was held left the state consistent with the file.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn persist(&self, state: &AudioRoutingState) -> Result<(), AudioRoutingFileError> {
        let bytes = schema::encode(state)
            .map_err(|error| AudioRoutingFileError::Unrepresentable(error.to_string()))?;
        let io_error = |source| AudioRoutingFileError::Io {
            path: self.path.clone(),
            source,
        };
        create_private_dir_all(parent_dir(&self.path)).map_err(io_error)?;
        self.original
            .keep_before(&self.path, &bytes)
            .map_err(io_error)?;
        write_atomic(&self.path, &bytes).map_err(io_error)
    }
}

impl AudioRoutingRepository for JsonAudioRoutingRepository {
    fn load(&self) -> Result<AudioRoutingState, ApplicationError> {
        Ok(self.lock().clone())
    }

    fn save(&self, state: &AudioRoutingState) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        if *current == *state && self.path.exists() {
            return Ok(());
        }
        self.persist(state)
            .map_err(|error| ApplicationError::Adapter(error.to_string()))?;
        *current = state.clone();
        Ok(())
    }
}

/// Exported presets as JSON files (`openrecord.audio-routing-preset`,
/// version 2; version 1 is still read).
#[derive(Debug, Clone, Copy, Default)]
pub struct JsonAudioPresetCodec;

impl AudioPresetCodec for JsonAudioPresetCodec {
    fn encode(&self, preset: &RoutingPreset) -> Result<Vec<u8>, ApplicationError> {
        schema::encode_preset(preset)
            .map_err(|error| ApplicationError::Adapter(format!("the preset {error}")))
    }

    fn decode(&self, bytes: &[u8]) -> Result<RoutingPreset, ApplicationError> {
        schema::decode_preset(bytes).map_err(|error| {
            ApplicationError::Adapter(match error {
                DecodeError::Corrupt => "not an Open Record audio routing preset".to_owned(),
                DecodeError::Newer(found) => format!(
                    "the preset was exported by a newer Open Record (format version {found}; \
                     this build reads versions up to {})",
                    schema::VERSION
                ),
            })
        })
    }
}

/// The largest effect preset file read: 16 effects take a few KiB.
const MAX_EFFECT_PRESET_BYTES: u64 = 1024 * 1024;

/// Effect preset files as JSON (`openrecord.effect-preset`, version 4).
/// Every file read is untrusted: at most 1 MiB, the format and version
/// checked, the chain checked as a stored preset's; the file is never
/// changed. Writing replaces the target atomically.
#[derive(Debug, Clone, Copy, Default)]
pub struct JsonEffectPresetFiles;

impl EffectPresetFiles for JsonEffectPresetFiles {
    fn read(&self, path: &Path) -> Result<EffectPreset, ApplicationError> {
        use std::io::Read as _;
        let adapter = |what: String| ApplicationError::Adapter(what);
        let mut bytes = Vec::new();
        fs::File::open(path)
            .and_then(|file| {
                file.take(MAX_EFFECT_PRESET_BYTES + 1)
                    .read_to_end(&mut bytes)
            })
            .map_err(|error| adapter(format!("the file could not be read ({})", error.kind())))?;
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_EFFECT_PRESET_BYTES {
            return Err(adapter(
                "the file is too large to be an effect preset".into(),
            ));
        }
        schema::decode_effect_preset(&bytes).map_err(|error| {
            adapter(match error {
                DecodeError::Corrupt => "the file is not an Open Record effect preset".to_owned(),
                DecodeError::Newer(found) => format!(
                    "the preset was exported by a newer Open Record (format version {found}; \
                     this build reads versions up to {})",
                    schema::VERSION
                ),
            })
        })
    }

    fn write(&self, path: &Path, preset: &EffectPreset) -> Result<(), ApplicationError> {
        let bytes = schema::encode_effect_preset(preset)
            .map_err(|error| ApplicationError::Adapter(format!("the preset {error}")))?;
        write_atomic(path, &bytes).map_err(|error| {
            ApplicationError::Adapter(format!("the file could not be written ({})", error.kind()))
        })
    }

    /// The user's documents folder, or the home folder when the system
    /// reports none.
    fn suggested_directory(&self) -> Option<PathBuf> {
        dirs::document_dir().or_else(dirs::home_dir)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_application::services::audio_routing::{AudioRoutingService, EditOutcome};
    use openrecord_domain::audio_routing::{
        default_document, DeviceRef, InputKind, PresetId, RoutingCommand, Strip,
    };

    use super::schema::VERSION;
    use super::*;
    use crate::test_support::TempDir;

    fn open(path: &Path) -> JsonAudioRoutingRepository {
        let opened = JsonAudioRoutingRepository::open(path).unwrap();
        assert_eq!(opened.set_aside, None);
        opened.repository
    }

    /// How a file names the version this build writes.
    fn written_version() -> String {
        format!("\"version\": {VERSION}")
    }

    fn file_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn edited() -> AudioRoutingState {
        let mut state = AudioRoutingState::default();
        let add = state.document.add_input_command(
            "Old headset",
            InputKind::Capture(DeviceRef {
                endpoint_id: "{0.0.1.00000000}.{not-on-this-machine}".into(),
                name_hint: Some("Headset".into()),
                stable_id: None,
            }),
        );
        add.apply(&mut state.document).unwrap();
        state.presets.push(RoutingPreset::capture(
            PresetId::from_raw(1),
            "Default",
            &default_document(),
        ));
        state
    }

    #[test]
    fn a_missing_file_is_the_one_track_state_and_nothing_is_created() {
        let dir = TempDir::new("routing-missing");
        let path = dir.path().join("config").join(AUDIO_ROUTING_FILE);
        let repository = open(&path);
        let state = repository.load().unwrap();
        assert_eq!(state, AudioRoutingState::first_run());
        assert_eq!(state.document.tracks.len(), 1);
        assert_eq!(state.document.routes.recording.len(), 1);
        assert!(repository.path().is_absolute());
        assert!(!dir.path().join("config").exists(), "open creates nothing");
        repository.save(&edited()).unwrap();
        assert!(path.is_file(), "the first write creates the directory");
    }

    #[test]
    fn the_state_round_trips_with_an_absent_device_kept() {
        let dir = TempDir::new("routing-round-trip");
        let path = dir.path().join(AUDIO_ROUTING_FILE);
        open(&path).save(&edited()).unwrap();
        let reopened = open(&path);
        let state = reopened.load().unwrap();
        assert_eq!(state, edited());
        assert!(matches!(
            &state.document.inputs[1].kind,
            InputKind::Capture(device) if device.endpoint_id.contains("not-on-this-machine")
        ));
        assert_eq!(file_names(dir.path()), [AUDIO_ROUTING_FILE]);
    }

    #[test]
    fn a_failed_write_keeps_the_file_and_the_memory() {
        let dir = TempDir::new("routing-unrepresentable");
        let path = dir.path().join(AUDIO_ROUTING_FILE);
        let repository = open(&path);
        repository.save(&edited()).unwrap();
        let before = fs::read(&path).unwrap();
        let mut broken = edited();
        broken.document.inputs[0].strip = Strip {
            gain: f32::NAN,
            ..Strip::default()
        };
        assert!(repository.save(&broken).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(repository.load().unwrap(), edited());
    }

    #[test]
    fn a_corrupt_file_is_set_aside_and_the_default_used() {
        let dir = TempDir::new("routing-corrupt");
        let path = dir.path().join(AUDIO_ROUTING_FILE);
        let corrupt = b"{\"format\":\"openrecord.audio-routing\",\"version\":1}";
        fs::write(&path, corrupt).unwrap();
        let opened = JsonAudioRoutingRepository::open(&path).unwrap();
        let aside = opened.set_aside.clone().unwrap();
        assert!(aside
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("audio-routing.json.corrupt-"));
        assert_eq!(
            opened.repository.load().unwrap(),
            AudioRoutingState::first_run()
        );
        assert!(!path.exists(), "nothing is written until a change");
        assert_eq!(fs::read(aside).unwrap(), corrupt, "kept as it was");
    }

    #[test]
    fn a_newer_file_is_neither_read_nor_written() {
        let dir = TempDir::new("routing-newer");
        let path = dir.path().join(AUDIO_ROUTING_FILE);
        let next = VERSION + 1;
        let newer = format!(
            "{{\"format\":\"openrecord.audio-routing\",\"version\":{next},\"document\":{{}}}}"
        );
        let newer = newer.as_bytes();
        fs::write(&path, newer).unwrap();
        let error = JsonAudioRoutingRepository::open(&path).unwrap_err();
        assert!(matches!(
            error,
            AudioRoutingFileError::NewerSchema {
                found,
                supported: VERSION,
                ..
            } if found == next
        ));
        assert!(error.to_string().contains("newer Open Record"));
        // The file's name, never the folder: it names the user's account.
        assert!(error.to_string().contains(AUDIO_ROUTING_FILE), "{error}");
        let folder = dir.path().to_string_lossy().into_owned();
        assert!(!error.to_string().contains(&folder), "{error}");
        assert_eq!(fs::read(&path).unwrap(), newer);
        assert_eq!(file_names(dir.path()), [AUDIO_ROUTING_FILE]);
    }

    #[test]
    fn effect_edits_through_the_service_reach_the_file() {
        use openrecord_domain::audio_routing::{
            Effect, EffectKind, EffectSlot, NodeRef, ReverbSettings,
        };

        let dir = TempDir::new("routing-effects");
        let path = dir.path().join(AUDIO_ROUTING_FILE);
        let service =
            AudioRoutingService::open(Arc::new(open(&path)), Arc::new(JsonAudioPresetCodec))
                .unwrap();
        let master = NodeRef::Bus(service.document().master().unwrap().id);
        let reverb = Effect::Reverb(ReverbSettings {
            room_size: 0.8,
            damping: 0.2,
            mix: 0.4,
        });
        service
            .add_effect(master, None, EffectSlot::new(reverb))
            .unwrap();
        service
            .add_effect(
                master,
                Some(0),
                EffectSlot::new(Effect::default_of(EffectKind::Denoise)),
            )
            .unwrap();
        service.set_effect_bypass(master, 1, true).unwrap();
        // Refused: nothing reaches the file.
        assert!(service.set_effect_mix(master, 0, 7.0).is_err());
        let expected = service.document();
        drop(service);

        let bytes = fs::read_to_string(&path).unwrap();
        assert!(bytes.contains(&written_version()), "{bytes}");
        assert!(bytes.contains("\"type\": \"reverb\""));
        let state = open(&path).load().unwrap();
        assert_eq!(state.document, expected);
        let chain = state.document.effect_chain(master).unwrap();
        assert_eq!(chain.slots.len(), 2);
        assert!(chain.slots[1].bypass);
        assert_eq!(chain.slots[1].effect, reverb);
    }

    #[test]
    fn a_path_opens_once_per_process() {
        let dir = TempDir::new("routing-claim");
        let path = dir.path().join(AUDIO_ROUTING_FILE);
        let first = open(&path);
        assert!(matches!(
            JsonAudioRoutingRepository::open(&path),
            Err(AudioRoutingFileError::AlreadyOpen { .. })
        ));
        drop(first);
        open(&path);
    }

    #[test]
    fn presets_export_and_import_through_the_service_with_a_new_id() {
        let dir = TempDir::new("routing-presets");
        let path = dir.path().join(AUDIO_ROUTING_FILE);
        let service =
            AudioRoutingService::open(Arc::new(open(&path)), Arc::new(JsonAudioPresetCodec))
                .unwrap();
        let mixer = service.document().tracks[0].id;
        let outcome = service
            .edit(&RoutingCommand::SetStrip {
                node: openrecord_domain::audio_routing::NodeRef::Track(mixer),
                strip: Strip {
                    gain: 0.5,
                    ..Strip::default()
                },
            })
            .unwrap();
        assert_eq!(outcome, EditOutcome::Applied);
        let saved = service.save_preset("Half track 1").unwrap();
        let bytes = service.export_preset(saved).unwrap();
        assert!(String::from_utf8_lossy(&bytes).contains("openrecord.audio-routing-preset"));

        // Importing the same file again: the identifier is taken, so the
        // copy gets a new one and keeps its name.
        let imported = service.import_preset(&bytes).unwrap();
        assert_ne!(imported, saved);
        let presets = service.presets();
        assert_eq!(presets.len(), 2);
        assert_eq!(presets[1].name, "Half track 1");
        assert_eq!(presets[1].document, presets[0].document);

        // Everything reached the file.
        drop(service);
        let state = open(&path).load().unwrap();
        assert_eq!(state.presets.len(), 2);
        assert!((state.document.tracks[0].strip.gain - 0.5).abs() < f32::EPSILON);

        // Bytes that are not a preset are refused with a plain message.
        let codec = JsonAudioPresetCodec;
        let error = codec.decode(b"{}").unwrap_err();
        assert!(error.to_string().contains("not an Open Record"), "{error}");
    }

    #[test]
    fn an_effect_preset_file_round_trips_and_bad_files_are_refused_untouched() {
        use openrecord_domain::audio_routing::{factory_effect_presets, EffectPresetId};
        let dir = TempDir::new("effect-preset-files");
        let files = JsonEffectPresetFiles;
        let preset = EffectPreset {
            id: EffectPresetId::from_raw(4),
            name: "Voice".into(),
            chain: factory_effect_presets().remove(1).chain,
        };
        let path = dir.path().join("Voice.json");
        files.write(&path, &preset).unwrap();
        assert_eq!(files.read(&path).unwrap(), preset);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"openrecord.effect-preset\""), "{text}");
        // Replacing an export leaves one file.
        files.write(&path, &preset).unwrap();
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);

        let refused = |name: &str, bytes: &[u8], says: &str| {
            let path = dir.path().join(name);
            fs::write(&path, bytes).unwrap();
            let error = files.read(&path).unwrap_err().to_string();
            assert!(error.contains(says), "{name}: {error}");
            assert_eq!(fs::read(&path).unwrap(), bytes, "{name} untouched");
        };
        refused(
            "garbage.json",
            b"\x00\xffnot json",
            "not an Open Record effect preset",
        );
        let routing = JsonAudioPresetCodec
            .encode(&RoutingPreset {
                id: openrecord_domain::audio_routing::PresetId::from_raw(1),
                name: "Show".into(),
                document: default_document(),
            })
            .unwrap();
        refused("routing.json", &routing, "not an Open Record effect preset");
        let next = format!("\"version\": {}", VERSION + 1);
        let newer = text.replace(&written_version(), &next);
        assert_ne!(newer, text);
        refused("newer.json", newer.as_bytes(), "newer Open Record");
        let empty = text.replace(&text[text.find("\"chain\"").unwrap()..], "\"chain\": []}}");
        refused(
            "empty.json",
            empty.as_bytes(),
            "not an Open Record effect preset",
        );
        let mut large = text.clone().into_bytes();
        large.resize(usize::try_from(MAX_EFFECT_PRESET_BYTES).unwrap() + 1, b' ');
        refused("large.json", &large, "too large");
    }
}
