//! Muxer thread: writes encoded packets into a container until the packet
//! stream closes (ADR-0010, ADR-0011), syncing and journaling its
//! checkpoints (ADR-0013).
//!
//! When the container's sink offers a handle to sync through from another
//! thread ([`ContainerWriter::sync_handle`]) and the policy syncs, syncs and
//! journal records run on a durability thread instead (ADR-0051): the mux
//! thread hands it the newest checkpoint and goes back to writing. One sync
//! is in flight at most; a checkpoint reached meanwhile replaces the one
//! still waiting, so the thread syncs and journals the newest only. A record
//! is written after the sync it relies on has returned, and covers only what
//! was written before that sync started.
//!
//! Every packet passes a [`TimestampGuard`] before the writer: a packet
//! whose timestamps the writer would refuse is left out, counted and
//! logged, instead of stopping the loop and failing the recording
//! (ADR-0100).

pub mod timestamp_guard;

use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{bounded, select, Receiver};
use tracing::{debug, warn};

use crate::cancellation::CancellationToken;
use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::{
    Checkpoint, ContainerWriter, DataSync, MuxError, MuxSummary, TrackIndex,
};
use crate::ports::recovery::RecoveryJournal;
use timestamp_guard::TimestampGuard;

/// Name of the thread that syncs and journals for a mux loop.
pub const DURABILITY_THREAD_NAME: &str = "openrecord-durability";

/// When the mux thread pushes written data to stable storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncPolicy {
    /// Never sync. A process crash keeps what was written; a power cut may
    /// lose anything the OS had not written out yet.
    Never,
    /// Sync the container at every checkpoint, before journaling it.
    EveryCheckpoint,
    /// Sync at a checkpoint once this long has passed since the last sync,
    /// and always when the container is finished.
    AtMostEvery(Duration),
}

/// How a mux loop makes its output durable.
#[derive(Debug)]
pub struct Durability {
    /// When to sync the container.
    pub policy: SyncPolicy,
    /// Where to record checkpoints, if anywhere.
    pub journal: Option<Box<dyn RecoveryJournal>>,
}

impl Durability {
    /// No sync, no journal.
    #[must_use]
    pub fn none() -> Self {
        Self {
            policy: SyncPolicy::Never,
            journal: None,
        }
    }
}

/// What durability did and what it cost.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DurabilityStats {
    /// Checkpoints reached: the init segment, each fragment, the finish.
    pub checkpoints: u64,
    /// Checkpoints replaced by a newer one while a sync was in flight:
    /// neither synced nor journaled on their own (ADR-0051).
    pub checkpoints_coalesced: u64,
    /// Syncs of the container.
    pub syncs: u64,
    /// Time spent syncing the container, in total.
    pub sync_total: Duration,
    /// Longest single sync of the container.
    pub sync_max: Duration,
    /// Journal records written (checkpoints and the final record).
    pub journal_records: u64,
    /// Time spent writing (and syncing) journal records, in total.
    pub journal_total: Duration,
    /// Longest single journal record.
    pub journal_max: Duration,
    /// Whether syncs and records ran on the durability thread rather than
    /// on the mux thread.
    pub asynchronous: bool,
}

/// Checkpoint bookkeeping of a running mux loop.
#[derive(Debug)]
pub(crate) struct Durable {
    policy: SyncPolicy,
    /// The journal, while syncs and records run on the mux thread.
    journal: Option<Box<dyn RecoveryJournal>>,
    /// The durability thread, when they run there.
    worker: Option<Worker>,
    pub(crate) stats: DurabilityStats,
    /// Bytes of the last checkpoint seen.
    checkpointed: u64,
    /// Bytes known to be on stable storage (mux thread only).
    synced: u64,
    /// When the last sync was done or handed over.
    last_sync: Option<Instant>,
}

fn timed<T>(
    total: &mut Duration,
    max: &mut Duration,
    work: impl FnOnce() -> Result<T, MuxError>,
) -> Result<T, MuxError> {
    let started = Instant::now();
    let result = work();
    let elapsed = started.elapsed();
    *total += elapsed;
    *max = (*max).max(elapsed);
    result
}

impl Durable {
    /// Bookkeeping for `writer`: on a durability thread when the policy
    /// syncs and the writer's sink offers a handle to sync through, on the
    /// mux thread otherwise.
    pub(crate) fn new(durability: Durability, writer: &dyn ContainerWriter) -> Self {
        let Durability { policy, journal } = durability;
        let mut durable = Self {
            policy,
            journal,
            worker: None,
            stats: DurabilityStats::default(),
            checkpointed: 0,
            synced: 0,
            last_sync: None,
        };
        if policy == SyncPolicy::Never {
            return durable;
        }
        let sync = match writer.sync_handle() {
            Ok(Some(sync)) => sync,
            Ok(None) => return durable,
            Err(error) => {
                warn!(%error, "no handle to sync from another thread; syncing on the mux thread");
                return durable;
            }
        };
        let tools = Tools {
            sync,
            journal: durable.journal.take(),
            policy,
            stats: DurabilityStats::default(),
            synced: 0,
        };
        match Worker::spawn(tools) {
            Ok(worker) => {
                durable.worker = Some(worker);
                durable.stats.asynchronous = true;
            }
            Err(failed) => {
                let (error, tools) = *failed;
                warn!(%error, "no durability thread; syncing on the mux thread");
                durable.journal = tools.journal;
            }
        }
        durable
    }

    fn sync(&mut self, writer: &mut dyn ContainerWriter, bytes: u64) -> Result<(), MuxError> {
        timed(&mut self.stats.sync_total, &mut self.stats.sync_max, || {
            writer.sync()
        })?;
        self.stats.syncs += 1;
        self.synced = bytes;
        self.last_sync = Some(Instant::now());
        Ok(())
    }

    /// Sync and journal the writer's checkpoint if it moved, or hand it to
    /// the durability thread. Fails with the durability thread's failure.
    pub(crate) fn advance(
        &mut self,
        writer: &mut dyn ContainerWriter,
        last: bool,
    ) -> Result<(), MuxError> {
        let checkpoint = writer.checkpoint();
        let bytes = checkpoint.committed.bytes_written;
        if bytes <= self.checkpointed {
            return self.worker.as_ref().map_or(Ok(()), Worker::check);
        }
        self.stats.checkpoints += 1;
        let due = match self.policy {
            SyncPolicy::Never => false,
            SyncPolicy::EveryCheckpoint => true,
            SyncPolicy::AtMostEvery(interval) => {
                last || self.last_sync.is_none_or(|at| at.elapsed() >= interval)
            }
        };
        self.checkpointed = bytes;
        if let Some(worker) = &self.worker {
            if due {
                self.last_sync = Some(Instant::now());
            }
            return worker.post(Job {
                checkpoint,
                sync: due,
            });
        }
        if due {
            self.sync(writer, bytes)?;
        }
        self.journal(&checkpoint, due)
    }

    fn journal(&mut self, checkpoint: &Checkpoint, durable: bool) -> Result<(), MuxError> {
        let Some(journal) = self.journal.as_mut() else {
            return Ok(());
        };
        timed(
            &mut self.stats.journal_total,
            &mut self.stats.journal_max,
            || Ok(journal.checkpoint(checkpoint, durable)?),
        )?;
        self.stats.journal_records += 1;
        Ok(())
    }

    /// The container was finished cleanly: sync what is left (unless the
    /// policy never syncs) and write the final journal record. With a
    /// durability thread, wait for it to have done so.
    pub(crate) fn finish(
        &mut self,
        writer: &mut dyn ContainerWriter,
        summary: &MuxSummary,
    ) -> Result<(), MuxError> {
        let advanced = self.advance(writer, true);
        if let Some(mut worker) = self.worker.take() {
            // The final record only after every checkpoint was handed over.
            let (stats, failure) = worker.close(advanced.is_ok().then_some(*summary));
            self.absorb(&stats);
            advanced?;
            return failure.map_or(Ok(()), Err);
        }
        advanced?;
        let bytes = summary.bytes_written;
        if self.policy != SyncPolicy::Never && self.synced < bytes {
            self.sync(writer, bytes)?;
        }
        let durable = self.synced >= bytes;
        if let Some(journal) = self.journal.as_mut() {
            timed(
                &mut self.stats.journal_total,
                &mut self.stats.journal_max,
                || Ok(journal.finalize(summary, durable)?),
            )?;
            self.stats.journal_records += 1;
        }
        Ok(())
    }

    /// Let the durability thread do what it was handed and wait for it:
    /// its failure, if not reported yet. Nothing to do without one.
    pub(crate) fn close(&mut self) -> Option<MuxError> {
        let mut worker = self.worker.take()?;
        let (stats, failure) = worker.close(None);
        self.absorb(&stats);
        failure
    }

    /// Add what the durability thread did.
    fn absorb(&mut self, worker: &DurabilityStats) {
        let stats = &mut self.stats;
        stats.checkpoints_coalesced += worker.checkpoints_coalesced;
        stats.syncs += worker.syncs;
        stats.sync_total += worker.sync_total;
        stats.sync_max = stats.sync_max.max(worker.sync_max);
        stats.journal_records += worker.journal_records;
        stats.journal_total += worker.journal_total;
        stats.journal_max = stats.journal_max.max(worker.journal_max);
    }
}

/// A checkpoint for the durability thread, synced first when `sync`.
#[derive(Debug)]
struct Job {
    checkpoint: Checkpoint,
    sync: bool,
}

/// Work for the durability thread.
#[derive(Debug)]
enum Task {
    Checkpoint(Job),
    /// The container is finished: sync what is left, write the final
    /// record.
    Finish(MuxSummary),
}

/// What the mux thread hands the durability thread.
#[derive(Debug, Default)]
struct Mailbox {
    /// The newest checkpoint not taken yet.
    next: Option<Job>,
    /// The summary of the finished container.
    finish: Option<MuxSummary>,
    /// Nothing more will come: the thread stops once the mailbox is empty.
    closed: bool,
    /// The thread's failure; it stops after it.
    failure: Option<MuxError>,
    /// Checkpoints replaced before the thread took them.
    coalesced: u64,
}

#[derive(Debug, Default)]
struct Shared {
    mailbox: Mutex<Mailbox>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Mailbox> {
        self.mailbox.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the durability thread owns.
#[derive(Debug)]
struct Tools {
    sync: Box<dyn DataSync>,
    journal: Option<Box<dyn RecoveryJournal>>,
    policy: SyncPolicy,
    stats: DurabilityStats,
    /// Bytes known to be on stable storage.
    synced: u64,
}

impl Tools {
    fn sync(&mut self, bytes: u64) -> Result<(), MuxError> {
        let sync = &mut self.sync;
        timed(&mut self.stats.sync_total, &mut self.stats.sync_max, || {
            Ok(sync.sync_data()?)
        })?;
        self.stats.syncs += 1;
        self.synced = self.synced.max(bytes);
        Ok(())
    }

    fn run(&mut self, task: &Task) -> Result<(), MuxError> {
        match *task {
            Task::Checkpoint(Job { checkpoint, sync }) => {
                // The checkpoint was taken before the sync starts, so the
                // record never claims bytes written during the sync.
                if sync {
                    self.sync(checkpoint.committed.bytes_written)?;
                }
                if let Some(journal) = self.journal.as_mut() {
                    timed(
                        &mut self.stats.journal_total,
                        &mut self.stats.journal_max,
                        || Ok(journal.checkpoint(&checkpoint, sync)?),
                    )?;
                    self.stats.journal_records += 1;
                }
            }
            Task::Finish(summary) => {
                let bytes = summary.bytes_written;
                if self.policy != SyncPolicy::Never && self.synced < bytes {
                    self.sync(bytes)?;
                }
                let durable = self.synced >= bytes;
                if let Some(journal) = self.journal.as_mut() {
                    timed(
                        &mut self.stats.journal_total,
                        &mut self.stats.journal_max,
                        || Ok(journal.finalize(&summary, durable)?),
                    )?;
                    self.stats.journal_records += 1;
                }
            }
        }
        Ok(())
    }
}

/// The durability thread: run what is handed over, the newest checkpoint
/// first, until the mailbox is closed and empty or a task fails.
fn work(shared: &Shared, mut tools: Tools) -> DurabilityStats {
    loop {
        let task = {
            let mut mailbox = shared.lock();
            loop {
                if let Some(job) = mailbox.next.take() {
                    break Task::Checkpoint(job);
                }
                if let Some(summary) = mailbox.finish.take() {
                    break Task::Finish(summary);
                }
                if mailbox.closed {
                    return tools.stats;
                }
                mailbox = shared
                    .wake
                    .wait(mailbox)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        // A panic in a sync or a record is reported like a failure, at the
        // mux thread's next packet (in builds that unwind).
        let ran = panic::catch_unwind(AssertUnwindSafe(|| tools.run(&task))).unwrap_or_else(|_| {
            Err(MuxError::Io(std::io::Error::other(
                "the durability thread panicked",
            )))
        });
        if let Err(error) = ran {
            let mut mailbox = shared.lock();
            mailbox.failure = Some(error);
            mailbox.closed = true;
            mailbox.next = None;
            mailbox.finish = None;
            return tools.stats;
        }
    }
}

/// The durability thread of a mux loop.
#[derive(Debug)]
struct Worker {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<DurabilityStats>>,
}

impl Worker {
    /// Start the thread, then hand it `tools`: when the thread cannot
    /// start, they come back.
    fn spawn(tools: Tools) -> Result<Self, Box<(std::io::Error, Tools)>> {
        let shared = Arc::new(Shared::default());
        let (hand_over, handed) = bounded::<Tools>(1);
        let thread_shared = Arc::clone(&shared);
        let spawned = std::thread::Builder::new()
            .name(DURABILITY_THREAD_NAME.into())
            .spawn(move || match handed.recv() {
                Ok(tools) => work(&thread_shared, tools),
                Err(_) => DurabilityStats::default(),
            });
        let thread = match spawned {
            Ok(thread) => thread,
            Err(error) => return Err(Box::new((error, tools))),
        };
        // The thread waits for the tools, so the channel is open.
        if let Err(unsent) = hand_over.send(tools) {
            let _ = thread.join();
            return Err(Box::new((
                std::io::Error::other("the durability thread stopped at its start"),
                unsent.into_inner(),
            )));
        }
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    /// Hand over a checkpoint, replacing one not taken yet (whose sync
    /// request it keeps). Fails with the thread's failure, once.
    fn post(&self, job: Job) -> Result<(), MuxError> {
        let mut mailbox = self.shared.lock();
        if let Some(error) = mailbox.failure.take() {
            return Err(error);
        }
        let job = match mailbox.next.take() {
            Some(waiting) => {
                mailbox.coalesced += 1;
                Job {
                    sync: job.sync || waiting.sync,
                    ..job
                }
            }
            None => job,
        };
        mailbox.next = Some(job);
        drop(mailbox);
        self.shared.wake.notify_one();
        Ok(())
    }

    /// The thread's failure, once.
    fn check(&self) -> Result<(), MuxError> {
        self.shared.lock().failure.take().map_or(Ok(()), Err)
    }

    /// Let the thread do what it was handed, then `finish` if given, and
    /// wait for it: what it did, and its failure if not reported yet.
    fn close(&mut self, finish: Option<MuxSummary>) -> (DurabilityStats, Option<MuxError>) {
        {
            let mut mailbox = self.shared.lock();
            if !mailbox.closed {
                mailbox.finish = finish;
                mailbox.closed = true;
            }
        }
        self.shared.wake.notify_one();
        let (mut stats, panicked) = match self.thread.take().map(JoinHandle::join) {
            Some(Ok(stats)) => (stats, None),
            Some(Err(_)) => (
                DurabilityStats::default(),
                Some(MuxError::Io(std::io::Error::other(
                    "the durability thread panicked",
                ))),
            ),
            None => (DurabilityStats::default(), None),
        };
        let mut mailbox = self.shared.lock();
        stats.checkpoints_coalesced = mailbox.coalesced;
        (stats, mailbox.failure.take().or(panicked))
    }
}

impl Drop for Worker {
    /// Not closed (the mux thread is unwinding): let the thread finish
    /// what it was handed and stop, without waiting for it.
    fn drop(&mut self) {
        if self.thread.is_some() {
            self.shared.lock().closed = true;
            self.shared.wake.notify_one();
        }
    }
}

/// Why a mux loop stopped.
#[derive(Debug)]
pub enum MuxLoopExit {
    /// The packet stream closed and the container was finished.
    Finished(MuxSummary),
    /// The loop was cancelled. The container was still finished on a best
    /// effort basis, so complete fragments stay readable; `None` when that
    /// failed too.
    Cancelled(Option<MuxSummary>),
    /// Writing failed.
    Failed(MuxError),
}

/// What a mux loop did before it stopped.
#[derive(Debug)]
pub struct MuxLoopReport {
    /// Packets accepted by the writer.
    pub packets_written: u64,
    /// Checkpoints, syncs and journal records, with their cost.
    pub durability: DurabilityStats,
    /// Why the loop stopped.
    pub exit: MuxLoopExit,
}

/// Run [`run_mux_loop`] on a new named thread.
pub fn spawn_mux_loop(
    thread_name: impl Into<String>,
    writer: Box<dyn ContainerWriter>,
    track: TrackIndex,
    packets: Receiver<EncodedPacket>,
    durability: Durability,
    cancel: CancellationToken,
) -> std::io::Result<JoinHandle<MuxLoopReport>> {
    std::thread::Builder::new()
        .name(thread_name.into())
        .spawn(move || run_mux_loop(writer, track, &packets, durability, &cancel))
}

/// Run [`run_guarded_mux_loop`] with `guard` on a new named thread; take
/// the guard's [`handle`](TimestampGuard::handle) first to read its report.
pub fn spawn_guarded_mux_loop(
    thread_name: impl Into<String>,
    writer: Box<dyn ContainerWriter>,
    track: TrackIndex,
    packets: Receiver<EncodedPacket>,
    durability: Durability,
    cancel: CancellationToken,
    mut guard: TimestampGuard,
) -> std::io::Result<JoinHandle<MuxLoopReport>> {
    std::thread::Builder::new()
        .name(thread_name.into())
        .spawn(move || {
            run_guarded_mux_loop(writer, track, &packets, durability, &cancel, &mut guard)
        })
}

/// Write every packet of `track` until the stream closes, then finish the
/// container. Each checkpoint is synced according to the policy, then
/// journaled; a clean finish writes the final journal record. Returns
/// once the last sync and record are done, on the durability thread too.
/// Packets pass a [`TimestampGuard`] with the default bounds.
pub fn run_mux_loop(
    writer: Box<dyn ContainerWriter>,
    track: TrackIndex,
    packets: &Receiver<EncodedPacket>,
    durability: Durability,
    cancel: &CancellationToken,
) -> MuxLoopReport {
    let mut guard = TimestampGuard::default();
    run_guarded_mux_loop(writer, track, packets, durability, cancel, &mut guard)
}

/// [`run_mux_loop`] with the caller's `guard`, whose
/// [`handle`](TimestampGuard::handle) reports what it left out.
pub fn run_guarded_mux_loop(
    mut writer: Box<dyn ContainerWriter>,
    track: TrackIndex,
    packets: &Receiver<EncodedPacket>,
    durability: Durability,
    cancel: &CancellationToken,
    guard: &mut TimestampGuard,
) -> MuxLoopReport {
    let mut durable = Durable::new(durability, &*writer);
    let mut packets_written = 0;
    let exit = loop {
        select! {
            recv(packets) -> message => {
                let Ok(packet) = message else {
                    break match writer.finish() {
                        Ok(summary) => match durable.finish(&mut *writer, &summary) {
                            Ok(()) => MuxLoopExit::Finished(summary),
                            Err(error) => MuxLoopExit::Failed(error),
                        },
                        Err(error) => MuxLoopExit::Failed(error),
                    };
                };
                if !guard.check(track, &packet).writes() {
                    continue;
                }
                if let Err(error) = writer.write_packet(track, &packet) {
                    break MuxLoopExit::Failed(error);
                }
                packets_written += 1;
                if let Err(error) = durable.advance(&mut *writer, false) {
                    break MuxLoopExit::Failed(error);
                }
            }
            recv(cancel.receiver()) -> _ => {
                // Best effort: keep complete fragments readable and journaled,
                // but do not mark the recording finalized.
                let summary = writer.finish().ok();
                if summary.is_some() {
                    if let Err(error) = durable.advance(&mut *writer, true) {
                        warn!(%error, "could not checkpoint a cancelled recording");
                    }
                }
                break MuxLoopExit::Cancelled(summary);
            }
        }
    };
    guard.finish();
    if let Some(error) = durable.close() {
        warn!(%error, "durability failed after the mux loop stopped");
    }
    let durability = durable.stats;
    match &exit {
        MuxLoopExit::Failed(error) => {
            warn!(%error, packets_written, ?durability, "mux loop failed");
        }
        other => debug!(?other, packets_written, ?durability, "mux loop stopped"),
    }
    MuxLoopReport {
        packets_written,
        durability,
        exit,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use bytes::Bytes;
    use crossbeam_channel::{bounded, unbounded, Sender};
    use openrecord_media_core::Timestamp;

    use super::*;
    use crate::cancellation::cancellation_pair;
    use crate::ports::encoding::PacketFraming;

    /// Records what it is asked to write. Each packet is a 10-byte
    /// fragment; finishing adds a 5-byte tail. Syncs go to `ops`; `handle`
    /// is given out once as the handle to sync from another thread.
    #[derive(Debug, Default)]
    struct RecordingWriter {
        written: Arc<Mutex<Vec<i64>>>,
        finished: Arc<Mutex<bool>>,
        fail_on: Option<i64>,
        ops: Arc<Mutex<Vec<String>>>,
        handle: Mutex<Option<Box<dyn DataSync>>>,
        /// Calls of `checkpoint`.
        checkpoints: Arc<AtomicUsize>,
        /// When each `write_packet` started.
        times: Arc<Mutex<Vec<Instant>>>,
    }

    /// Bytes written by a [`RecordingWriter`] with these lists.
    fn bytes_of(written: &Mutex<Vec<i64>>, finished: &Mutex<bool>) -> u64 {
        let fragments = written.lock().unwrap().len() as u64;
        fragments * 10 + if *finished.lock().unwrap() { 5 } else { 0 }
    }

    impl RecordingWriter {
        fn bytes(&self) -> u64 {
            bytes_of(&self.written, &self.finished)
        }
    }

    /// Logs its records into the same `ops` as the writer's syncs.
    #[derive(Debug)]
    struct TestJournal {
        ops: Arc<Mutex<Vec<String>>>,
    }

    impl RecoveryJournal for TestJournal {
        fn checkpoint(&mut self, checkpoint: &Checkpoint, durable: bool) -> std::io::Result<()> {
            let bytes = checkpoint.committed.bytes_written;
            self.ops
                .lock()
                .unwrap()
                .push(format!("checkpoint {bytes} {durable}"));
            Ok(())
        }

        fn finalize(&mut self, summary: &MuxSummary, durable: bool) -> std::io::Result<()> {
            let bytes = summary.bytes_written;
            self.ops
                .lock()
                .unwrap()
                .push(format!("finalize {bytes} {durable}"));
            Ok(())
        }
    }

    impl ContainerWriter for RecordingWriter {
        fn write_packet(
            &mut self,
            _track: TrackIndex,
            packet: &EncodedPacket,
        ) -> Result<(), MuxError> {
            self.times.lock().unwrap().push(Instant::now());
            if Some(packet.pts.ticks) == self.fail_on {
                return Err(MuxError::InvalidPacket("scripted failure".into()));
            }
            self.written.lock().unwrap().push(packet.pts.ticks);
            Ok(())
        }

        fn finish(&mut self) -> Result<MuxSummary, MuxError> {
            *self.finished.lock().unwrap() = true;
            Ok(self.checkpoint().committed)
        }

        fn checkpoint(&self) -> Checkpoint {
            self.checkpoints.fetch_add(1, Ordering::SeqCst);
            Checkpoint {
                committed: MuxSummary {
                    bytes_written: self.bytes(),
                    samples: self.written.lock().unwrap().len() as u64,
                    ..MuxSummary::default()
                },
                keyframe_aligned: true,
            }
        }

        fn sync(&mut self) -> Result<(), MuxError> {
            let bytes = self.bytes();
            self.ops.lock().unwrap().push(format!("sync {bytes}"));
            Ok(())
        }

        fn sync_handle(&self) -> Result<Option<Box<dyn DataSync>>, MuxError> {
            Ok(self.handle.lock().unwrap().take())
        }
    }

    fn packet(ticks: i64) -> EncodedPacket {
        EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::new(),
            pts: Timestamp::new(ticks, 30),
            dts: Timestamp::new(ticks, 30),
            is_keyframe: true,
        }
    }

    fn run(
        writer: RecordingWriter,
        packets: Receiver<EncodedPacket>,
        cancel: CancellationToken,
    ) -> MuxLoopReport {
        run_with(writer, packets, Durability::none(), cancel)
    }

    fn run_with(
        writer: RecordingWriter,
        packets: Receiver<EncodedPacket>,
        durability: Durability,
        cancel: CancellationToken,
    ) -> MuxLoopReport {
        join(spawn_mux_loop("test-mux", Box::new(writer), 0, packets, durability, cancel).unwrap())
    }

    /// The loop's report, waiting 30 s at most.
    fn join(handle: JoinHandle<MuxLoopReport>) -> MuxLoopReport {
        let (done_tx, done_rx) = bounded(1);
        std::thread::spawn(move || {
            let _ = done_tx.send(handle.join().unwrap());
        });
        done_rx.recv_timeout(Duration::from_secs(30)).unwrap()
    }

    #[test]
    fn writes_every_packet_then_finishes_when_the_stream_closes() {
        let writer = RecordingWriter::default();
        let written = Arc::clone(&writer.written);
        let finished = Arc::clone(&writer.finished);
        let (tx, rx) = unbounded();
        for ticks in 0..4 {
            tx.send(packet(ticks)).unwrap();
        }
        drop(tx);
        let (_canceller, token) = cancellation_pair();
        let report = run(writer, rx, token);
        assert_eq!(report.packets_written, 4);
        assert!(matches!(report.exit, MuxLoopExit::Finished(summary) if summary.samples == 4));
        assert_eq!(*written.lock().unwrap(), vec![0, 1, 2, 3]);
        assert!(*finished.lock().unwrap());
    }

    #[test]
    fn a_packet_the_writer_would_refuse_is_left_out_and_counted() {
        let writer = RecordingWriter::default();
        let written = Arc::clone(&writer.written);
        let (tx, rx) = unbounded();
        for ticks in [0, 1, 1, 0, 2, 3] {
            tx.send(packet(ticks)).unwrap();
        }
        drop(tx);
        let guard = TimestampGuard::default();
        let seen = guard.handle();
        let (_canceller, token) = cancellation_pair();
        let handle = spawn_guarded_mux_loop(
            "test-mux",
            Box::new(writer),
            0,
            rx,
            Durability::none(),
            token,
            guard,
        )
        .unwrap();
        let report = join(handle);
        assert!(matches!(report.exit, MuxLoopExit::Finished(summary) if summary.samples == 4));
        assert_eq!(report.packets_written, 4);
        assert_eq!(*written.lock().unwrap(), vec![0, 1, 2, 3]);
        let seen = seen.get();
        assert_eq!(seen.decode_not_increasing, 2);
        assert_eq!(seen.rejected(), 2);
    }

    #[test]
    fn a_write_error_stops_the_loop() {
        let writer = RecordingWriter {
            fail_on: Some(1),
            ..RecordingWriter::default()
        };
        let (tx, rx) = unbounded();
        tx.send(packet(0)).unwrap();
        tx.send(packet(1)).unwrap();
        let (_canceller, token) = cancellation_pair();
        let report = run(writer, rx, token);
        assert_eq!(report.packets_written, 1);
        assert!(matches!(
            report.exit,
            MuxLoopExit::Failed(MuxError::InvalidPacket(_))
        ));
    }

    #[test]
    fn cancellation_still_finishes_the_container() {
        let writer = RecordingWriter::default();
        let finished = Arc::clone(&writer.finished);
        let (_tx, rx) = unbounded::<EncodedPacket>();
        let (canceller, token) = cancellation_pair();
        canceller.cancel();
        let report = run(writer, rx, token);
        assert!(matches!(report.exit, MuxLoopExit::Cancelled(Some(_))));
        assert!(*finished.lock().unwrap());
    }

    /// Three packets then a clean close, under `policy`: the operations
    /// logged by the writer and the journal, and the report.
    fn journaled(policy: SyncPolicy) -> (Vec<String>, MuxLoopReport) {
        let writer = RecordingWriter::default();
        let ops = Arc::clone(&writer.ops);
        let journal = TestJournal {
            ops: Arc::clone(&ops),
        };
        let (tx, rx) = unbounded();
        for ticks in 0..3 {
            tx.send(packet(ticks)).unwrap();
        }
        drop(tx);
        let (_canceller, token) = cancellation_pair();
        let durability = Durability {
            policy,
            journal: Some(Box::new(journal)),
        };
        let report = run_with(writer, rx, durability, token);
        assert!(matches!(report.exit, MuxLoopExit::Finished(_)));
        let ops = ops.lock().unwrap().clone();
        (ops, report)
    }

    #[test]
    fn every_checkpoint_is_synced_before_it_is_journaled() {
        let (ops, report) = journaled(SyncPolicy::EveryCheckpoint);
        assert_eq!(
            ops,
            [
                "sync 10",
                "checkpoint 10 true",
                "sync 20",
                "checkpoint 20 true",
                "sync 30",
                "checkpoint 30 true",
                "sync 35",
                "checkpoint 35 true",
                "finalize 35 true",
            ]
        );
        let stats = report.durability;
        assert_eq!(
            (stats.checkpoints, stats.syncs, stats.journal_records),
            (4, 4, 5)
        );
        assert!(!stats.asynchronous, "the writer offers no sync handle");
    }

    #[test]
    fn without_syncs_the_journal_never_claims_durability() {
        let (ops, report) = journaled(SyncPolicy::Never);
        assert_eq!(
            ops,
            [
                "checkpoint 10 false",
                "checkpoint 20 false",
                "checkpoint 30 false",
                "checkpoint 35 false",
                "finalize 35 false",
            ]
        );
        assert_eq!(report.durability.syncs, 0);
    }

    #[test]
    fn an_interval_policy_skips_syncs_but_always_syncs_the_end() {
        let (ops, _) = journaled(SyncPolicy::AtMostEvery(Duration::from_secs(3600)));
        assert_eq!(
            ops,
            [
                "sync 10",
                "checkpoint 10 true",
                "checkpoint 20 false",
                "checkpoint 30 false",
                "sync 35",
                "checkpoint 35 true",
                "finalize 35 true",
            ]
        );
    }

    #[test]
    fn a_cancelled_recording_is_checkpointed_but_not_finalized() {
        let writer = RecordingWriter::default();
        let ops = Arc::clone(&writer.ops);
        let journal = TestJournal {
            ops: Arc::clone(&ops),
        };
        let (_tx, rx) = unbounded::<EncodedPacket>();
        let (canceller, token) = cancellation_pair();
        canceller.cancel();
        let durability = Durability {
            policy: SyncPolicy::EveryCheckpoint,
            journal: Some(Box::new(journal)),
        };
        let report = run_with(writer, rx, durability, token);
        assert!(matches!(report.exit, MuxLoopExit::Cancelled(Some(_))));
        assert_eq!(*ops.lock().unwrap(), ["sync 5", "checkpoint 5 true"]);
    }

    /// Syncs from another thread: logs `sync N` into `ops`, N being the
    /// bytes written when it starts, says it started, then waits for the
    /// test to end it (each message ends one sync; once the sender is
    /// gone, syncs end at once).
    #[derive(Debug)]
    struct GatedSync {
        written: Arc<Mutex<Vec<i64>>>,
        finished: Arc<Mutex<bool>>,
        ops: Arc<Mutex<Vec<String>>>,
        started: Sender<()>,
        release: Receiver<std::io::Result<()>>,
    }

    impl DataSync for GatedSync {
        fn sync_data(&mut self) -> std::io::Result<()> {
            let bytes = bytes_of(&self.written, &self.finished);
            self.ops.lock().unwrap().push(format!("sync {bytes}"));
            let _ = self.started.send(());
            self.release.recv().unwrap_or(Ok(()))
        }
    }

    /// A writer whose syncs go through a [`GatedSync`], a journal logging
    /// into the same `ops`, and the ends the test keeps.
    struct Gated {
        writer: RecordingWriter,
        journal: TestJournal,
        ops: Arc<Mutex<Vec<String>>>,
        started: Receiver<()>,
        release: Sender<std::io::Result<()>>,
    }

    fn gated() -> Gated {
        let writer = RecordingWriter::default();
        let ops = Arc::clone(&writer.ops);
        let (started_tx, started) = unbounded();
        let (release, release_rx) = unbounded();
        *writer.handle.lock().unwrap() = Some(Box::new(GatedSync {
            written: Arc::clone(&writer.written),
            finished: Arc::clone(&writer.finished),
            ops: Arc::clone(&ops),
            started: started_tx,
            release: release_rx,
        }));
        Gated {
            writer,
            journal: TestJournal {
                ops: Arc::clone(&ops),
            },
            ops,
            started,
            release,
        }
    }

    fn every_checkpoint(journal: TestJournal) -> Durability {
        Durability {
            policy: SyncPolicy::EveryCheckpoint,
            journal: Some(Box::new(journal)),
        }
    }

    fn wait_until(what: &str, done: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Every record that claims durability comes after a sync that started
    /// once its bytes were written.
    fn assert_records_follow_their_syncs(ops: &[String]) {
        let mut synced = 0_u64;
        for op in ops {
            let words: Vec<&str> = op.split(' ').collect();
            match words[..] {
                ["sync", bytes] => synced = bytes.parse().unwrap(),
                [_, bytes, "true"] => assert!(
                    bytes.parse::<u64>().unwrap() <= synced,
                    "{op} after a sync of {synced} bytes: {ops:?}"
                ),
                _ => {}
            }
        }
    }

    #[test]
    fn syncs_run_beside_the_writes_and_records_wait_for_their_sync() {
        let gated = gated();
        let written = Arc::clone(&gated.writer.written);
        let calls = Arc::clone(&gated.writer.checkpoints);
        let (tx, rx) = unbounded();
        let (_canceller, token) = cancellation_pair();
        let handle = spawn_mux_loop(
            "test-mux",
            Box::new(gated.writer),
            0,
            rx,
            every_checkpoint(gated.journal),
            token,
        )
        .unwrap();
        tx.send(packet(0)).unwrap();
        gated
            .started
            .recv_timeout(Duration::from_secs(30))
            .expect("the first sync starts");
        for ticks in 1..4 {
            tx.send(packet(ticks)).unwrap();
        }
        // The fourth checkpoint is read once the third was handed over.
        wait_until("four checkpoints", || calls.load(Ordering::SeqCst) >= 4);
        assert_eq!(
            written.lock().unwrap().len(),
            4,
            "every packet is written while the first sync is in flight"
        );
        assert_eq!(
            *gated.ops.lock().unwrap(),
            ["sync 10"],
            "no record before its sync returns"
        );
        drop(gated.release);
        drop(tx);
        let report = join(handle);

        assert!(matches!(report.exit, MuxLoopExit::Finished(_)));
        let ops = gated.ops.lock().unwrap().clone();
        assert_eq!(ops[..2], ["sync 10", "checkpoint 10 true"]);
        assert!(
            !ops.iter().any(|op| op.starts_with("checkpoint 20")),
            "replaced by a newer checkpoint while the first sync was in flight: {ops:?}"
        );
        assert_eq!(
            ops[ops.len() - 2..],
            ["checkpoint 45 true", "finalize 45 true"]
        );
        assert_records_follow_their_syncs(&ops);
        let stats = report.durability;
        assert!(stats.asynchronous);
        assert_eq!(stats.checkpoints, 5);
        assert!(stats.checkpoints_coalesced >= 1, "{stats:?}");
        assert_eq!(
            stats.journal_records,
            stats.checkpoints - stats.checkpoints_coalesced + 1
        );
        assert_eq!(stats.syncs, stats.checkpoints - stats.checkpoints_coalesced);
    }

    /// Says when each sync starts, then sleeps through it.
    #[derive(Debug)]
    struct SlowSync(Sender<Instant>);

    const SLOW_SYNC: Duration = Duration::from_millis(50);

    impl DataSync for SlowSync {
        fn sync_data(&mut self) -> std::io::Result<()> {
            let _ = self.0.send(Instant::now());
            std::thread::sleep(SLOW_SYNC);
            Ok(())
        }
    }

    #[test]
    fn writes_do_not_wait_for_a_slow_sync() {
        let writer = RecordingWriter::default();
        let (started_tx, started) = unbounded();
        *writer.handle.lock().unwrap() = Some(Box::new(SlowSync(started_tx)));
        let times = Arc::clone(&writer.times);
        let journal = TestJournal {
            ops: Arc::clone(&writer.ops),
        };
        let (tx, rx) = unbounded();
        let (_canceller, token) = cancellation_pair();
        let handle = spawn_mux_loop(
            "test-mux",
            Box::new(writer),
            0,
            rx,
            every_checkpoint(journal),
            token,
        )
        .unwrap();
        tx.send(packet(0)).unwrap();
        let first = started
            .recv_timeout(Duration::from_secs(30))
            .expect("the first sync starts");
        for ticks in 1..30 {
            tx.send(packet(ticks)).unwrap();
        }
        drop(tx);
        let report = join(handle);
        assert!(matches!(report.exit, MuxLoopExit::Finished(_)));
        let times = times.lock().unwrap();
        let during = times[1..]
            .iter()
            .filter(|at| **at < first + SLOW_SYNC)
            .count();
        let mut gaps: Vec<Duration> = times[1..]
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .collect();
        gaps.sort_unstable();
        let (median, max) = (gaps[gaps.len() / 2], gaps[gaps.len() - 1]);
        println!(
            "29 packets sent once a {SLOW_SYNC:?} sync had started, {during} of them written \
             during it; between writes: median {median:?}, max {max:?}; {:?}",
            report.durability
        );
        // On the mux thread, each write would wait for the sync of the
        // previous checkpoint: every gap would last a sync.
        assert!(median < Duration::from_millis(1), "median {median:?}");
        assert!(report.durability.asynchronous);
        assert!(report.durability.checkpoints_coalesced > 0);
    }

    #[test]
    fn the_finish_waits_for_the_last_sync() {
        let gated = gated();
        let (tx, rx) = unbounded();
        tx.send(packet(0)).unwrap();
        drop(tx);
        let (_canceller, token) = cancellation_pair();
        let handle = spawn_mux_loop(
            "test-mux",
            Box::new(gated.writer),
            0,
            rx,
            every_checkpoint(gated.journal),
            token,
        )
        .unwrap();
        gated
            .started
            .recv_timeout(Duration::from_secs(30))
            .expect("the first sync starts");
        std::thread::sleep(Duration::from_millis(100));
        assert!(
            !handle.is_finished(),
            "the loop waits for the sync in flight"
        );
        drop(gated.release);
        let report = join(handle);
        assert!(matches!(report.exit, MuxLoopExit::Finished(_)));
        let ops = gated.ops.lock().unwrap().clone();
        assert_eq!(
            ops[ops.len() - 2..],
            ["checkpoint 15 true", "finalize 15 true"]
        );
        assert_records_follow_their_syncs(&ops);
    }

    #[test]
    fn a_failed_sync_fails_the_loop_and_is_never_journaled() {
        let gated = gated();
        let (tx, rx) = unbounded();
        let (_canceller, token) = cancellation_pair();
        let handle = spawn_mux_loop(
            "test-mux",
            Box::new(gated.writer),
            0,
            rx,
            every_checkpoint(gated.journal),
            token,
        )
        .unwrap();
        tx.send(packet(0)).unwrap();
        gated
            .started
            .recv_timeout(Duration::from_secs(30))
            .expect("the first sync starts");
        gated
            .release
            .send(Err(std::io::Error::other("disk gone")))
            .unwrap();
        for ticks in 1..4 {
            let _ = tx.send(packet(ticks));
        }
        drop(tx);
        let report = join(handle);
        assert!(
            matches!(report.exit, MuxLoopExit::Failed(MuxError::Io(_))),
            "{:?}",
            report.exit
        );
        assert_eq!(
            *gated.ops.lock().unwrap(),
            ["sync 10"],
            "nothing journaled after the failure"
        );
    }

    #[test]
    fn a_cancelled_recording_is_synced_and_journaled_on_the_durability_thread() {
        let gated = gated();
        // Syncs end at once.
        drop(gated.release);
        let (_tx, rx) = unbounded::<EncodedPacket>();
        let (canceller, token) = cancellation_pair();
        canceller.cancel();
        let report = run_with(gated.writer, rx, every_checkpoint(gated.journal), token);
        assert!(matches!(report.exit, MuxLoopExit::Cancelled(Some(_))));
        assert!(report.durability.asynchronous);
        assert_eq!(*gated.ops.lock().unwrap(), ["sync 5", "checkpoint 5 true"]);
    }

    /// Panics in every sync.
    #[derive(Debug)]
    struct PanickingSync;

    impl DataSync for PanickingSync {
        fn sync_data(&mut self) -> std::io::Result<()> {
            panic!("scripted panic in a sync");
        }
    }

    #[test]
    fn a_panic_on_the_durability_thread_fails_the_loop() {
        let writer = RecordingWriter::default();
        *writer.handle.lock().unwrap() = Some(Box::new(PanickingSync));
        let ops = Arc::clone(&writer.ops);
        let journal = TestJournal {
            ops: Arc::clone(&ops),
        };
        let (tx, rx) = unbounded();
        for ticks in 0..3 {
            tx.send(packet(ticks)).unwrap();
        }
        drop(tx);
        let (_canceller, token) = cancellation_pair();
        let report = run_with(writer, rx, every_checkpoint(journal), token);
        assert!(
            matches!(report.exit, MuxLoopExit::Failed(MuxError::Io(_))),
            "{:?}",
            report.exit
        );
        assert!(ops.lock().unwrap().is_empty(), "nothing journaled");
    }
}
