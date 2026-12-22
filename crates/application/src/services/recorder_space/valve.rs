//! The emergency reserve for a write that finds the volume full
//! (ADR-0084, `TASK.md` 8.5).
//!
//! The watch reads free space every 2 seconds. Another program can fill
//! the disk faster than that, and the muxer's next write then fails with
//! a full volume before any read has seen it fall. A [`SpaceValve`]
//! stands between the muxer and its file and journal: on such a write it
//! gives the reserve back at once, writes again in the room the reserve
//! held, and wakes the watch, which stops the recording. The muxer then
//! finishes its last fragment and its index in that room and the file is
//! kept, as on a stop at the critical level.
//!
//! When there is no reserve to give back, or the second write fails
//! too, the error goes to the muxer as before: the recording ends on its
//! own and its journal lets the recovery copy its complete fragments to
//! a new file. Nothing here truncates or rewrites what was written.

use std::fmt;
use std::io::{self, IoSlice, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crossbeam_channel::{bounded, Receiver, Sender};
use tracing::warn;

use super::lock;
use crate::ports::muxing::{Checkpoint, DataSync, MuxSink, MuxSummary, SyncWrite};
use crate::ports::recovery::RecoveryJournal;
use crate::services::disk_space_monitor::DiskSpaceMonitor;
use crate::services::recording::RecordingOutput;

/// Whether `error` says the volume, or the user's quota on it, is full.
#[must_use]
pub fn is_full(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
    )
}

struct Shared {
    /// The monitor of the recorder this valve belongs to; `None` until a
    /// [`super::SpaceWatchedRecorder`] takes the valve.
    monitor: Mutex<Option<Arc<Mutex<DiskSpaceMonitor>>>>,
    /// A full write got the reserve back since the last start.
    opened: AtomicBool,
    wake: Sender<()>,
    woken: Receiver<()>,
}

/// Gives the reserve of a [`super::SpaceWatchedRecorder`] back to the
/// writes of its recordings when they find the volume full. Clones share
/// one valve: the composition root gives one to the launcher, which
/// passes the outputs it creates through [`SpaceValve::back`], and the
/// same to the recorder ([`super::SpaceWatchedRecorder::with_valve`]).
#[derive(Clone)]
pub struct SpaceValve {
    shared: Arc<Shared>,
}

impl fmt::Debug for SpaceValve {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpaceValve")
            .field("opened", &self.opened())
            .finish_non_exhaustive()
    }
}

impl Default for SpaceValve {
    fn default() -> Self {
        Self::new()
    }
}

impl SpaceValve {
    /// A valve that holds no reserve until a recorder takes it.
    #[must_use]
    pub fn new() -> Self {
        let (wake, woken) = bounded(1);
        Self {
            shared: Arc::new(Shared {
                monitor: Mutex::new(None),
                opened: AtomicBool::new(false),
                wake,
                woken,
            }),
        }
    }

    /// `output`, its file and journal writing on through the reserve's
    /// room when the volume is full.
    #[must_use]
    pub fn back(&self, output: RecordingOutput) -> RecordingOutput {
        RecordingOutput {
            sink: self.back_sink(output.sink),
            journal: output.journal.map(|journal| self.back_journal(journal)),
        }
    }

    /// `sink`, writing on through the reserve's room when the volume is
    /// full.
    #[must_use]
    pub fn back_sink(&self, sink: MuxSink) -> MuxSink {
        Box::new(BackedSink {
            inner: sink,
            valve: self.clone(),
        })
    }

    /// `journal`, recording on through the reserve's room when the volume
    /// is full.
    #[must_use]
    pub fn back_journal(&self, journal: Box<dyn RecoveryJournal>) -> Box<dyn RecoveryJournal> {
        Box::new(BackedJournal {
            inner: journal,
            valve: self.clone(),
        })
    }

    /// Whether a full write got the reserve back since the last start.
    #[must_use]
    pub fn opened(&self) -> bool {
        self.shared.opened.load(Ordering::SeqCst)
    }

    /// Belong to the recorder watching with `monitor`.
    pub(super) fn bind(&self, monitor: Arc<Mutex<DiskSpaceMonitor>>) {
        *lock(&self.shared.monitor) = Some(monitor);
    }

    /// A new recording starts: forget the last one's full write.
    pub(super) fn reset(&self) {
        self.shared.opened.store(false, Ordering::SeqCst);
        while self.shared.woken.try_recv().is_ok() {}
    }

    /// Where the watch learns of a full write.
    pub(super) fn woken(&self) -> Receiver<()> {
        self.shared.woken.clone()
    }

    /// A write found the volume full: give the reserve back and wake the
    /// watch. Whether the reserve was given back now, so a second write
    /// may succeed.
    fn open(&self) -> bool {
        let monitor = lock(&self.shared.monitor).clone();
        let given = monitor.is_some_and(|monitor| lock(&monitor).give_back());
        if given {
            warn!("the disk is full: the emergency reserve is given back to finish the recording");
            self.shared.opened.store(true, Ordering::SeqCst);
            // A wake already waiting says the same.
            let _ = self.shared.wake.try_send(());
        } else {
            warn!("the disk is full and no emergency reserve is held");
        }
        given
    }

    /// `write`, once more after the reserve was given back when it found
    /// the volume full.
    fn retry<T>(&self, mut write: impl FnMut() -> io::Result<T>) -> io::Result<T> {
        match write() {
            Err(error) if is_full(&error) && self.open() => write(),
            other => other,
        }
    }
}

/// A sink whose full writes get the reserve back. A failed write wrote
/// nothing (`Write::write`), so writing the same bytes again is safe.
struct BackedSink {
    inner: MuxSink,
    valve: SpaceValve,
}

impl Write for BackedSink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let inner = &mut self.inner;
        self.valve.retry(|| inner.write(bytes))
    }

    fn write_vectored(&mut self, bytes: &[IoSlice<'_>]) -> io::Result<usize> {
        let inner = &mut self.inner;
        self.valve.retry(|| inner.write_vectored(bytes))
    }

    fn flush(&mut self) -> io::Result<()> {
        let inner = &mut self.inner;
        self.valve.retry(|| inner.flush())
    }
}

impl SyncWrite for BackedSink {
    // A sync that failed may have lost what it was pushing: never
    // retried, the muxer is told.
    fn sync_data(&mut self) -> io::Result<()> {
        self.inner.sync_data()
    }

    fn sync_handle(&self) -> io::Result<Option<Box<dyn DataSync>>> {
        self.inner.sync_handle()
    }

    fn can_rewrite(&self) -> bool {
        self.inner.can_rewrite()
    }

    fn rewrite_behind(&mut self, distance: u64, bytes: &[u8]) -> io::Result<()> {
        let inner = &mut self.inner;
        self.valve.retry(|| inner.rewrite_behind(distance, bytes))
    }
}

/// A journal whose full writes get the reserve back.
struct BackedJournal {
    inner: Box<dyn RecoveryJournal>,
    valve: SpaceValve,
}

impl fmt::Debug for BackedJournal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BackedJournal")
            .field("inner", &self.inner)
            .finish_non_exhaustive()
    }
}

impl RecoveryJournal for BackedJournal {
    fn checkpoint(&mut self, checkpoint: &Checkpoint, durable: bool) -> io::Result<()> {
        let inner = &mut self.inner;
        self.valve.retry(|| inner.checkpoint(checkpoint, durable))
    }

    fn finalize(&mut self, summary: &MuxSummary, durable: bool) -> io::Result<()> {
        let inner = &mut self.inner;
        self.valve.retry(|| inner.finalize(summary, durable))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::volume_space::VolumeSpace;
    use crate::services::disk_space_monitor::DiskSpaceSettings;
    use crate::stand_ins::{InMemoryEmergencyReserve, InMemoryVolumeSpace};
    use std::path::Path;

    const GIB: u64 = 1024 * 1024 * 1024;

    /// A file on a volume that is full while the reserve is held: what it
    /// takes is what the reserve gives back.
    struct Volume {
        reserves: InMemoryEmergencyReserve,
        written: Arc<Mutex<Vec<u8>>>,
    }

    impl Write for Volume {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.reserves.held() > 0 {
                return Err(io::Error::from(io::ErrorKind::StorageFull));
            }
            lock(&self.written).extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl SyncWrite for Volume {
        fn sync_data(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[derive(Debug, Default)]
    struct Journal {
        tries: u32,
        records: u32,
        full_first: bool,
    }

    impl RecoveryJournal for Journal {
        fn checkpoint(&mut self, _: &Checkpoint, _: bool) -> io::Result<()> {
            self.tries += 1;
            if self.full_first && self.tries == 1 {
                return Err(io::Error::from(io::ErrorKind::QuotaExceeded));
            }
            self.records += 1;
            Ok(())
        }

        fn finalize(&mut self, _: &MuxSummary, _: bool) -> io::Result<()> {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        }
    }

    fn monitor(reserves: &InMemoryEmergencyReserve) -> Arc<Mutex<DiskSpaceMonitor>> {
        let probe = Arc::new(InMemoryVolumeSpace::new(Ok(VolumeSpace {
            available: 100 * GIB,
            total: 1024 * GIB,
        })));
        let mut monitor = DiskSpaceMonitor::new(
            probe,
            Arc::new(reserves.clone()),
            DiskSpaceSettings::DEFAULT,
        )
        .unwrap();
        monitor.start(Path::new("recordings"), 0).unwrap();
        Arc::new(Mutex::new(monitor))
    }

    #[test]
    fn only_a_full_volume_or_quota_counts_as_full() {
        assert!(is_full(&io::Error::from(io::ErrorKind::StorageFull)));
        assert!(is_full(&io::Error::from(io::ErrorKind::QuotaExceeded)));
        assert!(!is_full(&io::Error::from(io::ErrorKind::PermissionDenied)));
        assert!(!is_full(&io::Error::other("disk gone")));
    }

    #[test]
    fn a_full_write_gets_the_reserve_back_and_is_written_once() {
        let reserves = InMemoryEmergencyReserve::new();
        let valve = SpaceValve::new();
        valve.bind(monitor(&reserves));
        assert!(reserves.held() > 0);
        let written = Arc::default();
        let mut sink = valve.back_sink(Box::new(Volume {
            reserves: reserves.clone(),
            written: Arc::clone(&written),
        }));
        sink.write_all(b"last fragment").unwrap();
        assert_eq!(&*lock(&written), b"last fragment", "written once");
        assert_eq!(reserves.held(), 0, "the reserve was given back");
        assert!(valve.opened());
        assert!(valve.woken().try_recv().is_ok(), "the watch is woken");
        sink.write_all(b" and its index").unwrap();
        assert_eq!(&*lock(&written), b"last fragment and its index");
        assert!(valve.woken().try_recv().is_err(), "woken once");

        // The next recording starts with the valve shut.
        valve.reset();
        assert!(!valve.opened());
    }

    #[test]
    fn without_a_reserve_the_full_write_fails_as_it_did() {
        let reserves = InMemoryEmergencyReserve::new();
        // Never taken by a recorder: nothing to give back.
        let valve = SpaceValve::new();
        let other = InMemoryEmergencyReserve::new();
        let _held = monitor(&other);
        let mut sink = valve.back_sink(Box::new(Volume {
            reserves: other.clone(),
            written: Arc::default(),
        }));
        let error = sink.write_all(b"fragment").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::StorageFull);
        assert!(!valve.opened());

        // Taken, but the reserve was already given back: the same.
        let held = monitor(&reserves);
        assert!(lock(&held).give_back());
        valve.bind(held);
        let mut sink = valve.back_sink(Box::new(Volume {
            reserves: other,
            written: Arc::default(),
        }));
        assert_eq!(
            sink.write_all(b"fragment").unwrap_err().kind(),
            io::ErrorKind::StorageFull
        );
        assert!(!valve.opened());
    }

    #[test]
    fn a_full_journal_record_is_written_after_the_reserve_is_given_back() {
        let reserves = InMemoryEmergencyReserve::new();
        let valve = SpaceValve::new();
        valve.bind(monitor(&reserves));
        let mut journal = valve.back_journal(Box::new(Journal {
            full_first: true,
            ..Journal::default()
        }));
        journal.checkpoint(&Checkpoint::default(), true).unwrap();
        assert_eq!(reserves.held(), 0);
        assert!(valve.opened());
        // Other errors are not retried and keep their kind.
        let error = journal.finalize(&MuxSummary::default(), true).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert!(format!("{journal:?}").contains("records: 1"));
    }

    #[test]
    fn the_output_of_a_recording_is_backed_whole() {
        let reserves = InMemoryEmergencyReserve::new();
        let valve = SpaceValve::new();
        valve.bind(monitor(&reserves));
        let written = Arc::default();
        let output = valve.back(RecordingOutput {
            sink: Box::new(Volume {
                reserves: reserves.clone(),
                written: Arc::clone(&written),
            }),
            journal: Some(Box::new(Journal::default())),
        });
        let RecordingOutput { mut sink, journal } = output;
        assert!(journal.is_some());
        assert!(!sink.can_rewrite());
        sink.write_all(b"init").unwrap();
        assert_eq!(&*lock(&written), b"init");
    }
}
