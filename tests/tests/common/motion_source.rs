//! A synthetic source whose every frame differs from the one before, for
//! full-motion benchmarks (`gpu_recording_live`, scenario S-02 with a
//! synthetic source).
//!
//! The frames are BGRA pseudo-random noise, prepared before the run:
//! [`RING`] of them, sent in turn at the requested rate, so producing one
//! costs the clone of an `Arc`. Noise is the worst case for an encoder: no
//! bit budget describes it fully, so CBR spends all of it. It is not a
//! film; quality comparisons need real content and VMAF, which this source
//! does not give.
//!
//! The frames are in system memory: the compositor uploads each one to
//! the GPU, a copy that a screen capture on the GPU path does not make,
//! so the CPU time of a run includes that upload.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use crossbeam_channel::{bounded, Sender, TrySendError};
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CaptureSourceId, CapturedVideoFrame, PermissionKind,
    PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ApplicationError;
use openrecord_media_core::{ColorSpace, FrameRate, MediaClock, PixelFormat, VideoFrame};

/// Distinct frames sent in turn.
pub const RING: u64 = 8;

/// Identifier of the synthetic source.
pub const SOURCE_ID: &str = "bench.motion";

/// BGRA pseudo-random noise, different for every `seed`.
fn noise(width: u32, height: u32, seed: u64) -> Arc<[u8]> {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64 ^ seed.wrapping_mul(0xD6E8_FEB8_6659_FD93);
    let pixels = width as usize * height as usize;
    let mut data = Vec::with_capacity(pixels * 4);
    for _ in 0..pixels {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let [b, g, r, ..] = state.to_le_bytes();
        data.extend_from_slice(&[b, g, r, 255]);
    }
    Arc::from(data.into_boxed_slice())
}

/// The synthetic source as a [`VideoCapturePort`] with one source.
#[derive(Debug)]
pub struct MotionSource {
    clock: Arc<dyn MediaClock>,
    size: (u32, u32),
    rate: FrameRate,
    frames: Arc<[Arc<[u8]>]>,
}

impl MotionSource {
    /// A source of `size` at `rate`, stamping its frames with `clock`.
    /// Prepares the frames now: [`RING`] × width × height × 4 bytes.
    pub fn new(clock: Arc<dyn MediaClock>, size: (u32, u32), rate: FrameRate) -> Self {
        let frames: Vec<Arc<[u8]>> = (1..=RING).map(|seed| noise(size.0, size.1, seed)).collect();
        Self {
            clock,
            size,
            rate,
            frames: Arc::from(frames.into_boxed_slice()),
        }
    }

    /// The descriptor of the one source.
    pub fn descriptor(&self) -> VideoCaptureSourceDescriptor {
        VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new(SOURCE_ID),
            kind: VideoSourceKind::SyntheticTest,
            display_name: "Full-motion noise".into(),
            native_resolution: Some(self.size),
            max_frame_rate: Some(self.rate),
            supports_hdr: false,
            has_audio: false,
        }
    }
}

#[async_trait]
impl VideoCapturePort for MotionSource {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![self.descriptor()])
    }

    async fn permission_state(
        &self,
        _kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        Ok(PermissionState::Granted)
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        if source.id.as_str() != SOURCE_ID {
            return Err(CaptureError::UnsupportedConfig(format!(
                "unknown video source {}",
                source.id
            )));
        }
        let (frames, frame_rx) = bounded(config.frame_queue_capacity.max(1));
        let (events, event_rx) = bounded(config.event_queue_capacity.max(1));
        let session = MotionSession {
            descriptor: self.descriptor(),
            producer: Some(Producer {
                clock: Arc::clone(&self.clock),
                size: self.size,
                period: config
                    .frame_rate
                    .frame_duration()
                    .unwrap_or(Duration::from_millis(16)),
                frames: Arc::clone(&self.frames),
                sender: frames,
            }),
            events,
            counters: Arc::new(Counters::default()),
            thread: None,
        };
        Ok(VideoCaptureOpenResult {
            session: Box::new(session),
            frames: frame_rx,
            events: event_rx,
        })
    }
}

#[derive(Debug, Default)]
struct Counters {
    stop: AtomicBool,
    delivered: AtomicU64,
    dropped: AtomicU64,
}

/// What the producing thread owns. Its sender is the only one, so the
/// frame stream closes when the thread ends.
#[derive(Debug)]
struct Producer {
    clock: Arc<dyn MediaClock>,
    size: (u32, u32),
    period: Duration,
    frames: Arc<[Arc<[u8]>]>,
    sender: Sender<CapturedVideoFrame>,
}

impl Producer {
    /// Send a frame every `period` until told to stop or the receiver
    /// goes. A frame that finds the queue full is dropped and counted, as
    /// a capture backend does. After a stall longer than two periods the
    /// schedule restarts from now instead of sending a burst.
    fn run(self, counters: &Counters) {
        let source = CaptureSourceId::new(SOURCE_ID);
        let (width, height) = self.size;
        let mut next = Instant::now();
        let mut index = 0_usize;
        let mut dropped_since_last = 0_u32;
        while !counters.stop.load(Ordering::Acquire) {
            let now = Instant::now();
            if now < next {
                std::thread::sleep(next - now);
                continue;
            }
            next = if now > next + self.period * 2 {
                now + self.period
            } else {
                next + self.period
            };
            let pts = self.clock.now();
            let frame = CapturedVideoFrame {
                frame: VideoFrame::Cpu {
                    format: PixelFormat::Bgra8,
                    width,
                    height,
                    stride: width * 4,
                    data: Arc::clone(&self.frames[index % self.frames.len()]),
                    color_space: ColorSpace::SRGB,
                    pts,
                },
                source: source.clone(),
                capture_pts: pts,
                dropped_since_last,
            };
            index += 1;
            match self.sender.try_send(frame) {
                Ok(()) => {
                    counters.delivered.fetch_add(1, Ordering::Relaxed);
                    dropped_since_last = 0;
                }
                Err(TrySendError::Full(_)) => {
                    counters.dropped.fetch_add(1, Ordering::Relaxed);
                    dropped_since_last = dropped_since_last.saturating_add(1);
                }
                Err(TrySendError::Disconnected(_)) => break,
            }
        }
    }
}

#[derive(Debug)]
struct MotionSession {
    descriptor: VideoCaptureSourceDescriptor,
    producer: Option<Producer>,
    events: Sender<CaptureEvent>,
    counters: Arc<Counters>,
    thread: Option<JoinHandle<()>>,
}

impl VideoCaptureSession for MotionSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        let Some(producer) = self.producer.take() else {
            return Ok(());
        };
        let counters = Arc::clone(&self.counters);
        self.thread = Some(
            std::thread::Builder::new()
                .name("bench-motion-source".into())
                .spawn(move || producer.run(&counters))
                .map_err(|error| CaptureError::UnsupportedConfig(error.to_string()))?,
        );
        let _ = self.events.try_send(CaptureEvent::Started);
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        self.counters.stop.store(true, Ordering::Release);
        // Never started: dropping the producer closes the stream.
        self.producer = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot {
            frames_delivered: self.counters.delivered.load(Ordering::Relaxed),
            frames_dropped: self.counters.dropped.load(Ordering::Relaxed),
            signal_losses: 0,
        }
    }
}
