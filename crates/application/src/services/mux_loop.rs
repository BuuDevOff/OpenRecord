//! Muxer thread: writes encoded packets into a container until the packet
//! stream closes (ADR-0010, ADR-0011), syncing and journaling its
//! checkpoints (ADR-0013).

use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{select, Receiver};
use tracing::{debug, warn};

use crate::cancellation::CancellationToken;
use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::{Checkpoint, ContainerWriter, MuxError, MuxSummary, TrackIndex};
use crate::ports::recovery::RecoveryJournal;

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

/// What durability did and cost on the mux thread.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DurabilityStats {
    /// Checkpoints reached: the init segment, each fragment, the finish.
    pub checkpoints: u64,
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
}

/// Checkpoint bookkeeping of a running mux loop.
#[derive(Debug)]
pub(crate) struct Durable {
    durability: Durability,
    pub(crate) stats: DurabilityStats,
    /// Bytes of the last checkpoint seen.
    checkpointed: u64,
    /// Bytes known to be on stable storage.
    synced: u64,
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
    pub(crate) fn new(durability: Durability) -> Self {
        Self {
            durability,
            stats: DurabilityStats::default(),
            checkpointed: 0,
            synced: 0,
            last_sync: None,
        }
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

    /// Sync and journal the writer's checkpoint if it moved.
    pub(crate) fn advance(
        &mut self,
        writer: &mut dyn ContainerWriter,
        last: bool,
    ) -> Result<(), MuxError> {
        let checkpoint = writer.checkpoint();
        let bytes = checkpoint.committed.bytes_written;
        if bytes <= self.checkpointed {
            return Ok(());
        }
        self.stats.checkpoints += 1;
        let due = match self.durability.policy {
            SyncPolicy::Never => false,
            SyncPolicy::EveryCheckpoint => true,
            SyncPolicy::AtMostEvery(interval) => {
                last || self.last_sync.is_none_or(|at| at.elapsed() >= interval)
            }
        };
        if due {
            self.sync(writer, bytes)?;
        }
        self.checkpointed = bytes;
        self.journal(&checkpoint, due)
    }

    fn journal(&mut self, checkpoint: &Checkpoint, durable: bool) -> Result<(), MuxError> {
        let Some(journal) = self.durability.journal.as_mut() else {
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
    /// policy never syncs) and write the final journal record.
    pub(crate) fn finish(
        &mut self,
        writer: &mut dyn ContainerWriter,
        summary: &MuxSummary,
    ) -> Result<(), MuxError> {
        self.advance(writer, true)?;
        let bytes = summary.bytes_written;
        if self.durability.policy != SyncPolicy::Never && self.synced < bytes {
            self.sync(writer, bytes)?;
        }
        let durable = self.synced >= bytes;
        if let Some(journal) = self.durability.journal.as_mut() {
            timed(
                &mut self.stats.journal_total,
                &mut self.stats.journal_max,
                || Ok(journal.finalize(summary, durable)?),
            )?;
            self.stats.journal_records += 1;
        }
        Ok(())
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

/// Write every packet of `track` until the stream closes, then finish the
/// container. Each checkpoint is synced according to the policy, then
/// journaled; a clean finish writes the final journal record.
pub fn run_mux_loop(
    mut writer: Box<dyn ContainerWriter>,
    track: TrackIndex,
    packets: &Receiver<EncodedPacket>,
    durability: Durability,
    cancel: &CancellationToken,
) -> MuxLoopReport {
    let mut durable = Durable::new(durability);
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
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use bytes::Bytes;
    use crossbeam_channel::{bounded, unbounded};
    use openrecord_media_core::Timestamp;

    use super::*;
    use crate::cancellation::cancellation_pair;
    use crate::ports::encoding::PacketFraming;

    /// Records what it is asked to write. Each packet is a 10-byte
    /// fragment; finishing adds a 5-byte tail. Syncs go to `ops`.
    #[derive(Debug, Default)]
    struct RecordingWriter {
        written: Arc<Mutex<Vec<i64>>>,
        finished: Arc<Mutex<bool>>,
        fail_on: Option<i64>,
        ops: Arc<Mutex<Vec<String>>>,
    }

    impl RecordingWriter {
        fn bytes(&self) -> u64 {
            let fragments = self.written.lock().unwrap().len() as u64;
            fragments * 10 + if *self.finished.lock().unwrap() { 5 } else { 0 }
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
        let handle =
            spawn_mux_loop("test-mux", Box::new(writer), 0, packets, durability, cancel).unwrap();
        let (done_tx, done_rx) = bounded(1);
        std::thread::spawn(move || {
            let _ = done_tx.send(handle.join().unwrap());
        });
        done_rx.recv_timeout(Duration::from_secs(5)).unwrap()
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
}
