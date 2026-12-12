//! Encoder thread: feeds captured frames to an encoder session and
//! forwards the packets it produces (ADR-0007).
//!
//! Backpressure policy: encoded packets are never dropped here, because a
//! decoder needs every packet up to the next keyframe. When the consumer
//! is slow, forwarding blocks, the encoder stops pulling frames, and the
//! bounded capture queue upstream drops *raw frames* instead (ADR-0006).
//! Per-destination isolation, where dropping is keyframe-aware, belongs
//! to the output fan-out stage, not to the encoder.

use std::thread::JoinHandle;

use crossbeam_channel::{select, Receiver, Sender};
use tracing::{debug, warn};

use openrecord_media_core::VideoFrame;

use crate::cancellation::CancellationToken;
use crate::ports::capture::{CapturedAudioFrame, CapturedVideoFrame};
use crate::ports::compositor::FrameConverter;
use crate::ports::encoding::{AudioEncoder, EncodedPacket, EncoderError, VideoEncoder};

/// Uniform view of the video and audio encoder sessions, so one loop
/// drives both.
pub trait EncodeSession: Send {
    /// Message the loop receives from upstream.
    type Input: Send + 'static;

    /// Hand one input to the encoder.
    fn feed(&mut self, input: &Self::Input) -> Result<(), EncoderError>;

    /// Move every packet produced so far into `out`.
    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError>;

    /// Finish the stream and move the remaining packets into `out`.
    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError>;
}

impl EncodeSession for Box<dyn VideoEncoder + Send> {
    type Input = CapturedVideoFrame;

    fn feed(&mut self, input: &CapturedVideoFrame) -> Result<(), EncoderError> {
        (**self).feed(&input.frame)
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        (**self).drain(out)
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        (**self).flush(out)
    }
}

/// Converts each captured frame onto the canvas, then encodes it, on the
/// encoder thread. When the encoder is busy, the converted frame is kept
/// so the retry does not convert again.
#[derive(Debug)]
pub struct ConvertingVideoSession {
    converter: Box<dyn FrameConverter>,
    encoder: Box<dyn VideoEncoder + Send>,
    retry: Option<VideoFrame>,
}

impl ConvertingVideoSession {
    /// Pair `converter` with `encoder`.
    #[must_use]
    pub fn new(converter: Box<dyn FrameConverter>, encoder: Box<dyn VideoEncoder + Send>) -> Self {
        Self {
            converter,
            encoder,
            retry: None,
        }
    }
}

impl EncodeSession for ConvertingVideoSession {
    type Input = CapturedVideoFrame;

    fn feed(&mut self, input: &CapturedVideoFrame) -> Result<(), EncoderError> {
        let frame = match self.retry.take() {
            Some(converted) if converted.pts() == input.frame.pts() => converted,
            _ => self
                .converter
                .convert(&input.frame)
                .map_err(|error| EncoderError::InvalidFrame(error.to_string()))?,
        };
        match (*self.encoder).feed(&frame) {
            Err(EncoderError::EncoderBusy) => {
                self.retry = Some(frame);
                Err(EncoderError::EncoderBusy)
            }
            other => other,
        }
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        (*self.encoder).drain(out)
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        (*self.encoder).flush(out)
    }
}

impl EncodeSession for Box<dyn AudioEncoder + Send> {
    type Input = CapturedAudioFrame;

    fn feed(&mut self, input: &CapturedAudioFrame) -> Result<(), EncoderError> {
        (**self).feed(&input.frame)
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        (**self).drain(out)
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        (**self).flush(out)
    }
}

/// Why an encode loop stopped.
#[derive(Debug, Clone)]
pub enum EncodeLoopExit {
    /// Upstream closed the input; the encoder was flushed and every packet
    /// forwarded. This is the graceful path.
    InputClosed,
    /// The packet consumer went away.
    OutputClosed,
    /// The loop was cancelled. The encoder is not flushed: cancellation
    /// is the abort path.
    Cancelled,
    /// The encoder failed. `DeviceLost` may be worth one reopen.
    Failed(EncoderError),
}

/// What an encode loop did before it stopped.
#[derive(Debug, Clone)]
pub struct EncodeLoopReport {
    /// Inputs accepted by the encoder.
    pub frames_encoded: u64,
    /// Inputs skipped because the encoder stayed busy after a drain.
    pub frames_skipped_busy: u64,
    /// Packets handed to the consumer.
    pub packets_forwarded: u64,
    /// Why the loop stopped.
    pub exit: EncodeLoopExit,
}

/// Run [`run_encode_loop`] on a new named thread.
pub fn spawn_encode_loop<S>(
    thread_name: impl Into<String>,
    session: S,
    input: Receiver<S::Input>,
    output: Sender<EncodedPacket>,
    cancel: CancellationToken,
) -> std::io::Result<JoinHandle<EncodeLoopReport>>
where
    S: EncodeSession + 'static,
{
    std::thread::Builder::new()
        .name(thread_name.into())
        .spawn(move || run_encode_loop(session, &input, &output, &cancel))
}

/// Pull inputs until upstream closes, the consumer goes away, the token
/// is cancelled or the encoder fails, and report what happened.
pub fn run_encode_loop<S: EncodeSession>(
    session: S,
    input: &Receiver<S::Input>,
    output: &Sender<EncodedPacket>,
    cancel: &CancellationToken,
) -> EncodeLoopReport {
    let mut run = Run {
        session,
        scratch: Vec::with_capacity(8),
        output,
        cancel,
        frames_encoded: 0,
        frames_skipped_busy: 0,
        packets_forwarded: 0,
    };

    let exit = loop {
        select! {
            recv(input) -> message => {
                let Ok(frame) = message else {
                    break run.finish();
                };
                if let Err(exit) = run.encode(&frame) {
                    break exit;
                }
            }
            recv(cancel.receiver()) -> _ => break EncodeLoopExit::Cancelled,
        }
    };

    let report = EncodeLoopReport {
        frames_encoded: run.frames_encoded,
        frames_skipped_busy: run.frames_skipped_busy,
        packets_forwarded: run.packets_forwarded,
        exit,
    };
    if let EncodeLoopExit::Failed(error) = &report.exit {
        warn!(%error, frames = report.frames_encoded, "encode loop failed");
    } else {
        debug!(?report, "encode loop stopped");
    }
    report
}

struct Run<'a, S: EncodeSession> {
    session: S,
    scratch: Vec<EncodedPacket>,
    output: &'a Sender<EncodedPacket>,
    cancel: &'a CancellationToken,
    frames_encoded: u64,
    frames_skipped_busy: u64,
    packets_forwarded: u64,
}

impl<S: EncodeSession> Run<'_, S> {
    fn encode(&mut self, frame: &S::Input) -> Result<(), EncodeLoopExit> {
        match self.session.feed(frame) {
            Ok(()) => self.frames_encoded += 1,
            Err(EncoderError::EncoderBusy) => {
                // Free the encoder's output side, then retry once.
                self.drain_and_forward()?;
                match self.session.feed(frame) {
                    Ok(()) => self.frames_encoded += 1,
                    Err(EncoderError::EncoderBusy) => self.frames_skipped_busy += 1,
                    Err(error) => return Err(EncodeLoopExit::Failed(error)),
                }
            }
            Err(error) => return Err(EncodeLoopExit::Failed(error)),
        }
        self.drain_and_forward()
    }

    fn finish(&mut self) -> EncodeLoopExit {
        if let Err(error) = self.session.flush(&mut self.scratch) {
            return EncodeLoopExit::Failed(error);
        }
        match self.forward() {
            Ok(()) => EncodeLoopExit::InputClosed,
            Err(exit) => exit,
        }
    }

    fn drain_and_forward(&mut self) -> Result<(), EncodeLoopExit> {
        self.session
            .drain(&mut self.scratch)
            .map_err(EncodeLoopExit::Failed)?;
        self.forward()
    }

    /// Send every scratch packet, blocking while the consumer is full but
    /// waking up on cancellation.
    fn forward(&mut self) -> Result<(), EncodeLoopExit> {
        for packet in self.scratch.drain(..) {
            select! {
                send(self.output, packet) -> sent => {
                    if sent.is_err() {
                        return Err(EncodeLoopExit::OutputClosed);
                    }
                }
                recv(self.cancel.receiver()) -> _ => return Err(EncodeLoopExit::Cancelled),
            }
            self.packets_forwarded += 1;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::time::Duration;

    use bytes::Bytes;
    use crossbeam_channel::{bounded, unbounded};
    use openrecord_media_core::Timestamp;

    use super::*;
    use crate::cancellation::cancellation_pair;

    /// Scripted session: inputs are frame indices; each accepted input
    /// yields one packet and flush yields one trailer packet.
    #[derive(Default)]
    struct ScriptedSession {
        pending: Vec<EncodedPacket>,
        /// Result of each successive `feed` call; `Ok` once exhausted.
        script: VecDeque<Result<(), EncoderError>>,
    }

    fn packet(ticks: i64) -> EncodedPacket {
        EncodedPacket {
            video_codec: None,
            data: Bytes::new(),
            pts: Timestamp::new(ticks, 60),
            dts: Timestamp::new(ticks, 60),
            is_keyframe: true,
        }
    }

    impl EncodeSession for ScriptedSession {
        type Input = i64;

        fn feed(&mut self, input: &i64) -> Result<(), EncoderError> {
            self.script.pop_front().unwrap_or(Ok(()))?;
            self.pending.push(packet(*input));
            Ok(())
        }

        fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
            out.append(&mut self.pending);
            Ok(())
        }

        fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
            self.drain(out)?;
            out.push(packet(-1));
            Ok(())
        }
    }

    fn run_with_timeout(
        session: ScriptedSession,
        input: Receiver<i64>,
        output: Sender<EncodedPacket>,
        cancel: CancellationToken,
    ) -> Receiver<EncodeLoopReport> {
        let (done_tx, done_rx) = bounded(1);
        let handle = spawn_encode_loop("test-encode", session, input, output, cancel).unwrap();
        std::thread::spawn(move || {
            let _ = done_tx.send(handle.join().unwrap());
        });
        done_rx
    }

    const TIMEOUT: Duration = Duration::from_secs(5);

    #[test]
    fn forwards_every_packet_in_order_and_flushes_when_input_closes() {
        let (input_tx, input_rx) = unbounded();
        let (output_tx, output_rx) = unbounded();
        let (_canceller, token) = cancellation_pair();
        for index in 0..5 {
            input_tx.send(index).unwrap();
        }
        drop(input_tx);

        let report = run_with_timeout(ScriptedSession::default(), input_rx, output_tx, token)
            .recv_timeout(TIMEOUT)
            .unwrap();
        assert!(matches!(report.exit, EncodeLoopExit::InputClosed));
        assert_eq!(report.frames_encoded, 5);
        assert_eq!(report.packets_forwarded, 6);
        let ticks: Vec<i64> = output_rx.try_iter().map(|p| p.pts.ticks).collect();
        assert_eq!(ticks, vec![0, 1, 2, 3, 4, -1]);
    }

    #[test]
    fn a_busy_encoder_is_drained_and_retried_once_before_skipping() {
        let session = ScriptedSession {
            script: VecDeque::from([
                Err(EncoderError::EncoderBusy),
                Ok(()),
                Err(EncoderError::EncoderBusy),
                Err(EncoderError::EncoderBusy),
            ]),
            ..ScriptedSession::default()
        };
        let (input_tx, input_rx) = unbounded();
        let (output_tx, output_rx) = unbounded();
        let (_canceller, token) = cancellation_pair();
        input_tx.send(10).unwrap();
        input_tx.send(11).unwrap();
        drop(input_tx);

        let report = run_with_timeout(session, input_rx, output_tx, token)
            .recv_timeout(TIMEOUT)
            .unwrap();
        assert_eq!(report.frames_encoded, 1);
        assert_eq!(report.frames_skipped_busy, 1);
        let ticks: Vec<i64> = output_rx.try_iter().map(|p| p.pts.ticks).collect();
        assert_eq!(ticks, vec![10, -1]);
    }

    #[test]
    fn an_encoder_failure_stops_the_loop_with_the_error() {
        let session = ScriptedSession {
            script: VecDeque::from([Ok(()), Err(EncoderError::DeviceLost)]),
            ..ScriptedSession::default()
        };
        let (input_tx, input_rx) = unbounded();
        let (output_tx, _output_rx) = unbounded();
        let (_canceller, token) = cancellation_pair();
        for index in 0..3 {
            input_tx.send(index).unwrap();
        }

        let report = run_with_timeout(session, input_rx, output_tx, token)
            .recv_timeout(TIMEOUT)
            .unwrap();
        assert!(matches!(
            report.exit,
            EncodeLoopExit::Failed(EncoderError::DeviceLost)
        ));
        assert_eq!(report.frames_encoded, 1);
        assert_eq!(report.packets_forwarded, 1);
    }

    #[test]
    fn cancellation_wakes_a_loop_blocked_on_a_full_consumer() {
        let (input_tx, input_rx) = unbounded();
        let (output_tx, _output_rx) = bounded(1);
        let (canceller, token) = cancellation_pair();
        for index in 0..3 {
            input_tx.send(index).unwrap();
        }
        let done = run_with_timeout(ScriptedSession::default(), input_rx, output_tx, token);

        // The consumer never reads: the loop forwards one packet, then
        // blocks on the second until it is cancelled.
        assert!(done.recv_timeout(Duration::from_millis(100)).is_err());
        canceller.cancel();
        let report = done.recv_timeout(TIMEOUT).unwrap();
        assert!(matches!(report.exit, EncodeLoopExit::Cancelled));
        assert_eq!(report.packets_forwarded, 1);
    }

    #[test]
    fn a_vanished_consumer_stops_the_loop() {
        let (input_tx, input_rx) = unbounded();
        let (output_tx, output_rx) = bounded(1);
        let (_canceller, token) = cancellation_pair();
        drop(output_rx);
        input_tx.send(0).unwrap();

        let report = run_with_timeout(ScriptedSession::default(), input_rx, output_tx, token)
            .recv_timeout(TIMEOUT)
            .unwrap();
        assert!(matches!(report.exit, EncodeLoopExit::OutputClosed));
        assert_eq!(report.packets_forwarded, 0);
    }
}
