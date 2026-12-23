//! The buffer sizes chosen in Settings > Audio, kept between runs
//! (TASK.md 6.10b, ADR-0285), in a JSON file, normally
//! [`AUDIO_BUFFERS_FILE`] in [`crate::paths::config_dir`].
//!
//! - **Writes** are atomic (temporary file, sync, rename) under one lock.
//! - **Creating the store** reads and creates nothing; [`load`] reads the
//!   file. A missing file keeps no size.
//! - **A corrupt file or a format version this build does not read** is
//!   refused with the reason and left as it was until the next save,
//!   which first keeps a copy of it beside the file (`crate::original`).
//!
//! The file holds routing input identifiers and frame counts only, and
//! errors never carry its path.
//!
//! Format, version 1:
//!
//! ```json
//! {
//!   "format": "openrecord.audio-buffers",
//!   "version": 1,
//!   "inputs": [
//!     { "input": 3, "frames": 144, "sample_rate": 48000 }
//!   ]
//! }
//! ```
//!
//! [`load`]: BufferSizeStore::load

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::audio::BufferSize;
use openrecord_application::ports::audio_device_settings::buffer_sizes::{
    BufferSizeStore, ChosenBufferSizes,
};
use openrecord_application::ports::audio_engine::SourceKey;
use serde::{Deserialize, Serialize};

use crate::atomic::{create_private_dir_all, parent_dir, write_atomic};
use crate::original::Original;

/// The buffer sizes file's name in the per-user config directory.
pub const AUDIO_BUFFERS_FILE: &str = "audio-buffers.json";

/// Value of the `format` field.
const FORMAT: &str = "openrecord.audio-buffers";
/// The version this build writes, and the only one it reads.
const VERSION: u64 = 1;
/// The largest file read; one entry per input is a few dozen bytes.
const MAX_BYTES: u64 = 256 * 1024;
/// The fastest device rate kept, in frames per second; the longest
/// buffer kept is one second at it. A device checks a size against its
/// own range before it is kept.
const MAX_RATE: u32 = 384_000;

/// The chosen buffer sizes, kept in a JSON file.
#[derive(Debug)]
pub struct JsonBufferSizeStore {
    path: PathBuf,
    writes: Mutex<()>,
}

impl JsonBufferSizeStore {
    /// A store over the file at `path`. Reads and creates nothing.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            writes: Mutex::new(()),
        }
    }

    /// What the file holds just before a save replaces it.
    fn on_disk(&self) -> Original {
        match read_capped(&self.path) {
            Ok(bytes) if decode(&bytes).is_ok() => Original::read(&bytes),
            Ok(bytes) => Original::unread(other_version(&bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Original::none(),
            Err(_) => Original::unread(None),
        }
    }
}

impl BufferSizeStore for JsonBufferSizeStore {
    fn load(&self) -> Result<ChosenBufferSizes, ApplicationError> {
        match read_capped(&self.path) {
            Ok(bytes) => decode(&bytes).map_err(ApplicationError::Adapter),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(ChosenBufferSizes::new()),
            Err(_) => Err(ApplicationError::Adapter(
                "the audio buffer sizes file could not be read".into(),
            )),
        }
    }

    fn save(&self, sizes: &ChosenBufferSizes) -> Result<(), ApplicationError> {
        let _writing = self.writes.lock().unwrap_or_else(PoisonError::into_inner);
        let failed = |error: io::Error| {
            ApplicationError::Adapter(format!("cannot write the audio buffer sizes file: {error}"))
        };
        let bytes = encode(sizes).map_err(|error| failed(io::Error::other(error)))?;
        create_private_dir_all(parent_dir(&self.path)).map_err(failed)?;
        self.on_disk()
            .keep_before(&self.path, &bytes)
            .map_err(failed)?;
        write_atomic(&self.path, &bytes).map_err(failed)
    }
}

/// The file's bytes, refused past [`MAX_BYTES`].
fn read_capped(path: &Path) -> io::Result<Vec<u8>> {
    use std::io::Read;
    let file = fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "too large"));
    }
    Ok(bytes)
}

/// The fields read first, to decide whether to read the rest.
#[derive(Deserialize)]
struct Envelope {
    format: String,
    version: u64,
}

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u64,
    inputs: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    input: u64,
    frames: u32,
    sample_rate: u32,
}

const CORRUPT: &str = "the audio buffer sizes file is not valid";

fn decode(bytes: &[u8]) -> Result<ChosenBufferSizes, String> {
    let envelope: Envelope = serde_json::from_slice(bytes).map_err(|_| CORRUPT.to_owned())?;
    if envelope.format != FORMAT {
        return Err(CORRUPT.to_owned());
    }
    if envelope.version != VERSION {
        return Err(format!(
            "the audio buffer sizes file is in format version {}; this build reads version {VERSION}",
            envelope.version
        ));
    }
    let file: File = serde_json::from_slice(bytes).map_err(|_| CORRUPT.to_owned())?;
    let mut seen = BTreeSet::new();
    let mut sizes = ChosenBufferSizes::new();
    for entry in file.inputs {
        let valid = entry.input != 0
            && (1..=MAX_RATE).contains(&entry.sample_rate)
            && (1..=entry.sample_rate).contains(&entry.frames)
            && seen.insert(entry.input);
        if !valid {
            return Err(CORRUPT.to_owned());
        }
        sizes.insert(
            SourceKey(entry.input),
            BufferSize {
                frames: entry.frames,
                sample_rate: entry.sample_rate,
            },
        );
    }
    Ok(sizes)
}

/// The version of a buffer sizes file this build does not read.
fn other_version(bytes: &[u8]) -> Option<u64> {
    let envelope: Envelope = serde_json::from_slice(bytes).ok()?;
    (envelope.format == FORMAT && envelope.version != VERSION).then_some(envelope.version)
}

/// Serialise the sizes: pretty-printed, inputs in order, with a final
/// newline.
fn encode(sizes: &ChosenBufferSizes) -> serde_json::Result<Vec<u8>> {
    let file = File {
        format: FORMAT.to_owned(),
        version: VERSION,
        inputs: sizes
            .iter()
            .map(|(key, size)| Entry {
                input: key.0,
                frames: size.frames,
                sample_rate: size.sample_rate,
            })
            .collect(),
    };
    let mut bytes = serde_json::to_vec_pretty(&file)?;
    bytes.push(b'\n');
    Ok(bytes)
}

#[cfg(test)]
mod tests;
