//! Find the recordings of a directory and read them (ADR-0025).
//!
//! The scanner only ever opens files with `File::open`, reads them and
//! closes them: it never writes, renames or deletes anything.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use openrecord_application::ports::recovery::{
    display_name, FileFingerprint, Fingerprints, RecoveryError, RecoveryScan,
};

use crate::classify::{
    classify, interpret_journal, journal_boundaries, media_needed, Inputs, JournalRead, MediaRead,
};
use crate::journal::JOURNAL_EXTENSION;
use crate::naming::{is_mp4, media_of_journal, output_of, partial_of};
use crate::walk::{walk, Keep, WalkLimits};

/// What a scan may read.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// Changes within this window flag a recording as recently modified;
    /// zero disables the flag.
    pub recent_window: Duration,
    /// Journals larger than this are not read.
    pub max_journal: u64,
    /// Caps of the box walker.
    pub walk: WalkLimits,
}

/// The files of one directory, sorted into recordings, their repaired
/// copies and unfinished repair files.
#[derive(Debug, Default, PartialEq, Eq)]
struct Listing {
    /// Recording name to whether it has a journal.
    sessions: BTreeMap<String, bool>,
    /// Recording name to repaired copies and unfinished repair files.
    linked: BTreeMap<String, Vec<String>>,
    /// Unfinished repair files of no recording.
    orphans: Vec<String>,
}

/// Sort the regular files of a directory. Repaired copies and unfinished
/// repair files are linked to the recording they were made from.
fn sort_names(names: &BTreeSet<String>) -> Listing {
    let mut listing = Listing::default();
    for name in names {
        if let Some(media) = media_of_journal(name) {
            listing.sessions.insert(media.to_owned(), true);
        }
    }
    // Shorter names first, so that a copy of a copy is linked to a copy
    // that is a recording of its own.
    let mut mp4s: Vec<&String> = names
        .iter()
        .filter(|name| is_mp4(name) && !listing.sessions.contains_key(name.as_str()))
        .collect();
    mp4s.sort_by_key(|name| (name.len(), name.as_str()));
    for name in mp4s {
        let copy_of_session =
            output_of(name).is_some_and(|(source, _)| listing.sessions.contains_key(&source));
        if !copy_of_session {
            listing.sessions.insert(name.clone(), false);
        }
    }
    for name in names {
        if listing.sessions.contains_key(name) || media_of_journal(name).is_some() {
            continue;
        }
        let source = partial_of(name)
            .and_then(output_of)
            .or_else(|| output_of(name))
            .map(|(source, _)| source);
        match source {
            Some(source) if listing.sessions.contains_key(&source) => {
                listing.linked.entry(source).or_default().push(name.clone());
            }
            _ if partial_of(name).is_some() || output_of(name).is_some() => {
                listing.orphans.push(name.clone());
            }
            _ => {}
        }
    }
    listing
}

/// Scan `directory`. `now` is the time the recent window is measured
/// from.
pub(crate) fn scan(
    limits: &Limits,
    directory: &Path,
    in_progress: &[PathBuf],
    now: SystemTime,
) -> Result<RecoveryScan, RecoveryError> {
    let unreadable = |error: io::Error| RecoveryError::DirectoryUnreadable {
        name: display_name(directory),
        kind: error.kind(),
    };
    let mut names = BTreeSet::new();
    for entry in fs::read_dir(directory).map_err(unreadable)? {
        // One entry that cannot be listed does not fail the scan.
        let Ok(entry) = entry else { continue };
        let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
        if let (true, Ok(name)) = (is_file, entry.file_name().into_string()) {
            names.insert(name);
        }
    }
    let mut listing = sort_names(&names);
    let recording = recording_now(directory, in_progress);

    // An empty file named like a copy of a recording that is gone is the
    // leftover of a repair, not a recording.
    listing.sessions.retain(|media, &mut has_journal| {
        let leftover = !has_journal
            && output_of(media).is_some()
            && file_len(&directory.join(media)) == Some(0);
        if leftover {
            listing.orphans.push(media.clone());
            if let Some(copies) = listing.linked.remove(media) {
                listing.orphans.extend(copies);
            }
        }
        !leftover
    });
    listing.orphans.sort();

    let mut orphan_leftovers = Vec::new();
    let mut linked = listing.linked;
    for name in listing.orphans {
        // An empty copy, or an unfinished one, of no recording.
        if partial_of(&name).is_some() || file_len(&directory.join(&name)) == Some(0) {
            orphan_leftovers.push(directory.join(name));
        }
    }
    let sessions = listing
        .sessions
        .into_iter()
        .map(|(media, has_journal)| {
            let copies = linked.remove(&media).unwrap_or_default();
            let in_progress = recording.contains(&media.to_ascii_lowercase());
            read_session(
                limits,
                directory,
                &media,
                has_journal,
                in_progress,
                &copies,
                now,
            )
        })
        .collect();
    Ok(RecoveryScan {
        directory: directory.to_path_buf(),
        sessions,
        orphan_leftovers,
    })
}

/// The file names, in ASCII lower case, of the recordings the caller is
/// writing in `directory`. Over-inclusive on purpose: a recording wrongly
/// taken as in progress is only left alone.
fn recording_now(directory: &Path, in_progress: &[PathBuf]) -> HashSet<String> {
    let canonical = fs::canonicalize(directory).ok();
    in_progress
        .iter()
        .filter(|path| {
            let parent = path.parent().unwrap_or(Path::new(""));
            parent.as_os_str().is_empty()
                || parent == directory
                || (canonical.is_some() && fs::canonicalize(parent).ok() == canonical)
        })
        .filter_map(|path| path.file_name()?.to_str())
        .map(str::to_ascii_lowercase)
        .collect()
}

fn file_len(path: &Path) -> Option<u64> {
    File::open(path)
        .and_then(|file| file.metadata())
        .ok()
        .map(|metadata| metadata.len())
}

fn fingerprint(file: &File) -> io::Result<FileFingerprint> {
    let metadata = file.metadata()?;
    Ok(FileFingerprint {
        len: metadata.len(),
        modified: metadata.modified().ok(),
    })
}

/// Whether `fingerprint` changed within `window` before `now`. A time in
/// the future counts as recent.
pub(crate) fn is_recent(
    fingerprint: Option<FileFingerprint>,
    window: Duration,
    now: SystemTime,
) -> bool {
    let Some(modified) = fingerprint.and_then(|fingerprint| fingerprint.modified) else {
        return false;
    };
    !window.is_zero()
        && now
            .duration_since(modified)
            .map_or(true, |age| age < window)
}

/// Read a journal whole, up to `max` bytes.
fn read_journal_file(path: &Path, media: &str, max: u64) -> (JournalRead, Option<FileFingerprint>) {
    let Ok(file) = File::open(path) else {
        return (JournalRead::Unreadable, None);
    };
    let Ok(fingerprint) = fingerprint(&file) else {
        return (JournalRead::Unreadable, None);
    };
    if fingerprint.len > max {
        return (JournalRead::Unreadable, Some(fingerprint));
    }
    let mut data = Vec::new();
    let read = file.take(max.saturating_add(1)).read_to_end(&mut data);
    if read.is_err() || data.len() as u64 > max {
        return (JournalRead::Unreadable, Some(fingerprint));
    }
    (interpret_journal(&data, media), Some(fingerprint))
}

/// Open and walk a recording, keeping the boundaries at `keep`.
fn read_media(
    path: &Path,
    limits: &WalkLimits,
    keep: &[u64],
) -> (MediaRead, Option<FileFingerprint>) {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return (MediaRead::Missing, None);
        }
        Err(error) => return (MediaRead::Unreadable(error.kind()), None),
    };
    let fingerprint = match fingerprint(&file) {
        Ok(fingerprint) => fingerprint,
        Err(error) => return (MediaRead::Unreadable(error.kind()), None),
    };
    match walk(&mut file, fingerprint.len, limits, Keep::At(keep)) {
        Ok(walk) => (
            MediaRead::Read {
                len: fingerprint.len,
                walk,
            },
            Some(fingerprint),
        ),
        Err(error) => (MediaRead::Unreadable(error.kind()), Some(fingerprint)),
    }
}

fn read_session(
    limits: &Limits,
    directory: &Path,
    media: &str,
    has_journal: bool,
    in_progress: bool,
    copies: &[String],
    now: SystemTime,
) -> openrecord_application::ports::recovery::SessionScan {
    let media_path = directory.join(media);
    let journal_path = has_journal.then(|| directory.join(format!("{media}.{JOURNAL_EXTENSION}")));
    let (mut outputs, mut leftovers) = (Vec::new(), Vec::new());
    for copy in copies {
        let path = directory.join(copy);
        if partial_of(copy).is_some() || file_len(&path) == Some(0) {
            leftovers.push(path);
        } else {
            outputs.push(path);
        }
    }
    let mut fingerprints = Fingerprints::default();
    let journal = match &journal_path {
        None => JournalRead::Missing,
        Some(_) if in_progress => JournalRead::NotRead,
        Some(path) => {
            let (read, fingerprint) = read_journal_file(path, media, limits.max_journal);
            fingerprints.journal = fingerprint;
            read
        }
    };
    let media_read = if media_needed(in_progress, &journal) {
        let keep = journal_boundaries(&journal);
        let (read, fingerprint) = read_media(&media_path, &limits.walk, &keep);
        fingerprints.media = fingerprint;
        read
    } else {
        MediaRead::NotRead
    };
    let recently_modified = is_recent(fingerprints.media, limits.recent_window, now)
        || is_recent(fingerprints.journal, limits.recent_window, now);
    classify(Inputs {
        media: media_path,
        journal_path,
        in_progress,
        journal,
        media_read,
        fingerprints,
        recently_modified,
        outputs,
        leftovers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(names: &[&str]) -> Listing {
        sort_names(&names.iter().map(|&name| name.to_owned()).collect())
    }

    fn sessions(listing: &Listing) -> Vec<(&str, bool)> {
        listing
            .sessions
            .iter()
            .map(|(name, &journal)| (name.as_str(), journal))
            .collect()
    }

    #[test]
    fn journals_and_lone_mp4_files_are_recordings() {
        let found = listing(&[
            "a.mp4",
            "a.mp4.orjournal",
            "b.MP4",
            "gone.mp4.orjournal",
            "notes.txt",
            "c.mkv",
            "noext.orjournal",
        ]);
        assert_eq!(
            sessions(&found),
            vec![
                ("a.mp4", true),
                ("b.MP4", false),
                ("gone.mp4", true),
                ("noext", true)
            ]
        );
        assert_eq!((found.linked.len(), found.orphans.len()), (0, 0));
    }

    #[test]
    fn copies_and_unfinished_repairs_are_linked_to_their_recording() {
        let found = listing(&[
            "a.mp4",
            "a.recovered.mp4",
            "a.recovered-2.mp4",
            "a.recovered-3.mp4.orpartial",
            "gone.mp4.orjournal",
            "gone.recovered.mp4",
            "noext.orjournal",
            "noext.recovered",
            "lost.recovered.mp4.orpartial",
            "lost.recovered.mkv",
            "a.recovered.recovered.mp4",
            "solo.recovered.mp4",
            "solo.recovered.recovered.mp4",
        ]);
        // A copy of a copy is a recording of its own: only copies of a
        // recording are linked to it.
        assert_eq!(
            sessions(&found),
            vec![
                ("a.mp4", false),
                ("a.recovered.recovered.mp4", false),
                ("gone.mp4", true),
                ("noext", true),
                ("solo.recovered.mp4", false),
            ]
        );
        let linked: Vec<(&str, Vec<&str>)> = found
            .linked
            .iter()
            .map(|(media, copies)| (media.as_str(), copies.iter().map(String::as_str).collect()))
            .collect();
        assert_eq!(
            linked,
            vec![
                (
                    "a.mp4",
                    vec![
                        "a.recovered-2.mp4",
                        "a.recovered-3.mp4.orpartial",
                        "a.recovered.mp4"
                    ]
                ),
                ("gone.mp4", vec!["gone.recovered.mp4"]),
                ("noext", vec!["noext.recovered"]),
                ("solo.recovered.mp4", vec!["solo.recovered.recovered.mp4"]),
            ]
        );
        // Named like a copy of no recording: reported by the scan when
        // empty or unfinished, ignored otherwise.
        assert_eq!(
            found.orphans,
            vec!["lost.recovered.mkv", "lost.recovered.mp4.orpartial"]
        );
    }

    #[test]
    fn only_recent_or_future_changes_are_recent() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let at = |seconds| {
            Some(FileFingerprint {
                len: 1,
                modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)),
            })
        };
        let window = Duration::from_secs(15);
        assert!(is_recent(at(990), window, now));
        assert!(is_recent(at(1_005), window, now));
        assert!(!is_recent(at(985), window, now));
        assert!(!is_recent(at(990), Duration::ZERO, now));
        assert!(!is_recent(None, window, now));
        let unknown = Some(FileFingerprint {
            len: 1,
            modified: None,
        });
        assert!(!is_recent(unknown, window, now));
    }

    #[test]
    fn recordings_in_progress_match_by_directory_and_name() {
        let directory = Path::new("captures");
        let found = recording_now(
            directory,
            &[
                PathBuf::from("captures/Live.mp4"),
                PathBuf::from("elsewhere/other.mp4"),
                PathBuf::from("bare.mp4"),
            ],
        );
        let mut found: Vec<_> = found.into_iter().collect();
        found.sort();
        assert_eq!(found, vec!["bare.mp4", "live.mp4"]);
    }
}
