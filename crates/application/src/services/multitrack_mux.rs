//! Mux thread for several tracks (ADR-0022): the video packets and the
//! packets of every audio track go into one container, with the same
//! checkpoint, sync and journal handling as the single-track loop
//! (ADR-0013), on a durability thread when the sink allows (ADR-0051).
//!
//! Packets of different tracks arrive in any order: the container writer
//! orders them into fragments. The loop finishes the container once every
//! track's packet stream has closed.
//!
//! Every packet passes a [`TimestampGuard`] before the writer, which also
//! watches the audio tracks drift from the video (ADR-0100).

use std::thread::JoinHandle;

use crossbeam_channel::{Receiver, Select};
use tracing::{debug, warn};

use crate::cancellation::CancellationToken;
use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::{ContainerWriter, TrackIndex};
use crate::services::mux_loop::timestamp_guard::TimestampGuard;
use crate::services::mux_loop::{Durability, Durable, MuxLoopExit, MuxLoopReport};

/// Run [`run_multitrack_mux_loop`] on a new named thread.
pub fn spawn_multitrack_mux_loop(
    thread_name: impl Into<String>,
    writer: Box<dyn ContainerWriter>,
    inputs: Vec<(TrackIndex, Receiver<EncodedPacket>)>,
    durability: Durability,
    cancel: CancellationToken,
) -> std::io::Result<JoinHandle<MuxLoopReport>> {
    std::thread::Builder::new()
        .name(thread_name.into())
        .spawn(move || run_multitrack_mux_loop(writer, inputs, durability, &cancel))
}

/// Run [`run_guarded_multitrack_mux_loop`] with `guard` on a new named
/// thread; take the guard's [`handle`](TimestampGuard::handle) first to
/// read its report.
pub fn spawn_guarded_multitrack_mux_loop(
    thread_name: impl Into<String>,
    writer: Box<dyn ContainerWriter>,
    inputs: Vec<(TrackIndex, Receiver<EncodedPacket>)>,
    durability: Durability,
    cancel: CancellationToken,
    mut guard: TimestampGuard,
) -> std::io::Result<JoinHandle<MuxLoopReport>> {
    std::thread::Builder::new()
        .name(thread_name.into())
        .spawn(move || {
            run_guarded_multitrack_mux_loop(writer, inputs, durability, &cancel, &mut guard)
        })
}

/// Write the packets of every `(track, stream)` pair as they come, then
/// finish the container when every stream has closed. Each checkpoint is
/// synced according to the policy, then journaled; a clean finish writes
/// the final journal record. Packets pass a [`TimestampGuard`] with the
/// default bounds.
pub fn run_multitrack_mux_loop(
    writer: Box<dyn ContainerWriter>,
    inputs: Vec<(TrackIndex, Receiver<EncodedPacket>)>,
    durability: Durability,
    cancel: &CancellationToken,
) -> MuxLoopReport {
    let mut guard = TimestampGuard::default();
    run_guarded_multitrack_mux_loop(writer, inputs, durability, cancel, &mut guard)
}

/// [`run_multitrack_mux_loop`] with the caller's `guard`, whose
/// [`handle`](TimestampGuard::handle) reports what it left out.
pub fn run_guarded_multitrack_mux_loop(
    mut writer: Box<dyn ContainerWriter>,
    mut inputs: Vec<(TrackIndex, Receiver<EncodedPacket>)>,
    durability: Durability,
    cancel: &CancellationToken,
    guard: &mut TimestampGuard,
) -> MuxLoopReport {
    let mut durable = Durable::new(durability, &*writer);
    let mut packets_written = 0;
    let exit = loop {
        if inputs.is_empty() {
            break match writer.finish() {
                Ok(summary) => match durable.finish(&mut *writer, &summary) {
                    Ok(()) => MuxLoopExit::Finished(summary),
                    Err(error) => MuxLoopExit::Failed(error),
                },
                Err(error) => MuxLoopExit::Failed(error),
            };
        }
        let mut select = Select::new();
        for (_, packets) in &inputs {
            select.recv(packets);
        }
        let cancelled = select.recv(cancel.receiver());
        let operation = select.select();
        let index = operation.index();
        if index == cancelled {
            let _ = operation.recv(cancel.receiver());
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
        let (track, packets) = &inputs[index];
        if let Ok(packet) = operation.recv(packets) {
            if !guard.check(*track, &packet).writes() {
                continue;
            }
            if let Err(error) = writer.write_packet(*track, &packet) {
                break MuxLoopExit::Failed(error);
            }
            packets_written += 1;
            if let Err(error) = durable.advance(&mut *writer, false) {
                break MuxLoopExit::Failed(error);
            }
        } else {
            debug!(track, "track stream closed");
            guard.close(*track);
            inputs.remove(index);
        }
    };
    guard.finish();
    if let Some(error) = durable.close() {
        warn!(%error, "durability failed after the multitrack mux loop stopped");
    }
    let durability = durable.stats;
    match &exit {
        MuxLoopExit::Failed(error) => {
            warn!(%error, packets_written, ?durability, "multitrack mux loop failed");
        }
        other => debug!(
            ?other,
            packets_written,
            ?durability,
            "multitrack mux loop stopped"
        ),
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
    use crate::ports::muxing::{Checkpoint, DataSync, MuxError, MuxSummary};
    use crate::ports::recovery::RecoveryJournal;
    use crate::services::mux_loop::SyncPolicy;

    /// Logs `(track, ticks)` of each packet; every packet is a 10-byte
    /// fragment, the finish a 5-byte tail. `handle` is given out once as
    /// the handle to sync from another thread.
    #[derive(Debug, Default)]
    struct LogWriter {
        written: Arc<Mutex<Vec<(TrackIndex, i64)>>>,
        finished: Arc<Mutex<bool>>,
        handle: Mutex<Option<Box<dyn DataSync>>>,
    }

    /// Logs `sync` into the journal's log.
    #[derive(Debug)]
    struct LogSync(Arc<Mutex<Vec<String>>>);

    impl DataSync for LogSync {
        fn sync_data(&mut self) -> std::io::Result<()> {
            self.0.lock().unwrap().push("sync".into());
            Ok(())
        }
    }

    impl LogWriter {
        fn bytes(&self) -> u64 {
            let count = self.written.lock().unwrap().len() as u64;
            count * 10 + if *self.finished.lock().unwrap() { 5 } else { 0 }
        }
    }

    impl ContainerWriter for LogWriter {
        fn write_packet(
            &mut self,
            track: TrackIndex,
            packet: &EncodedPacket,
        ) -> Result<(), MuxError> {
            if packet.data.as_ref() == b"fail" {
                return Err(MuxError::InvalidPacket("scripted".into()));
            }
            self.written.lock().unwrap().push((track, packet.pts.ticks));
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
            Ok(())
        }

        fn sync_handle(&self) -> Result<Option<Box<dyn DataSync>>, MuxError> {
            Ok(self.handle.lock().unwrap().take())
        }
    }

    #[derive(Debug)]
    struct LogJournal(Arc<Mutex<Vec<String>>>);

    impl RecoveryJournal for LogJournal {
        fn checkpoint(&mut self, checkpoint: &Checkpoint, durable: bool) -> std::io::Result<()> {
            let bytes = checkpoint.committed.bytes_written;
            self.0
                .lock()
                .unwrap()
                .push(format!("checkpoint {bytes} {durable}"));
            Ok(())
        }

        fn finalize(&mut self, summary: &MuxSummary, durable: bool) -> std::io::Result<()> {
            let bytes = summary.bytes_written;
            self.0
                .lock()
                .unwrap()
                .push(format!("finalize {bytes} {durable}"));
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
        writer: LogWriter,
        inputs: Vec<(TrackIndex, Receiver<EncodedPacket>)>,
        durability: Durability,
        cancel: CancellationToken,
    ) -> MuxLoopReport {
        let handle =
            spawn_multitrack_mux_loop("test-mux", Box::new(writer), inputs, durability, cancel)
                .unwrap();
        let (done_tx, done_rx) = bounded(1);
        std::thread::spawn(move || {
            let _ = done_tx.send(handle.join().unwrap());
        });
        done_rx.recv_timeout(Duration::from_secs(30)).unwrap()
    }

    #[test]
    fn every_track_is_written_and_the_container_finishes_after_the_last_closes() {
        let writer = LogWriter::default();
        let written = Arc::clone(&writer.written);
        let finished = Arc::clone(&writer.finished);
        let journal = Arc::new(Mutex::new(Vec::new()));
        let mut inputs = Vec::new();
        let mut senders = Vec::new();
        for track in 0..3 {
            let (tx, rx) = unbounded();
            for ticks in 0..4 {
                tx.send(packet(ticks)).unwrap();
            }
            senders.push(tx);
            inputs.push((track, rx));
        }
        // Track 2 closes first; the others later.
        drop(senders.pop());
        let late = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            drop(senders);
        });
        let (_canceller, token) = cancellation_pair();
        let durability = Durability {
            policy: SyncPolicy::Never,
            journal: Some(Box::new(LogJournal(Arc::clone(&journal)))),
        };
        let report = run(writer, inputs, durability, token);
        late.join().unwrap();
        assert_eq!(report.packets_written, 12);
        assert!(matches!(report.exit, MuxLoopExit::Finished(summary) if summary.samples == 12));
        assert!(*finished.lock().unwrap());
        let written = written.lock().unwrap().clone();
        for track in 0..3 {
            let ticks: Vec<i64> = written
                .iter()
                .filter(|(t, _)| *t == track)
                .map(|(_, ticks)| *ticks)
                .collect();
            assert_eq!(ticks, vec![0, 1, 2, 3], "track {track} in order");
        }
        let journal = journal.lock().unwrap().clone();
        assert_eq!(
            journal.len(),
            14,
            "a checkpoint per packet, the finish, the final record"
        );
        assert_eq!(journal.last().unwrap(), "finalize 125 false");
    }

    #[test]
    fn bad_video_is_left_out_until_a_keyframe_while_audio_goes_on() {
        use crate::ports::encoding::VideoCodec;
        use crate::services::mux_loop::timestamp_guard::{TimestampBounds, TimestampGuard};

        let video = |ticks: i64, keyframe: bool| EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            is_keyframe: keyframe,
            ..packet(ticks)
        };
        let writer = LogWriter::default();
        let written = Arc::clone(&writer.written);
        let (video_tx, video_rx) = unbounded();
        for (ticks, keyframe) in [(0, true), (1, false), (1, false), (2, false), (3, true)] {
            video_tx.send(video(ticks, keyframe)).unwrap();
        }
        drop(video_tx);
        let (audio_tx, audio_rx) = unbounded();
        for ticks in 0..4 {
            audio_tx.send(packet(ticks)).unwrap();
        }
        drop(audio_tx);
        let guard = TimestampGuard::new(TimestampBounds {
            max_gap: Duration::from_secs(1),
            max_drift: Duration::from_secs(60),
        });
        let seen = guard.handle();
        let (_canceller, token) = cancellation_pair();
        let handle = spawn_guarded_multitrack_mux_loop(
            "test-mux",
            Box::new(writer),
            vec![(0, video_rx), (1, audio_rx)],
            Durability::none(),
            token,
            guard,
        )
        .unwrap();
        let (done_tx, done_rx) = bounded(1);
        std::thread::spawn(move || {
            let _ = done_tx.send(handle.join().unwrap());
        });
        let report = done_rx.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(matches!(report.exit, MuxLoopExit::Finished(_)));
        assert_eq!(report.packets_written, 7);
        let written = written.lock().unwrap();
        let of = |track| {
            written
                .iter()
                .filter(|(t, _)| *t == track)
                .map(|(_, ticks)| *ticks)
                .collect::<Vec<_>>()
        };
        assert_eq!(of(0), vec![0, 1, 3], "the duplicate and the frame after it");
        assert_eq!(of(1), vec![0, 1, 2, 3]);
        let seen = seen.get();
        assert_eq!(seen.decode_not_increasing, 1);
        assert_eq!(seen.awaiting_keyframe, 1);
        assert_eq!(seen.drift_episodes, 0);
    }

    #[test]
    fn a_write_error_or_a_cancel_stops_the_loop() {
        let (tx, rx) = unbounded();
        tx.send(packet(0)).unwrap();
        tx.send(EncodedPacket {
            data: Bytes::from_static(b"fail"),
            ..packet(1)
        })
        .unwrap();
        let (_other_tx, other_rx) = unbounded::<EncodedPacket>();
        let (_canceller, token) = cancellation_pair();
        let report = run(
            LogWriter::default(),
            vec![(0, rx), (1, other_rx)],
            Durability::none(),
            token,
        );
        assert_eq!(report.packets_written, 1);
        assert!(matches!(report.exit, MuxLoopExit::Failed(_)));

        let writer = LogWriter::default();
        let finished = Arc::clone(&writer.finished);
        let (_tx, rx) = unbounded::<EncodedPacket>();
        let (canceller, token) = cancellation_pair();
        canceller.cancel();
        let report = run(writer, vec![(0, rx)], Durability::none(), token);
        assert!(matches!(report.exit, MuxLoopExit::Cancelled(Some(_))));
        assert!(*finished.lock().unwrap());
    }

    #[test]
    fn with_a_sync_handle_every_record_follows_a_sync_on_the_durability_thread() {
        let journal = Arc::new(Mutex::new(Vec::new()));
        let writer = LogWriter::default();
        *writer.handle.lock().unwrap() = Some(Box::new(LogSync(Arc::clone(&journal))));
        let mut inputs = Vec::new();
        for track in 0..3 {
            let (tx, rx) = unbounded();
            for ticks in 0..4 {
                tx.send(packet(ticks)).unwrap();
            }
            inputs.push((track, rx));
        }
        let (_canceller, token) = cancellation_pair();
        let durability = Durability {
            policy: SyncPolicy::EveryCheckpoint,
            journal: Some(Box::new(LogJournal(Arc::clone(&journal)))),
        };
        let report = run(writer, inputs, durability, token);
        assert!(matches!(report.exit, MuxLoopExit::Finished(summary) if summary.samples == 12));
        let stats = report.durability;
        assert!(stats.asynchronous);
        assert_eq!(
            stats.checkpoints, 13,
            "a checkpoint per packet and the finish"
        );
        assert_eq!(
            stats.journal_records,
            stats.checkpoints - stats.checkpoints_coalesced + 1
        );
        let journal = journal.lock().unwrap().clone();
        assert_eq!(journal.last().unwrap(), "finalize 125 true");
        for (index, record) in journal.iter().enumerate() {
            if record.starts_with("checkpoint") {
                assert!(record.ends_with("true"), "{journal:?}");
                assert_eq!(journal[index - 1], "sync", "{journal:?}");
            }
        }
    }
}
