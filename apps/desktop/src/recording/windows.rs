//! The Windows launchers (ADR-0027, ADR-0072, ADR-0074): the primary
//! display through Windows.Graphics.Capture, or DXGI Desktop Duplication
//! where this Windows build lacks it (ADR-0140, [`DisplayBackend`]),
//! encoded by NVENC H.264 on an NVIDIA GPU, by a Media Foundation H.264
//! encoder on any other computer that has one ([`media_foundation`]), or
//! by rav1e. [`WgcVideo`] is the video side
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
//! decided once, by its first setup, and every launch uses it; a start
//! after the GPU was reset or removed makes a new device ([`prepared`]).

use std::sync::{Arc, Mutex, PoisonError};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    RegionCapturePort, VideoCaptureConfig, VideoCapturePort, VideoCaptureSourceDescriptor,
    VideoSourceKind,
};
use openrecord_application::ports::compositor::{CanvasFormat, FrameConverter, SceneComposer};
use openrecord_application::ports::encoding::{
    AudioCodec, EncodingPort, RateControlMode, VideoCodec, VideoEncoderConfig,
};
use openrecord_application::ports::graphics_cards::CardChoice;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::program::StillImageLoader;
use openrecord_application::ports::recorder::{LaunchError, RecordedTracks};
use openrecord_application::services::delay_protection::slate::EmergencySlate;
use openrecord_application::services::encoder_settings::encoder_choice::PassedOver;
use openrecord_application::services::encoder_settings::output::EncoderControls;
use openrecord_application::services::game_picture::GamePicture;
use openrecord_application::services::multi_canvas::StreamEncode;
use openrecord_application::services::program_canvas::{
    CanvasConfig, CanvasPorts, FollowedProgram, ProgramCanvas,
};
use openrecord_application::services::program_output::{
    ProgramAudio, ProgramLauncher, ProgramPipeline, ProgramPlan, ProgramRate,
};
use openrecord_application::services::recording::RecordingError;
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::source_status::SourceReconnects;
use openrecord_capture::windows::duplication::DxgiDuplicationPort;
use openrecord_capture::windows::WindowsCapturePort;
use openrecord_compositor::{CpuConverter, D3d11Compositor};
use openrecord_domain::canvas::{CanvasColor, CanvasSet, CanvasSettings, ConfiguredCanvas};
use openrecord_encoding::{MediaFoundationBackend, Rav1eBackend};
use openrecord_gpu::d3d11::{AdapterInfo, AdapterPreference, D3d11Device};
use openrecord_media_core::{FrameRate, FrameStorage, MediaClock, PixelFormat};
use openrecord_nvenc::NvencBackend;
use tracing::{info, warn};

mod av1_recording;
#[cfg(test)]
mod av1_recording_tests;
#[cfg(test)]
mod browser_inputs_tests;
pub mod camera;
#[cfg(test)]
mod camera_steady_tests;
pub mod canvases;
#[cfg(test)]
mod capability_plan_tests;
mod clips;
#[cfg(test)]
mod display_backend_tests;
mod encoder_fallback;
#[cfg(test)]
mod encoder_fallback_tests;
mod encoder_retry;
mod encoder_textures;
#[cfg(test)]
mod encoder_textures_tests;
mod filterer;
#[cfg(test)]
mod filterer_tests;
#[cfg(test)]
mod gpu_sources_tests;
mod media_foundation;
#[cfg(test)]
pub(super) mod media_foundation_tests;
mod output_settings;
#[cfg(test)]
mod output_settings_tests;
mod prepared;
mod processing;
#[cfg(test)]
mod processing_tests;
mod program_facts;
#[cfg(test)]
mod program_follow_tests;
mod readback;
#[cfg(test)]
mod scale_filter_tests;
#[cfg(test)]
mod scene_canvas_tests;
#[cfg(test)]
mod scene_edits_tests;
#[cfg(test)]
mod scene_inputs_tests;
#[cfg(test)]
mod scene_shape_tests;
mod slate;
mod software_load;
mod software_scene;
#[cfg(test)]
pub(super) mod software_scene_tests;
#[cfg(test)]
mod source_parity_tests;
mod stream_encode;
#[cfg(test)]
mod stream_encode_tests;
mod studio_canvas;
#[cfg(test)]
mod studio_canvas_tests;
mod transfer_log;
#[cfg(test)]
mod transfer_log_tests;
#[cfg(test)]
mod transition_canvas_tests;
mod transitions;
mod unchanged;
#[cfg(test)]
mod unchanged_tests;
mod vp9_recording;
#[cfg(test)]
mod vp9_recording_tests;
#[cfg(test)]
mod widget_tests;

use super::launch::{VideoParts, VideoSide, AUDIO_WAIT};
use super::plan::{
    failed_stage, plan, program_plan, start_failure, VideoPath, CAPTURE_UNSUPPORTED, FRAME_RATE,
    NO_CANVAS, NO_DISPLAY,
};
use crate::preview_media::devices;
use crate::scene_inputs::SceneInputs;
use crate::sound::{AppAudio, NoSound};
use crate::widgets::Widgets;
use encoder_fallback::NotReady;
use prepared::{PreparedSlot, SceneDevice};

pub use encoder_fallback::launched;
pub use media_foundation::listed_backend;
pub use output_settings::ProgramEncoder;
pub use processing::SystemCards;
pub use stream_encode::stream_launchers;

/// Under Record when the active scene draws nothing.
pub const SCENE_EMPTY: &str = "The scene shows nothing: the recording is black.";

/// Under Record when no source of the active scene is drawn.
pub const SCENE_NOT_DRAWN: &str = "No source of the scene is drawn yet: the recording is black.";

/// Which encoders the launcher may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncoderChoice {
    /// NVENC H.264 when the GPU offers it, a Media Foundation H.264
    /// encoder otherwise, rav1e without either.
    Auto,
    /// rav1e, whatever the computer has. For the live test of the path
    /// computers without an H.264 encoder take.
    #[cfg_attr(not(test), allow(dead_code))]
    Software,
}

/// What every launch records with, decided once, and again after its
/// device was lost.
#[derive(Debug)]
struct Prepared {
    path: VideoPath,
    /// The device that captures and composes: the NVIDIA one, which also
    /// encodes, for [`VideoPath::NvencH264`]; the graphics card's whose
    /// encoder runs, else the default adapter's, for
    /// [`VideoPath::MediaFoundationH264`].
    device: Option<Arc<D3d11Device>>,
    /// What captures the displays.
    display: DisplayBackend,
    /// What the H.264 encoder of the path offers (ADR-0245), read when it
    /// was chosen.
    encoder: Option<EncoderControls>,
    /// Why each encoder before this path's is not used (ADR-0330).
    passed: Vec<PassedOver>,
    /// What composes the scenes [`VideoPath::SoftwareAv1`] encodes
    /// (ADR-0321).
    scene_device: SceneDevice,
}

impl Prepared {
    /// Whether this path composes scenes; no device is made to say it.
    fn composes(&self) -> bool {
        match self.path {
            VideoPath::NvencH264 | VideoPath::MediaFoundationH264 { .. } => self.device.is_some(),
            VideoPath::SoftwareAv1 => self.scene_device.may_compose(),
        }
    }

    /// The device the scenes are composed on: the path's own with an
    /// H.264 encoder, one made now otherwise.
    fn composer(&self) -> Option<&Arc<D3d11Device>> {
        match self.path {
            VideoPath::NvencH264 | VideoPath::MediaFoundationH264 { .. } => self.device.as_ref(),
            VideoPath::SoftwareAv1 => self.scene_device.get(),
        }
    }
}

/// What captures the displays (ADR-0140).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DisplayBackend {
    /// Windows.Graphics.Capture: displays and windows, the frames kept on
    /// the GPU when the pipeline runs on one.
    Wgc,
    /// DXGI Desktop Duplication, where this Windows build lacks WGC:
    /// displays only, the pointer drawn in, the frames copied to the CPU
    /// and uploaded by the compositor on a GPU pipeline. Its displays
    /// carry WGC's ids, so a scene's display source opens on either.
    Duplication,
}

impl DisplayBackend {
    /// The backend of this system.
    fn of_system() -> Self {
        Self::choose(WindowsCapturePort::is_supported())
    }

    /// WGC when `wgc_supported`, duplication otherwise.
    fn choose(wgc_supported: bool) -> Self {
        if wgc_supported {
            Self::Wgc
        } else {
            Self::Duplication
        }
    }

    /// The name logs give it.
    fn name(self) -> &'static str {
        match self {
            Self::Wgc => WindowsCapturePort::BACKEND,
            Self::Duplication => DxgiDuplicationPort::BACKEND,
        }
    }

    /// A port of this backend stamping frames on `clock`, delivering them
    /// on `device` when WGC can and one is given.
    fn port(
        self,
        clock: &Arc<dyn MediaClock>,
        device: Option<&Arc<D3d11Device>>,
    ) -> Box<dyn VideoCapturePort> {
        match (self, device) {
            (Self::Wgc, Some(device)) => Box::new(WindowsCapturePort::with_gpu(
                Arc::clone(clock),
                Arc::clone(device),
            )),
            (Self::Wgc, None) => Box::new(WindowsCapturePort::new(Arc::clone(clock))),
            (Self::Duplication, _) => Box::new(DxgiDuplicationPort::new(Arc::clone(clock))),
        }
    }

    /// The region capture of this backend (ADR-0107, ADR-0196), made as
    /// [`port`](Self::port) makes its capture: it lists the same
    /// displays, and crops each to the region a display source keeps.
    fn region_port(
        self,
        clock: &Arc<dyn MediaClock>,
        device: Option<&Arc<D3d11Device>>,
    ) -> Arc<dyn RegionCapturePort> {
        match (self, device) {
            (Self::Wgc, Some(device)) => Arc::new(WindowsCapturePort::with_gpu(
                Arc::clone(clock),
                Arc::clone(device),
            )),
            (Self::Wgc, None) => Arc::new(WindowsCapturePort::new(Arc::clone(clock))),
            (Self::Duplication, _) => Arc::new(DxgiDuplicationPort::new(Arc::clone(clock))),
        }
    }
}

/// The Windows [`VideoSide`].
#[derive(Debug)]
pub struct WgcVideo {
    choice: EncoderChoice,
    prepared: PreparedSlot,
    /// Where the saved encoder settings are read at each start (ADR-0263).
    output: output_settings::SavedSettings,
    /// The program whose scene is recorded on a pipeline of its own
    /// (ADR-0321); the primary display alone without it.
    program: Option<Arc<WindowsProgram>>,
}

impl WgcVideo {
    /// A video side that may use the encoders of `choice`. Nothing is
    /// probed until the first setup or launch.
    #[must_use]
    pub fn new(choice: EncoderChoice) -> Self {
        Self {
            choice,
            prepared: PreparedSlot::default(),
            output: output_settings::SavedSettings::default(),
            program: None,
        }
    }

    fn prepared(&self) -> Arc<Prepared> {
        self.prepared.get_or_prepare(|| self.probe())
    }
}

/// Pick the display capture and the encoder, on `card` when one is chosen
/// (ADR-0345).
fn prepare(choice: EncoderChoice, card: &CardChoice<AdapterInfo>) -> Prepared {
    let backend = DisplayBackend::of_system();
    if backend == DisplayBackend::Duplication {
        info!("Windows.Graphics.Capture is not supported: displays are captured through DXGI Desktop Duplication");
    }
    let mut passed = Vec::new();
    if *card == CardChoice::Missing {
        passed.push(PassedOver::ChosenCardMissing);
    }
    let found = first_path(
        choice,
        || processing::nvenc_adapter(card).and_then(nvenc_h264_device),
        |passed| media_foundation::h264_device(card, passed),
        &mut passed,
    );
    let (path, device, encoder) = match found {
        Some((path, device, controls)) => (path, Some(device), Some(controls)),
        None => (VideoPath::SoftwareAv1, None, None),
    };
    info!(
        path = path.name(),
        capture = backend.name(),
        "recordings use this video path"
    );
    Prepared {
        path,
        device,
        display: backend,
        encoder,
        passed,
        scene_device: SceneDevice::on(processing::scene_adapter(card)),
    }
}

/// The first H.264 path `choice` allows that is there: what `nvenc` finds,
/// then what `media_foundation` does; `None` for rav1e. Why each one before
/// it is not used is added to `passed`. The capability report plans the
/// same order (ADR-0167).
fn first_path<D, C>(
    choice: EncoderChoice,
    nvenc: impl FnOnce() -> Result<(D, C), PassedOver>,
    media_foundation: impl FnOnce(&mut Vec<PassedOver>) -> Option<(VideoPath, D, C)>,
    passed: &mut Vec<PassedOver>,
) -> Option<(VideoPath, D, C)> {
    match choice {
        EncoderChoice::Auto => match nvenc() {
            Ok((device, controls)) => Some((VideoPath::NvencH264, device, controls)),
            Err(reason) => {
                passed.push(reason);
                media_foundation(passed)
            }
        },
        EncoderChoice::Software => None,
    }
}

/// The device of `adapter`, an NVIDIA one, when NVENC encodes H.264 on it, and what
/// NVENC offers there.
///
/// # Errors
///
/// Why NVENC is not used.
fn nvenc_h264_device(
    adapter: AdapterPreference,
) -> Result<(Arc<D3d11Device>, EncoderControls), PassedOver> {
    let device = match D3d11Device::create(adapter) {
        Ok(device) => device,
        Err(error) => {
            info!(%error, "no NVIDIA device: NVENC does not encode the recordings");
            return Err(PassedOver::NoNvidia);
        }
    };
    let probe = match NvencBackend::new(Arc::clone(&device)).probe() {
        Ok(probe) => probe,
        Err(error) => {
            info!(%error, "NVENC is not offered: it does not encode the recordings");
            return Err(PassedOver::NvencNotOffered);
        }
    };
    let h264 = openrecord_nvenc::descriptor(&probe)
        .is_some_and(|found| found.supported_video_codecs.contains(&VideoCodec::H264));
    if !h264 {
        info!("NVENC does not encode H.264 here: it does not encode the recordings");
    }
    h264.then(|| openrecord_nvenc::controls(&probe).map(|controls| (device, controls)))
        .flatten()
        .ok_or(PassedOver::NvencNotOffered)
}

impl VideoSide for WgcVideo {
    fn setup(&self) -> Result<String, String> {
        match &self.program {
            Some(program) => ProgramLauncher::setup(program.as_ref()),
            None => Ok(self.prepared().path.setup().to_owned()),
        }
    }

    fn name(&self) -> &'static str {
        match &self.program {
            Some(program) => program.path().name(),
            None => self.prepared().path.name(),
        }
    }

    fn open(&self, clock: &Arc<dyn MediaClock>, session: u64) -> Result<VideoParts, LaunchError> {
        if let Some(scene) = self.scene_parts(session) {
            return scene;
        }
        self.follow_card();
        let prepared = self
            .prepared
            .for_start(|| self.probe(), media_foundation::proven);
        let parts =
            assemble(&prepared, clock).map_err(|reason| LaunchError::Failed(reason.into()))?;
        let parts = self.on_threads(&prepared, parts);
        Ok(VideoParts {
            plan: self.settled(&prepared, plan(prepared.path, session, parts.source))?,
            capture: parts.capture,
            encoding: parts.encoding,
            converter: parts.converter,
            canvas: None,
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
    let capture = prepared.display.port(clock, prepared.device.as_ref());
    let encoding = prepared.path.encoding(prepared.device.as_ref());
    // CPU frames of the duplication are uploaded to the device.
    let converter: Result<Box<dyn FrameConverter>, _> = match &prepared.device {
        Some(device) if prepared.path.reads_textures() => {
            D3d11Compositor::new(Arc::clone(device), canvas)
                .map(|converter| Box::new(converter) as _)
        }
        Some(device) => {
            readback::ReadBack::new(device, canvas).map(|converter| Box::new(converter) as _)
        }
        None => CpuConverter::new(canvas).map(|converter| Box::new(converter) as _),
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

impl VideoPath {
    /// Whether this path's encoder reads the composed textures as they
    /// are, NVENC as a graphics card's own encoder (ADR-0330); the others
    /// read frames copied to the CPU.
    const fn reads_textures(self) -> bool {
        matches!(
            self,
            Self::NvencH264 | Self::MediaFoundationH264 { hardware: true }
        )
    }

    /// The port of this path's encoder, on the device it composes on.
    fn encoding(self, device: Option<&Arc<D3d11Device>>) -> Box<dyn EncodingPort> {
        match (self, device) {
            (Self::NvencH264, Some(device)) => Box::new(NvencBackend::new(Arc::clone(device))),
            (Self::MediaFoundationH264 { hardware }, Some(device)) => Box::new(
                software_scene::bound_to(media_foundation::backend(device, hardware), device),
            ),
            (Self::MediaFoundationH264 { .. }, None) => Box::new(MediaFoundationBackend::new()),
            (Self::SoftwareAv1, Some(device)) => {
                Box::new(software_scene::bound_to(Rav1eBackend, device))
            }
            (Self::NvencH264 | Self::SoftwareAv1, _) => Box::new(Rav1eBackend),
        }
    }
}

/// The scene the program composes, and what it draws images with.
#[derive(Clone)]
pub struct SceneSource {
    /// The scenes; the active one is composed.
    pub scenes: Arc<SceneService>,
    /// Still images of the scene.
    pub images: Arc<dyn StillImageLoader>,
    /// Where Reconnect on a lost source is asked (ADR-0197); `None`: a
    /// lost source stays lost until the scene stops showing it.
    pub reconnects: Option<Arc<SourceReconnects>>,
    /// What its chat and alert widgets draw (ADR-0331); `None`: they are
    /// reported as not drawn.
    pub widgets: Option<Widgets>,
}

/// `canvas` drawing every kind of source as the previews do, through the
/// one [`SceneInputs`] of the app (ADR-0332): the region of a display
/// source captured by `display`'s region port on `device` (ADR-0196),
/// and the sources asked for through the reconnects of `scene` opened
/// again (ADR-0197). Every canvas recorded, streamed or fed to the
/// virtual camera passes here, and shows its scenes as they are arranged
/// on the stage, whatever its size.
fn with_scene_inputs(
    canvas: ProgramCanvas,
    scene: &SceneSource,
    display: DisplayBackend,
    clock: &Arc<dyn MediaClock>,
    device: Option<&Arc<D3d11Device>>,
) -> ProgramCanvas {
    SceneInputs::of_system(
        Some(display.region_port(clock, device)),
        devices::video_device_feeds(),
        scene.reconnects.clone(),
        scene.widgets.clone(),
    )
    .apply(canvas.laid_out_as_on_the_stage())
}

/// The program canvas on the device of an encoder that reads textures: the
/// active scene composed there with its sources captured on the same
/// device (uploaded to it from the duplication), handed to NVENC or to the
/// card's Media Foundation encoder with no readback (ADR-0061 section 14,
/// step 3, ADR-0330). What the device moved while it ran is
/// logged at its stop (ADR-0128).
#[cfg(test)]
fn assemble_scene(
    device: &Arc<D3d11Device>,
    (display, capture): (DisplayBackend, Arc<dyn VideoCapturePort>),
    clock: &Arc<dyn MediaClock>,
    scene: &SceneSource,
    program: Option<&FollowedProgram>,
    shape: SceneShape,
) -> (Assembly, Arc<ProgramCanvas>) {
    assemble_with_game(
        device,
        (display, capture),
        clock,
        scene,
        program,
        shape,
        Arc::default(),
    )
}

/// [`assemble_scene`], drawing the full-screen game for the clips while
/// `game` asks for it (ADR-0364).
fn assemble_with_game(
    device: &Arc<D3d11Device>,
    (display, capture): (DisplayBackend, Arc<dyn VideoCapturePort>),
    clock: &Arc<dyn MediaClock>,
    scene: &SceneSource,
    program: Option<&FollowedProgram>,
    shape: SceneShape,
    game: Arc<GamePicture>,
) -> (Assembly, Arc<ProgramCanvas>) {
    // Frame time and capture to output, for the Stats panel (ADR-0267).
    let canvas = Arc::new(with_scene_inputs(
        device_canvas(device, scene, program, Some(capture), shape, clock)
            .with_game(game)
            .with_render_metrics(Arc::clone(crate::stats::media_metrics()) as _),
        scene,
        display,
        clock,
        Some(device),
    ));
    let converter = canvas.pass_through(FrameStorage::Gpu {
        backend: openrecord_gpu::d3d11::BACKEND,
    });
    let assembly = Assembly {
        capture: Box::new(transfer_log::TransferLog::new(
            Box::new(ProgramCanvas::clone(&canvas)),
            Arc::clone(device),
            transfer_log::to_log(),
        )),
        encoding: Box::new(NvencBackend::new(Arc::clone(device))),
        converter: Box::new(converter),
        source: canvas.descriptor(),
    };
    (assembly, canvas)
}

/// The program canvas of `scene` composed on `device` at `shape`, its
/// sources captured by `capture`, its layers filtered on the same device
/// (ADR-0127); the Program of `program` rather than the active scene
/// when given, its fades and wipes mixed on the device (ADR-0260).
fn device_canvas(
    device: &Arc<D3d11Device>,
    scene: &SceneSource,
    program: Option<&FollowedProgram>,
    capture: Option<Arc<dyn VideoCapturePort>>,
    shape: SceneShape,
    clock: &Arc<dyn MediaClock>,
) -> ProgramCanvas {
    let composer_device = Arc::clone(device);
    scene_canvas(
        Arc::clone(&scene.scenes),
        program,
        CanvasPorts {
            capture,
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
            canvas: shape.canvas,
            background: [0, 0, 0],
        },
        Arc::clone(clock),
    )
    .with_filterer(Arc::new(filterer::D3d11Filterer::new(
        Arc::clone(device),
        shape.canvas,
    )))
    .with_transitions(transitions::composers(device))
}

/// How large, how fast and in which colour the program composes the
/// active scene: the first enabled canvas of the canvas set of Settings >
/// Video (ADR-0130), in the pixel format of the video path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SceneShape {
    /// The canvas composed, the layout of the stage drawn at its size.
    canvas: CanvasFormat,
    frame_rate: FrameRate,
    /// Width and height of the encoded picture: the canvas's, smaller on
    /// the software path (ADR-0321).
    encoded: (u32, u32),
}

/// Seconds between two keyframes of the program, whatever its rate: the
/// 60 frames of `plan::KEYFRAME_INTERVAL` at 30 fps.
const KEYFRAME_SECONDS: u32 = 2;

impl SceneShape {
    /// The video path's own canvas at the recordings' 30 fps, as before a
    /// canvas set is read.
    fn of_path(path: VideoPath) -> Self {
        Self {
            canvas: path.canvas(),
            frame_rate: FRAME_RATE,
            encoded: path.size(),
        }
    }

    /// The canvas of `settings` on `path`: its size, frame rate and
    /// output colour, composed in NV12. The software path encodes it
    /// smaller, at 30 frames per second at most (ADR-0321). A colour kept
    /// that is none of the choices of Settings, which no path composes, is
    /// BT.709 as Settings shows it.
    fn of_settings(path: VideoPath, settings: CanvasSettings) -> Self {
        let size = (settings.size.width, settings.size.height);
        Self {
            canvas: CanvasFormat {
                width: size.0,
                height: size.1,
                pixel_format: PixelFormat::Nv12,
                color_space: CanvasColor::of(settings.color)
                    .unwrap_or(CanvasColor::Rec709)
                    .space(),
            },
            frame_rate: path.encoded_rate(settings.frame_rate),
            encoded: path.encoded_size(size),
        }
    }

    /// The canvas a scene is composed at when no set can be read: the
    /// path's own in H.264, the standard PC canvas otherwise.
    fn unread(path: VideoPath) -> Self {
        match (path, CanvasSet::standard().enabled().next()) {
            (VideoPath::SoftwareAv1, Some(pc)) => Self::of_settings(path, pc.settings()),
            _ => Self::of_path(path),
        }
    }

    /// The shape of the first enabled canvas of the set kept in
    /// `preferences`, the standard set when none is saved (what the Video
    /// page of Settings shows then); `path`'s own canvas when there is no
    /// store or it cannot be read.
    fn read(path: VideoPath, preferences: Option<&dyn PreferencesStore>) -> Self {
        let Some(preferences) = preferences else {
            return Self::unread(path);
        };
        let set = match preferences.canvas_set() {
            Ok(set) => set.unwrap_or_else(CanvasSet::standard),
            Err(error) => {
                warn!(%error, "the canvases could not be read; the program keeps its own");
                return Self::unread(path);
            }
        };
        let first = set.enabled().next().map(ConfiguredCanvas::settings);
        first.map_or_else(
            || Self::unread(path),
            |settings| Self::of_settings(path, settings),
        )
    }

    /// What the program captures at this shape, in one sentence for the
    /// user.
    fn setup(self, path: VideoPath) -> String {
        format!(
            "The active scene, {}×{} at {} fps, {}.",
            self.encoded.0,
            self.encoded.1,
            fps_text(self.frame_rate),
            path.encoder_name()
        )
    }

    /// `plan` at this shape.
    fn apply(self, mut plan: ProgramPlan) -> ProgramPlan {
        self.apply_to(&mut plan.capture, &mut plan.encoder);
        plan
    }

    /// The canvas paced at its rate, the encoder at its size, format,
    /// rate and colour, a keyframe every [`KEYFRAME_SECONDS`].
    fn apply_to(self, capture: &mut VideoCaptureConfig, encoder: &mut VideoEncoderConfig) {
        capture.frame_rate = self.frame_rate;
        self.apply_to_encoder(encoder);
    }

    fn apply_to_encoder(self, encoder: &mut VideoEncoderConfig) {
        (encoder.width, encoder.height) = self.encoded;
        encoder.input_pixel_format = self.canvas.pixel_format;
        encoder.frame_rate = self.frame_rate;
        encoder.color_space = self.canvas.color_space;
        let rate = self.frame_rate;
        encoder.gop.keyframe_interval_frames = (u64::from(KEYFRAME_SECONDS) * u64::from(rate.num))
            .div_ceil(u64::from(rate.den.max(1)))
            .clamp(1, u64::from(u32::MAX))
            .try_into()
            .unwrap_or(u32::MAX);
    }
}

/// A frame rate as the user reads it: `30`, `29.97`.
fn fps_text(rate: FrameRate) -> String {
    if rate.den <= 1 {
        return rate.num.to_string();
    }
    let text = format!("{:.2}", f64::from(rate.num) / f64::from(rate.den));
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The program canvas composing the active scene of `scenes` with
/// `ports`; [`with_scene_inputs`] gives it what draws the sources. With
/// `program`, the Program of that studio canvas instead, its stinger
/// played over its stinger transitions (ADR-0141).
fn scene_canvas(
    scenes: Arc<SceneService>,
    program: Option<&FollowedProgram>,
    ports: CanvasPorts,
    config: CanvasConfig,
    clock: Arc<dyn MediaClock>,
) -> ProgramCanvas {
    let canvas = ProgramCanvas::new(scenes, ports, config, clock);
    match program {
        Some(program) => canvas.with_program(program.clone()),
        None => canvas,
    }
}

/// The Windows [`ProgramLauncher`] Go Live streams from: the primary
/// display, its canvas and its encoder, with the routed audio of the
/// application's engine (ADR-0075), all stamped on one clock.
pub struct WindowsProgram {
    choice: EncoderChoice,
    sound: Option<Arc<AppAudio>>,
    clock: Arc<dyn MediaClock>,
    /// Shared with the canvases made beside it (ADR-0276).
    prepared: PreparedSlot,
    /// Probes the hardware for what is prepared.
    probe: processing::Probe,
    /// Why the running pipeline has no sound, for a recording on it.
    no_sound: Mutex<Option<NoSound>>,
    /// What the emergency slate of the pipeline last started is encoded
    /// with (ADR-0300).
    slate: Mutex<Option<slate::SlatePlan>>,
    /// The scene composed; the primary display until it holds a source.
    scene: Option<SceneSource>,
    /// The canvas of the pipeline last started, for the note under Record.
    canvas: Mutex<Option<Arc<ProgramCanvas>>>,
    /// Where the canvas set is kept (ADR-0130), read at each start; the
    /// video path's own canvas without it.
    canvases: Option<Arc<dyn PreferencesStore>>,
    /// The studio canvas whose Program is composed instead of the active
    /// scene (TASK.md 5.7b).
    program: Option<FollowedProgram>,
    /// The canvas composed beside the program (ADR-0276); `None` for the
    /// program, which composes the first enabled canvas.
    canvas_id: Option<openrecord_domain::ids::CanvasId>,
    /// The capture port shared with the canvases beside it (ADR-0276).
    shared_capture: Option<Arc<canvases::CanvasCapture>>,
    /// What the encoder of a stream with an encode of its own differs by
    /// (ADR-0321); `None` for a canvas's shared program.
    encode: Option<StreamEncode>,
    /// Whether this computer has a VP9 encoder for recordings (ADR-0343).
    vp9: vp9_recording::Listing,
    /// What the pipeline last started was opened with (ADR-0364).
    opened: unchanged::Opened,
    /// When the clips show the full-screen game (ADR-0364).
    game: Arc<GamePicture>,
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
            prepared: PreparedSlot::default(),
            probe: processing::Probe::default(),
            no_sound: Mutex::new(None),
            slate: Mutex::new(None),
            scene: None,
            canvas: Mutex::new(None),
            canvases: None,
            program: None,
            canvas_id: None,
            shared_capture: None,
            encode: None,
            vp9: vp9_recording::Listing::default(),
            opened: unchanged::Opened::default(),
            game: Arc::default(),
        }
    }

    /// Compose the Program of `program` instead of the active scene, with
    /// its stinger played over its stinger transitions (ADR-0141): what
    /// studio mode puts on air is what Record and Go Live get. The scene is
    /// composed once that Program holds an item, as the active scene is
    /// without it.
    #[must_use]
    pub fn with_program(mut self, program: FollowedProgram) -> Self {
        self.program = Some(program);
        self
    }

    /// Compose the active scene at the first enabled canvas of the set
    /// kept in `preferences` (Settings > Video, ADR-0130): its size, frame
    /// rate and colour, read at each start. The primary display, when no
    /// scene is composed, keeps the video path's canvas.
    #[must_use]
    pub fn with_canvases(mut self, preferences: Arc<dyn PreferencesStore>) -> Self {
        self.canvases = Some(preferences);
        self
    }

    /// The shape the active scene is composed at when it starts now.
    fn scene_shape(&self, path: VideoPath) -> SceneShape {
        let shape = match self.canvas_id {
            Some(id) => SceneShape::of_canvas(path, self.canvases.as_deref(), id),
            None => SceneShape::read(path, self.canvases.as_deref()),
        };
        self.slowed(shape)
    }

    /// Compose the active scene of `scene` instead of capturing the
    /// primary display (ADR-0061 section 14; for rav1e ADR-0321), once
    /// there is an active scene with at least one item: a new
    /// installation, which has no scene, keeps recording the display.
    #[must_use]
    pub fn with_scene(mut self, scene: SceneSource) -> Self {
        self.scene = Some(scene);
        self
    }

    /// The Program composed when the program starts now: that of the
    /// studio canvas the canvas composed has the mode of (ADR-0273).
    fn followed(&self) -> Option<FollowedProgram> {
        if let Some(id) = self.canvas_id {
            return self.followed_beside(id);
        }
        studio_canvas::followed_on(self.program.as_ref(), self.canvases.as_deref())
    }

    /// The scene to compose when the program starts now: an active scene,
    /// or the Program followed, that holds an item, on a path that
    /// composes.
    fn scene_in_use(&self, prepared: &Prepared) -> Option<&SceneSource> {
        if !prepared.composes() {
            return None;
        }
        let scene = self.scene.as_ref()?;
        let followed = self.followed();
        let active = match &followed {
            Some(program) => program.scene()?,
            None => scene.scenes.active()?,
        };
        // The scenes the Program is composed from: in studio mode its own
        // copy, without the Preview's edits (ADR-0273).
        let collection = followed
            .as_ref()
            .and_then(FollowedProgram::scenes)
            .unwrap_or_else(|| scene.scenes.snapshot());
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
        picture_note(&canvas)
    }

    /// Whether Record runs on this program (ADR-0090): with H.264, whose
    /// encoders switch their rate while they run. rav1e cannot switch, so Record keeps
    /// a pipeline of its own there. Probes the hardware once.
    #[must_use]
    pub fn records(&self) -> bool {
        self.prepared().path.switches_rate()
    }

    /// The video path the program uses. Probes the hardware once.
    pub(in crate::recording) fn path(&self) -> VideoPath {
        self.prepared().path
    }

    /// The video path a pipeline started now takes, its encoder tried.
    pub(in crate::recording) fn path_at_start(&self) -> VideoPath {
        self.for_start().path
    }

    /// The codecs of the recorded tracks `tracks` keeps, in the routing as
    /// it is now; empty without an audio engine to take the sound from.
    #[must_use]
    pub fn recorded_codecs(&self, tracks: &RecordedTracks) -> Vec<AudioCodec> {
        self.sound
            .as_ref()
            .map_or_default(|sound| sound.recorded_codecs(tracks))
    }

    /// Why the pipeline last started has no sound; `None` when it has.
    #[must_use]
    pub fn no_sound(&self) -> Option<NoSound> {
        *self.no_sound.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_no_sound(&self, reason: Option<NoSound>) {
        *self.no_sound.lock().unwrap_or_else(PoisonError::into_inner) = reason;
    }

    /// Start the pipeline with `audio` on parts assembled for it. An
    /// encoder that does not open is replaced by the next one, once
    /// (ADR-0330).
    fn start(
        &self,
        prepared: &Arc<Prepared>,
        rate: ProgramRate,
        audio: Option<ProgramAudio>,
    ) -> Result<ProgramPipeline, NotReady> {
        let sound = audio.is_some();
        let (used, (parts, plan)) = encoder_fallback::once_more(
            prepared,
            |refused| {
                self.prepared.replace(
                    refused,
                    |first| self.asked(first),
                    media_foundation::after_refusal,
                )
            },
            |prepared| Ok((Arc::clone(prepared), self.ready(prepared, rate)?)),
        )?;
        let (path, device) = (used.path, used.device.clone());
        let clip_video = clips::clip_video(path, device.clone(), &plan.encoder);
        let encoder = plan.encoder.clone();
        block_on(ProgramPipeline::start_with_audio(
            plan,
            audio,
            Arc::clone(&self.clock),
            parts.capture.as_ref(),
            parts.encoding.as_ref(),
            parts.converter,
        ))
        .map(|pipeline| pipeline.with_clip_video(clip_video))
        .inspect(|pipeline| {
            let plan = slate::SlatePlan::new(path, device, encoder, pipeline.sound());
            *self.slate.lock().unwrap_or_else(PoisonError::into_inner) = Some(plan);
        })
        .map_err(|error| {
            log_start_failure(&error, sound);
            NotReady::Said(start_failure(&error).to_owned())
        })
    }

    /// The parts of a pipeline on `prepared` and its plan. An encoder that
    /// another one replaces is opened here; one of a codec a stream asks
    /// for is not, as its failure says nothing of the program's.
    fn ready(
        &self,
        prepared: &Arc<Prepared>,
        rate: ProgramRate,
    ) -> Result<(Assembly, ProgramPlan), NotReady> {
        *self.canvas.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let (mut parts, shape) = if let Some((parts, canvas, shape)) = self.compose(prepared) {
            *self.canvas.lock().unwrap_or_else(PoisonError::into_inner) = Some(canvas);
            (parts, shape)
        } else {
            self.refuses_display(prepared).map_err(NotReady::Said)?;
            let parts = assemble(prepared, &self.clock)
                .map_err(|reason| NotReady::Said(reason.to_owned()))?;
            (
                processing::on_threads(prepared, parts, self.threads()),
                self.slowed(SceneShape::of_path(prepared.path)),
            )
        };
        let plan = self
            .own_encode(
                prepared.path,
                shape.apply(program_plan(prepared.path, rate, parts.source.clone())),
                |plan| self.settled(prepared, plan, rate),
                rate,
            )
            .map_err(NotReady::Said)?;
        if prepared.falls_back() && plan.encoder.codec == VideoCodec::H264 {
            parts.encoding =
                encoder_fallback::opened(parts.encoding, &plan.encoder_backend, &plan.encoder)
                    .map_err(NotReady::Encoder)?;
        }
        parts.converter = Box::new(processing::Running::on(&self.prepared, parts.converter));
        Ok((parts, plan))
    }

    /// The scene in use composed on `prepared`'s path, its canvas and its
    /// shape; `None` when the primary display is captured instead.
    fn compose(&self, prepared: &Prepared) -> Option<(Assembly, Arc<ProgramCanvas>, SceneShape)> {
        self.compose_at(prepared, || self.scene_shape(prepared.path))
    }

    /// [`compose`](Self::compose) at the shape `shape` gives.
    fn compose_at(
        &self,
        prepared: &Prepared,
        shape: impl FnOnce() -> SceneShape,
    ) -> Option<(Assembly, Arc<ProgramCanvas>, SceneShape)> {
        let scene = self.scene_in_use(prepared)?;
        let device = prepared.composer()?;
        let shape = shape();
        let capture = (
            prepared.display,
            self.capture_port(prepared.display, device),
        );
        let followed = self.followed();
        let (clock, followed) = (&self.clock, followed.as_ref());
        let path = prepared.path;
        let (parts, canvas) = if path.reads_textures() {
            let game = Arc::clone(&self.game);
            assemble_with_game(device, capture, clock, scene, followed, shape, game)
        } else {
            software_scene::assemble(device, capture, clock, scene, followed, shape)
        };
        let parts = Assembly {
            encoding: path.encoding_with(Some(device), self.threads()),
            ..parts
        };
        Some((parts, canvas, shape))
    }

    fn prepared(&self) -> Arc<Prepared> {
        self.prepared.get_or_prepare(|| self.probe())
    }

    /// What a pipeline starts with now, its encoder tried by the first
    /// start (ADR-0324), on the card chosen now unless one runs already
    /// (ADR-0345). One that did not open is tried again when it is asked
    /// something else (ADR-0350).
    fn for_start(&self) -> Arc<Prepared> {
        self.follow_card();
        self.prepared.for_ask(
            || self.probe(),
            media_foundation::proven,
            |first| self.asked(first),
            |first, _| self.tried_again(first),
        )
    }
}

impl ProgramLauncher for WindowsProgram {
    fn setup(&self) -> Result<String, String> {
        let prepared = self.prepared();
        self.refuses_display(&prepared)?;
        Ok(if self.scene_in_use(&prepared).is_some() {
            self.scene_shape(prepared.path).setup(prepared.path)
        } else {
            prepared.path.setup().to_owned()
        })
    }

    fn launch(&self, rate: ProgramRate) -> Result<ProgramPipeline, String> {
        let prepared = self.for_start();
        self.refuses_display(&prepared)?;
        // A program Record runs on encodes the recorded tracks too; one
        // Go Live alone streams from encodes the streamed mix alone. With
        // rav1e, Record runs on the canvases beside the program.
        let shared = prepared.path.switches_rate() || self.canvas_id.is_some();
        self.set_no_sound(None);
        self.opened.forget();
        let picture = self.picture_now(&prepared);
        let audio = match self.sound.as_ref().map(|sound| {
            if let Some(encode) = &self.encode {
                sound.stream_audio(AUDIO_WAIT, encode.audio)
            } else if shared {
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
        let sound = if audio.is_some() {
            self.sound_now()
        } else {
            unchanged::SILENT.to_owned()
        };
        let opened = |pipeline| {
            self.opened.with(picture, sound);
            pipeline
        };
        if audio.is_none() {
            return self
                .start(&prepared, rate, None)
                .map(opened)
                .map_err(NotReady::words);
        }
        // The picture matters more than the sound: once more without
        // the tracks when the pipeline refused them, which an encoder that
        // did not open says nothing about.
        self.start(&prepared, rate, audio)
            .or_else(|error| {
                if matches!(error, NotReady::Encoder(_)) {
                    return Err(error);
                }
                warn!("the program starts again without sound");
                self.set_no_sound(Some(NoSound::TracksFailed));
                self.start(&self.prepared(), rate, None)
            })
            .map(opened)
            .map_err(NotReady::words)
    }

    fn picture_changed(&self) -> Option<bool> {
        self.opened
            .picture_differs(self.picture_now(&self.prepared()))
    }

    fn sound_changed(&self) -> Option<bool> {
        self.opened.sound_differs(self.sound_now())
    }

    fn game_picture(&self) -> Option<Arc<GamePicture>> {
        Some(Arc::clone(&self.game))
    }

    fn slate(&self) -> Option<EmergencySlate> {
        let plan = self
            .slate
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()?;
        plan.make()
            .inspect_err(|error| warn!(%error, "the emergency slate could not be made"))
            .ok()
    }

    /// H.264 switches its rate while it runs (ADR-0090); rav1e cannot, so
    /// a stream never joins its constant quality.
    fn rate_control(&self, rate: ProgramRate) -> Option<RateControlMode> {
        let prepared = self.prepared();
        prepared
            .path
            .switches_rate()
            .then(|| self.own_rate(prepared.path, self.settled_rate(&prepared, rate), rate))
    }

    /// rav1e says the average it opens a stream with too, so that Go Live
    /// can estimate the upload (ADR-0179).
    fn start_rate(&self, rate: ProgramRate) -> Option<RateControlMode> {
        let prepared = self.prepared();
        Some(self.own_rate(prepared.path, self.settled_rate(&prepared, rate), rate))
    }

    /// Read by a start of Go Live: the encoder is tried first, so that no
    /// stream is planned on one that then gives way (ADR-0330).
    fn stream_codecs(&self) -> Vec<VideoCodec> {
        stream_encode::codecs(&self.for_start())
    }
}

/// What Record should say of the picture `canvas` composes: see
/// [`WindowsProgram::canvas_note`].
pub(super) fn picture_note(canvas: &ProgramCanvas) -> Option<String> {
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
