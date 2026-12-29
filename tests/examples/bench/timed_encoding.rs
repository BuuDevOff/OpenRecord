//! An encoder behind the encoding port, each feed and each frame's latency
//! timed exactly (ADR-0281): how long an accepted feed took, and the time
//! from the start of a frame's feed to its packet coming out of the
//! encoder.
//!
//! The streaming harness of `openrecord-streaming` includes this file
//! too; both name the statistics module `stats`.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use async_trait::async_trait;
use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncodedPacket, EncoderError,
    EncodingPort, RateControlMode, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::ApplicationError;
use openrecord_media_core::{FrameStorage, VideoFrame};

use crate::stats::FrameTimes;

/// What the encoders of one [`TimedEncoding`] did inside the window.
#[derive(Debug, Clone)]
pub struct EncoderTimes {
    /// How long each accepted feed took, and the time between feeds.
    pub feed: FrameTimes,
    /// From the start of a frame's feed to its packet coming out.
    pub latency: FrameTimes,
}

impl EncoderTimes {
    /// Count the frames whose feed starts in `[from, to)`.
    pub fn new(from: Instant, to: Instant) -> Self {
        Self {
            feed: FrameTimes::new(from, to),
            latency: FrameTimes::new(from, to),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug)]
struct TimedEncoder {
    inner: Box<dyn VideoEncoder + Send>,
    times: Arc<Mutex<EncoderTimes>>,
    /// Feed start of each frame whose packet has not come out, by
    /// presentation time, in feed order (no B-frames).
    pending: VecDeque<(i64, Instant)>,
}

impl TimedEncoder {
    fn observe(&mut self, out: &[EncodedPacket]) {
        let now = Instant::now();
        let mut times = lock(&self.times);
        for packet in out {
            while let Some(&(pts, fed)) = self.pending.front() {
                if pts > packet.pts.ticks {
                    break;
                }
                self.pending.pop_front();
                if pts == packet.pts.ticks {
                    times
                        .latency
                        .record(fed, now.saturating_duration_since(fed));
                    break;
                }
            }
        }
    }
}

impl VideoEncoder for TimedEncoder {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        let at = Instant::now();
        let fed = self.inner.feed(frame);
        if fed.is_ok() {
            lock(&self.times).feed.record(at, at.elapsed());
            self.pending.push_back((frame.pts().ticks, at));
        }
        fed
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        let before = out.len();
        let drained = self.inner.drain(out);
        self.observe(&out[before..]);
        drained
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        let before = out.len();
        let flushed = self.inner.flush(out);
        self.observe(&out[before..]);
        flushed
    }

    fn request_keyframe(&mut self) {
        self.inner.request_keyframe();
    }

    fn config(&self) -> &VideoEncoderConfig {
        self.inner.config()
    }

    fn switch_rate(&mut self, mode: RateControlMode, keyframe: bool) -> Result<(), EncoderError> {
        self.inner.switch_rate(mode, keyframe)
    }

    fn codec_config(&self) -> Option<Bytes> {
        self.inner.codec_config()
    }

    // Without it an encoder on the graphics card is taken for one that
    // reads the processor's memory, and the recording is refused.
    fn input_storage(&self) -> FrameStorage {
        self.inner.input_storage()
    }
}

/// An encoding port with every video encoder it opens timed into
/// `times`.
pub struct TimedEncoding {
    inner: Box<dyn EncodingPort>,
    times: Arc<Mutex<EncoderTimes>>,
}

impl std::fmt::Debug for TimedEncoding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TimedEncoding").finish_non_exhaustive()
    }
}

impl TimedEncoding {
    /// Time the encoders `inner` opens, for the frames whose feed starts
    /// in `[from, to)`.
    pub fn new(inner: Box<dyn EncodingPort>, (from, to): (Instant, Instant)) -> Self {
        Self {
            inner,
            times: Arc::new(Mutex::new(EncoderTimes::new(from, to))),
        }
    }

    /// What the encoders did so far.
    pub fn times(&self) -> EncoderTimes {
        lock(&self.times).clone()
    }
}

#[async_trait]
impl EncodingPort for TimedEncoding {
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
            times: Arc::clone(&self.times),
            pending: VecDeque::new(),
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
