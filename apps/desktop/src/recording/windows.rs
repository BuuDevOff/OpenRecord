//! The Windows launcher (ADR-0027): the primary display through
//! Windows.Graphics.Capture, encoded by NVENC H.264 on an NVIDIA GPU or by
//! rav1e otherwise, into a fragmented MP4 with its recovery journal.
//!
//! The two assemblies are those of the live tests
//! `tests/tests/gpu_recording_live.rs` (GPU) and
//! `tests/tests/wgc_recording_live.rs` (CPU). Which one a recording uses is
//! decided once, by [`RecordingLauncher::setup`], and every launch uses it.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use futures::executor::block_on;
use openrecord_application::ports::capture::VideoCapturePort;
use openrecord_application::ports::compositor::FrameConverter;
use openrecord_application::ports::encoding::{EncodingPort, VideoCodec};
use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedFile, RecordingLauncher,
};
use openrecord_application::services::recording::{
    Recording, RecordingError, RecordingOutput, RecordingReport,
};
use openrecord_capture::windows::WindowsCapturePort;
use openrecord_compositor::{CpuConverter, D3d11Compositor};
use openrecord_encoding::Rav1eBackend;
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device, NVIDIA_VENDOR_ID};
use openrecord_media_core::SystemMediaClock;
use openrecord_muxing::Muxer;
use openrecord_nvenc::NvencBackend;
use openrecord_recovery::{
    create_journal_file, create_recording_file, journal_path_for, JournalHeader,
};
use tracing::{info, warn};

use super::plan::{
    create_failure, failed_stage, lost_frames, plan, recorded_file, start_failure, VideoPath,
    CAPTURE_UNSUPPORTED, NO_CANVAS, NO_DISPLAY, STOP_FAILED,
};

/// Which encoders the launcher may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncoderChoice {
    /// NVENC H.264 when the GPU offers it, the software encoder otherwise.
    Auto,
    /// The software encoder, whatever the GPU. For the live test of the
    /// path computers without NVENC take.
    #[cfg_attr(not(test), allow(dead_code))]
    Software,
}

/// What every launch records with, decided once.
#[derive(Debug)]
struct Prepared {
    path: VideoPath,
    /// The NVIDIA device that captures, composes and encodes, for
    /// [`VideoPath::NvencH264`].
    device: Option<Arc<D3d11Device>>,
}

/// The Windows [`RecordingLauncher`].
#[derive(Debug)]
pub struct WindowsLauncher {
    choice: EncoderChoice,
    prepared: OnceLock<Result<Prepared, String>>,
    /// Identifier of the last recording, for its plan and journal.
    sessions: AtomicU64,
}

impl WindowsLauncher {
    /// A launcher that may use the encoders of `choice`. Nothing is probed
    /// until the first setup or launch.
    #[must_use]
    pub fn new(choice: EncoderChoice) -> Self {
        Self {
            choice,
            prepared: OnceLock::new(),
            sessions: AtomicU64::new(0),
        }
    }

    fn prepared(&self) -> &Result<Prepared, String> {
        self.prepared.get_or_init(|| prepare(self.choice))
    }
}

/// Check display capture and pick the encoder.
fn prepare(choice: EncoderChoice) -> Result<Prepared, String> {
    if !WindowsCapturePort::is_supported() {
        warn!("Windows.Graphics.Capture is not supported: nothing can be recorded");
        return Err(CAPTURE_UNSUPPORTED.to_owned());
    }
    let device = match choice {
        EncoderChoice::Auto => nvenc_h264_device(),
        EncoderChoice::Software => None,
    };
    let path = VideoPath::choose(device.is_some());
    info!(path = path.name(), "recordings use this video path");
    Ok(Prepared { path, device })
}

/// The first NVIDIA device, when NVENC encodes H.264 on it.
fn nvenc_h264_device() -> Option<Arc<D3d11Device>> {
    let device = match D3d11Device::create(AdapterPreference::Vendor(NVIDIA_VENDOR_ID)) {
        Ok(device) => device,
        Err(error) => {
            info!(%error, "no NVIDIA device: recordings use the software encoder");
            return None;
        }
    };
    let probe = match NvencBackend::new(Arc::clone(&device)).probe() {
        Ok(probe) => probe,
        Err(error) => {
            info!(%error, "NVENC is not offered: recordings use the software encoder");
            return None;
        }
    };
    let h264 = openrecord_nvenc::descriptor(&probe)
        .is_some_and(|found| found.supported_video_codecs.contains(&VideoCodec::H264));
    if !h264 {
        info!("NVENC does not encode H.264 here: recordings use the software encoder");
    }
    h264.then_some(device)
}

/// Files a launch created, removed again unless the launch succeeds.
#[derive(Debug, Default)]
struct Created(Vec<PathBuf>);

impl Created {
    /// Keep the files: the recording owns them now.
    fn keep(mut self) {
        self.0.clear();
    }
}

impl Drop for Created {
    fn drop(&mut self) {
        for path in &self.0 {
            if let Err(error) = fs::remove_file(path) {
                warn!(%error, "a file of a failed launch could not be removed");
            }
        }
    }
}

/// Create the recording and its journal next to it. The recording file
/// has a second handle, so its syncs run beside the writes (ADR-0051).
fn create_output(
    path: &Path,
    session: u64,
    created: &mut Created,
) -> Result<RecordingOutput, LaunchError> {
    let file = create_recording_file(path).map_err(|error| create_failure(&error))?;
    created.0.push(path.to_owned());
    let media = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let header = JournalHeader {
        session,
        media,
        container: "fmp4".into(),
    };
    // A journal left under this name makes the name taken, as the file.
    let journal = create_journal_file(path, &header).map_err(|error| create_failure(&error))?;
    created.0.push(journal_path_for(path));
    Ok(RecordingOutput {
        sink: Box::new(file),
        journal: Some(Box::new(journal)),
    })
}

impl RecordingLauncher for WindowsLauncher {
    fn setup(&self) -> Result<String, String> {
        self.prepared()
            .as_ref()
            .map(|prepared| prepared.path.setup().to_owned())
            .map_err(Clone::clone)
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let prepared = self
            .prepared()
            .as_ref()
            .map_err(|reason| LaunchError::Failed(reason.clone()))?;
        let session = self.sessions.fetch_add(1, Ordering::Relaxed) + 1;
        let mut created = Created::default();
        let output = create_output(path, session, &mut created)?;

        let clock = Arc::new(SystemMediaClock::new());
        let canvas = prepared.path.canvas();
        let (capture, encoding, converter): (
            WindowsCapturePort,
            Box<dyn EncodingPort>,
            Result<Box<dyn FrameConverter>, _>,
        ) = match &prepared.device {
            Some(device) => (
                WindowsCapturePort::with_gpu(clock.clone(), Arc::clone(device)),
                Box::new(NvencBackend::new(Arc::clone(device))),
                D3d11Compositor::new(Arc::clone(device), canvas)
                    .map(|converter| Box::new(converter) as Box<dyn FrameConverter>),
            ),
            None => (
                WindowsCapturePort::new(clock.clone()),
                Box::new(Rav1eBackend),
                CpuConverter::new(canvas)
                    .map(|converter| Box::new(converter) as Box<dyn FrameConverter>),
            ),
        };
        let converter = converter.map_err(|error| {
            warn!(%error, "the canvas could not be prepared");
            LaunchError::Failed(NO_CANVAS.into())
        })?;
        // Displays are listed primary first.
        let source = block_on(capture.enumerate())
            .ok()
            .and_then(|sources| sources.into_iter().next())
            .ok_or_else(|| LaunchError::Failed(NO_DISPLAY.into()))?;
        let recording = block_on(Recording::start(
            plan(prepared.path, session, source),
            clock,
            &capture,
            encoding.as_ref(),
            converter,
            &Muxer::default(),
            output,
        ))
        .map_err(|error| {
            let stage = failed_stage(&error);
            // Encoder errors name the driver's status, which helps; the
            // others may name a display, so only the stage is logged.
            if let RecordingError::Encoder(encoder) = &error {
                warn!(stage, error = %encoder, "the recording could not start");
            } else {
                warn!(stage, "the recording could not start");
            }
            LaunchError::Failed(start_failure(&error).into())
        })?;
        created.keep();
        Ok(Box::new(LiveRecording {
            path: path.to_owned(),
            video: prepared.path,
            recording,
        }))
    }
}

/// A recording the Windows launcher started.
#[derive(Debug)]
struct LiveRecording {
    path: PathBuf,
    video: VideoPath,
    recording: Recording,
}

impl LaunchedRecording for LiveRecording {
    fn recorded(&self) -> Duration {
        self.recording.recorded().unwrap_or_default()
    }

    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        let Self {
            path,
            video,
            recording,
        } = *self;
        let report = recording.stop().map_err(|error| {
            warn!(%error, "the recording pipeline did not stop");
            STOP_FAILED.to_owned()
        })?;
        log_counts(video, &report);
        let on_disk = fs::metadata(&path).ok().map(|metadata| metadata.len());
        Ok(recorded_file(path, &report, on_disk))
    }
}

/// The pipeline's counters, for diagnosing a recording that lost frames.
fn log_counts(video: VideoPath, report: &RecordingReport) {
    let pacing = report.canvas.pacing;
    let latency = report.encode.feed_to_packet;
    let micros = |at: Option<Duration>| at.map_or(0, |at| at.as_micros());
    info!(
        path = video.name(),
        state = ?report.state,
        recorded_ms = report.recorded.as_millis(),
        captured = report.capture.frames_delivered,
        dropped_at_capture = report.capture.frames_dropped,
        presented = pacing.frames_presented,
        repeated = pacing.repeats,
        superseded = pacing.frames_superseded,
        late = pacing.frames_late,
        late_same_slot = pacing.frames_late_same_slot,
        slots_skipped = pacing.slots_skipped,
        encoded = report.encode.frames_encoded,
        skipped_busy = report.encode.frames_skipped_busy,
        over_budget = report.encode.frames_over_budget,
        encode_p50_us = micros(latency.quantile(500)),
        encode_p99_us = micros(latency.quantile(990)),
        encode_max_us = micros(latency.max()),
        lost = lost_frames(report),
        "recording pipeline counts"
    );
}
