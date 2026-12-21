//! The Windows launchers (ADR-0027, ADR-0072, ADR-0074): the primary
//! display through Windows.Graphics.Capture, encoded by NVENC H.264 on an
//! NVIDIA GPU or by rav1e otherwise. [`WgcVideo`] is the video side
//! [`super::launch::AvLauncher`] writes into a fragmented MP4 with its
//! recovery journal, next to the audio tracks; [`WindowsProgram`] is the
//! program pipeline Go Live streams from. Each opens its own capture and
//! encoder.
//!
//! The two assemblies are those of the live tests
//! `tests/tests/gpu_recording_live.rs` (GPU) and
//! `tests/tests/wgc_recording_live.rs` (CPU). Which one each uses is
//! decided once, by its first setup, and every launch uses it.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    VideoCapturePort, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::compositor::FrameConverter;
use openrecord_application::ports::encoding::{EncodingPort, RateControlMode, VideoCodec};
use openrecord_application::ports::recorder::LaunchError;
use openrecord_application::services::program_output::{
    ProgramAudio, ProgramLauncher, ProgramPipeline, ProgramRate,
};
use openrecord_application::services::recording::RecordingError;
use openrecord_capture::windows::WindowsCapturePort;
use openrecord_compositor::{CpuConverter, D3d11Compositor};
use openrecord_encoding::Rav1eBackend;
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device, NVIDIA_VENDOR_ID};
use openrecord_media_core::MediaClock;
use openrecord_nvenc::NvencBackend;
use tracing::{info, warn};

use super::launch::{VideoParts, VideoSide, AUDIO_WAIT};
use super::plan::{
    failed_stage, plan, program_plan, start_failure, VideoPath, CAPTURE_UNSUPPORTED, NO_CANVAS,
    NO_DISPLAY,
};
use crate::sound::{AppAudio, NoSound};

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

/// The Windows [`VideoSide`].
#[derive(Debug)]
pub struct WgcVideo {
    choice: EncoderChoice,
    prepared: OnceLock<Result<Prepared, String>>,
}

impl WgcVideo {
    /// A video side that may use the encoders of `choice`. Nothing is
    /// probed until the first setup or launch.
    #[must_use]
    pub fn new(choice: EncoderChoice) -> Self {
        Self {
            choice,
            prepared: OnceLock::new(),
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

impl VideoSide for WgcVideo {
    fn setup(&self) -> Result<String, String> {
        self.prepared()
            .as_ref()
            .map(|prepared| prepared.path.setup().to_owned())
            .map_err(Clone::clone)
    }

    fn name(&self) -> &'static str {
        self.prepared()
            .as_ref()
            .map_or("none", |prepared| prepared.path.name())
    }

    fn open(&self, clock: &Arc<dyn MediaClock>, session: u64) -> Result<VideoParts, LaunchError> {
        let prepared = self
            .prepared()
            .as_ref()
            .map_err(|reason| LaunchError::Failed(reason.clone()))?;
        let parts =
            assemble(prepared, clock).map_err(|reason| LaunchError::Failed(reason.into()))?;
        Ok(VideoParts {
            plan: plan(prepared.path, session, parts.source),
            capture: Box::new(parts.capture),
            encoding: parts.encoding,
            converter: parts.converter,
        })
    }
}

/// The capture, encoder and canvas of `prepared`, stamped on `clock`, and
/// the display they capture.
struct Assembly {
    capture: WindowsCapturePort,
    encoding: Box<dyn EncodingPort>,
    converter: Box<dyn FrameConverter>,
    source: VideoCaptureSourceDescriptor,
}

/// Assemble the capture, encoder and canvas of `prepared` and find the
/// primary display; the sentence to show when it fails.
fn assemble(prepared: &Prepared, clock: &Arc<dyn MediaClock>) -> Result<Assembly, &'static str> {
    let canvas = prepared.path.canvas();
    let (capture, encoding, converter): (
        WindowsCapturePort,
        Box<dyn EncodingPort>,
        Result<Box<dyn FrameConverter>, _>,
    ) = match &prepared.device {
        Some(device) => (
            WindowsCapturePort::with_gpu(Arc::clone(clock), Arc::clone(device)),
            Box::new(NvencBackend::new(Arc::clone(device))),
            D3d11Compositor::new(Arc::clone(device), canvas)
                .map(|converter| Box::new(converter) as Box<dyn FrameConverter>),
        ),
        None => (
            WindowsCapturePort::new(Arc::clone(clock)),
            Box::new(Rav1eBackend),
            CpuConverter::new(canvas)
                .map(|converter| Box::new(converter) as Box<dyn FrameConverter>),
        ),
    };
    let converter = converter.map_err(|error| {
        warn!(%error, "the canvas could not be prepared");
        NO_CANVAS
    })?;
    // Displays are listed primary first, windows after them.
    let source = block_on(capture.enumerate())
        .ok()
        .and_then(|sources| {
            sources
                .into_iter()
                .find(|source| source.kind == VideoSourceKind::Display)
        })
        .ok_or(NO_DISPLAY)?;
    Ok(Assembly {
        capture,
        encoding,
        converter,
        source,
    })
}

/// The Windows [`ProgramLauncher`] Go Live streams from: the primary
/// display, its canvas and its encoder, with the routed audio of the
/// application's engine (ADR-0075), all stamped on one clock.
pub struct WindowsProgram {
    choice: EncoderChoice,
    sound: Option<Arc<AppAudio>>,
    clock: Arc<dyn MediaClock>,
    prepared: OnceLock<Result<Prepared, String>>,
    /// Why the running pipeline has no sound, for a recording on it.
    no_sound: Mutex<Option<NoSound>>,
}

impl std::fmt::Debug for WindowsProgram {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowsProgram")
            .field("choice", &self.choice)
            .field("sound", &self.sound.is_some())
            .finish_non_exhaustive()
    }
}

impl WindowsProgram {
    /// A program that may use the encoders of `choice`, with the audio
    /// of `sound`, whose engine runs on `clock`. Nothing is probed until
    /// the first setup or launch.
    #[must_use]
    pub fn new(
        choice: EncoderChoice,
        sound: Option<Arc<AppAudio>>,
        clock: Arc<dyn MediaClock>,
    ) -> Self {
        Self {
            choice,
            sound,
            clock,
            prepared: OnceLock::new(),
            no_sound: Mutex::new(None),
        }
    }

    /// Whether Record runs on this program (ADR-0090): with NVENC, whose
    /// rate switches while it runs. rav1e cannot switch, so Record keeps
    /// a pipeline of its own there. Probes the hardware once.
    #[must_use]
    pub fn records(&self) -> bool {
        self.prepared()
            .as_ref()
            .is_ok_and(|prepared| prepared.path == VideoPath::NvencH264)
    }

    /// Why the pipeline last started has no sound; `None` when it has.
    #[must_use]
    pub fn no_sound(&self) -> Option<NoSound> {
        *self.no_sound.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_no_sound(&self, reason: Option<NoSound>) {
        *self.no_sound.lock().unwrap_or_else(PoisonError::into_inner) = reason;
    }

    /// Start the pipeline with `audio` on parts assembled for it.
    fn start(
        &self,
        prepared: &Prepared,
        rate: ProgramRate,
        audio: Option<ProgramAudio>,
    ) -> Result<ProgramPipeline, String> {
        let parts = assemble(prepared, &self.clock).map_err(str::to_owned)?;
        let sound = audio.is_some();
        block_on(ProgramPipeline::start_with_audio(
            program_plan(prepared.path, rate, parts.source),
            audio,
            Arc::clone(&self.clock),
            &parts.capture,
            parts.encoding.as_ref(),
            parts.converter,
        ))
        .map_err(|error| {
            log_start_failure(&error, sound);
            start_failure(&error).to_owned()
        })
    }

    fn prepared(&self) -> &Result<Prepared, String> {
        self.prepared.get_or_init(|| prepare(self.choice))
    }
}

impl ProgramLauncher for WindowsProgram {
    fn setup(&self) -> Result<String, String> {
        self.prepared()
            .as_ref()
            .map(|prepared| prepared.path.setup().to_owned())
            .map_err(Clone::clone)
    }

    fn launch(&self, rate: ProgramRate) -> Result<ProgramPipeline, String> {
        let prepared = self.prepared().as_ref().map_err(Clone::clone)?;
        // A program Record runs on encodes the recorded tracks too; one
        // Go Live alone streams from encodes the streamed mix alone.
        let shared = prepared.path == VideoPath::NvencH264;
        self.set_no_sound(None);
        let audio = match self.sound.as_ref().map(|sound| {
            if shared {
                sound.shared_audio(AUDIO_WAIT)
            } else {
                sound.program_audio(AUDIO_WAIT)
            }
        }) {
            None => None,
            Some(Ok(audio)) => Some(audio),
            Some(Err(reason)) => {
                warn!(reason = reason.name(), "the program runs without sound");
                self.set_no_sound(Some(reason));
                None
            }
        };
        if audio.is_none() {
            return self.start(prepared, rate, None);
        }
        // The picture matters more than the sound: once more without
        // the tracks when the pipeline refused them.
        self.start(prepared, rate, audio).or_else(|_| {
            warn!("the program starts again without sound");
            self.set_no_sound(Some(NoSound::TracksFailed));
            self.start(prepared, rate, None)
        })
    }

    /// NVENC switches its rate while it runs (ADR-0090); rav1e cannot, so
    /// a stream never joins its constant quality.
    fn rate_control(&self, rate: ProgramRate) -> Option<RateControlMode> {
        let prepared = self.prepared().as_ref().ok()?;
        (prepared.path == VideoPath::NvencH264).then(|| prepared.path.rate_control(rate))
    }
}

/// Log why the program pipeline did not start. Encoder errors name the
/// driver's status, which helps; the others may name a display, so only
/// the stage is logged.
fn log_start_failure(error: &RecordingError, sound: bool) {
    let stage = failed_stage(error);
    if let RecordingError::Encoder(encoder) = error {
        warn!(stage, sound, error = %encoder, "the program could not start");
    } else {
        warn!(stage, sound, "the program could not start");
    }
}
