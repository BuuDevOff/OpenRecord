//! The Windows launchers (ADR-0027, ADR-0072, ADR-0074): the primary
//! display through Windows.Graphics.Capture, encoded by NVENC H.264 on an
//! NVIDIA GPU or by rav1e otherwise. [`WgcVideo`] is the video side
//! [`super::launch::AvLauncher`] writes into a fragmented MP4 with its
//! recovery journal, next to the audio tracks; [`WindowsProgram`] is the
//! program pipeline Go Live streams from. Each opens its own capture and
//! encoder.
//!
//! [`camera`] composes the program for the virtual camera.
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
use openrecord_application::ports::compositor::{FrameConverter, SceneComposer};
use openrecord_application::ports::encoding::{EncodingPort, RateControlMode, VideoCodec};
use openrecord_application::ports::program::StillImageLoader;
use openrecord_application::ports::recorder::LaunchError;
use openrecord_application::services::program_canvas::{CanvasConfig, CanvasPorts, ProgramCanvas};
use openrecord_application::services::program_output::{
    ProgramAudio, ProgramLauncher, ProgramPipeline, ProgramRate,
};
use openrecord_application::services::recording::RecordingError;
use openrecord_application::services::scene::SceneService;
use openrecord_capture::windows::WindowsCapturePort;
use openrecord_capture::ImageFolderLister;
use openrecord_compositor::{CpuConverter, D3d11Compositor, SystemFontText};
use openrecord_encoding::Rav1eBackend;
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device, NVIDIA_VENDOR_ID};
use openrecord_media_core::{FrameStorage, MediaClock};
use openrecord_nvenc::NvencBackend;
use tracing::{info, warn};

// The virtual camera's canvases (ADR-0180): used once the composition
// root feeds the camera with `camera::fed_camera`.
#[cfg_attr(not(test), allow(dead_code))]
pub mod camera;
#[cfg(test)]
mod scene_canvas_tests;

use super::launch::{VideoParts, VideoSide, AUDIO_WAIT};
use super::plan::{
    failed_stage, plan, program_plan, start_failure, VideoPath, CAPTURE_UNSUPPORTED, NO_CANVAS,
    NO_DISPLAY,
};
use crate::sound::{AppAudio, NoSound};

/// Under Record when the active scene draws nothing.
pub const SCENE_EMPTY: &str = "The scene shows nothing: the recording is black.";

/// Under Record when no source of the active scene is drawn.
pub const SCENE_NOT_DRAWN: &str = "No source of the scene is drawn yet: the recording is black.";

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
            capture: parts.capture,
            encoding: parts.encoding,
            converter: parts.converter,
        })
    }
}

/// The capture, encoder and canvas of `prepared`, stamped on `clock`, and
/// the display they capture.
struct Assembly {
    capture: Box<dyn VideoCapturePort>,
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
        capture: Box::new(capture),
        encoding,
        converter,
        source,
    })
}

/// The scene the program composes, and what it draws images with.
#[derive(Clone)]
pub struct SceneSource {
    /// The scenes; the active one is composed.
    pub scenes: Arc<SceneService>,
    /// Still images of the scene.
    pub images: Arc<dyn StillImageLoader>,
}

/// The program canvas on the NVENC device of `prepared`: the active scene
/// composed there with its sources captured on the same device, handed
/// to NVENC with no readback (ADR-0061 section 14, step 3).
fn assemble_scene(
    prepared: &Prepared,
    device: &Arc<D3d11Device>,
    clock: &Arc<dyn MediaClock>,
    scene: &SceneSource,
) -> (Assembly, Arc<ProgramCanvas>) {
    let canvas_format = prepared.path.canvas();
    let composer_device = Arc::clone(device);
    let canvas = Arc::new(scene_canvas(
        Arc::clone(&scene.scenes),
        CanvasPorts {
            capture: Some(Arc::new(WindowsCapturePort::with_gpu(
                Arc::clone(clock),
                Arc::clone(device),
            ))),
            capture_unavailable: CAPTURE_UNSUPPORTED.to_owned(),
            images: Arc::clone(&scene.images),
            composer: Arc::new(move |format| {
                D3d11Compositor::new(Arc::clone(&composer_device), format)
                    .map(|composer| Box::new(composer) as Box<dyn SceneComposer>)
                    .map_err(|error| {
                        warn!(%error, "the program canvas could not be prepared");
                        NO_CANVAS.to_owned()
                    })
            }),
        },
        CanvasConfig {
            canvas: canvas_format,
            background: [0, 0, 0],
        },
        Arc::clone(clock),
    ));
    let converter = canvas.pass_through(FrameStorage::Gpu {
        backend: openrecord_gpu::d3d11::BACKEND,
    });
    let assembly = Assembly {
        capture: Box::new(ProgramCanvas::clone(&canvas)),
        encoding: Box::new(NvencBackend::new(Arc::clone(device))),
        converter: Box::new(converter),
        source: canvas.descriptor(),
    };
    (assembly, canvas)
}

/// The program canvas composing the active scene of `scenes` with
/// `ports`, as the preview draws it: text sources with the system fonts
/// (ADR-0139) and slideshow folders listed from the disk (ADR-0165).
fn scene_canvas(
    scenes: Arc<SceneService>,
    ports: CanvasPorts,
    config: CanvasConfig,
    clock: Arc<dyn MediaClock>,
) -> ProgramCanvas {
    ProgramCanvas::new(scenes, ports, config, clock)
        .with_text(Arc::new(SystemFontText::new()))
        .with_image_folders(Arc::new(ImageFolderLister::new()))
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
    /// The scene composed with NVENC; the primary display without it.
    scene: Option<SceneSource>,
    /// The canvas of the pipeline last started, for the note under Record.
    canvas: Mutex<Option<Arc<ProgramCanvas>>>,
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
            scene: None,
            canvas: Mutex::new(None),
        }
    }

    /// Compose the active scene of `scene` with NVENC instead of capturing
    /// the primary display (ADR-0061 section 14), once there is an active
    /// scene with at least one item: a new installation, which has no
    /// scene, keeps recording the display. rav1e keeps the display.
    #[must_use]
    pub fn with_scene(mut self, scene: SceneSource) -> Self {
        self.scene = Some(scene);
        self
    }

    /// The scene to compose when the program starts now: with NVENC, and
    /// an active scene that holds an item.
    fn scene_in_use(&self, prepared: &Prepared) -> Option<&SceneSource> {
        prepared.device.as_ref()?;
        let scene = self.scene.as_ref()?;
        let active = scene.scenes.active()?;
        let collection = scene.scenes.snapshot();
        let holds_items = collection
            .scene(active)
            .is_some_and(|scene| !scene.items.is_empty());
        holds_items.then_some(scene)
    }

    /// What Record should say of the picture: that the scene shows
    /// nothing, or which of its sources are not drawn; `None` when every
    /// source is drawn or the program captures the display.
    #[must_use]
    pub fn canvas_note(&self) -> Option<String> {
        let canvas = self
            .canvas
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()?;
        let shown = canvas.shown();
        match (shown.layers, shown.not_drawn.len()) {
            // Sources still opening are not a black picture yet.
            (0, 0) if shown.waiting > 0 => None,
            (0, 0) => Some(SCENE_EMPTY.to_owned()),
            (0, _) => Some(SCENE_NOT_DRAWN.to_owned()),
            (_, 0) => None,
            (_, 1) => Some("1 source of the scene is not drawn.".to_owned()),
            (_, count) => Some(format!("{count} sources of the scene are not drawn.")),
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

    /// Whether the program has an audio engine to take its sound from.
    #[must_use]
    pub fn has_sound(&self) -> bool {
        self.sound.is_some()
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
        let in_use = self.scene_in_use(prepared);
        *self.canvas.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let parts = match (&prepared.device, in_use) {
            (Some(device), Some(scene)) => {
                let (parts, canvas) = assemble_scene(prepared, device, &self.clock, scene);
                *self.canvas.lock().unwrap_or_else(PoisonError::into_inner) = Some(canvas);
                parts
            }
            _ => assemble(prepared, &self.clock).map_err(str::to_owned)?,
        };
        let sound = audio.is_some();
        block_on(ProgramPipeline::start_with_audio(
            program_plan(prepared.path, rate, parts.source),
            audio,
            Arc::clone(&self.clock),
            parts.capture.as_ref(),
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
            .map(|prepared| {
                if self.scene_in_use(prepared).is_some() {
                    prepared.path.scene_setup().to_owned()
                } else {
                    prepared.path.setup().to_owned()
                }
            })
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
