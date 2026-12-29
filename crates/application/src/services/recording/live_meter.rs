//! The frames a recording on a pipeline of its own has lost so far
//! (ADR-0349) and what its encoder did (ADR-0435), read while it runs, as
//! those of a program pipeline are.
//!
//! The capture session belongs to the recording, which stops it and lets
//! it go. A [`RecordingMeter`] only looks: it never waits for a recording
//! that is stopping, and never keeps a session, or a device, alive.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError, Weak};

use crate::ports::capture::{CaptureError, VideoCaptureMetricsSnapshot, VideoCaptureSession};
use crate::ports::performance_reports::EncodedVideo;
use crate::services::canvas_loop::{PacingMeter, PacingStats};
use crate::services::encode_loop::{EncodeMeter, EncodeProgress};

type Session = Option<Box<dyn VideoCaptureSession>>;

/// The capture session of a recording, and what counts its canvas and its
/// encoder.
#[derive(Debug)]
pub(super) struct MeteredCapture {
    session: Arc<Mutex<Session>>,
    pacing: Arc<PacingMeter>,
    encode: Arc<EncodeMeter>,
    video: EncodedVideo,
}

impl MeteredCapture {
    pub(super) fn new(
        session: Box<dyn VideoCaptureSession>,
        pacing: Arc<PacingMeter>,
        encode: Arc<EncodeMeter>,
        video: EncodedVideo,
    ) -> Self {
        Self {
            session: Arc::new(Mutex::new(Some(session))),
            pacing,
            encode,
            video,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn meter(&self) -> RecordingMeter {
        RecordingMeter {
            session: Arc::downgrade(&self.session),
            pacing: Arc::clone(&self.pacing),
            encode: Arc::clone(&self.encode),
            video: self.video.clone(),
        }
    }

    /// Stop the session and let it go; its last counters.
    pub(super) fn close(&self) -> (Result<(), CaptureError>, VideoCaptureMetricsSnapshot) {
        let session = self.lock().take();
        let Some(mut session) = session else {
            return (Ok(()), VideoCaptureMetricsSnapshot::default());
        };
        let stopped = session.stop();
        (stopped, session.metrics())
    }
}

impl Drop for MeteredCapture {
    /// The session goes with the recording, on its thread, even while a
    /// meter is being read.
    fn drop(&mut self) {
        drop(self.lock().take());
    }
}

/// Reads the frames a running recording has lost so far, and what its
/// encoder did.
#[derive(Debug, Clone)]
pub struct RecordingMeter {
    session: Weak<Mutex<Session>>,
    pacing: Arc<PacingMeter>,
    encode: Arc<EncodeMeter>,
    video: EncodedVideo,
}

impl RecordingMeter {
    /// The counters of the capture and of the canvas so far; `None` once
    /// the recording stops. Never waits.
    #[must_use]
    pub fn read(&self) -> Option<(VideoCaptureMetricsSnapshot, PacingStats)> {
        let session = self.session.upgrade()?;
        let session = match session.try_lock() {
            Ok(session) => session,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        let capture = session.as_ref()?.metrics();
        Some((capture, self.pacing.snapshot()))
    }

    /// Everything its encoder did so far; `None` once the recording stops,
    /// whose report then holds it. Never waits for a stop.
    #[must_use]
    pub fn encoded(&self) -> Option<EncodeProgress> {
        let session = self.session.upgrade()?;
        let runs = match session.try_lock() {
            Ok(session) => session.is_some(),
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner().is_some(),
            Err(TryLockError::WouldBlock) => false,
        };
        runs.then(|| self.encode.progress())
    }

    /// What the recording encodes (ADR-0368).
    #[must_use]
    pub fn video(&self) -> &EncodedVideo {
        &self.video
    }

    /// Whether its recording is gone, so nothing will be read again.
    #[must_use]
    pub fn is_over(&self) -> bool {
        self.session.strong_count() == 0
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::{FrameRate, PixelFormat};

    use super::*;
    use crate::ports::capture::{CaptureSourceId, VideoCaptureSourceDescriptor, VideoSourceKind};
    use crate::ports::encoding::{
        BackendId, LatencyMode, QualityPreset, RateControlModeKind, VideoCodec,
    };

    #[derive(Debug)]
    struct Counting(VideoCaptureSourceDescriptor, #[allow(dead_code)] Arc<()>);

    impl VideoCaptureSession for Counting {
        fn start(&mut self) -> Result<(), CaptureError> {
            Ok(())
        }

        fn stop(&mut self) -> Result<(), CaptureError> {
            Ok(())
        }

        fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
            &self.0
        }

        fn metrics(&self) -> VideoCaptureMetricsSnapshot {
            VideoCaptureMetricsSnapshot {
                frames_dropped: 7,
                ..VideoCaptureMetricsSnapshot::default()
            }
        }
    }

    fn capture(alive: &Arc<()>) -> MeteredCapture {
        let descriptor = VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new("test"),
            kind: VideoSourceKind::SyntheticTest,
            display_name: "Test".into(),
            native_resolution: None,
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        };
        MeteredCapture::new(
            Box::new(Counting(descriptor, Arc::clone(alive))),
            Arc::new(PacingMeter::new()),
            Arc::new(EncodeMeter::new()),
            EncodedVideo {
                backend: BackendId::new("software.test"),
                codec: VideoCodec::Av1,
                width: 1280,
                height: 720,
                frame_rate: FrameRate { num: 30, den: 1 },
                bitrate_kbps: None,
                rate_control: RateControlModeKind::Cq,
                preset: QualityPreset::Balanced,
                latency: LatencyMode::Balanced,
                keyframe_frames: 60,
                b_frames: 0,
                pixel_format: PixelFormat::Nv12,
            },
        )
    }

    #[test]
    fn a_meter_reads_while_the_recording_runs_and_never_waits_or_keeps_it() {
        let alive = Arc::new(());
        let capture = capture(&alive);
        let meter = capture.meter();
        assert_eq!(meter.read().unwrap().0.frames_dropped, 7);
        assert_eq!(meter.video().codec, VideoCodec::Av1);
        assert!(meter.encoded().is_some());

        // The recording is stopping: the reader does not wait for it.
        let stopping = capture.lock();
        assert!(meter.read().is_none() && meter.encoded().is_none());
        drop(stopping);

        let (stopped, last) = capture.close();
        assert!(stopped.is_ok());
        assert_eq!(last.frames_dropped, 7);
        assert_eq!(Arc::strong_count(&alive), 1, "the session is gone");
        assert!(meter.read().is_none() && meter.encoded().is_none());
        assert!(!meter.is_over());
        drop(capture);
        assert!(meter.is_over());
    }

    #[test]
    fn a_recording_dropped_without_a_stop_lets_its_session_go() {
        let alive = Arc::new(());
        let capture = capture(&alive);
        let meter = capture.meter();
        drop(capture);
        assert_eq!(Arc::strong_count(&alive), 1);
        assert!(meter.read().is_none());
    }
}
