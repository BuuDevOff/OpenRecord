//! Find the recordings of a directory and read them (ADR-0025).
//!
//! The scanner only ever opens files with `File::open`, reads them and
//! closes them: it never writes, renames or deletes anything.
//!
//! Subfolders are scanned too, down to a depth limit and up to a number of
//! folders (ADR-0073). A folder is entered only when its directory entry
//! says it is a directory: symbolic links and junctions are neither files
//! nor directories to `DirEntry::file_type` (on Windows, every name
//! surrogate reparse point counts as a link), so they are never followed
//! and a link loop cannot make the scan run forever.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use openrecord_application::ports::recovery::{
    display_name, failure_kind, Content, FileFingerprint, Fingerprints, RecoveryError,
    RecoveryScan, SessionScan, SessionStatus,
};

use crate::classify::{
    classify, interpret_journal, journal_boundaries, matches_file, media_needed, Inputs,
    JournalRead, MediaRead,
};
use crate::dismissal::{self, is_marker, DISMISSAL_EXTENSION};
use crate::journal::{journal_path_for, FragmentChecksum, JOURNAL_EXTENSION};
use crate::naming::{is_media, media_of_journal, output_of, partial_of};
use crate::walk::{walk_with, Keep, Stop, WalkLimits, WalkOptions, WalkOutcome};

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
    /// Check each fragment against the checksum its journal recorded,
    /// reading it whole, where the journal has one.
    pub verify_checksums: bool,
    /// Levels of subfolders scanned below the directory; 0 scans the
    /// directory alone.
    pub max_depth: u32,
    /// Most folders scanned, the directory included.
    pub max_folders: usize,
    /// Progress reports per repair or validation, at most (and the last).
    pub progress_steps: u32,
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
    let mut media: Vec<&String> = names
        .iter()
        .filter(|name| is_media(name) && !listing.sessions.contains_key(name.as_str()))
        .collect();
    media.sort_by_key(|name| (name.len(), name.as_str()));
    for name in media {
        let copy_of_session =
            output_of(name).is_some_and(|(source, _)| listing.sessions.contains_key(&source));
        if !copy_of_session {
            listing.sessions.insert(name.clone(), false);
        }
    }
    for name in names {
        if listing.sessions.contains_key(name)
            || media_of_journal(name).is_some()
            || is_marker(name)
        {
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

/// A recording a scan did not read because its caller knows it as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KnownRecording {
    /// The recording.
    pub media: PathBuf,
    /// Its repaired copies, not read either.
    pub outputs: Vec<PathBuf>,
}

/// Whether the caller knows the recording at a path from an earlier
/// scan, given its fingerprint and its journal's, `None` without one.
pub(crate) type Known<'a> = &'a dyn Fn(&Path, FileFingerprint, Option<FileFingerprint>) -> bool;

/// Scan `directory` and its subfolders. `now` is the time the recent
/// window is measured from.
pub(crate) fn scan(
    limits: &Limits,
    directory: &Path,
    in_progress: &[PathBuf],
    now: SystemTime,
) -> Result<RecoveryScan, RecoveryError> {
    scan_unknown(limits, directory, in_progress, now, &|_, _, _| false).map(|(scan, _)| scan)
}

/// [`scan`], without reading the recordings `known` says it knows: they
/// are opened for their fingerprint only, are not in the scan and are
/// returned beside it. One in progress is never asked about.
pub(crate) fn scan_unknown(
    limits: &Limits,
    directory: &Path,
    in_progress: &[PathBuf],
    now: SystemTime,
    known: Known<'_>,
) -> Result<(RecoveryScan, Vec<KnownRecording>), RecoveryError> {
    let entries = fs::read_dir(directory).map_err(|error| RecoveryError::DirectoryUnreadable {
        name: display_name(directory),
        kind: error.kind(),
    })?;
    let mut found = RecoveryScan {
        directory: directory.to_path_buf(),
        ..RecoveryScan::default()
    };
    let mut folders = 1;
    let mut left_out = Vec::new();
    let mut walk = FolderWalk {
        limits,
        in_progress,
        now,
        known,
        found: &mut found,
        left_out: &mut left_out,
        folders: &mut folders,
    };
    walk.folder(directory, entries, 0);
    Ok((found, left_out))
}

/// One scan going through a tree of folders.
struct FolderWalk<'a> {
    limits: &'a Limits,
    in_progress: &'a [PathBuf],
    now: SystemTime,
    known: Known<'a>,
    found: &'a mut RecoveryScan,
    /// The recordings the caller knows.
    left_out: &'a mut Vec<KnownRecording>,
    /// Folders entered so far, the scanned directory included.
    folders: &'a mut usize,
}

impl FolderWalk<'_> {
    /// Scan the folder `directory` listed by `entries`, `depth` levels
    /// below the scanned directory, then its subfolders.
    fn folder(&mut self, directory: &Path, entries: fs::ReadDir, depth: u32) {
        let mut names = BTreeSet::new();
        let mut subfolders = BTreeSet::new();
        for entry in entries {
            // One entry that cannot be listed does not fail the scan.
            let Ok(entry) = entry else { continue };
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            // A link (or a junction) is neither a file nor a directory here.
            if kind.is_file() {
                names.insert(name);
            } else if kind.is_dir() && depth < self.limits.max_depth {
                subfolders.insert(name);
            }
        }
        self.files(directory, &names);
        for name in subfolders {
            if *self.folders >= self.limits.max_folders {
                return;
            }
            let path = directory.join(name);
            // Checked again without following anything: the entry may
            // have been replaced by a link since it was listed.
            let still_a_folder = fs::symlink_metadata(&path)
                .is_ok_and(|metadata| metadata.file_type().is_dir() && !is_link(&metadata));
            if !still_a_folder {
                continue;
            }
            match fs::read_dir(&path) {
                Ok(entries) => {
                    *self.folders += 1;
                    self.folder(&path, entries, depth + 1);
                }
                Err(_) => self.found.unreadable_folders.push(path),
            }
        }
    }

    /// The recordings, copies and leftovers among the files `names` of
    /// `directory`.
    fn files(&mut self, directory: &Path, names: &BTreeSet<String>) {
        let limits = self.limits;
        let mut listing = sort_names(names);
        let recording = recording_now(directory, self.in_progress);

        // An empty file named like a copy of a recording that is gone is
        // the leftover of a repair, not a recording.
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

        let mut linked = listing.linked;
        for name in listing.orphans {
            // An empty copy, or an unfinished one, of no recording.
            if partial_of(&name).is_some() || file_len(&directory.join(&name)) == Some(0) {
                self.found.orphan_leftovers.push(directory.join(name));
            }
        }
        for (media, has_journal) in listing.sessions {
            let copies = linked.remove(&media).unwrap_or_default();
            let in_progress = recording.contains(&media.to_ascii_lowercase());
            if !in_progress && self.is_known(directory, &media, has_journal) {
                self.left_out.push(KnownRecording {
                    media: directory.join(&media),
                    outputs: split_copies(directory, &copies).0,
                });
                continue;
            }
            let mut session = read_session(
                limits,
                directory,
                &media,
                has_journal,
                in_progress,
                &copies,
                self.now,
            );
            let marked = names.contains(&format!("{media}.{DISMISSAL_EXTENSION}"));
            if marked && session.status != SessionStatus::InProgress {
                let (found, problem) = dismissal::finding(limits.max_journal, &session);
                session.dismissal = found;
                session.problems.extend(problem);
            }
            self.found.sessions.push(session);
        }
    }

    /// Whether the caller knows the recording `media` of `directory` as
    /// it and its journal are now.
    fn is_known(&self, directory: &Path, media: &str, has_journal: bool) -> bool {
        let path = directory.join(media);
        let Some(file) = fingerprint_of(&path) else {
            return false;
        };
        let journal = if has_journal {
            let Some(journal) = fingerprint_of(&journal_path_for(&path)) else {
                return false;
            };
            Some(journal)
        } else {
            None
        };
        (self.known)(&path, file, journal)
    }
}

/// Whether `metadata`, read without following links, is a link: a
/// symbolic link, or on Windows any name surrogate reparse point (a
/// junction among them), which the standard library reports as a link.
fn is_link(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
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

/// The fingerprint of the file at `path`, when it can be opened.
pub(crate) fn fingerprint_of(path: &Path) -> Option<FileFingerprint> {
    File::open(path).and_then(|file| fingerprint(&file)).ok()
}

/// The names `copies` of `directory` as repaired copies, then as
/// leftovers: unfinished files, and empty copies.
fn split_copies(directory: &Path, copies: &[String]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut outputs, mut leftovers) = (Vec::new(), Vec::new());
    for copy in copies {
        let path = directory.join(copy);
        if partial_of(copy).is_some() || file_len(&path) == Some(0) {
            leftovers.push(path);
        } else {
            outputs.push(path);
        }
    }
    (outputs, leftovers)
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

/// The checksums a walk of a recording with this journal checks: the
/// journal's, when it is usable and checks are on.
fn journal_checksums<'a>(limits: &Limits, journal: &'a JournalRead) -> &'a [FragmentChecksum] {
    match journal {
        JournalRead::Usable { state, .. } if limits.verify_checksums => &state.checksums,
        _ => &[],
    }
}

/// The checksums the scan of `session` checked, read again from its
/// journal for a repair or a validation, which must walk the recording as
/// the scan did. Refused when the journal is no longer the one the scan
/// read.
pub(crate) fn session_checksums(
    limits: &Limits,
    session: &SessionScan,
) -> Result<Vec<FragmentChecksum>, RecoveryError> {
    let Some(scanned) = session.fingerprints.journal else {
        return Ok(Vec::new());
    };
    if !limits.verify_checksums {
        return Ok(Vec::new());
    }
    let path = journal_path_for(&session.media);
    let media = session.media_name();
    let (read, fingerprint) = read_journal_file(&path, &media, limits.max_journal);
    if fingerprint != Some(scanned) {
        return Err(RecoveryError::ChangedSinceScan {
            name: display_name(&path),
        });
    }
    Ok(journal_checksums(limits, &read).to_vec())
}

/// The length, the modification time and what a finished file holds,
/// read from its headers as a scan reads a recording, without a journal:
/// for the repaired copies the scan names but does not read. Each is
/// `None` when the file cannot be opened or its header read.
pub(crate) fn probe_file(
    limits: &WalkLimits,
    path: &Path,
) -> (Option<FileFingerprint>, Option<Content>) {
    let (read, fingerprint) = read_media(path, limits, &[], &[]);
    let content = match read {
        MediaRead::Read {
            walk: WalkOutcome::Walked(walk),
            ..
        } => Some(walk.recovered()),
        _ => None,
    };
    (fingerprint, content)
}

/// Open and walk a recording, keeping the boundaries at `keep` and
/// checking `checksums`.
fn read_media(
    path: &Path,
    limits: &WalkLimits,
    keep: &[u64],
    checksums: &[FragmentChecksum],
) -> (MediaRead, Option<FileFingerprint>) {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return (MediaRead::Missing, None);
        }
        Err(error) => return (MediaRead::Unreadable(failure_kind(&error)), None),
    };
    let fingerprint = match fingerprint(&file) {
        Ok(fingerprint) => fingerprint,
        Err(error) => return (MediaRead::Unreadable(failure_kind(&error)), None),
    };
    let options = WalkOptions {
        checksums,
        salvage: true,
        ..WalkOptions::keep(Keep::At(keep))
    };
    match walk_with(&mut file, fingerprint.len, limits, options) {
        Ok(walk) => (
            MediaRead::Read {
                len: fingerprint.len,
                walk,
            },
            Some(fingerprint),
        ),
        Err(error) => (
            MediaRead::Unreadable(failure_kind(&error)),
            Some(fingerprint),
        ),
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
    let (outputs, leftovers) = split_copies(directory, copies);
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
        let checksums = journal_checksums(limits, &journal);
        // A recording stopped cleanly that still matches its final record
        // is clean and not checked further (ADR-0025): its fragments are
        // read whole only when it does not match. Every other recording
        // is checked against its journal's checksums as it is walked.
        let finalized = match &journal {
            JournalRead::Usable { state, .. } => state.finalized,
            _ => None,
        };
        let first = if finalized.is_some() {
            &[][..]
        } else {
            checksums
        };
        let (mut read, mut fingerprint) = read_media(&media_path, &limits.walk, &keep, first);
        let clean = match (&read, finalized) {
            (
                MediaRead::Read {
                    len,
                    walk: WalkOutcome::Walked(walk),
                },
                Some(finalized),
            ) => {
                walk.stop == Stop::EndOfFile
                    && matches_file(&finalized, *len, &walk.content(walk.last()))
            }
            _ => false,
        };
        if first.is_empty() && !checksums.is_empty() && !clean {
            (read, fingerprint) = read_media(&media_path, &limits.walk, &keep, checksums);
        }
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
    fn journals_and_lone_media_files_are_recordings() {
        let found = listing(&[
            "a.mp4",
            "a.mp4.orjournal",
            "b.MP4",
            "gone.mp4.orjournal",
            "notes.txt",
            "c.mkv",
            "d.webm",
            "e.MOV",
            "f.avi",
            "noext.orjournal",
        ]);
        assert_eq!(
            sessions(&found),
            vec![
                ("a.mp4", true),
                ("b.MP4", false),
                ("c.mkv", false),
                ("d.webm", false),
                ("e.MOV", false),
                ("gone.mp4", true),
                ("noext", true)
            ]
        );
        assert_eq!((found.linked.len(), found.orphans.len()), (0, 0));
    }

    #[test]
    fn an_emergency_reserve_left_by_a_crash_is_not_a_recording() {
        // ADR-0084: Record holds one in the recordings folder while it
        // records; a crash leaves it for the next start to remove.
        let found = listing(&[
            "take.mp4",
            "take.mp4.orjournal",
            ".openrecord-reserve-4242-1.tmp",
        ]);
        assert_eq!(sessions(&found), vec![("take.mp4", true)]);
        assert_eq!((found.linked.len(), found.orphans.len()), (0, 0));
    }

    #[test]
    fn a_delay_s_ring_file_left_by_a_crash_is_not_a_recording() {
        // ADR-0223: it may lie in the recordings folder when the user chose
        // it for the delay; the next start removes it.
        let found = listing(&["take.mp4", ".openrecord-delay-4242-17.tmp"]);
        assert_eq!(sessions(&found), vec![("take.mp4", false)]);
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
            "lost.recovered.avi",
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
            vec!["lost.recovered.avi", "lost.recovered.mp4.orpartial"]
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
