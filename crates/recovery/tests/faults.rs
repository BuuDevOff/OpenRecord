//! Fault injection on real recordings (TASK.md section 8).
//!
//! The real mux loop of `openrecord-application` (`run_mux_loop`, with
//! `SyncPolicy::EveryCheckpoint` as the app uses) drives the real
//! fragmented MP4 and Matroska writers of `openrecord-muxing` into a real
//! recording file made by [`create_recording_file`], journaled by a real
//! journal made by [`create_journal_file`]. Between the writer and the file
//! sits [`Faulty`], a sink that fails as a disk does: a write after a given
//! byte (writing the part before it), a sync, or a rewrite far behind the
//! end, with the typed OS errors of a full disk, a lost permission and a
//! removed device. Once it has failed it keeps failing, as a full disk or
//! a missing device does.
//!
//! Each case then scans the folder (which must not change), repairs the
//! recording to a new file, validates the copy, and checks that every
//! fragment written before the fault is kept and that the copy is, byte
//! for byte, the start of the same recording made without a fault.
//!
//! Each case runs twice: syncs on the mux thread (deterministic: every
//! checkpoint is synced and journaled before the next write), and syncs
//! through the file's second handle on the durability thread, as the app
//! does (ADR-0051), where checkpoints may be coalesced.
//!
//! A power cut is simulated after the run, from what the sink knows was
//! synced: the file cut back to that length, or its unsynced end zeroed,
//! and the journal record being written torn. A real power cut is not
//! tested. The last test kills a real child process (this test binary,
//! run again) while it records, then recovers what it left.
//!
//! Classic MP4 has no case: `Recording::start` refuses it for recordings
//! (ADR-0070). What is guaranteed and what cannot be is written down in
//! `docs/architecture/crash-safety.md`.

mod support;

use std::fs;
use std::io::{self, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crossbeam_channel::unbounded;
use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::muxing::{
    ContainerWriter, DataSync, MuxError, MuxSummary, SyncWrite, TrackConfig,
};
use openrecord_application::ports::recovery::{
    RecoveryPort, RepairExtent, SessionScan, SessionStatus, StopReason,
};
use openrecord_application::services::mux_loop::{
    run_mux_loop, Durability, MuxLoopExit, MuxLoopReport, SyncPolicy,
};
use openrecord_muxing::{Fmp4Writer, MatroskaFlavor, MatroskaWriter};
use openrecord_recovery::{
    create_journal_file, create_recording_file, journal_path_for, read_journal, FileRecovery,
    JournalHeader, JournalState, RecordingFile, RecoveryConfig,
};
use support::{
    assert_same, fresh_dir, packet_for_tests, record, snapshot, track_for_tests, End, Recording,
};

/// Frames of every recording: 3 s at 30 fps.
const FRAMES: i64 = 90;
/// A keyframe every half second.
const GOP: i64 = 15;
/// Longest fragment, as the scanner tests write them: 3 frames.
const FRAGMENT: Duration = Duration::from_millis(100);
/// Longest Matroska cluster.
const CLUSTER: Duration = Duration::from_millis(250);
/// The recording of every fragmented MP4 case.
const NAME: &str = "clip.mp4";

/// An OS error a disk gives, with its raw code, so the error the mux loop
/// returns is the one the platform would.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Os {
    /// `ERROR_DISK_FULL` on Windows, `ENOSPC` elsewhere.
    DiskFull,
    /// `ERROR_ACCESS_DENIED` on Windows, `EACCES` elsewhere.
    AccessDenied,
    /// `ERROR_DEVICE_NOT_CONNECTED` on Windows (an unplugged drive), `EIO`
    /// elsewhere.
    DeviceRemoved,
}

impl Os {
    #[cfg(windows)]
    fn code(self) -> i32 {
        match self {
            Self::DiskFull => 112,
            Self::AccessDenied => 5,
            Self::DeviceRemoved => 1167,
        }
    }

    #[cfg(not(windows))]
    fn code(self) -> i32 {
        match self {
            Self::DiskFull => 28,
            Self::AccessDenied => 13,
            Self::DeviceRemoved => 5,
        }
    }

    fn error(self) -> io::Error {
        io::Error::from_raw_os_error(self.code())
    }

    /// The kind the standard library gives the raw code, where it has one.
    fn kind(self) -> Option<io::ErrorKind> {
        match self {
            Self::DiskFull => Some(io::ErrorKind::StorageFull),
            Self::AccessDenied => Some(io::ErrorKind::PermissionDenied),
            Self::DeviceRemoved => None,
        }
    }
}

/// Where a [`Faulty`] sink fails first.
#[derive(Debug, Clone, Copy)]
enum Fault {
    /// The write that would pass byte `at` writes up to it, and the next
    /// one fails.
    WriteAt { at: u64, error: Os },
    /// The `nth` sync (from 1) fails.
    SyncNth { nth: u64, error: Os },
    /// The first sync started once `covering` bytes were written fails.
    SyncCovering { covering: u64, error: Os },
    /// A rewrite reaching further back than `beyond` bytes from the end
    /// fails.
    FarRewrite { beyond: u64, error: Os },
}

/// What a [`Faulty`] sink saw.
#[derive(Debug, Default, Clone, Copy)]
struct State {
    /// Bytes in the file.
    written: u64,
    /// Bytes on stable storage: the file's length when the last successful
    /// sync started.
    synced: u64,
    /// Syncs started, failed ones included.
    syncs: u64,
    /// The error every operation gives once the sink has failed.
    failed: Option<Os>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A sync of a [`Faulty`] sink, through its own handle or another.
fn sync_with(
    state: &Mutex<State>,
    fault: Fault,
    sync: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let covered = {
        let mut state = lock(state);
        if let Some(error) = state.failed {
            return Err(error.error());
        }
        state.syncs += 1;
        let fails = match fault {
            Fault::SyncNth { nth, error } if state.syncs == nth => Some(error),
            Fault::SyncCovering { covering, error } if state.written >= covering => Some(error),
            _ => None,
        };
        if let Some(error) = fails {
            state.failed = Some(error);
            return Err(error.error());
        }
        state.written
    };
    sync()?;
    let mut state = lock(state);
    state.synced = state.synced.max(covered);
    Ok(())
}

/// The file of a recording, failing as `fault` says.
#[derive(Debug)]
struct Faulty {
    file: RecordingFile,
    fault: Fault,
    state: Arc<Mutex<State>>,
    /// Whether it offers a handle to sync from the durability thread, as
    /// the file of a recording does.
    handle: bool,
}

impl Write for Faulty {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut state = lock(&self.state);
        if let Some(error) = state.failed {
            return Err(error.error());
        }
        let mut len = buf.len();
        if let Fault::WriteAt { at, error } = self.fault {
            let room = at.saturating_sub(state.written);
            if len as u64 > room {
                if room == 0 {
                    state.failed = Some(error);
                    return Err(error.error());
                }
                len = usize::try_from(room).unwrap();
            }
        }
        let count = self.file.write(&buf[..len])?;
        state.written += count as u64;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(error) = lock(&self.state).failed {
            return Err(error.error());
        }
        self.file.flush()
    }
}

impl SyncWrite for Faulty {
    fn sync_data(&mut self) -> io::Result<()> {
        let file = &mut self.file;
        sync_with(&self.state, self.fault, || file.sync_data())
    }

    fn sync_handle(&self) -> io::Result<Option<Box<dyn DataSync>>> {
        if !self.handle {
            return Ok(None);
        }
        let inner = self.file.sync_handle()?.expect("a recording file has one");
        Ok(Some(Box::new(FaultySync {
            inner,
            fault: self.fault,
            state: Arc::clone(&self.state),
        })))
    }

    fn can_rewrite(&self) -> bool {
        true
    }

    fn rewrite_behind(&mut self, distance: u64, bytes: &[u8]) -> io::Result<()> {
        let mut state = lock(&self.state);
        if let Some(error) = state.failed {
            return Err(error.error());
        }
        if let Fault::FarRewrite { beyond, error } = self.fault {
            if distance > beyond {
                state.failed = Some(error);
                return Err(error.error());
            }
        }
        self.file.rewrite_behind(distance, bytes)
    }
}

/// The second handle of a [`Faulty`] sink.
#[derive(Debug)]
struct FaultySync {
    inner: Box<dyn DataSync>,
    fault: Fault,
    state: Arc<Mutex<State>>,
}

impl DataSync for FaultySync {
    fn sync_data(&mut self) -> io::Result<()> {
        let inner = &mut self.inner;
        sync_with(&self.state, self.fault, || inner.sync_data())
    }
}

/// The containers of the cases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Fmp4,
    Mkv,
}

/// What a faulty recording did.
#[derive(Debug)]
struct Outcome {
    report: MuxLoopReport,
    state: State,
}

impl Outcome {
    /// The loop stopped with `error`, as the OS gave it.
    fn failed_with(&self, error: Os) {
        match &self.report.exit {
            MuxLoopExit::Failed(MuxError::Io(found)) => {
                assert_eq!(found.raw_os_error(), Some(error.code()), "{found}");
                if let Some(kind) = error.kind() {
                    assert_eq!(found.kind(), kind, "{found}");
                }
            }
            other => panic!("expected a failure with {error:?}, got {other:?}"),
        }
    }
}

fn mode(handle: bool) -> &'static str {
    if handle {
        "durability_thread"
    } else {
        "mux_thread"
    }
}

/// Record `frames` frames of `kind` as `name` in `dir` through the real
/// mux loop, journaled, the file failing as `fault` says.
fn record_faulty(
    dir: &Path,
    name: &str,
    kind: Kind,
    frames: i64,
    fault: Fault,
    handle: bool,
) -> Outcome {
    let media = dir.join(name);
    let state = Arc::new(Mutex::new(State::default()));
    let sink = Faulty {
        file: create_recording_file(&media).unwrap(),
        fault,
        state: Arc::clone(&state),
        handle,
    };
    let header = JournalHeader {
        session: 7,
        media: name.into(),
        container: match kind {
            Kind::Fmp4 => "fmp4",
            Kind::Mkv => "mkv",
        }
        .into(),
    };
    let journal = create_journal_file(&media, &header).unwrap();
    let writer: Box<dyn ContainerWriter> = match kind {
        Kind::Fmp4 => Box::new(Fmp4Writer::new(sink, track_for_tests(), FRAGMENT).unwrap()),
        Kind::Mkv => Box::new(
            MatroskaWriter::new(
                sink,
                MatroskaFlavor::Matroska,
                vec![TrackConfig::Video(track_for_tests())],
                CLUSTER,
            )
            .unwrap(),
        ),
    };
    let (send, packets) = unbounded();
    // On the durability thread, packets come at a steady pace, as from an
    // encoder, so syncs and writes interleave; all at once, every
    // checkpoint but the last could be coalesced.
    let feeder = std::thread::spawn(move || {
        for index in 0..frames {
            if send
                .send(packet_for_tests(index, index % GOP == 0))
                .is_err()
            {
                return;
            }
            if handle {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    });
    // Kept alive: dropping the canceller cancels.
    let (_canceller, cancel) = cancellation_pair();
    let report = run_mux_loop(
        writer,
        0,
        &packets,
        Durability {
            policy: SyncPolicy::EveryCheckpoint,
            journal: Some(Box::new(journal)),
        },
        &cancel,
    );
    // The loop stops at a failure; the rest of the stream is dropped.
    drop(packets);
    feeder.join().unwrap();
    // Syncs ran where the case says.
    assert_eq!(report.durability.asynchronous, handle);
    let state = *lock(&state);
    assert_eq!(fs::metadata(&media).unwrap().len(), state.written);
    Outcome { report, state }
}

/// The fragmented MP4 recording of every case, without a fault.
fn fmp4_reference() -> Recording {
    record(NAME, FRAMES, GOP, End::Finalized)
}

/// The journal of `name`, read back.
fn journal_of(dir: &Path, name: &str) -> JournalState {
    read_journal(&fs::read(journal_path_for(&dir.join(name))).unwrap()).unwrap()
}

/// Bytes the journal says were synced.
fn journaled(journal: &JournalState) -> u64 {
    journal
        .last_durable_checkpoint
        .map_or(0, |checkpoint| checkpoint.committed.bytes_written)
}

/// Checkpoint records of the journal, as lines after the header.
fn checkpoint_records(dir: &Path, name: &str) -> usize {
    let data = fs::read(journal_path_for(&dir.join(name))).unwrap();
    data.split_inclusive(|&byte| byte == b'\n')
        .skip(1)
        .filter(|line| line.windows(12).any(|w| w == b"\"checkpoint\""))
        .count()
}

fn recovery() -> FileRecovery {
    FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    })
}

/// Scan `dir`, which must not change, and return the session of `name`.
fn scan_session(recovery: &FileRecovery, dir: &Path, name: &str) -> SessionScan {
    let before = snapshot(dir);
    let found = recovery.scan(dir, &[]).unwrap();
    assert_same(&before, &snapshot(dir));
    found
        .sessions
        .into_iter()
        .find(|session| session.media_name() == name)
        .unwrap_or_else(|| panic!("no session {name}"))
}

/// Repair `session` to a new file, which must be the only change to
/// `dir`, validate the copy and return its bytes.
fn repair_and_validate(recovery: &FileRecovery, dir: &Path, session: &SessionScan) -> Vec<u8> {
    let (_canceller, cancel) = cancellation_pair();
    let before = snapshot(dir);
    let output = recovery
        .repair(session, RepairExtent::AllComplete, &cancel)
        .unwrap();
    let mut after = snapshot(dir);
    let added = output.output.file_name().unwrap().to_str().unwrap();
    assert!(after.remove(added).is_some(), "the copy was not written");
    assert_same(&before, &after);
    let validation = recovery.validate(session, &output.output, &cancel).unwrap();
    assert!(validation.passed, "{validation}");
    assert!(validation.complete, "{validation}");
    assert_eq!(validation.found.as_ref(), session.recoverable.as_ref());
    fs::read(&output.output).unwrap()
}

/// Scan, repair and validate the fragmented MP4 recording `name`: it holds
/// `expected` (and the journal confirms no more), and its copy is the
/// start of `reference`.
fn recover_prefix(
    dir: &Path,
    name: &str,
    reference: &Recording,
    expected: MuxSummary,
) -> SessionScan {
    let recovery = recovery();
    let session = scan_session(&recovery, dir, name);
    assert!(session.status.is_repairable(), "{name}: {}", session.status);
    let content = session.recoverable.clone().unwrap();
    assert_eq!(
        (
            content.bytes,
            content.fragments,
            content.samples,
            content.duration
        ),
        (
            expected.bytes_written,
            expected.fragments,
            expected.samples,
            expected.duration
        ),
        "{name}"
    );
    if let Some(confirmed) = &session.confirmed {
        assert!(confirmed.bytes <= content.bytes, "{name}");
    }
    let copy = repair_and_validate(&recovery, dir, &session);
    let end = usize::try_from(expected.bytes_written).unwrap();
    assert!(
        copy == reference.media[..end],
        "{name}: the copy is not the start of the recording made without a fault"
    );
    session
}

/// The bytes of fragment `n` (from 1) of `reference`: where its `moof`
/// starts and where its `mdat` ends.
fn fragment(reference: &Recording, n: usize) -> (u64, u64) {
    (
        reference.checkpoints[n - 1].bytes_written,
        reference.checkpoints[n].bytes_written,
    )
}

/// A write fault at `at`: the file holds exactly the bytes before it, and
/// everything up to the last fragment boundary before it is recovered.
fn write_fault(test: &str, at: u64, error: Os) {
    let reference = fmp4_reference();
    for handle in [false, true] {
        let dir = fresh_dir(&format!("faults_{test}_{}", mode(handle)));
        let outcome = record_faulty(
            &dir,
            NAME,
            Kind::Fmp4,
            FRAMES,
            Fault::WriteAt { at, error },
            handle,
        );
        outcome.failed_with(error);
        assert_eq!(outcome.state.written, at);
        let media = fs::read(dir.join(NAME)).unwrap();
        assert!(media == reference.media[..usize::try_from(at).unwrap()]);

        let expected = reference.checkpoint_at(at).unwrap();
        let journal = journal_of(&dir, NAME);
        assert_eq!(journal.finalized, None);
        // The journal never claims more than was synced.
        assert!(journaled(&journal) <= outcome.state.synced);
        if !handle {
            // Each checkpoint was synced and journaled before the next
            // write: the journal vouches for every fragment written.
            assert_eq!(journaled(&journal), expected.bytes_written);
        }
        let session = recover_prefix(&dir, NAME, &reference, expected);
        assert_eq!(
            session
                .confirmed
                .as_ref()
                .map_or(0, |content| content.bytes),
            journaled(&journal)
        );
    }
}

#[test]
fn a_full_disk_mid_fragment_keeps_every_fragment_before_it() {
    let reference = fmp4_reference();
    // Halfway through fragment 12: its first half reaches the file.
    let (start, end) = fragment(&reference, 12);
    write_fault("disk_full", start + (end - start) / 2, Os::DiskFull);
}

#[test]
fn a_permission_lost_on_write_keeps_every_fragment_before_it() {
    let reference = fmp4_reference();
    // Right at the start of fragment 9: nothing of it is written.
    let (start, _) = fragment(&reference, 9);
    write_fault("write_denied", start, Os::AccessDenied);
}

#[test]
fn an_unplugged_drive_keeps_every_fragment_written_before() {
    let reference = fmp4_reference();
    // Inside the `moof` of fragment 16.
    let (start, _) = fragment(&reference, 16);
    write_fault("unplugged", start + 9, Os::DeviceRemoved);
}

#[test]
fn a_permission_lost_on_sync_keeps_the_file_and_journals_only_what_was_synced() {
    let reference = fmp4_reference();
    // Syncs on the mux thread follow the checkpoints one by one: sync 10
    // is the one of checkpoint 9, the end of fragment 9.
    let dir = fresh_dir("faults_sync_denied_mux_thread");
    let fault = Fault::SyncNth {
        nth: 10,
        error: Os::AccessDenied,
    };
    let outcome = record_faulty(&dir, NAME, Kind::Fmp4, FRAMES, fault, false);
    outcome.failed_with(Os::AccessDenied);
    assert_eq!(outcome.state.syncs, 10);
    let written = reference.checkpoints[9];
    assert_eq!(outcome.state.written, written.bytes_written);
    assert_eq!(outcome.state.synced, reference.checkpoints[8].bytes_written);
    assert_eq!(checkpoint_records(&dir, NAME), 9);
    let journal = journal_of(&dir, NAME);
    assert_eq!(
        journal.last_durable_checkpoint.unwrap().committed,
        reference.checkpoints[8]
    );
    // The file speaks for itself: fragment 9 is whole, though unconfirmed.
    let session = recover_prefix(&dir, NAME, &reference, written);
    assert_eq!(
        session.confirmed.unwrap().bytes,
        reference.checkpoints[8].bytes_written
    );

    // On the durability thread, checkpoints may be coalesced: the first
    // sync covering fragment 9 fails, whichever it is.
    let dir = fresh_dir("faults_sync_denied_durability_thread");
    let covering = reference.checkpoints[9].bytes_written;
    let fault = Fault::SyncCovering {
        covering,
        error: Os::AccessDenied,
    };
    let outcome = record_faulty(&dir, NAME, Kind::Fmp4, FRAMES, fault, true);
    outcome.failed_with(Os::AccessDenied);
    let len = outcome.state.written;
    assert!(len >= covering);
    let media = fs::read(dir.join(NAME)).unwrap();
    assert!(media == reference.media[..usize::try_from(len).unwrap()]);
    let journal = journal_of(&dir, NAME);
    assert!(journaled(&journal) < covering);
    assert!(journaled(&journal) <= outcome.state.synced);
    // One record per successful sync, none after the failure.
    assert_eq!(
        checkpoint_records(&dir, NAME) as u64,
        outcome.state.syncs - 1
    );
    let session = recover_prefix(
        &dir,
        NAME,
        &reference,
        reference.checkpoint_at(len).unwrap(),
    );
    assert_eq!(
        session.confirmed.map_or(0, |content| content.bytes),
        journaled(&journal)
    );
}

/// What a power cut loses of what the OS had not written out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lost {
    /// The file is back to its synced length.
    Cut,
    /// The file keeps its length, its unsynced end reads as zeros.
    Zeroed,
}

/// Tear the last record of the journal next to `media`: the record being
/// written when the power went.
fn tear_last_record(media: &Path) {
    let path = journal_path_for(media);
    let data = fs::read(&path).unwrap();
    let body = &data[..data.len() - 1];
    let last = body
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(0, |at| at + 1);
    let torn = last + (data.len() - last) / 2;
    fs::write(&path, &data[..torn]).unwrap();
}

#[test]
fn a_power_cut_keeps_what_was_synced() {
    let reference = fmp4_reference();
    for handle in [false, true] {
        for lost in [Lost::Cut, Lost::Zeroed] {
            let dir = fresh_dir(&format!("faults_power_{lost:?}_{}", mode(handle)));
            // The power goes halfway through fragment 20: the drive stops
            // taking anything.
            let (start, end) = fragment(&reference, 20);
            let at = start + (end - start) / 2;
            let fault = Fault::WriteAt {
                at,
                error: Os::DeviceRemoved,
            };
            let outcome = record_faulty(&dir, NAME, Kind::Fmp4, FRAMES, fault, handle);
            outcome.failed_with(Os::DeviceRemoved);
            let State {
                written, synced, ..
            } = outcome.state;
            assert!(synced <= written);
            if !handle {
                assert_eq!(synced, start, "synced at the end of fragment 19");
            }

            // What the drive never got is gone.
            let media = dir.join(NAME);
            let file = fs::File::options().write(true).open(&media).unwrap();
            match lost {
                Lost::Cut => file.set_len(synced).unwrap(),
                Lost::Zeroed => {
                    drop(file);
                    let mut data = fs::read(&media).unwrap();
                    data[usize::try_from(synced).unwrap()..].fill(0);
                    fs::write(&media, &data).unwrap();
                }
            }
            // The record being written when the power went is torn; the
            // header was synced before the recording started.
            if checkpoint_records(&dir, NAME) > 0 {
                tear_last_record(&media);
                assert!(journal_of(&dir, NAME).trailing_bytes > 0, "torn");
            }
            let journal = journal_of(&dir, NAME);
            assert!(journaled(&journal) <= synced);

            // A checkpoint of the init segment alone holds no media.
            let media = reference
                .checkpoint_at(synced)
                .filter(|checkpoint| checkpoint.fragments > 0);
            let Some(expected) = media else {
                // Not even the first fragment was synced (the durability
                // thread can lag behind, more so on a loaded machine):
                // nothing can be recovered, and nothing is claimed.
                assert!(handle);
                let session = scan_session(&recovery(), &dir, NAME);
                assert!(!session.status.is_repairable(), "{}", session.status);
                // The journal may confirm the init segment, never media.
                assert!(session
                    .confirmed
                    .is_none_or(|content| content.bytes <= reference.init_len()));
                println!("power cut before the first synced fragment ({lost:?})");
                continue;
            };
            let session = recover_prefix(&dir, NAME, &reference, expected);
            let confirmed = session.confirmed.map_or(0, |content| content.bytes);
            assert_eq!(confirmed, journaled(&journal));
            if lost == Lost::Zeroed && synced == expected.bytes_written {
                assert_eq!(session.stop, Some(StopReason::Unwritten));
            }
        }
    }
}

#[test]
fn a_failed_last_sync_of_a_fragmented_mp4_keeps_the_whole_recording() {
    let reference = fmp4_reference();
    let total = reference.media.len() as u64;
    let last = *reference.checkpoints.last().unwrap();
    for handle in [false, true] {
        let dir = fresh_dir(&format!("faults_last_sync_{}", mode(handle)));
        // The sync made once everything is written fails: the final
        // record is never written.
        let fault = Fault::SyncCovering {
            covering: total,
            error: Os::DeviceRemoved,
        };
        let outcome = record_faulty(&dir, NAME, Kind::Fmp4, FRAMES, fault, handle);
        outcome.failed_with(Os::DeviceRemoved);
        assert!(fs::read(dir.join(NAME)).unwrap() == reference.media);
        let journal = journal_of(&dir, NAME);
        assert_eq!(journal.finalized, None);
        assert!(journaled(&journal) < total);
        if !handle {
            assert_eq!(outcome.state.syncs, reference.checkpoints.len() as u64);
            assert_eq!(
                journal.last_durable_checkpoint.unwrap().committed,
                reference.checkpoints[reference.checkpoints.len() - 2]
            );
        }
        let session = recover_prefix(&dir, NAME, &reference, last);
        // Every byte is whole, but the stop was not clean.
        assert_eq!(session.status, SessionStatus::Whole);
    }
}

/// A Matroska recording without a fault, its bytes and checkpoints.
fn mkv_reference() -> (Vec<u8>, Vec<MuxSummary>) {
    let mut data = Vec::new();
    let mut checkpoints = Vec::new();
    {
        let mut writer = MatroskaWriter::new(
            &mut data,
            MatroskaFlavor::Matroska,
            vec![TrackConfig::Video(track_for_tests())],
            CLUSTER,
        )
        .unwrap();
        for index in 0..FRAMES {
            writer
                .write_packet(0, &packet_for_tests(index, index % GOP == 0))
                .unwrap();
            let checkpoint = writer.checkpoint().committed;
            if checkpoints.last() != Some(&checkpoint) {
                checkpoints.push(checkpoint);
            }
        }
        checkpoints.push(writer.finish().unwrap());
    }
    (data, checkpoints)
}

#[test]
fn a_failed_matroska_finalization_keeps_every_cluster() {
    let (reference, checkpoints) = mkv_reference();
    let total = reference.len() as u64;
    let finished = *checkpoints.last().unwrap();
    // Rewrites further back than this are the finalization's: the
    // `SeekHead`, `Duration` and segment size at the start. A cluster's
    // own size is rewritten from much closer.
    let far = total / 2;
    let widest = checkpoints
        .windows(2)
        .map(|pair| pair[1].bytes_written - pair[0].bytes_written)
        .max()
        .unwrap();
    assert!(widest < far, "clusters of {widest} bytes, far is {far}");
    for handle in [false, true] {
        let dir = fresh_dir(&format!("faults_mkv_finalize_{}", mode(handle)));
        let fault = Fault::FarRewrite {
            beyond: far,
            error: Os::DeviceRemoved,
        };
        let outcome = record_faulty(&dir, "clip.mkv", Kind::Mkv, FRAMES, fault, handle);
        outcome.failed_with(Os::DeviceRemoved);
        // Every cluster and the `Cues` are written; only the header was
        // never filled in.
        let media = fs::read(dir.join("clip.mkv")).unwrap();
        assert_eq!(media.len(), reference.len());
        let last_difference = media
            .iter()
            .zip(&reference)
            .rposition(|(a, b)| a != b)
            .unwrap();
        assert!((last_difference as u64) < total - far);
        let journal = journal_of(&dir, "clip.mkv");
        assert_eq!(journal.finalized, None);
        assert!(journaled(&journal) <= outcome.state.synced);

        let recovery = recovery();
        let session = scan_session(&recovery, &dir, "clip.mkv");
        assert!(session.status.is_repairable(), "{}", session.status);
        let content = session.recoverable.clone().unwrap();
        // The duration is read back from block times in milliseconds,
        // and so is not compared.
        assert_eq!(
            (content.fragments, content.samples),
            (finished.fragments, finished.samples)
        );
        let copy = repair_and_validate(&recovery, &dir, &session);
        // The copy is the recording made without a fault, but for the
        // `Duration`, which the repair rebuilds from block times in
        // milliseconds where the writer used nanoseconds.
        assert_eq!(copy.len(), reference.len());
        let at = duration_payload(&reference);
        let (copied, written) = (float_at(&copy, at), float_at(&reference, at));
        assert!((copied - written).abs() < 1.0, "{copied} ms, {written} ms");
        assert!(copy[..at] == reference[..at] && copy[at + 8..] == reference[at + 8..]);
    }
}

/// Where the 8-byte float payload of the `Duration` element (ID 0x4489)
/// of a Matroska file starts.
fn duration_payload(file: &[u8]) -> usize {
    file.windows(3)
        .position(|window| window == [0x44, 0x89, 0x88])
        .expect("a Duration element")
        + 3
}

/// The big-endian `f64` at `at`.
fn float_at(file: &[u8], at: usize) -> f64 {
    f64::from_be_bytes(file[at..at + 8].try_into().unwrap())
}

/// A small deterministic generator (xorshift64*).
#[derive(Debug)]
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number below `bound` (> 0).
    fn below(&mut self, bound: usize) -> usize {
        usize::try_from(self.next() % bound as u64).unwrap()
    }

    fn byte(&mut self) -> u8 {
        self.next().to_le_bytes()[0]
    }
}

/// `journal` damaged in one of ten ways, chosen by `rng`.
fn damage(journal: &[u8], rng: &mut Rng) -> (&'static str, Vec<u8>) {
    let mut out = journal.to_vec();
    let len = out.len();
    let lines: Vec<&[u8]> = journal.split_inclusive(|&byte| byte == b'\n').collect();
    match rng.below(10) {
        0 => {
            let at = rng.below(len);
            out[at] ^= 1 << rng.below(8);
            ("bit flip", out)
        }
        1 => {
            for _ in 0..=rng.below(8) {
                let at = rng.below(len);
                out[at] = rng.byte();
            }
            ("bytes overwritten", out)
        }
        2 => {
            out.truncate(rng.below(len));
            ("cut", out)
        }
        3 => {
            let at = rng.below(len + 1);
            let garbage: Vec<u8> = (0..=rng.below(64)).map(|_| rng.byte()).collect();
            out.splice(at..at, garbage);
            ("garbage inserted", out)
        }
        4 => {
            let start = rng.below(len);
            let end = (start + 1 + rng.below(80)).min(len);
            out.drain(start..end);
            ("bytes removed", out)
        }
        5 => {
            let from = rng.below(lines.len());
            let to = rng.below(lines.len() + 1);
            let mut lines = lines.clone();
            lines.insert(to, lines[from]);
            ("record repeated", lines.concat())
        }
        6 => {
            let (a, b) = (rng.below(lines.len()), rng.below(lines.len()));
            let mut lines = lines.clone();
            lines.swap(a, b);
            ("records swapped", lines.concat())
        }
        7 => {
            let start = rng.below(len);
            let end = (start + 1 + rng.below(512)).min(len);
            out[start..end].fill(0);
            ("zeroed blocks", out)
        }
        8 => {
            let new_len = rng.below(4096);
            ("garbage", (0..new_len).map(|_| rng.byte()).collect())
        }
        _ => {
            let at = rng.below(lines.len());
            let mut lines = lines.clone();
            lines.remove(at);
            ("record lost", lines.concat())
        }
    }
}

#[test]
fn three_hundred_damaged_journals_never_hide_a_whole_recording() {
    let recording = record("whole.mp4", 45, GOP, End::Finalized);
    let last = *recording.checkpoints.last().unwrap();
    let dir = fresh_dir("faults_journal_fuzz");
    fs::write(dir.join("whole.mp4"), &recording.media).unwrap();
    let journal = journal_path_for(&dir.join("whole.mp4"));
    let recovery = recovery();
    let mut rng = Rng(0x0D15_EA5E_CAFE_F00D);
    let (mut clean, mut copies) = (0, 0);
    for case in 0..300 {
        let (how, damaged) = damage(&recording.journal, &mut rng);
        fs::write(&journal, &damaged).unwrap();
        let session = panic::catch_unwind(AssertUnwindSafe(|| {
            scan_session(&recovery, &dir, "whole.mp4")
        }))
        .unwrap_or_else(|_| panic!("case {case} ({how}): the scan panicked or wrote"));
        // The file speaks for itself, whatever its journal says.
        assert!(
            matches!(session.status, SessionStatus::Clean | SessionStatus::Whole),
            "case {case} ({how}): {}",
            session.status
        );
        let content = session.recoverable.as_ref().unwrap();
        assert_eq!(
            (content.bytes, content.fragments, content.samples),
            (last.bytes_written, last.fragments, last.samples),
            "case {case} ({how})"
        );
        assert_eq!(session.stop, Some(StopReason::EndOfFile), "case {case}");
        if let Some(confirmed) = &session.confirmed {
            assert!(confirmed.bytes <= content.bytes, "case {case} ({how})");
        }
        // Every tenth copy of a recording not stopped cleanly is made and
        // checked too (a clean one needs no copy).
        if session.status == SessionStatus::Clean {
            clean += 1;
        }
        if case % 10 == 0 && session.status == SessionStatus::Whole {
            copies += 1;
            let copy = repair_and_validate(&recovery, &dir, &session);
            assert!(copy == recording.media, "case {case} ({how})");
            for entry in fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.to_string_lossy().contains(".recovered") {
                    fs::remove_file(path).unwrap();
                }
            }
        }
    }
    println!("{clean} damaged journals still vouched for a clean stop, {copies} copies made");
    assert!(copies > 0 && clean < 300);
}

/// Set for the child process of the killed-process test: the folder to
/// record in.
const CHILD_DIR: &str = "OPENRECORD_FAULTS_CHILD_DIR";
/// Frames the child would record if never killed: 60 s.
const CHILD_FRAMES: i64 = 1_800;

/// The child of [`a_killed_recording_process_keeps_its_journaled_fragments`]:
/// records in real time, as the app does, until it is killed. Does nothing
/// in a normal run.
#[test]
fn child_records_until_killed() {
    let Some(dir) = std::env::var_os(CHILD_DIR) else {
        return;
    };
    let media = Path::new(&dir).join(NAME);
    let file = create_recording_file(&media).unwrap();
    let header = JournalHeader {
        session: 7,
        media: NAME.into(),
        container: "fmp4".into(),
    };
    let journal = create_journal_file(&media, &header).unwrap();
    let writer = Fmp4Writer::new(file, track_for_tests(), FRAGMENT).unwrap();
    let (send, packets) = unbounded();
    let feeder = std::thread::spawn(move || {
        for index in 0..CHILD_FRAMES {
            if send
                .send(packet_for_tests(index, index % GOP == 0))
                .is_err()
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(33));
        }
    });
    let (_canceller, cancel) = cancellation_pair();
    run_mux_loop(
        Box::new(writer),
        0,
        &packets,
        Durability {
            policy: SyncPolicy::EveryCheckpoint,
            journal: Some(Box::new(journal)),
        },
        &cancel,
    );
    feeder.join().unwrap();
}

#[test]
fn a_killed_recording_process_keeps_its_journaled_fragments() {
    let dir = fresh_dir("faults_killed");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "child_records_until_killed",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_DIR, &dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    // Wait for 8 fragments to be synced and journaled, then kill it.
    let journal_path = journal_path_for(&dir.join(NAME));
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            panic!("the child stopped by itself: {status}");
        }
        let fragments = fs::read(&journal_path)
            .ok()
            .and_then(|data| read_journal(&data).ok())
            .and_then(|journal| journal.last_durable_checkpoint)
            .map_or(0, |checkpoint| checkpoint.committed.fragments);
        if fragments >= 8 {
            break;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the child journaled {fragments} fragments in 60 s");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    child.kill().unwrap();
    let status = child.wait().unwrap();
    assert!(!status.success(), "the child was killed");

    let reference = record(NAME, CHILD_FRAMES, GOP, End::Finalized);
    let media = fs::read(dir.join(NAME)).unwrap();
    let len = media.len() as u64;
    // A killed process loses nothing the OS took: the file is exactly what
    // was written, the start of the same recording made in one go.
    assert!(media == reference.media[..media.len()]);
    let journal = journal_of(&dir, NAME);
    assert_eq!(journal.finalized, None);
    assert!(journal.last_durable_checkpoint.unwrap().committed.fragments >= 8);
    assert!(journaled(&journal) <= len);
    let expected = reference.checkpoint_at(len).unwrap();
    let session = recover_prefix(&dir, NAME, &reference, expected);
    assert_eq!(
        session.confirmed.map_or(0, |content| content.bytes),
        journaled(&journal)
    );
}
