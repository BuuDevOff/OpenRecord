//! The recordings on a pipeline of their own that run now (rav1e and
//! VP9), so that the frames they lose are counted while they run, as
//! those of the program's pipelines are (ADR-0349).

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use openrecord_application::ports::capture::VideoCaptureMetricsSnapshot;
use openrecord_application::ports::performance_reports::EncodedVideo;
use openrecord_application::services::canvas_loop::PacingStats;
use openrecord_application::services::encode_loop::EncodeProgress;
use openrecord_application::services::recording::RecordingMeter;

/// The meters of the recordings that run.
#[derive(Debug, Default)]
pub struct OwnRecordings(Mutex<Vec<RecordingMeter>>);

impl OwnRecordings {
    /// Count the frames of the recording `meter` reads until it ends.
    pub fn add(&self, meter: RecordingMeter) {
        let mut meters = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        meters.retain(|meter| !meter.is_over());
        meters.push(meter);
    }

    /// What each recording that runs encodes.
    pub fn videos(&self) -> Vec<EncodedVideo> {
        let mut meters = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        meters.retain(|meter| !meter.is_over());
        meters.iter().map(|meter| meter.video().clone()).collect()
    }

    /// The counters so far of each recording that runs. Never waits for
    /// one that is stopping.
    pub fn counters(&self) -> Vec<(VideoCaptureMetricsSnapshot, PacingStats)> {
        let mut meters = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        meters.retain(|meter| !meter.is_over());
        meters.iter().filter_map(RecordingMeter::read).collect()
    }

    /// What the encoder of each recording that runs did so far. Never waits
    /// for one that is stopping.
    pub fn progress(&self) -> Vec<EncodeProgress> {
        let mut meters = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        meters.retain(|meter| !meter.is_over());
        meters.iter().filter_map(RecordingMeter::encoded).collect()
    }
}

/// Those of the whole run.
pub fn own_recordings() -> &'static Arc<OwnRecordings> {
    static RECORDINGS: OnceLock<Arc<OwnRecordings>> = OnceLock::new();
    RECORDINGS.get_or_init(Arc::default)
}
