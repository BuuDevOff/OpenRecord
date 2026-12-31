//! The archive file and the pending request, as JSON.
//!
//! An archive is
//! `{"format": "openrecord.settings-export", "version": 3, "files": {...},
//! "not_included": [...]}`: each settings file's text under its name,
//! byte for byte as it was saved, so that nothing (key order, a float's
//! last digit) changes on the way through. `not_included` lists the
//! secrets left in the credential store; it is for a person reading the
//! file and is ignored when reading. Version 2 added the files kept with
//! another kind's (`browser-sources.json`, `studio.json`,
//! `audio-buffers.json`, `upload.json`); an
//! archive without any is still written as version 1, which older builds
//! read.
//!
//! The pending request, `pending-settings.json` in the settings folder, is
//! `{"format": "openrecord.pending-settings", "version": 3, "action":
//! "import", "files": {...}}` or `{..., "action": "reset", "reset":
//! ["preferences", ...]}`, with the versions of the archive.

use std::collections::BTreeMap;

use openrecord_application::ports::settings_archive::{
    SettingsArchiveError, SettingsFile, MAX_ARCHIVE_MIB,
};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::automation::AUTOMATION_FILE;
use crate::source_recordings::SOURCE_RECORDINGS_FILE;

use super::entries::{is_companion, kind_of, Entry, MAX_COLLECTIONS};

/// The archive's `format`.
pub(super) const FORMAT: &str = "openrecord.settings-export";
/// The newest archive version this build writes and reads; it reads every
/// one since 1.
pub(super) const VERSION: u64 = 4;
/// Largest archive read or written, in bytes.
pub(super) const MAX_ARCHIVE_BYTES: u64 = MAX_ARCHIVE_MIB * 1024 * 1024;

/// The pending request's `format`.
pub(super) const PENDING_FORMAT: &str = "openrecord.pending-settings";
/// The newest pending request version this build writes and reads; it
/// reads every one since 1.
pub(super) const PENDING_VERSION: u64 = 4;
/// Largest pending request read, in bytes: an archive's files, escaped
/// once more at worst.
pub(super) const MAX_PENDING_BYTES: u64 = 2 * MAX_ARCHIVE_BYTES;

/// What `not_included` says, one secret kind per line.
const NOT_INCLUDED: [&str; 3] = ["stream-keys", "oauth-refresh-tokens", "srt-passphrases"];

#[derive(Serialize)]
struct ArchiveOut<'a> {
    format: &'static str,
    version: u64,
    files: BTreeMap<&'a str, &'a str>,
    not_included: [&'static str; 3],
}

/// The version of an archive or a request holding the files `names`: the
/// oldest one that knows them all.
pub(super) fn version_of<'a>(names: impl IntoIterator<Item = &'a str>) -> u64 {
    names
        .into_iter()
        .map(|name| match name {
            SOURCE_RECORDINGS_FILE => 4,
            AUTOMATION_FILE => 3,
            name if is_companion(name) => 2,
            _ => 1,
        })
        .max()
        .unwrap_or(1)
}

/// The archive holding `entries`.
pub(super) fn encode_archive<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> Vec<u8> {
    let files: BTreeMap<&str, &str> = entries
        .into_iter()
        .map(|entry| (entry.name.as_str(), entry.text.as_str()))
        .collect();
    let archive = ArchiveOut {
        format: FORMAT,
        version: version_of(files.keys().copied()),
        files,
        not_included: NOT_INCLUDED,
    };
    // Strings and fixed keys only: serialising cannot fail.
    let mut bytes = serde_json::to_vec_pretty(&archive).unwrap_or_default();
    bytes.push(b'\n');
    bytes
}

/// The files of an archive, checked for its envelope only.
pub(super) fn decode_archive(bytes: &[u8]) -> Result<Vec<Entry>, SettingsArchiveError> {
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_ARCHIVE_BYTES {
        return Err(SettingsArchiveError::TooLarge);
    }
    let object = parse_object(bytes).ok_or(SettingsArchiveError::NotArchive)?;
    if object.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(SettingsArchiveError::NotArchive);
    }
    match object.get("version").and_then(Value::as_u64) {
        Some(1..=VERSION) => {}
        Some(found) if found > VERSION => {
            return Err(SettingsArchiveError::NewerArchive {
                found,
                supported: VERSION,
            })
        }
        _ => return Err(SettingsArchiveError::Damaged),
    }
    let entries = decode_files(object.get("files")).ok_or(SettingsArchiveError::Damaged)?;
    if entries.is_empty() {
        return Err(SettingsArchiveError::Empty);
    }
    Ok(entries)
}

/// The JSON object `bytes` hold, if they hold one.
fn parse_object(bytes: &[u8]) -> Option<Map<String, Value>> {
    match serde_json::from_slice(bytes).ok()? {
        Value::Object(object) => Some(object),
        _ => None,
    }
}

/// The entries of a `files` object: every name one an archive may hold,
/// every value a string, at most [`MAX_COLLECTIONS`] scene collections, and
/// no companion without the files it is kept with.
fn decode_files(files: Option<&Value>) -> Option<Vec<Entry>> {
    let files = files?.as_object()?;
    let mut entries = Vec::with_capacity(files.len());
    let mut collections = 0;
    let (mut kinds, mut companions) = (Vec::new(), Vec::new());
    for (name, text) in files {
        let kind = kind_of(name)?;
        if is_companion(name) {
            companions.push(kind);
        } else {
            kinds.push(kind);
            collections += usize::from(kind == SettingsFile::SceneCollections);
        }
        entries.push(Entry {
            name: name.clone(),
            text: text.as_str()?.to_owned(),
        });
    }
    let kept = companions.iter().all(|kind| kinds.contains(kind));
    (kept && collections <= MAX_COLLECTIONS + 1).then_some(entries)
}

/// A change waiting for the next start.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Pending {
    /// Write these files, each kind replacing the files of its kind.
    Import(Vec<Entry>),
    /// Reset these kinds to their defaults.
    Reset(Vec<SettingsFile>),
}

/// Why a pending request was not read.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum PendingProblem {
    /// Not a request this build wrote, or one that does not validate.
    Corrupt,
    /// A request of a newer version.
    Newer(u64),
}

#[derive(Serialize)]
struct PendingOut<'a> {
    format: &'static str,
    version: u64,
    action: &'static str,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    files: BTreeMap<&'a str, &'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    reset: Vec<&'static str>,
}

/// The request file for `pending`.
pub(super) fn encode_pending(pending: &Pending) -> Vec<u8> {
    let out = match pending {
        Pending::Import(entries) => PendingOut {
            format: PENDING_FORMAT,
            version: version_of(entries.iter().map(|entry| entry.name.as_str())),
            action: "import",
            files: entries
                .iter()
                .map(|entry| (entry.name.as_str(), entry.text.as_str()))
                .collect(),
            reset: Vec::new(),
        },
        Pending::Reset(files) => PendingOut {
            format: PENDING_FORMAT,
            version: 1,
            action: "reset",
            files: BTreeMap::new(),
            reset: files.iter().map(|file| file.slug()).collect(),
        },
    };
    let mut bytes = serde_json::to_vec_pretty(&out).unwrap_or_default();
    bytes.push(b'\n');
    bytes
}

/// The request in `bytes`.
pub(super) fn decode_pending(bytes: &[u8]) -> Result<Pending, PendingProblem> {
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_PENDING_BYTES {
        return Err(PendingProblem::Corrupt);
    }
    let object = parse_object(bytes).ok_or(PendingProblem::Corrupt)?;
    if object.get("format").and_then(Value::as_str) != Some(PENDING_FORMAT) {
        return Err(PendingProblem::Corrupt);
    }
    match object.get("version").and_then(Value::as_u64) {
        Some(1..=PENDING_VERSION) => {}
        Some(found) if found > PENDING_VERSION => return Err(PendingProblem::Newer(found)),
        _ => return Err(PendingProblem::Corrupt),
    }
    match object.get("action").and_then(Value::as_str) {
        Some("import") => decode_files(object.get("files"))
            .filter(|entries| !entries.is_empty())
            .map(Pending::Import)
            .ok_or(PendingProblem::Corrupt),
        Some("reset") => {
            let slugs = object
                .get("reset")
                .and_then(Value::as_array)
                .ok_or(PendingProblem::Corrupt)?;
            let mut files = Vec::with_capacity(slugs.len());
            for slug in slugs {
                let file = slug
                    .as_str()
                    .and_then(SettingsFile::from_slug)
                    .ok_or(PendingProblem::Corrupt)?;
                if !files.contains(&file) {
                    files.push(file);
                }
            }
            if files.is_empty() {
                return Err(PendingProblem::Corrupt);
            }
            files.sort();
            Ok(Pending::Reset(files))
        }
        _ => Err(PendingProblem::Corrupt),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, text: &str) -> Entry {
        Entry {
            name: name.to_owned(),
            text: text.to_owned(),
        }
    }

    #[test]
    fn an_archive_starts_with_its_format_and_version_and_keeps_text_exactly() {
        let text = "{\n  \"version\": 2,\n  \"format\": \"x\", \"scale\": 0.30000001192092896\n}";
        let bytes = encode_archive(&[entry("preferences.json", text)]);
        let written = String::from_utf8(bytes.clone()).unwrap();
        assert!(written
            .starts_with("{\n  \"format\": \"openrecord.settings-export\",\n  \"version\": 1,"));
        assert!(written.contains("\"stream-keys\""));
        assert_eq!(
            decode_archive(&bytes).unwrap(),
            [entry("preferences.json", text)]
        );
    }

    #[test]
    fn archives_that_are_not_ours_or_are_newer_are_refused() {
        assert_eq!(
            decode_archive(b"not json"),
            Err(SettingsArchiveError::NotArchive)
        );
        assert_eq!(
            decode_archive(b"[1, 2]"),
            Err(SettingsArchiveError::NotArchive)
        );
        assert_eq!(
            decode_archive(br#"{"format": "openrecord.scenes", "version": 1, "files": {}}"#),
            Err(SettingsArchiveError::NotArchive)
        );
        assert_eq!(
            decode_archive(br#"{"format": "openrecord.settings-export", "version": 5}"#),
            Err(SettingsArchiveError::NewerArchive {
                found: 5,
                supported: 4
            })
        );
        assert_eq!(
            decode_archive(
                br#"{"format": "openrecord.settings-export", "version": 0, "files": {}}"#
            ),
            Err(SettingsArchiveError::Damaged)
        );
        assert_eq!(
            decode_archive(
                br#"{"format": "openrecord.settings-export", "version": 1, "files": {}}"#
            ),
            Err(SettingsArchiveError::Empty)
        );
        for files in [
            r#"{"plugin-trust.json": "{}"}"#,
            r#"{"../preferences.json": "{}"}"#,
            r#"{"preferences.json": {"format": "openrecord.preferences"}}"#,
            "[]",
        ] {
            let archive = format!(
                r#"{{"format": "openrecord.settings-export", "version": 1, "files": {files}}}"#
            );
            assert_eq!(
                decode_archive(archive.as_bytes()),
                Err(SettingsArchiveError::Damaged),
                "{files}"
            );
        }
    }

    #[test]
    fn requests_round_trip_and_bad_ones_are_named() {
        let import = Pending::Import(vec![entry("scenes.json", "{}")]);
        assert_eq!(decode_pending(&encode_pending(&import)), Ok(import));
        let reset = Pending::Reset(vec![SettingsFile::Workspace, SettingsFile::Destinations]);
        assert_eq!(decode_pending(&encode_pending(&reset)), Ok(reset));
        assert_eq!(decode_pending(b"{"), Err(PendingProblem::Corrupt));
        assert_eq!(
            decode_pending(br#"{"format": "openrecord.pending-settings", "version": 7}"#),
            Err(PendingProblem::Newer(7))
        );
        assert_eq!(
            decode_pending(
                br#"{"format": "openrecord.pending-settings", "version": 1, "action": "reset", "reset": ["plugins"]}"#
            ),
            Err(PendingProblem::Corrupt)
        );
    }
}
