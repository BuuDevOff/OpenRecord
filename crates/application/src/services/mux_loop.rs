//! Muxer thread: writes encoded packets into a container until the packet
//! stream closes (ADR-0010, ADR-0011).

use std::thread::JoinHandle;

use crossbeam_channel::{select, Receiver};
use tracing::{debug, warn};

use crate::cancellation::CancellationToken;
use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::{ContainerWriter, MuxError, MuxSummary, TrackIndex};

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
    /// Why the loop stopped.
    pub exit: MuxLoopExit,
}

/// Run [`run_mux_loop`] on a new named thread.
pub fn spawn_mux_loop(
    thread_name: impl Into<String>,
    writer: Box<dyn ContainerWriter>,
    track: TrackIndex,
    packets: Receiver<EncodedPacket>,
    cancel: CancellationToken,
) -> std::io::Result<JoinHandle<MuxLoopReport>> {
    std::thread::Builder::new()
        .name(thread_name.into())
        .spawn(move || run_mux_loop(writer, track, &packets, &cancel))
}

/// Write every packet of `track` until the stream closes, then finish the
/// container.
pub fn run_mux_loop(
    mut writer: Box<dyn ContainerWriter>,
    track: TrackIndex,
    packets: &Receiver<EncodedPacket>,
    cancel: &CancellationToken,
) -> MuxLoopReport {
    let mut packets_written = 0;
    let exit = loop {
        select! {
            recv(packets) -> message => {
                let Ok(packet) = message else {
                    break match writer.finish() {
                        Ok(summary) => MuxLoopExit::Finished(summary),
                        Err(error) => MuxLoopExit::Failed(error),
                    };
                };
                if let Err(error) = writer.write_packet(track, &packet) {
                    break MuxLoopExit::Failed(error);
                }
                packets_written += 1;
            }
            recv(cancel.receiver()) -> _ => break MuxLoopExit::Cancelled(writer.finish().ok()),
        }
    };
    match &exit {
        MuxLoopExit::Failed(error) => warn!(%error, packets_written, "mux loop failed"),
        other => debug!(?other, packets_written, "mux loop stopped"),
    }
    MuxLoopReport {
        packets_written,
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

    /// Records what it is asked to write.
    #[derive(Debug, Default)]
    struct RecordingWriter {
        written: Arc<Mutex<Vec<i64>>>,
        finished: Arc<Mutex<bool>>,
        fail_on: Option<i64>,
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
            Ok(MuxSummary {
                samples: self.written.lock().unwrap().len() as u64,
                ..MuxSummary::default()
            })
        }
    }

    fn packet(ticks: i64) -> EncodedPacket {
        EncodedPacket {
            video_codec: None,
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
        let handle = spawn_mux_loop("test-mux", Box::new(writer), 0, packets, cancel).unwrap();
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
}
