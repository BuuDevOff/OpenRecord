//! Recovery journal file (ADR-0013).
//!
//! A journal sits next to its recording and is only ever appended to. Each
//! record is one line: compact JSON, a space, the CRC-32 of the JSON as 8
//! hex digits, and a newline. The first record is the header; checkpoints
//! follow; a clean stop ends with one `finalized` record. A reader keeps
//! the longest run of valid records from the start, so a record torn by a
//! crash, or damaged, is detected and everything from it on is ignored.

use std::fmt;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use openrecord_application::ports::muxing::{Checkpoint, DataSync, MuxSummary, SyncWrite};
use openrecord_application::ports::recovery::RecoveryJournal;
use serde::{Deserialize, Serialize};

/// Version written in the header record.
pub const JOURNAL_VERSION: u32 = 1;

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
    /// Container of the recording, such as `fmp4`.
    pub container: String,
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

/// What a journal says, as far as its records are valid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalState {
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
    },
    Finalized {
        bytes: u64,
        fragments: u64,
        samples: u64,
        duration_ns: u64,
        durable: bool,
    },
}

/// CRC-32 (IEEE 802.3, reflected, as in zlib and PNG).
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
            Some(version) if version != JOURNAL_VERSION => {
                JournalReadError::UnsupportedVersion(version)
            }
            _ => JournalReadError::NoHeader,
        });
    };
    if version != JOURNAL_VERSION {
        return Err(JournalReadError::UnsupportedVersion(version));
    }
    let mut state = JournalState {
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
            } => {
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
            } => {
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

/// Appends records to a journal sink.
pub struct JournalWriter<W: SyncWrite> {
    sink: W,
    records: u64,
}

impl<W: SyncWrite> fmt::Debug for JournalWriter<W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JournalWriter")
            .field("records", &self.records)
            .finish_non_exhaustive()
    }
}

impl<W: SyncWrite> JournalWriter<W> {
    /// Start a journal in `sink` with `header`, synced before returning.
    pub fn new(sink: W, header: &JournalHeader) -> io::Result<Self> {
        let mut journal = Self { sink, records: 0 };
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

    /// Records written so far, the header included.
    #[must_use]
    pub fn records(&self) -> u64 {
        self.records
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
        self.append(
            &Record::Checkpoint {
                bytes: committed.bytes_written,
                fragments: committed.fragments,
                samples: committed.samples,
                duration_ns: nanos(committed.duration),
                keyframe_aligned: checkpoint.keyframe_aligned,
                durable,
            },
            durable,
        )
    }

    fn finalize(&mut self, summary: &MuxSummary, durable: bool) -> io::Result<()> {
        self.append(
            &Record::Finalized {
                bytes: summary.bytes_written,
                fragments: summary.fragments,
                samples: summary.samples,
                duration_ns: nanos(summary.duration),
                durable,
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
/// this returns.
pub fn create_journal_file(
    media: &Path,
    header: &JournalHeader,
) -> io::Result<JournalWriter<File>> {
    JournalWriter::new(create_durable_file(&journal_path_for(media))?, header)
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
            (r#"{"type":"header","version":2,"media":"a.mp4"}"#, 2),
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
        let mut unchecked = line(r#"{"type":"header","version":2}"#);
        let last_digit = unchecked.len() - 2;
        unchecked[last_digit] ^= 0x01;
        for data in [
            line(r#"{"type":"header","version":1}"#),
            line(r#"{"type":"header"}"#),
            line(r#"{"version":"2"}"#),
            line(r#"{"version":4294967296}"#),
            line("[2]"),
            unchecked,
            br#"{"type":"header","version":2}"#.to_vec(),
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
