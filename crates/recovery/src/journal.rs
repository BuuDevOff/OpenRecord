//! Recovery journal file (ADR-0013, version 2 in ADR-0073).
//!
//! A journal sits next to its recording and is only ever appended to. Each
//! record is one line: compact JSON, a space, the CRC-32 of the JSON as 8
//! hex digits, and a newline. The first record is the header; checkpoints
//! follow; a clean stop ends with one `finalized` record. A reader keeps
//! the longest run of valid records from the start, so a record torn by a
//! crash, or damaged, is detected and everything from it on is ignored.
//!
//! Version 2 adds, to each checkpoint and final record, the CRC-32 of the
//! bytes of every fragment completed since the previous record, with where
//! the fragment starts and ends. A writer given a read handle on the
//! recording ([`JournalWriter::with_media`], which [`create_journal_file`]
//! does) reads those fragments back from the file: a fragmented MP4 is
//! only appended to, so the bytes below a checkpoint never change once
//! written. Version 1 journals, which carry no checksums, are still read.

use std::fmt;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

use openrecord_application::ports::muxing::{
    Checkpoint, Container, DataSync, MuxSummary, SyncWrite,
};
use openrecord_application::ports::recovery::RecoveryJournal;
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::bmff::{read_header, HeaderRead};

/// Version written in the header record.
pub const JOURNAL_VERSION: u32 = 2;

/// Oldest version still read: version 1 journals carry no checksums.
pub const OLDEST_JOURNAL_VERSION: u32 = 1;

/// Bytes read back from the recording per read while checksumming.
const CHECKSUM_CHUNK: usize = 1 << 20;

/// Extension appended to the recording's file name: `clip.mp4` is
/// journaled in `clip.mp4.orjournal`.
pub const JOURNAL_EXTENSION: &str = "orjournal";

/// The journal of the recording at `media`.
#[must_use]
pub fn journal_path_for(media: &Path) -> PathBuf {
    let mut name = media.as_os_str().to_owned();
    name.push(".");
    name.push(JOURNAL_EXTENSION);
    PathBuf::from(name)
}

/// What a journal is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalHeader {
    /// Recording session identifier.
    pub session: u64,
    /// File name of the recording, relative to the journal's directory.
    pub media: String,
    /// Container of the recording, as [`journal_container`] names it:
    /// `fmp4`, `mkv`, `webm`, or `mp4` and `mov` for a recording written
    /// as fragmented MP4 and finished in place at its stop (ADR-0264).
    pub container: String,
}

/// The name a journal header gives `container`. Recovery reads the
/// recordings of fragmented MP4 (`fmp4`), Matroska (`mkv`) and WebM
/// (`webm`) journals. A classic MP4 (`mp4`) or MOV (`mov`) journal is
/// that of a recording written as fragmented MP4 and finished in place at
/// its stop (ADR-0264): cut before its finish it is read as the
/// fragmented MP4 it is, and finished it is whole. A classic file cut
/// before its `moov` is reported as not recoverable. Any other name is a
/// container recovery does not handle.
#[must_use]
pub const fn journal_container(container: Container) -> &'static str {
    match container {
        Container::FMp4 => "fmp4",
        Container::Mkv => "mkv",
        Container::WebM => "webm",
        Container::Mp4 => "mp4",
        Container::Mov => "mov",
    }
}

/// Whether a journal header's container is classic MP4 or MOV: a
/// recording written as fragmented MP4 and finished in place at its stop
/// (ADR-0264).
pub(crate) fn finished_in_place(name: &str) -> bool {
    [Container::Mp4, Container::Mov]
        .into_iter()
        .any(|container| journal_container(container) == name)
}

/// Whether a journal header's container is one [`journal_container`]
/// names.
pub(crate) fn known_container(name: &str) -> bool {
    Container::ALL
        .into_iter()
        .any(|container| journal_container(container) == name)
}

/// A checkpoint or the final record, as read back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JournalCheckpoint {
    /// What the recording held in complete units at that point.
    pub committed: MuxSummary,
    /// Whether what follows starts with a keyframe.
    pub keyframe_aligned: bool,
    /// Whether the recording had been synced to stable storage first.
    pub durable: bool,
}

/// The content checksum of one fragment, as a version 2 journal records
/// it: the CRC-32 (IEEE) of the fragment's bytes, its `moof` box through
/// the end of its `mdat` box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FragmentChecksum {
    /// The fragment, counted from 1 (its `mfhd` sequence number).
    pub fragment: u64,
    /// Offset of its `moof` box in the recording.
    pub start: u64,
    /// Offset just past its `mdat` box.
    pub end: u64,
    /// CRC-32 of the bytes from `start` to `end`.
    pub crc32: u32,
}

/// What a journal says, as far as its records are valid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalState {
    /// The format version of the journal: 1 or 2.
    pub version: u32,
    /// The header record.
    pub header: JournalHeader,
    /// The last checkpoint, durable or not.
    pub last_checkpoint: Option<JournalCheckpoint>,
    /// The last checkpoint written after a sync of the recording: the
    /// recording holds at least this much on stable storage.
    pub last_durable_checkpoint: Option<JournalCheckpoint>,
    /// The final record of a clean stop.
    pub finalized: Option<JournalCheckpoint>,
    /// Bytes of valid records from the start.
    pub valid_len: u64,
    /// Bytes after them: a record torn by a crash, or damage.
    pub trailing_bytes: u64,
    /// The fragment checksums of the valid records, in increasing fragment
    /// and offset order (version 2; empty for version 1). A fragment
    /// without one is not checked: the record that would carry it is torn,
    /// or the writer could not read it back.
    pub checksums: Vec<FragmentChecksum>,
}

impl JournalState {
    /// The checksum recorded for fragment `fragment` (counted from 1).
    #[must_use]
    pub fn checksum_of(&self, fragment: u64) -> Option<&FragmentChecksum> {
        find_checksum(&self.checksums, fragment)
    }
}

/// The checksum of `fragment` in `checksums`, sorted by fragment.
pub(crate) fn find_checksum(
    checksums: &[FragmentChecksum],
    fragment: u64,
) -> Option<&FragmentChecksum> {
    checksums
        .binary_search_by_key(&fragment, |checksum| checksum.fragment)
        .ok()
        .map(|index| &checksums[index])
}

/// Why a journal cannot be used at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalReadError {
    /// The data does not start with a valid header record.
    NoHeader,
    /// The header names a version this build does not read.
    UnsupportedVersion(u32),
}

impl fmt::Display for JournalReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoHeader => f.write_str("no valid journal header"),
            Self::UnsupportedVersion(version) => write!(f, "unsupported journal version {version}"),
        }
    }
}

impl std::error::Error for JournalReadError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Record {
    Header {
        version: u32,
        session: u64,
        media: String,
        container: String,
    },
    Checkpoint {
        bytes: u64,
        fragments: u64,
        samples: u64,
        duration_ns: u64,
        keyframe_aligned: bool,
        durable: bool,
        /// Version 2: the fragments completed since the previous record.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        checksums: Vec<FragmentChecksum>,
    },
    Finalized {
        bytes: u64,
        fragments: u64,
        samples: u64,
        duration_ns: u64,
        durable: bool,
        /// Version 2: the fragments completed since the previous record.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        checksums: Vec<FragmentChecksum>,
    },
}

/// CRC-32 (IEEE 802.3, reflected, as in zlib and PNG). The same function
/// as [`crc32fast`], which checksums fragments; this one, kept for the
/// record lines, is a few lines with no table.
#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0_u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn nanos(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

fn encode(record: &Record) -> io::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(record).map_err(io::Error::other)?;
    let crc = crc32(&line);
    line.extend_from_slice(format!(" {crc:08x}\n").as_bytes());
    Ok(line)
}

/// The JSON of a complete line (newline excluded), if its checksum holds.
fn checked(line: &[u8]) -> Option<&[u8]> {
    let split = line.iter().rposition(|&byte| byte == b' ')?;
    let (json, crc) = (&line[..split], &line[split + 1..]);
    let crc = std::str::from_utf8(crc).ok()?;
    if crc.len() != 8 || u32::from_str_radix(crc, 16).ok()? != crc32(json) {
        return None;
    }
    Some(json)
}

/// The record of a complete line (newline excluded), if it is valid.
fn decode(line: &[u8]) -> Option<Record> {
    serde_json::from_slice(checked(line)?).ok()
}

/// The `version` the first line names, read as loosely as a later
/// version may write it: any JSON object on a line whose checksum holds.
/// Only the line format and this field are fixed for every version; a
/// later version may change the rest of its header record.
fn first_line_version(data: &[u8]) -> Option<u32> {
    let end = data.iter().position(|&byte| byte == b'\n')?;
    let value: serde_json::Value = serde_json::from_slice(checked(&data[..end])?).ok()?;
    u32::try_from(value.get("version")?.as_u64()?).ok()
}

fn summary(bytes: u64, fragments: u64, samples: u64, duration_ns: u64) -> MuxSummary {
    MuxSummary {
        bytes_written: bytes,
        fragments,
        samples,
        duration: Duration::from_nanos(duration_ns),
    }
}

/// Read a journal that may have been cut, or damaged, anywhere.
pub fn read_journal(data: &[u8]) -> Result<JournalState, JournalReadError> {
    let mut at = 0;
    let mut records = Vec::new();
    while let Some(end) = data[at..].iter().position(|&byte| byte == b'\n') {
        let Some(record) = decode(&data[at..at + end]) else {
            break;
        };
        // A header first, then checkpoints, then at most one final record.
        let in_order = match records.last() {
            None => matches!(record, Record::Header { .. }),
            Some(Record::Finalized { .. }) => false,
            Some(_) => !matches!(record, Record::Header { .. }),
        };
        if !in_order {
            break;
        }
        records.push(record);
        at += end + 1;
    }
    let mut records = records.into_iter();
    let Some(Record::Header {
        version,
        session,
        media,
        container,
    }) = records.next()
    else {
        // Not today's header record: a later version's, if its first line
        // names another version.
        return Err(match first_line_version(data) {
            Some(version) if !is_read(version) => JournalReadError::UnsupportedVersion(version),
            _ => JournalReadError::NoHeader,
        });
    };
    if !is_read(version) {
        return Err(JournalReadError::UnsupportedVersion(version));
    }
    let mut state = JournalState {
        version,
        header: JournalHeader {
            session,
            media,
            container,
        },
        last_checkpoint: None,
        last_durable_checkpoint: None,
        finalized: None,
        valid_len: at as u64,
        trailing_bytes: (data.len() - at) as u64,
        checksums: Vec::new(),
    };
    for record in records {
        match record {
            Record::Checkpoint {
                bytes,
                fragments,
                samples,
                duration_ns,
                keyframe_aligned,
                durable,
                checksums,
            } => {
                add_checksums(&mut state, checksums);
                let checkpoint = JournalCheckpoint {
                    committed: summary(bytes, fragments, samples, duration_ns),
                    keyframe_aligned,
                    durable,
                };
                state.last_checkpoint = Some(checkpoint);
                if durable {
                    state.last_durable_checkpoint = Some(checkpoint);
                }
            }
            Record::Finalized {
                bytes,
                fragments,
                samples,
                duration_ns,
                durable,
                checksums,
            } => {
                add_checksums(&mut state, checksums);
                state.finalized = Some(JournalCheckpoint {
                    committed: summary(bytes, fragments, samples, duration_ns),
                    keyframe_aligned: true,
                    durable,
                });
            }
            Record::Header { .. } => unreachable!("only the first record is a header"),
        }
    }
    Ok(state)
}

/// Whether this build reads journals of `version`.
fn is_read(version: u32) -> bool {
    (OLDEST_JOURNAL_VERSION..=JOURNAL_VERSION).contains(&version)
}

/// Keep the checksums of a version 2 record that follow the ones already
/// kept, in fragment and offset order; drop the others. Version 1 records
/// carry none, and any found in one are ignored.
fn add_checksums(state: &mut JournalState, checksums: Vec<FragmentChecksum>) {
    if state.version < 2 {
        return;
    }
    for checksum in checksums {
        let follows = state
            .checksums
            .last()
            .is_none_or(|last| checksum.fragment > last.fragment && checksum.start >= last.end);
        if follows && checksum.fragment > 0 && checksum.end > checksum.start {
            state.checksums.push(checksum);
        }
    }
}

/// A read handle on the recording a journal writer checksums.
trait MediaSource: Read + Seek + Send {}

impl<T: Read + Seek + Send> MediaSource for T {}

/// Reads the fragments of the recording back as they are journaled.
struct MediaChecksums {
    source: Box<dyn MediaSource>,
    /// Bytes of the recording the records so far cover.
    covered: u64,
    /// Fragments the records so far cover.
    fragments: u64,
    /// Reused for every read; allocated at the first fragment.
    buffer: Vec<u8>,
    /// A read failed once: logged once.
    warned: bool,
}

impl MediaChecksums {
    /// The checksums of the fragments completed between the previous
    /// record and one covering `bytes` and `fragments`. Empty when the
    /// recording cannot be read back or does not hold exactly that many
    /// fragments there: the record then carries no checksum, which means
    /// "not checked", never "damaged".
    fn since_last(&mut self, bytes: u64, fragments: u64) -> Vec<FragmentChecksum> {
        if bytes <= self.covered {
            return Vec::new();
        }
        let (from, first) = (self.covered, self.fragments + 1);
        self.covered = bytes;
        let expected = fragments.saturating_sub(first - 1);
        self.fragments = self.fragments.max(fragments);
        match self.read(from, bytes, first) {
            Ok(Some(found)) if found.len() as u64 == expected => found,
            Ok(_) => Vec::new(),
            Err(error) => {
                if !self.warned {
                    self.warned = true;
                    warn!(%error, "fragments could not be read back for their checksums");
                }
                Vec::new()
            }
        }
    }

    /// Checksum every `moof` + `mdat` pair between `from` and `to`,
    /// numbering them from `first`. Other top-level boxes (`ftyp`, `moov`,
    /// an index) are skipped. `None` when the boxes do not tile the range.
    fn read(
        &mut self,
        from: u64,
        to: u64,
        first: u64,
    ) -> io::Result<Option<Vec<FragmentChecksum>>> {
        let mut found = Vec::new();
        let mut at = from;
        while at < to {
            let HeaderRead::Box(header) = read_header(&mut self.source, at, to)? else {
                return Ok(None);
            };
            if header.end > to {
                return Ok(None);
            }
            if header.kind != *b"moof" {
                at = header.end;
                continue;
            }
            let HeaderRead::Box(mdat) = read_header(&mut self.source, header.end, to)? else {
                return Ok(None);
            };
            if mdat.kind != *b"mdat" || mdat.end > to {
                return Ok(None);
            }
            let crc32 = self.crc(header.start, mdat.end)?;
            found.push(FragmentChecksum {
                fragment: first + found.len() as u64,
                start: header.start,
                end: mdat.end,
                crc32,
            });
            at = mdat.end;
        }
        Ok(Some(found))
    }

    /// The CRC-32 of the bytes from `start` to `end`.
    fn crc(&mut self, start: u64, end: u64) -> io::Result<u32> {
        if self.buffer.is_empty() {
            self.buffer = vec![0; CHECKSUM_CHUNK];
        }
        self.source.seek(SeekFrom::Start(start))?;
        let mut hasher = crc32fast::Hasher::new();
        let mut left = end - start;
        while left > 0 {
            let chunk =
                usize::try_from(left).map_or(CHECKSUM_CHUNK, |left| left.min(CHECKSUM_CHUNK));
            self.source.read_exact(&mut self.buffer[..chunk])?;
            hasher.update(&self.buffer[..chunk]);
            left -= chunk as u64;
        }
        Ok(hasher.finalize())
    }
}

/// Appends records to a journal sink.
pub struct JournalWriter<W: SyncWrite> {
    sink: W,
    records: u64,
    media: Option<MediaChecksums>,
}

impl<W: SyncWrite> fmt::Debug for JournalWriter<W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JournalWriter")
            .field("records", &self.records)
            .field("checksums", &self.media.is_some())
            .finish_non_exhaustive()
    }
}

impl<W: SyncWrite> JournalWriter<W> {
    /// Start a journal in `sink` with `header`, synced before returning.
    /// Its records carry no fragment checksum until
    /// [`JournalWriter::with_media`] gives it the recording to read.
    pub fn new(sink: W, header: &JournalHeader) -> io::Result<Self> {
        let mut journal = Self {
            sink,
            records: 0,
            media: None,
        };
        journal.append(
            &Record::Header {
                version: JOURNAL_VERSION,
                session: header.session,
                media: header.media.clone(),
                container: header.container.clone(),
            },
            true,
        )?;
        Ok(journal)
    }

    /// Read the recording back through `media`, a read handle on it, to
    /// record the checksum of every fragment a checkpoint or the final
    /// record covers. The bytes below a checkpoint are complete and never
    /// written again, so reading them on the journaling thread gives what
    /// the writer wrote, without touching the writing thread.
    #[must_use]
    pub fn with_media<R: Read + Seek + Send + 'static>(mut self, media: R) -> Self {
        self.media = Some(MediaChecksums {
            source: Box::new(media),
            covered: 0,
            fragments: 0,
            buffer: Vec::new(),
            warned: false,
        });
        self
    }

    /// Records written so far, the header included.
    #[must_use]
    pub fn records(&self) -> u64 {
        self.records
    }

    /// The checksums of the fragments up to `summary`.
    fn checksums(&mut self, summary: &MuxSummary) -> Vec<FragmentChecksum> {
        self.media.as_mut().map_or_else(Vec::new, |media| {
            media.since_last(summary.bytes_written, summary.fragments)
        })
    }

    /// Write one record in a single call, then sync it when asked.
    fn append(&mut self, record: &Record, sync: bool) -> io::Result<()> {
        self.sink.write_all(&encode(record)?)?;
        self.sink.flush()?;
        if sync {
            self.sink.sync_data()?;
        }
        self.records += 1;
        Ok(())
    }
}

impl<W: SyncWrite> RecoveryJournal for JournalWriter<W> {
    fn checkpoint(&mut self, checkpoint: &Checkpoint, durable: bool) -> io::Result<()> {
        let committed = checkpoint.committed;
        let checksums = self.checksums(&committed);
        self.append(
            &Record::Checkpoint {
                bytes: committed.bytes_written,
                fragments: committed.fragments,
                samples: committed.samples,
                duration_ns: nanos(committed.duration),
                keyframe_aligned: checkpoint.keyframe_aligned,
                durable,
                checksums,
            },
            durable,
        )
    }

    fn finalize(&mut self, summary: &MuxSummary, durable: bool) -> io::Result<()> {
        let checksums = self.checksums(summary);
        self.append(
            &Record::Finalized {
                bytes: summary.bytes_written,
                fragments: summary.fragments,
                samples: summary.samples,
                duration_ns: nanos(summary.duration),
                durable,
                checksums,
            },
            durable,
        )
    }
}

/// Create a new file at `path`, never replacing one, and make its name
/// durable: on Unix the parent directory is synced. Windows offers no
/// directory sync through the standard library; NTFS journals the name
/// with its own metadata.
pub fn create_durable_file(path: &Path) -> io::Result<File> {
    let file = File::options().write(true).create_new(true).open(path)?;
    sync_parent(path)?;
    Ok(file)
}

/// The file of a recording: written through one handle and synced through
/// a second one, so a sync on the mux loop's durability thread does not
/// hold up the writes (ADR-0051).
///
/// The second handle is opened again by path rather than duplicated from
/// the first: on Windows, writes through a handle waited for a
/// `FlushFileBuffers` running through a duplicate of it
/// (`File::try_clone`), and did not wait for one through a handle opened
/// again. A sync acts on the file, not on the handle: `FlushFileBuffers`
/// writes the buffered data of the file, and `fdatasync` (or `fcntl` with
/// `F_FULLFSYNC` on macOS) the data of the file the descriptor refers to.
#[derive(Debug)]
pub struct RecordingFile {
    file: File,
    sync: File,
}

/// Create the file of a recording at `path` as [`create_durable_file`]
/// does, with a second handle to sync it from another thread.
///
/// # Errors
///
/// The file exists already or cannot be created, or cannot be opened a
/// second time (the new, empty file is then removed).
pub fn create_recording_file(path: &Path) -> io::Result<RecordingFile> {
    let file = create_durable_file(path)?;
    match File::options().write(true).open(path) {
        Ok(sync) => Ok(RecordingFile { file, sync }),
        Err(error) => {
            drop(file);
            // Created just above with `create_new`: nothing else is in it.
            let _ = std::fs::remove_file(path);
            Err(error)
        }
    }
}

impl io::Write for RecordingFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.file.write(buf)
    }

    fn write_vectored(&mut self, bufs: &[io::IoSlice<'_>]) -> io::Result<usize> {
        self.file.write_vectored(bufs)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl SyncWrite for RecordingFile {
    fn sync_data(&mut self) -> io::Result<()> {
        self.file.sync_data()
    }

    fn sync_handle(&self) -> io::Result<Option<Box<dyn DataSync>>> {
        Ok(Some(Box::new(self.sync.try_clone()?)))
    }
    fn can_rewrite(&self) -> bool {
        true
    }

    fn rewrite_behind(&mut self, distance: u64, bytes: &[u8]) -> io::Result<()> {
        SyncWrite::rewrite_behind(&mut self.file, distance, bytes)
    }
}

/// Make the name of `path` durable: on Unix, sync its parent directory.
#[cfg(unix)]
pub(crate) fn sync_parent(path: &Path) -> io::Result<()> {
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    File::open(parent)?.sync_all()
}

/// Make the name of `path` durable: nothing to do outside Unix.
#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
pub(crate) fn sync_parent(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// Create the journal of the recording at `media`, next to it, with
/// `header`; the header record and the journal's name are durable when
/// this returns. The journal of a fragmented MP4, or of a recording
/// finished in place as classic MP4 or MOV (fragmented while it records),
/// reads the recording back to record its fragment checksums
/// ([`JournalWriter::with_media`]); when the recording cannot be opened
/// for reading, its records carry none, and neither do those of any other
/// container (a Matroska cluster has no checksum in the journal).
pub fn create_journal_file(
    media: &Path,
    header: &JournalHeader,
) -> io::Result<JournalWriter<File>> {
    let journal = JournalWriter::new(create_durable_file(&journal_path_for(media))?, header)?;
    if header.container != journal_container(Container::FMp4)
        && !finished_in_place(&header.container)
    {
        return Ok(journal);
    }
    Ok(match File::open(media) {
        Ok(file) => journal.with_media(file),
        Err(error) => {
            warn!(%error, "the recording cannot be read back: its journal has no checksums");
            journal
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> JournalHeader {
        JournalHeader {
            session: 7,
            media: "clip one.mp4".into(),
            container: "fmp4".into(),
        }
    }

    fn checkpoint(fragments: u64, durable: bool) -> (Checkpoint, bool) {
        (
            Checkpoint {
                committed: MuxSummary {
                    bytes_written: 1_000 + fragments * 500,
                    fragments,
                    samples: fragments * 30,
                    duration: Duration::from_secs(fragments),
                },
                keyframe_aligned: fragments.is_multiple_of(2),
            },
            durable,
        )
    }

    /// A journal of a header, 3 checkpoints (the second not durable) and a
    /// final record, with the end offset of each record.
    fn sample() -> (Vec<u8>, Vec<usize>) {
        let mut data = Vec::new();
        let mut ends = Vec::new();
        let mut journal = JournalWriter::new(&mut data, &header()).unwrap();
        let mut lengths = Vec::new();
        for (fragments, durable) in [(1, true), (2, false), (3, true)] {
            let (checkpoint, durable) = checkpoint(fragments, durable);
            journal.checkpoint(&checkpoint, durable).unwrap();
            lengths.push(journal.records());
        }
        journal
            .finalize(&checkpoint(3, true).0.committed, true)
            .unwrap();
        assert_eq!(journal.records(), 5);
        for (index, byte) in data.iter().enumerate() {
            if *byte == b'\n' {
                ends.push(index + 1);
            }
        }
        assert_eq!(ends.len(), 5);
        (data, ends)
    }

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn a_journal_reads_back_what_was_written() {
        let (data, _) = sample();
        let state = read_journal(&data).unwrap();
        assert_eq!(state.header, header());
        assert_eq!(state.last_checkpoint.unwrap().committed.fragments, 3);
        let durable = state.last_durable_checkpoint.unwrap();
        assert_eq!(durable.committed, checkpoint(3, true).0.committed);
        assert!(!durable.keyframe_aligned);
        let finalized = state.finalized.unwrap();
        assert_eq!(finalized.committed.samples, 90);
        assert!(finalized.durable);
        assert_eq!(
            (state.valid_len, state.trailing_bytes),
            (data.len() as u64, 0)
        );
        assert_eq!(
            journal_path_for(Path::new("dir/clip.mp4")),
            PathBuf::from("dir/clip.mp4.orjournal")
        );
    }

    #[test]
    fn a_journal_cut_at_any_byte_keeps_its_complete_records() {
        let (data, ends) = sample();
        for cut in 0..=data.len() {
            let complete = ends.iter().filter(|&&end| end <= cut).count();
            match read_journal(&data[..cut]) {
                Err(JournalReadError::NoHeader) => assert_eq!(complete, 0, "cut {cut}"),
                Err(error) => panic!("cut {cut}: {error}"),
                Ok(state) => {
                    assert!(complete >= 1, "cut {cut}");
                    let valid = ends[complete - 1];
                    assert_eq!(state.valid_len, valid as u64, "cut {cut}");
                    assert_eq!(state.trailing_bytes, (cut - valid) as u64, "cut {cut}");
                    let fragments = state.last_checkpoint.map(|c| c.committed.fragments);
                    let durable = state.last_durable_checkpoint.map(|c| c.committed.fragments);
                    let expected = match complete {
                        1 => (None, None),
                        2 => (Some(1), Some(1)),
                        3 => (Some(2), Some(1)),
                        _ => (Some(3), Some(3)),
                    };
                    assert_eq!((fragments, durable), expected, "cut {cut}");
                    assert_eq!(state.finalized.is_some(), complete == 5, "cut {cut}");
                }
            }
        }
    }

    #[test]
    fn a_damaged_record_ends_the_valid_records() {
        let (data, ends) = sample();
        // Flip one byte in every position of the third record (the second
        // checkpoint): reading stops before it.
        for at in ends[1]..ends[2] {
            let mut damaged = data.clone();
            damaged[at] ^= 0x01;
            let state = read_journal(&damaged).unwrap();
            assert_eq!(state.valid_len, ends[1] as u64, "byte {at}");
            assert_eq!(
                state.last_checkpoint.unwrap().committed.fragments,
                1,
                "byte {at}"
            );
            assert!(state.finalized.is_none());
        }
        // Zeros where a record should be (a file extended but not written).
        let mut zeroed = data[..ends[1]].to_vec();
        zeroed.extend_from_slice(&[0; 64]);
        let state = read_journal(&zeroed).unwrap();
        assert_eq!(state.trailing_bytes, 64);
    }

    #[test]
    fn a_checked_first_line_with_another_version_is_a_later_version() {
        let line = |json: &str| format!("{json} {:08x}\n", crc32(json.as_bytes())).into_bytes();
        let error = |data: &[u8]| read_journal(data).err();
        // A later version's header, whatever its shape.
        for (json, version) in [
            (r#"{"type":"header","version":3,"media":"a.mp4"}"#, 3),
            (r#"{"type":"start","version":7,"tracks":[]}"#, 7),
            (r#"{"version":0}"#, 0),
        ] {
            assert_eq!(
                error(&line(json)),
                Some(JournalReadError::UnsupportedVersion(version)),
                "{json}"
            );
        }
        // Today's version, or no usable version, in another shape: no
        // header. So is a later version's line whose checksum fails.
        let mut unchecked = line(r#"{"type":"header","version":3}"#);
        let last_digit = unchecked.len() - 2;
        unchecked[last_digit] ^= 0x01;
        for data in [
            line(r#"{"type":"header","version":1}"#),
            line(r#"{"type":"header","version":2}"#),
            line(r#"{"type":"header"}"#),
            line(r#"{"version":"3"}"#),
            line(r#"{"version":4294967296}"#),
            line("[3]"),
            unchecked,
            br#"{"type":"header","version":3}"#.to_vec(),
        ] {
            assert_eq!(
                error(&data),
                Some(JournalReadError::NoHeader),
                "{}",
                String::from_utf8_lossy(&data)
            );
        }
        // No damage to today's header line reads as another version.
        let (data, ends) = sample();
        for at in 0..ends[0] {
            for mask in [0x01, 0x80, 0xFF] {
                let mut damaged = data.clone();
                damaged[at] ^= mask;
                assert!(
                    !matches!(
                        error(&damaged),
                        Some(JournalReadError::UnsupportedVersion(_))
                    ),
                    "byte {at} mask {mask:#04x}"
                );
            }
        }
    }

    /// A journal written by the version 1 writer (commit b3e507d), byte
    /// for byte: the records of [`sample`].
    const VERSION_1: &str = concat!(
        r#"{"type":"header","version":1,"session":7,"media":"clip one.mp4","container":"fmp4"} c01d3ec5"#,
        "\n",
        r#"{"type":"checkpoint","bytes":1500,"fragments":1,"samples":30,"duration_ns":1000000000,"keyframe_aligned":false,"durable":true} f747b7fa"#,
        "\n",
        r#"{"type":"checkpoint","bytes":2000,"fragments":2,"samples":60,"duration_ns":2000000000,"keyframe_aligned":true,"durable":false} c8cb3002"#,
        "\n",
        r#"{"type":"checkpoint","bytes":2500,"fragments":3,"samples":90,"duration_ns":3000000000,"keyframe_aligned":false,"durable":true} 4baf7452"#,
        "\n",
        r#"{"type":"finalized","bytes":2500,"fragments":3,"samples":90,"duration_ns":3000000000,"durable":true} f9d7b5c2"#,
        "\n",
    );

    #[test]
    fn a_version_1_journal_still_reads_as_it_did() {
        let old = read_journal(VERSION_1.as_bytes()).unwrap();
        assert_eq!(old.version, 1);
        assert_eq!(old.checksums, []);
        // The same records written today: version 2, and nothing else
        // differs, since a writer without the recording adds no checksum.
        let (data, _) = sample();
        let today = read_journal(&data).unwrap();
        assert_eq!(today.version, JOURNAL_VERSION);
        assert_eq!(
            JournalState {
                version: 1,
                ..today
            },
            old
        );
        assert_eq!(
            String::from_utf8(data)
                .unwrap()
                .replace(r#""version":2"#, r#""version":1"#)
                .lines()
                .skip(1)
                .collect::<Vec<_>>(),
            VERSION_1.lines().skip(1).collect::<Vec<_>>()
        );
        // Checksums in a version 1 record are not used.
        let with_checksum = |version: u32| {
            let line = |json: String| format!("{json} {:08x}\n", crc32(json.as_bytes()));
            [
                line(format!(
                    r#"{{"type":"header","version":{version},"session":1,"media":"a.mp4","container":"fmp4"}}"#
                )),
                line(
                    r#"{"type":"checkpoint","bytes":9,"fragments":1,"samples":1,"duration_ns":1,"keyframe_aligned":true,"durable":true,"checksums":[{"fragment":1,"start":4,"end":9,"crc32":7}]}"#
                        .to_owned(),
                ),
            ]
            .concat()
        };
        assert_eq!(
            read_journal(with_checksum(1).as_bytes()).unwrap().checksums,
            []
        );
        assert_eq!(
            read_journal(with_checksum(2).as_bytes()).unwrap().checksums,
            [FragmentChecksum {
                fragment: 1,
                start: 4,
                end: 9,
                crc32: 7
            }]
        );
    }

    #[test]
    fn the_fast_crc_is_the_same_crc_32() {
        assert_eq!(crc32fast::hash(b"123456789"), 0xCBF4_3926);
        let data: Vec<u8> = (0..10_000_u32)
            .map(|value| (value * 7 % 251) as u8)
            .collect();
        assert_eq!(crc32fast::hash(&data), crc32(&data));
    }

    /// Replay the checkpoints at `taken` (indexes into the writer's
    /// checkpoints; the others are coalesced away), then finalize, with a
    /// journal reading `media` back.
    fn journal_of(
        recorded: &crate::testing::Recorded,
        taken: &[usize],
        media: Vec<u8>,
    ) -> JournalState {
        let mut data = Vec::new();
        let mut journal = JournalWriter::new(&mut data, &header())
            .unwrap()
            .with_media(io::Cursor::new(media));
        for &index in taken {
            let checkpoint = Checkpoint {
                committed: recorded.checkpoints[index],
                keyframe_aligned: true,
            };
            journal.checkpoint(&checkpoint, true).unwrap();
        }
        let last = *recorded.checkpoints.last().unwrap();
        journal.finalize(&last, true).unwrap();
        drop(journal);
        read_journal(&data).unwrap()
    }

    #[test]
    fn a_journal_given_the_recording_checksums_every_fragment_once() {
        let recorded = crate::testing::record(45, 15, Duration::from_millis(100));
        let ends: Vec<u64> = recorded
            .checkpoints
            .iter()
            .map(|checkpoint| checkpoint.bytes_written)
            .collect();
        assert_eq!(ends.len(), 16, "the init segment and 15 fragments");
        let expected: Vec<FragmentChecksum> = ends
            .windows(2)
            .enumerate()
            .map(|(index, pair)| FragmentChecksum {
                fragment: index as u64 + 1,
                start: pair[0],
                end: pair[1],
                crc32: crc32(
                    &recorded.data
                        [usize::try_from(pair[0]).unwrap()..usize::try_from(pair[1]).unwrap()],
                ),
            })
            .collect();
        // Every checkpoint journaled; checkpoints coalesced (the init
        // segment with the first fragments, then several at once); and
        // nothing but the final record.
        for taken in [(0..16).collect::<Vec<_>>(), vec![2, 3, 7, 8, 14], vec![]] {
            let state = journal_of(&recorded, &taken, recorded.data.clone());
            assert_eq!(state.version, 2);
            assert_eq!(state.checksums, expected, "{taken:?}");
            assert_eq!(state.checksum_of(4), Some(&expected[3]));
            assert_eq!(state.checksum_of(16), None);
        }
    }

    #[test]
    fn a_recording_that_does_not_read_back_as_written_gets_no_checksum() {
        let recorded = crate::testing::record(45, 15, Duration::from_millis(100));
        // Blank bytes, and a recording cut short: no record carries a
        // checksum, and the journal is otherwise the same.
        for media in [vec![0; recorded.data.len()], recorded.data[..100].to_vec()] {
            let state = journal_of(&recorded, &[0, 5, 9], media);
            assert_eq!(state.checksums, []);
            assert_eq!(state.finalized.unwrap().committed.fragments, 15);
        }
        // One fragment overwritten with another layout: the records that
        // cover it carry none, the others still do.
        let mut media = recorded.data.clone();
        let start = usize::try_from(recorded.checkpoints[6].bytes_written).unwrap();
        media[start + 4..start + 8].copy_from_slice(b"free");
        let state = journal_of(&recorded, &(0..16).collect::<Vec<_>>(), media);
        let fragments: Vec<u64> = state.checksums.iter().map(|c| c.fragment).collect();
        assert_eq!(fragments, (1..=6).chain(8..=15).collect::<Vec<_>>());
    }

    #[test]
    fn records_after_the_final_one_are_ignored() {
        let (mut data, ends) = sample();
        let extra = encode(&Record::Checkpoint {
            bytes: 1,
            fragments: 1,
            samples: 1,
            duration_ns: 1,
            keyframe_aligned: true,
            durable: true,
            checksums: Vec::new(),
        })
        .unwrap();
        data.extend_from_slice(&extra);
        let state = read_journal(&data).unwrap();
        assert_eq!(state.valid_len, ends[4] as u64);
        assert_eq!(state.trailing_bytes, extra.len() as u64);
    }

    #[test]
    fn a_durable_file_is_never_replaced() {
        let dir = std::env::temp_dir().join(format!("openrecord-journal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let media = dir.join("clip.mp4");
        let _ = std::fs::remove_file(journal_path_for(&media));
        let journal = create_journal_file(&media, &header()).unwrap();
        drop(journal);
        let error = create_journal_file(&media, &header()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        let state = read_journal(&std::fs::read(journal_path_for(&media)).unwrap()).unwrap();
        assert_eq!(state.header, header());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_recording_file_syncs_from_another_thread_through_its_second_handle() {
        use std::io::Write as _;

        let dir = std::env::temp_dir().join(format!("openrecord-recording-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let media = dir.join("clip.mp4");
        let _ = std::fs::remove_file(&media);
        let mut file = create_recording_file(&media).unwrap();
        file.write_all(b"first").unwrap();
        let mut sync = file
            .sync_handle()
            .unwrap()
            .expect("a handle to sync through");
        let synced = std::thread::spawn(move || sync.sync_data()).join().unwrap();
        synced.unwrap();
        file.write_all(b" second").unwrap();
        SyncWrite::sync_data(&mut file).unwrap();
        // A header written last (ADR-0070) lands in place, and writing
        // goes on at the end.
        assert!(file.can_rewrite());
        file.rewrite_behind(12, b"F").unwrap();
        file.write_all(b"!").unwrap();
        drop(file);
        assert_eq!(std::fs::read(&media).unwrap(), b"First second!");
        let error = create_recording_file(&media).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
