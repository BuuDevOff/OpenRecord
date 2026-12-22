//! The synthetic capture every scenario reads: a few frames of moving
//! bars delivered in turn at a fixed rate, stamped on arrival and dropped
//! when the queue is full, as screen captures do.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use openrecord_application::ports::capture::{
    CaptureError, CaptureSourceId, CapturedVideoFrame, PermissionKind, PermissionState,
    VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCapturePort,
    VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ApplicationError;
use openrecord_media_core::{ColorSpace, FrameRate, MediaClock, PixelFormat, VideoFrame};

/// The key of the synthetic source.
pub const SOURCE_KEY: &str = "bench:synthetic";

/// A synthetic capture: `frames` delivered in turn at `rate`, stamped
/// with `clock` on arrival and dropped when the queue is full. With
/// `count`, exactly that many frames are sent, stamped at the frame rate
/// from zero and waiting for room, then the stream closes: for offline
/// encodes.
pub struct Spec {
    pub size: (u32, u32),
    pub rate: FrameRate,
    pub frames: Vec<Arc<[u8]>>,
    pub clock: Arc<dyn MediaClock>,
    pub count: Option<u32>,
    pub kind: VideoSourceKind,
}

/// What a [`SyntheticCapture`] did over all its sessions.
#[derive(Debug, Default)]
pub struct CaptureCounters {
    pub opens: AtomicU64,
    pub delivered: AtomicU64,
    pub dropped: AtomicU64,
}

/// A [`Spec`] shared with the producer thread of each session, and what
/// its sessions did.
pub struct SyntheticCapture {
    spec: Arc<Spec>,
    counters: Arc<CaptureCounters>,
}

impl std::ops::Deref for SyntheticCapture {
    type Target = Spec;

    fn deref(&self) -> &Spec {
        &self.spec
    }
}

impl SyntheticCapture {
    pub fn new(spec: Spec) -> Self {
        Self {
            spec: Arc::new(spec),
            counters: Arc::default(),
        }
    }

    /// Sessions opened, frames delivered and frames dropped so far, over
    /// every session.
    pub fn counters(&self) -> Arc<CaptureCounters> {
        Arc::clone(&self.counters)
    }
}

impl Spec {
    pub fn descriptor(&self) -> VideoCaptureSourceDescriptor {
        VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new(SOURCE_KEY),
            kind: self.kind,
            display_name: "Synthetic".into(),
            native_resolution: Some(self.size),
            max_frame_rate: Some(self.rate),
            supports_hdr: false,
            has_audio: false,
        }
    }

    pub fn frame(&self, index: usize, pts: openrecord_media_core::Timestamp) -> VideoFrame {
        let (width, height) = self.size;
        VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width,
            height,
            stride: width * 4,
            data: Arc::clone(&self.frames[index % self.frames.len()]),
            color_space: ColorSpace::SRGB,
            pts,
        }
    }
}

/// `count` BGRA frames of vertical bars scrolling 12 pixels a frame over
/// a gradient.
pub fn bars_frames(width: u32, height: u32, count: u32) -> Vec<Arc<[u8]>> {
    (0..count).map(|index| bars(width, height, index)).collect()
}

/// Vertical bars scrolling `index × 12` pixels over a gradient.
fn bars(width: u32, height: u32, index: u32) -> Arc<[u8]> {
    let shift = index * 12;
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let byte = |value: u32| u8::try_from(value % 256).unwrap_or(0);
            let bar = ((x + shift) / 64).is_multiple_of(2);
            data.extend_from_slice(&[if bar { 200 } else { 40 }, byte(y), byte(x + shift), 255]);
        }
    }
    Arc::from(data.into_boxed_slice())
}

#[derive(Debug)]
struct SyntheticSession {
    descriptor: VideoCaptureSourceDescriptor,
    stop: Arc<AtomicBool>,
    counters: Arc<CaptureCounters>,
    thread: Option<JoinHandle<()>>,
}

impl VideoCaptureSession for SyntheticSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        self.stop.store(true, Ordering::SeqCst);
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
            frames_delivered: self.counters.delivered.load(Ordering::SeqCst),
            frames_dropped: self.counters.dropped.load(Ordering::SeqCst),
            ..VideoCaptureMetricsSnapshot::default()
        }
    }
}

#[async_trait]
impl VideoCapturePort for SyntheticCapture {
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
        self.counters.opens.fetch_add(1, Ordering::SeqCst);
        let (frames_tx, frames) = crossbeam_channel::bounded(config.frame_queue_capacity);
        let (_events_tx, events) = crossbeam_channel::bounded(config.event_queue_capacity);
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let stop = Arc::clone(&stop);
            let counters = Arc::clone(&self.counters);
            let capture = Arc::clone(&self.spec);
            std::thread::spawn(move || {
                if let Some(count) = capture.count {
                    // Every frame reaches the encoder: a stop waits for
                    // them, as a file being encoded does.
                    for index in 0..count {
                        let frame =
                            capture.frame(index as usize, capture.rate.pts(i64::from(index)));
                        let captured = CapturedVideoFrame {
                            capture_pts: frame.pts(),
                            frame,
                            source: CaptureSourceId::new(SOURCE_KEY),
                            dropped_since_last: 0,
                        };
                        if frames_tx.send(captured).is_err() {
                            break;
                        }
                        counters.delivered.fetch_add(1, Ordering::SeqCst);
                    }
                    return;
                }
                let interval = capture
                    .rate
                    .frame_duration()
                    .unwrap_or(Duration::from_millis(16));
                let mut next = Instant::now();
                let mut index = 0_u32;
                while !stop.load(Ordering::SeqCst) {
                    let frame = capture.frame(index as usize, capture.clock.now());
                    let captured = CapturedVideoFrame {
                        capture_pts: frame.pts(),
                        frame,
                        source: CaptureSourceId::new(SOURCE_KEY),
                        dropped_since_last: 0,
                    };
                    if frames_tx.try_send(captured).is_ok() {
                        counters.delivered.fetch_add(1, Ordering::SeqCst);
                    } else {
                        counters.dropped.fetch_add(1, Ordering::SeqCst);
                    }
                    index = index.wrapping_add(1);
                    next += interval;
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                }
            })
        };
        Ok(VideoCaptureOpenResult {
            session: Box::new(SyntheticSession {
                descriptor: source.clone(),
                stop,
                counters: Arc::clone(&self.counters),
                thread: Some(thread),
            }),
            frames,
            events,
        })
    }
}
