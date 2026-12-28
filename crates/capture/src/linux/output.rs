//! What every Linux capture session hands its frames and events to.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crossbeam_channel::{bounded, Sender};
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CaptureEventReceiver, CaptureRegion, CapturedVideoFrame,
    VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureSourceDescriptor,
    VideoFrameReceiver,
};
use openrecord_media_core::VideoFrame;
use tracing::info;

use crate::region::RegionTracker;
use crate::shared::{require_queue_capacity, DropNewestProducer, Lifecycle};

/// The producing half of one session.
#[derive(Debug)]
pub(super) struct Output {
    pub descriptor: VideoCaptureSourceDescriptor,
    pub lifecycle: Lifecycle,
    frames: DropNewestProducer<CapturedVideoFrame>,
    events: Sender<CaptureEvent>,
    signal_losses: AtomicU64,
    /// The region a region capture keeps (ADR-0107); `None` delivers the
    /// whole source.
    region: Option<Mutex<RegionTracker>>,
}

/// An output and the receivers of its session.
pub(super) type Opened = (Arc<Output>, VideoFrameReceiver, CaptureEventReceiver);

impl Output {
    pub(super) fn open(
        source: &VideoCaptureSourceDescriptor,
        config: &VideoCaptureConfig,
        region: Option<RegionTracker>,
    ) -> Result<Opened, CaptureError> {
        require_queue_capacity("frame", config.frame_queue_capacity)?;
        require_queue_capacity("event", config.event_queue_capacity)?;
        let (frame_tx, frames) = bounded(config.frame_queue_capacity);
        let (event_tx, events) = bounded(config.event_queue_capacity);
        let output = Self {
            descriptor: source.clone(),
            lifecycle: Lifecycle::default(),
            frames: DropNewestProducer::new(frame_tx),
            events: event_tx,
            signal_losses: AtomicU64::new(0),
            region: region.map(Mutex::new),
        };
        Ok((Arc::new(output), frames, events))
    }

    /// Lifecycle events are best effort, as in every capture backend.
    pub(super) fn emit(&self, event: CaptureEvent) {
        if event == CaptureEvent::SignalLost {
            self.signal_losses.fetch_add(1, Ordering::Relaxed);
        }
        let _ = self.events.try_send(event);
    }

    /// The part to deliver of a source that is `size` now: all of it, the
    /// region, or `None` while the region lies outside.
    pub(super) fn area(&self, size: (u32, u32)) -> Option<CaptureRegion> {
        let Some(tracker) = &self.region else {
            return Some(CaptureRegion::whole(size.0, size.1));
        };
        let mut tracker = tracker.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(event) = tracker.resize(size) {
            info!(?event, "capture region changed visibility");
            self.emit(event);
        }
        tracker.effective()
    }

    /// Hand `frame` over, or drop it when the queue is full.
    pub(super) fn submit(&self, frame: VideoFrame) {
        let source = self.descriptor.id.clone();
        let pts = frame.pts();
        self.frames.submit(|dropped_since_last| CapturedVideoFrame {
            frame,
            source,
            capture_pts: pts,
            dropped_since_last,
        });
    }

    /// End the frame stream.
    pub(super) fn close(&self) {
        self.frames.close();
    }

    pub(super) fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot {
            frames_delivered: self.frames.delivered(),
            frames_dropped: self.frames.dropped(),
            signal_losses: self.signal_losses.load(Ordering::Relaxed),
        }
    }
}
