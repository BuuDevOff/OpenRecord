//! The marker a dismissed recording leaves next to it (ADR-0126).
//!
//! `clip.mp4` is dismissed by writing `clip.mp4.ordismissed`: a small
//! versioned file that binds the dismissal to the recording and its
//! journal as they were, by their lengths, the recording's modification
//! time and the journal's CRC-32. A later scan reports the recording as
//! dismissed only while it is still unrecoverable and both files still
//! match; anything else lists it again. A marker that is damaged, too
//! large, names another file or comes from a newer version is ignored and
//! left as it is: a scan never writes, renames or removes anything.
//!
//! The marker is written to `<marker>.tmp` first, synced, then renamed
//! over its final name, so a crash leaves either no marker, the earlier
//! one, or the new one whole. The temporary name is no media, journal,
//! copy or unfinished copy to the scanner, so it is never listed.
//!
//! Layout of version 1, integers little-endian:
//!
//! | Bytes | Field |
//! |---|---|
//! | 8 | magic `ORDISMIS` |
//! | 4 | version, 1 |
//! | 2 + n | the recording's file name, UTF-8, n at most 1 024 |
//! | 1 + 8 + 1 + 8 + 4 | recording: present, length, time known, seconds and nanoseconds since 1970 |
//! | 1 + 8 + 4 | journal: present, length, CRC-32 of its bytes |
//! | 8 | when it was dismissed, seconds since 1970 (for people, not checked) |
//! | 4 | CRC-32 of every byte before it |

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use openrecord_application::ports::recovery::{
    Dismissal, FileFingerprint, RecoveryError, RecoveryProblem, SessionScan, SessionStatus,
    UnrecoverableReason,
};

use crate::journal::{crc32, journal_path_for};

/// Extension of a dismissal marker, after the recording's own name.
pub(crate) const DISMISSAL_EXTENSION: &str = "ordismissed";

/// Extension of a marker while it is written.
const TEMPORARY_EXTENSION: &str = "tmp";

/// First bytes of every marker.
const MAGIC: &[u8; 8] = b"ORDISMIS";

/// The marker format written.
pub(crate) const DISMISSAL_VERSION: u32 = 1;

/// Longest file name a marker holds.
const MAX_NAME: usize = 1_024;

/// Largest marker read; larger ones are ignored.
const MAX_MARKER: u64 = 4_096;

/// The marker of the recording at `media`.
#[must_use]
pub(crate) fn dismissal_path_for(media: &Path) -> PathBuf {
    with_extension(media, DISMISSAL_EXTENSION)
}

fn with_extension(path: &Path, extension: &str) -> PathBuf {
    let mut name: OsString = path.as_os_str().to_owned();
    name.push(".");
    name.push(extension);
    PathBuf::from(name)
}

/// What the recording and its journal were, or are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Bound {
    /// The recording's length and modification time; `None` when missing.
    pub media: Option<MediaPrint>,
    /// The journal's length and CRC-32; `None` when missing.
    pub journal: Option<JournalPrint>,
}

/// A recording file as a marker binds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MediaPrint {
    pub len: u64,
    /// Seconds and nanoseconds since 1970; `None` when the system does not
    /// say, or says a time before 1970.
    pub modified: Option<(u64, u32)>,
}

/// A journal as a marker binds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct JournalPrint {
    pub len: u64,
    pub crc: u32,
}

/// A marker's content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Marker {
    /// The recording's file name.
    pub media: String,
    /// The files as they were when it was dismissed.
    pub bound: Bound,
    /// When it was dismissed, seconds since 1970.
    pub dismissed_at: u64,
}

/// What reading a marker gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MarkerRead {
    /// A marker of this format.
    Read(Marker),
    /// Damaged, cut, too large, or not a marker.
    Unreadable,
    /// Written by a newer version.
    Newer(u32),
}

fn since_epoch(time: SystemTime) -> Option<(u64, u32)> {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .map(|since| (since.as_secs(), since.subsec_nanos()))
}

impl Marker {
    /// The marker's bytes.
    pub(crate) fn encode(&self) -> Vec<u8> {
        let name = self.media.as_bytes();
        let name = &name[..name.len().min(MAX_NAME)];
        let mut out = Vec::with_capacity(64 + name.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&DISMISSAL_VERSION.to_le_bytes());
        let name_len = u16::try_from(name.len()).unwrap_or(u16::MAX);
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(name);
        let media = self.bound.media;
        out.push(u8::from(media.is_some()));
        out.extend_from_slice(&media.map_or(0, |media| media.len).to_le_bytes());
        let modified = media.and_then(|media| media.modified);
        out.push(u8::from(modified.is_some()));
        let (seconds, nanos) = modified.unwrap_or_default();
        out.extend_from_slice(&seconds.to_le_bytes());
        out.extend_from_slice(&nanos.to_le_bytes());
        let journal = self.bound.journal;
        out.push(u8::from(journal.is_some()));
        out.extend_from_slice(&journal.map_or(0, |journal| journal.len).to_le_bytes());
        out.extend_from_slice(&journal.map_or(0, |journal| journal.crc).to_le_bytes());
        out.extend_from_slice(&self.dismissed_at.to_le_bytes());
        let crc = crc32(&out);
        out.extend_from_slice(&crc.to_le_bytes());
        out
    }

    /// Read a marker's bytes.
    pub(crate) fn decode(data: &[u8]) -> MarkerRead {
        let mut reader = Reader { data, at: 0 };
        let Some(magic) = reader.take(MAGIC.len()) else {
            return MarkerRead::Unreadable;
        };
        if magic != MAGIC {
            return MarkerRead::Unreadable;
        }
        let Some(version) = reader.u32() else {
            return MarkerRead::Unreadable;
        };
        if version > DISMISSAL_VERSION {
            return MarkerRead::Newer(version);
        }
        if version == 0 {
            return MarkerRead::Unreadable;
        }
        Self::decode_v1(&mut reader).map_or(MarkerRead::Unreadable, MarkerRead::Read)
    }

    fn decode_v1(reader: &mut Reader<'_>) -> Option<Self> {
        let name_len = usize::from(reader.u16()?);
        if name_len == 0 || name_len > MAX_NAME {
            return None;
        }
        let media_name = std::str::from_utf8(reader.take(name_len)?).ok()?.to_owned();
        let media_present = reader.flag()?;
        let media_len = reader.u64()?;
        let modified_known = reader.flag()?;
        let seconds = reader.u64()?;
        let nanos = reader.u32()?;
        let journal_present = reader.flag()?;
        let journal_len = reader.u64()?;
        let journal_crc = reader.u32()?;
        let dismissed_at = reader.u64()?;
        let body = reader.at;
        let crc = reader.u32()?;
        if reader.at != reader.data.len() || crc != crc32(&reader.data[..body]) {
            return None;
        }
        if nanos >= 1_000_000_000 {
            return None;
        }
        Some(Self {
            media: media_name,
            bound: Bound {
                media: media_present.then_some(MediaPrint {
                    len: media_len,
                    modified: modified_known.then_some((seconds, nanos)),
                }),
                journal: journal_present.then_some(JournalPrint {
                    len: journal_len,
                    crc: journal_crc,
                }),
            },
            dismissed_at,
        })
    }
}

/// Reads a marker's fields in turn.
struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, len: usize) -> Option<&[u8]> {
        let end = self.at.checked_add(len)?;
        let bytes = self.data.get(self.at..end)?;
        self.at = end;
        Some(bytes)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    fn flag(&mut self) -> Option<bool> {
        match self.array::<1>()? {
            [0] => Some(false),
            [1] => Some(true),
            _ => None,
        }
    }

    fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.array().map(u64::from_le_bytes)
    }
}

/// The recording at `media` and its journal now, with their fingerprints.
/// A journal larger than `max_journal` is an error: it cannot be bound.
fn current(
    media: &Path,
    max_journal: u64,
) -> io::Result<(Bound, Option<FileFingerprint>, Option<FileFingerprint>)> {
    let (media_print, media_fingerprint) = match File::open(media) {
        Ok(file) => {
            let metadata = file.metadata()?;
            let modified = metadata.modified().ok();
            (
                Some(MediaPrint {
                    len: metadata.len(),
                    modified: modified.and_then(since_epoch),
                }),
                Some(FileFingerprint {
                    len: metadata.len(),
                    modified,
                }),
            )
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => (None, None),
        Err(error) => return Err(error),
    };
    let (journal_print, journal_fingerprint) = match File::open(journal_path_for(media)) {
        Ok(file) => {
            let metadata = file.metadata()?;
            if metadata.len() > max_journal {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "the journal is too large",
                ));
            }
            let mut data = Vec::new();
            file.take(max_journal.saturating_add(1))
                .read_to_end(&mut data)?;
            if data.len() as u64 > max_journal {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "the journal is too large",
                ));
            }
            (
                Some(JournalPrint {
                    len: data.len() as u64,
                    crc: crc32(&data),
                }),
                Some(FileFingerprint {
                    len: metadata.len(),
                    modified: metadata.modified().ok(),
                }),
            )
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => (None, None),
        Err(error) => return Err(error),
    };
    Ok((
        Bound {
            media: media_print,
            journal: journal_print,
        },
        media_fingerprint,
        journal_fingerprint,
    ))
}

/// Whether the files are as the scan of `session` read them: every
/// fingerprint the scan took matches, and a recording the scan found
/// missing is still missing.
fn as_scanned(
    session: &SessionScan,
    media: Option<FileFingerprint>,
    journal: Option<FileFingerprint>,
) -> bool {
    let media_ok = match session.fingerprints.media {
        Some(scanned) => media == Some(scanned),
        None if session.status
            == SessionStatus::Unrecoverable(UnrecoverableReason::MediaMissing) =>
        {
            media.is_none()
        }
        None => true,
    };
    let journal_ok = match (session.fingerprints.journal, &session.journal) {
        (Some(scanned), _) => journal == Some(scanned),
        (None, None) => journal.is_none(),
        (None, Some(_)) => true,
    };
    media_ok && journal_ok
}

/// Read the marker at `path`, up to [`MAX_MARKER`] bytes.
fn read_marker(path: &Path) -> MarkerRead {
    let Ok(file) = File::open(path) else {
        return MarkerRead::Unreadable;
    };
    let mut data = Vec::new();
    if file.take(MAX_MARKER + 1).read_to_end(&mut data).is_err() || data.len() as u64 > MAX_MARKER {
        return MarkerRead::Unreadable;
    }
    Marker::decode(&data)
}

/// What the marker next to the recording of `session` says, read after
/// the scan classified it, and the problem to tell when it is not used.
/// Only reads.
pub(crate) fn finding(
    max_journal: u64,
    session: &SessionScan,
) -> (Dismissal, Option<RecoveryProblem>) {
    let ignored = Some(RecoveryProblem::DismissalIgnored);
    let marker = match read_marker(&dismissal_path_for(&session.media)) {
        MarkerRead::Read(marker) => marker,
        MarkerRead::Unreadable => return (Dismissal::Unreadable, ignored),
        MarkerRead::Newer(version) => return (Dismissal::NewerVersion { version }, ignored),
    };
    if marker.media != session.media_name() {
        return (Dismissal::Unreadable, ignored);
    }
    let outdated = (
        Dismissal::Outdated,
        Some(RecoveryProblem::DismissalOutdated),
    );
    let Ok((bound, media, journal)) = current(&session.media, max_journal) else {
        return outdated;
    };
    let unrecoverable = matches!(session.status, SessionStatus::Unrecoverable(_));
    if unrecoverable && bound == marker.bound && as_scanned(session, media, journal) {
        (Dismissal::Dismissed, None)
    } else {
        outdated
    }
}

/// Write the marker that dismisses the recording of `session`, as it and
/// its journal are now. Refused unless it is unrecoverable and unchanged
/// since its scan. Never touches the recording or its journal.
pub(crate) fn dismiss(
    max_journal: u64,
    session: &SessionScan,
    now: SystemTime,
) -> Result<PathBuf, RecoveryError> {
    if !matches!(session.status, SessionStatus::Unrecoverable(_)) {
        return Err(RecoveryError::NotDismissable {
            name: session.media_name(),
            status: session.status,
        });
    }
    let (bound, media, journal) = current(&session.media, max_journal)
        .map_err(|error| RecoveryError::io(&session.media, &error))?;
    if !as_scanned(session, media, journal) {
        return Err(RecoveryError::ChangedSinceScan {
            name: session.media_name(),
        });
    }
    let marker = Marker {
        media: session.media_name(),
        bound,
        dismissed_at: since_epoch(now).map_or(0, |(seconds, _)| seconds),
    };
    let path = dismissal_path_for(&session.media);
    write_replacing(&path, &marker.encode())?;
    Ok(path)
}

/// Write `data` to `path` through a synced temporary file renamed over it.
/// On an error the temporary file is removed and `path` is as it was.
fn write_replacing(path: &Path, data: &[u8]) -> Result<(), RecoveryError> {
    let temporary = with_extension(path, TEMPORARY_EXTENSION);
    // Left by a write that did not finish.
    match fs::remove_file(&temporary) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(RecoveryError::io(&temporary, &error)),
    }
    let written = File::options()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .and_then(|mut file| {
            file.write_all(data)?;
            file.sync_all()
        });
    let renamed = written.and_then(|()| fs::rename(&temporary, path));
    if let Err(error) = renamed {
        let _ = fs::remove_file(&temporary);
        return Err(RecoveryError::io(path, &error));
    }
    Ok(())
}

/// Whether `name` is a marker or a marker being written, which a scan
/// never lists.
pub(crate) fn is_marker(name: &str) -> bool {
    let name = name
        .strip_suffix(TEMPORARY_EXTENSION)
        .and_then(|name| name.strip_suffix('.'))
        .unwrap_or(name);
    name.strip_suffix(DISMISSAL_EXTENSION)
        .and_then(|name| name.strip_suffix('.'))
        .is_some_and(|media| !media.is_empty())
}

#[cfg(test)]
mod fuzz_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn marker() -> Marker {
        Marker {
            media: "Take 1.mp4".into(),
            bound: Bound {
                media: Some(MediaPrint {
                    len: 4_096,
                    modified: Some((1_766_400_000, 123_456_700)),
                }),
                journal: Some(JournalPrint {
                    len: 312,
                    crc: 0xDEAD_BEEF,
                }),
            },
            dismissed_at: 1_766_400_100,
        }
    }

    #[test]
    fn a_marker_reads_back_as_written() {
        for marker in [
            marker(),
            Marker {
                bound: Bound {
                    media: None,
                    journal: None,
                },
                ..marker()
            },
            Marker {
                bound: Bound {
                    media: Some(MediaPrint {
                        len: 0,
                        modified: None,
                    }),
                    ..marker().bound
                },
                media: "é.mkv".into(),
                ..marker()
            },
        ] {
            let bytes = marker.encode();
            assert!(bytes.starts_with(MAGIC));
            assert_eq!(Marker::decode(&bytes), MarkerRead::Read(marker));
        }
    }

    #[test]
    fn a_damaged_cut_or_foreign_marker_is_unreadable() {
        let bytes = marker().encode();
        for cut in [0, 7, 12, 20, bytes.len() - 1] {
            assert_eq!(
                Marker::decode(&bytes[..cut]),
                MarkerRead::Unreadable,
                "{cut}"
            );
        }
        for at in [0, 15, 30, bytes.len() - 6, bytes.len() - 1] {
            let mut changed = bytes.clone();
            changed[at] ^= 0x40;
            assert_eq!(Marker::decode(&changed), MarkerRead::Unreadable, "{at}");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert_eq!(Marker::decode(&longer), MarkerRead::Unreadable);
        // A flag that is neither 0 nor 1, with a CRC that matches.
        let mut flag = bytes[..bytes.len() - 4].to_vec();
        let at = MAGIC.len() + 4 + 2 + "Take 1.mp4".len();
        flag[at] = 2;
        let crc = crc32(&flag);
        flag.extend_from_slice(&crc.to_le_bytes());
        assert_eq!(Marker::decode(&flag), MarkerRead::Unreadable);
        // Version 0 never existed.
        let mut zero = bytes;
        zero[8..12].copy_from_slice(&0_u32.to_le_bytes());
        assert_eq!(Marker::decode(&zero), MarkerRead::Unreadable);
        assert_eq!(
            Marker::decode(b"not a marker at all"),
            MarkerRead::Unreadable
        );
    }

    #[test]
    fn a_newer_marker_says_its_version_whatever_follows() {
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&2_u32.to_le_bytes());
        bytes.extend_from_slice(b"anything a later format holds");
        assert_eq!(Marker::decode(&bytes), MarkerRead::Newer(2));
    }

    #[test]
    fn markers_and_markers_being_written_are_named_after_their_recording() {
        assert_eq!(
            dismissal_path_for(Path::new("dir/clip.mp4")),
            Path::new("dir/clip.mp4.ordismissed")
        );
        assert!(is_marker("clip.mp4.ordismissed"));
        assert!(is_marker("clip.mp4.ordismissed.tmp"));
        assert!(!is_marker(".ordismissed"));
        assert!(!is_marker("clip.mp4"));
        assert!(!is_marker("clip.mp4.tmp"));
    }
}
