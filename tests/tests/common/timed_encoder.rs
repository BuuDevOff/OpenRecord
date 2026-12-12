//! Encode latency of any encoder backend, measured around the encoder port
//! (ADR-0005), for the live pipeline measurements in `docs/benchmarks.md`.
//!
//! [`TimedEncodingPort`] wraps another port. Its encoders note when
//! `feed` accepted each frame, keyed by the frame's `pts`, and when a
//! packet with that `pts` came out of `drain` or `flush`. The difference
//! is the frame's encode latency.
//!
//! What it does not include: the time a frame waited in the queue between
//! the canvas and the encoder before `feed`, and the mux and write after
//! `drain`. The encode loop calls `drain` right after every `feed`, so a
//! packet that an asynchronous encoder finishes between two calls is seen
//! at the next call; a synchronous encoder (rav1e) does its work inside
//! these calls.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncodedPacket, EncoderError,
    EncodingPort, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::ApplicationError;
use openrecord_media_core::{FrameStorage, Timestamp, VideoFrame};

/// Latencies observed by the encoders of one [`TimedEncodingPort`].
#[derive(Debug, Default)]
struct LatencyLog {
    /// When `feed` accepted each frame whose packet has not come out yet.
    pending: HashMap<Timestamp, Instant>,
    /// Feed-to-packet latency of every packet matched to a frame.
    latencies: Vec<Duration>,
    /// Packets out of the encoder.
    packets: u64,
    /// Packets whose `pts` matched no accepted frame.
    unmatched: u64,
}

impl LatencyLog {
    fn record_packets(&mut self, packets: &[EncodedPacket], at: Instant) {
        for packet in packets {
            self.packets += 1;
            match self.pending.remove(&packet.pts) {
                Some(fed) => self.latencies.push(at - fed),
                None => self.unmatched += 1,
            }
        }
    }
}

/// Summary of the encode latencies of a run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LatencySummary {
    /// Packets out of the encoder.
    pub packets: u64,
    /// Packets matched to the frame that produced them.
    pub matched: u64,
    /// Packets whose `pts` matched no accepted frame.
    pub unmatched: u64,
    /// Frames accepted whose packet never came out.
    pub pending: u64,
    /// Mean latency, in milliseconds.
    pub mean_ms: f64,
    /// 95th percentile (nearest rank), in milliseconds.
    pub p95_ms: f64,
    /// Largest latency, in milliseconds.
    pub max_ms: f64,
}

/// An [`EncodingPort`] whose encoders time every frame of another port's.
pub struct TimedEncodingPort {
    inner: Box<dyn EncodingPort>,
    log: Arc<Mutex<LatencyLog>>,
}

impl std::fmt::Debug for TimedEncodingPort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TimedEncodingPort").finish_non_exhaustive()
    }
}

impl TimedEncodingPort {
    /// Time the encoders of `inner`.
    pub fn new(inner: Box<dyn EncodingPort>) -> Self {
        Self {
            inner,
            log: Arc::default(),
        }
    }

    /// Latencies seen so far. `None` when no packet came out.
    pub fn summary(&self) -> Option<LatencySummary> {
        let log = self.log.lock().expect("latency log");
        let mut sorted = log.latencies.clone();
        if sorted.is_empty() {
            return None;
        }
        sorted.sort_unstable();
        let count = u32::try_from(sorted.len()).expect("fewer than 2^32 packets");
        let total: Duration = sorted.iter().sum();
        // Nearest rank: the smallest value with at least 95 % of the
        // values at or below it.
        let rank = (sorted.len() * 95).div_ceil(100).max(1);
        let ms = |duration: Duration| duration.as_secs_f64() * 1000.0;
        Some(LatencySummary {
            packets: log.packets,
            matched: u64::from(count),
            unmatched: log.unmatched,
            pending: log.pending.len() as u64,
            mean_ms: ms(total / count),
            p95_ms: ms(sorted[rank - 1]),
            max_ms: ms(sorted[sorted.len() - 1]),
        })
    }
}

#[async_trait]
impl EncodingPort for TimedEncodingPort {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        self.inner.describe_backends().await
    }

    async fn open_video_encoder(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        let inner = self.inner.open_video_encoder(backend, config).await?;
        Ok(Box::new(TimedEncoder {
            inner,
            log: Arc::clone(&self.log),
        }))
    }

    async fn open_audio_encoder(
        &self,
        backend: &BackendId,
        config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        self.inner.open_audio_encoder(backend, config).await
    }
}

#[derive(Debug)]
struct TimedEncoder {
    inner: Box<dyn VideoEncoder + Send>,
    log: Arc<Mutex<LatencyLog>>,
}

impl TimedEncoder {
    fn timed(
        &mut self,
        out: &mut Vec<EncodedPacket>,
        call: impl FnOnce(
            &mut Box<dyn VideoEncoder + Send>,
            &mut Vec<EncodedPacket>,
        ) -> Result<(), EncoderError>,
    ) -> Result<(), EncoderError> {
        let before = out.len();
        let result = call(&mut self.inner, out);
        let at = Instant::now();
        self.log
            .lock()
            .expect("latency log")
            .record_packets(&out[before..], at);
        result
    }
}

impl VideoEncoder for TimedEncoder {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        let fed = Instant::now();
        self.inner.feed(frame)?;
        self.log
            .lock()
            .expect("latency log")
            .pending
            .insert(frame.pts(), fed);
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.timed(out, |inner, out| inner.drain(out))
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.timed(out, |inner, out| inner.flush(out))
    }

    fn request_keyframe(&mut self) {
        self.inner.request_keyframe();
    }

    fn config(&self) -> &VideoEncoderConfig {
        self.inner.config()
    }

    fn codec_config(&self) -> Option<Bytes> {
        self.inner.codec_config()
    }

    fn input_storage(&self) -> FrameStorage {
        self.inner.input_storage()
    }
}
