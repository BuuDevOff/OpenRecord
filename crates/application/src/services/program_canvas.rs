//! The program canvas (ADR-0061 section 14): the active scene composed at
//! the canvas size on every slot of the frame rate, offered to the
//! program pipeline as a capture source.
//!
//! [`ProgramCanvas`] is a [`VideoCapturePort`] with one source, the
//! canvas. Opening it makes the composer; starting the session starts a
//! thread that, on every slot, takes the newest frame of every input,
//! lays the active scene out as the preview does (ADR-0028: the same
//! render list, layers and inputs, from [`super::scene_sources`]),
//! composes it with a [`SceneComposer`] and delivers the frame stamped
//! with the time of its slot on the media clock (ADR-0418). A still scene therefore gives one frame per slot
//! and the program needs no repeats: while nothing it is made of changes,
//! that frame is the picture composed before with the time of the new slot,
//! for a second at most (ADR-0429, [`still`]). The first frame waits, up to
//! [`FIRST_FRAME_WAIT`], until every source of the scene has a frame or
//! is known not to be drawn, so a recording does not open on a picture
//! still missing its sources. When the frame queue is full the
//! frame is dropped and counted, as a capture does. Stopping the session
//! ends the thread and closes every input it opened.
//!
//! Each layer is drawn in its item's blend mode, and its source passed
//! through the item's filters first (ADR-0127), as the preview draws them:
//! the filters go through the [`SceneFilterer`] given with
//! [`ProgramCanvas::with_filterer`] before the scene is composed. Without
//! one, or when it fails, the layers are drawn unfiltered, in their blend
//! modes. The images of image masks are decoded on helper threads by the
//! canvas's still image loader; a layer is drawn unmasked until its mask
//! image is ready, or when it cannot be read.
//!
//! Given a [`FollowedProgram`] ([`ProgramCanvas::with_program`]), the
//! canvas composes that studio canvas's Program instead of the active
//! scene, a stinger played over its stinger transitions; see
//! [`program`]. Given a [`TransitionComposerFactory`] as well
//! ([`ProgramCanvas::with_transitions`]), a fade or a wipe of that Program
//! mixes both scenes; see [`mix`].
//!
//! Given a [`RegionCapturePort`] ([`ProgramCanvas::with_region_capture`]),
//! a display source with a region is captured through it, cropped to
//! that region (ADR-0196); without one such a source is not drawn.
//!
//! Given the video device feeds ([`ProgramCanvas::with_video_devices`]),
//! a camera or capture card source is drawn from its session, shared with
//! the previews (ADR-0271); without them it is not drawn.
//!
//! Given the browser pages ([`ProgramCanvas::with_browser_pages`]), a
//! browser source is drawn from its page's process, shared with the
//! previews (ADR-0313); without them it is not drawn.
//!
//! Given a [`RenderMetrics`] ([`ProgramCanvas::with_render_metrics`]),
//! the canvas records each frame's frame time, and, once per captured
//! display or window frame, the time from its capture to the first
//! composed frame delivered with it (ADR-0240).

#[cfg(test)]
mod card_effect_tests;
#[cfg(test)]
mod device_tests;
#[cfg(test)]
mod edit_tests;
mod effects;
#[cfg(test)]
mod filtered_tests;
mod fixed;
#[cfg(test)]
mod fixed_tests;
mod game;
#[cfg(test)]
mod game_tests;
#[cfg(test)]
mod mask_tests;
mod masks;
mod mix;
#[cfg(test)]
mod mix_tests;
mod over;
#[cfg(test)]
mod over_tests;
mod program;
#[cfg(test)]
mod program_tests;
#[cfg(test)]
mod reconnect_tests;
#[cfg(test)]
mod stage_tests;
mod still;
#[cfg(test)]
mod still_tests;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use crossbeam_channel::{bounded, Receiver, Sender, TrySendError};
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SourceId;
use openrecord_domain::scene::{LayerOutput, SceneCollection};
use openrecord_domain::source::SourceKind;
use openrecord_media_core::{FrameRate, MediaClock, Timestamp, VideoFrame};
use tracing::{info, warn};

use crate::errors::ApplicationError;
use crate::ports::alert::AlertWidgetRenderer;
use crate::ports::capture::{
    CaptureError, CaptureSourceId, CapturedVideoFrame, PermissionKind, PermissionState,
    RegionCapturePort, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use crate::ports::chat::ChatWidgetRenderer;
use crate::ports::compositor::{
    CanvasFormat, CompositorError, FrameConverter, Layer, LayerFilter, Rect, Scene, SceneComposer,
    SceneFilterer,
};
use crate::ports::network_video::NetworkVideoReader;
use crate::ports::plugin_pictures::PluginPictures;
use crate::ports::program::{ImageFolderReader, NotDrawn, StillImageLoader, VideoFileReader};
use crate::ports::resources::{NoRenderMetrics, RenderMetrics};
use crate::ports::text::TextRasterizer;
use crate::services::alerts::AlertService;
use crate::services::browser_pages::BrowserPages;
use crate::services::card_effects::{filtered, CardEffects};
use crate::services::chat::ChatService;
use crate::services::filtered_sources::FilteredSources;
use crate::services::game_picture::{GamePicture, GAME_FRAME};
use crate::services::recording::DEFAULT_REPEAT_AFTER;
use crate::services::scene::sounds::{SoundBoard, SoundRank};
use crate::services::scene::SceneService;
use crate::services::scene_sources::inputs::alert_widget::AlertPorts;
use crate::services::scene_sources::inputs::chat_widget::{system_wall_clock, ChatPorts};
use crate::services::scene_sources::inputs::{InputPorts, Inputs};
use crate::services::scene_sources::layers::Skipped;
use crate::services::scene_sources::over::{LaidOver, Over, OverTrack};
use crate::services::scene_sources::stage::Layout;
use crate::services::scene_sources::{frame_interval, heard_before_a_tick, reasons};
use crate::services::studio::motion::MotionStage;
use crate::services::studio::CollectionOnAir;

use self::effects::FilterParts;
use self::game::GameView;
use self::masks::Masks;
pub use self::mix::TransitionComposerFactory;
use self::mix::{Composer, Other, Outgoing};
pub use self::program::FollowedProgram;
use self::program::Shot;
use self::still::Still;
use crate::services::source_status::{ReconnectCursor, SourceReconnects};
use crate::services::video_devices::VideoDeviceFeeds;

/// How long a filterer with nothing to filter keeps what it holds: longer
/// than a scene without filters shown between two that have some.
const FILTERER_KEPT_FOR: Duration = Duration::from_secs(10);

/// Longest the first frame waits for the sources of the scene to deliver
/// theirs: a capture opens in well under a second.
pub const FIRST_FRAME_WAIT: Duration = Duration::from_secs(2);

/// Why a source is not drawn once the first frame stopped waiting for it.
pub const NO_PICTURE_YET: &str = "This source has not sent a picture yet.";

/// Identifier of the canvas, the one source of [`ProgramCanvas`].
pub const CANVAS_SOURCE_ID: &str = "program-canvas";

/// Makes the composer of a canvas, or says why it cannot.
pub type ComposerFactory =
    Arc<dyn Fn(CanvasFormat) -> Result<Box<dyn SceneComposer>, String> + Send + Sync>;

/// What the canvas draws with.
#[derive(Clone)]
pub struct CanvasPorts {
    /// Display and window capture, if this build has it. It delivers
    /// frames the composer draws: on the CPU, or textures of the
    /// composer's device.
    pub capture: Option<Arc<dyn VideoCapturePort>>,
    /// Why there is no capture, in one sentence for the user.
    pub capture_unavailable: String,
    /// Still images.
    pub images: Arc<dyn StillImageLoader>,
    /// Makes the composer when the canvas is opened.
    pub composer: ComposerFactory,
}

impl fmt::Debug for CanvasPorts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CanvasPorts")
            .field("capture", &self.capture.is_some())
            .finish_non_exhaustive()
    }
}

/// How the canvas composes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanvasConfig {
    /// Size, pixel format and color space of the frames.
    pub canvas: CanvasFormat,
    /// R'G'B' under every layer.
    pub background: [u8; 3],
}

/// What the last frame composed showed, for the note under Record.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CanvasShown {
    /// Layers drawn.
    pub layers: usize,
    /// Sources of the active scene that were not drawn, and why.
    pub not_drawn: Vec<NotDrawn>,
    /// Sources of the active scene still opening while the first frame
    /// waits: no frame yet and no problem either. Once the first frame is
    /// sent, such sources are among `not_drawn` instead.
    pub waiting: usize,
}

/// The active scene of a [`SceneService`] as a capture source. Clones
/// share what the last frame showed.
#[derive(Clone)]
pub struct ProgramCanvas {
    scenes: Arc<SceneService>,
    ports: CanvasPorts,
    config: CanvasConfig,
    clock: Arc<dyn MediaClock>,
    /// Draws text sources (ADR-0139); without it they are not drawn.
    text: Option<Arc<dyn TextRasterizer>>,
    /// Draws chat widgets from the chat (ADR-0255); without it they are
    /// not drawn.
    chat: Option<ChatPorts>,
    /// Draws alert widgets from the alerts (ADR-0305); without them they
    /// are not drawn.
    alerts: Option<AlertPorts>,
    /// Lists slideshow folders (ADR-0165); without it they are not drawn.
    folders: Option<Arc<dyn ImageFolderReader>>,
    /// Reads video files (ADR-0193); without it they are not drawn.
    videos: Option<Arc<dyn VideoFileReader>>,
    /// Passes the layers' sources through their filters (ADR-0127);
    /// without it they are drawn unfiltered.
    filterer: Option<Arc<dyn SceneFilterer>>,
    /// Reconnect asked from the views (ADR-0197); without it a lost
    /// source stays lost until the scene stops and starts showing it.
    reconnects: Option<Arc<SourceReconnects>>,
    /// Captures the region of a display source (ADR-0196); without it
    /// such a source is not drawn.
    regions: Option<Arc<dyn RegionCapturePort>>,
    /// Sessions of cameras and capture cards (ADR-0271); without them
    /// such a source is not drawn.
    devices: Option<Arc<VideoDeviceFeeds>>,
    /// Reads the network (ADR-0304); without it network sources are
    /// reported as not drawn.
    network: Option<Arc<dyn NetworkVideoReader>>,
    /// What the plugins show (ADR-0306); without them plugin sources are
    /// reported as not drawn.
    plugins: Option<Arc<dyn PluginPictures>>,
    /// The sources filtered by plugins (ADR-0451); without them such a
    /// source is shown as it is.
    filtered: Option<FilteredSources>,
    /// The effects of plugins on the graphics card (ADR-0467).
    card_effects: CardEffects,
    /// The pages of browser sources (ADR-0313); without them they are not
    /// drawn.
    browsers: Option<Arc<BrowserPages>>,
    /// How the scenes are laid out and drawn on the canvas.
    layout: Layout,
    /// The Program composed instead of the active scene.
    program: Option<FollowedProgram>,
    /// Makes a composer that mixes fades and wipes (ADR-0260); without
    /// it they are cuts.
    transitions: Option<TransitionComposerFactory>,
    /// Where frame times and capture-to-output latencies go (ADR-0240).
    metrics: Arc<dyn RenderMetrics>,
    shown: Arc<Mutex<CanvasShown>>,
    /// When the clips show the full-screen game instead of the scene
    /// (ADR-0364); without it they never do.
    game: Option<Arc<GamePicture>>,
    /// How much its videos' sound matters beside the other views' of the
    /// same videos (ADR-0333).
    sound_rank: SoundRank,
    /// The output whose layers over all scenes it shows (ADR-0464).
    layers_of: LayerOutput,
    /// How long the picture of a still scene is sent again (ADR-0429).
    kept_for: Duration,
    /// How long the filterer keeps what it holds on the graphics card once
    /// no layer has a filter.
    filterer_kept_for: Duration,
}

impl fmt::Debug for ProgramCanvas {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProgramCanvas")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ProgramCanvas {
    /// The canvas of `config` composing the active scene of `scenes` with
    /// `ports`, stamping frames with `clock`.
    #[must_use]
    pub fn new(
        scenes: Arc<SceneService>,
        ports: CanvasPorts,
        config: CanvasConfig,
        clock: Arc<dyn MediaClock>,
    ) -> Self {
        let size = Size::new(config.canvas.width, config.canvas.height);
        Self {
            scenes,
            ports,
            config,
            layout: Layout::in_pixels_of(size),
            clock,
            text: None,
            chat: None,
            alerts: None,
            folders: None,
            videos: None,
            filterer: None,
            program: None,
            transitions: None,
            reconnects: None,
            regions: None,
            devices: None,
            network: None,
            plugins: None,
            filtered: None,
            card_effects: CardEffects::default(),
            browsers: None,
            metrics: Arc::new(NoRenderMetrics),
            shown: Arc::default(),
            game: None,
            sound_rank: SoundRank::Program,
            layers_of: LayerOutput::Stream,
            kept_for: still::KEPT_FOR,
            filterer_kept_for: FILTERER_KEPT_FOR,
        }
    }

    /// The same canvas, its videos heard as those of a view of `rank`
    /// (ADR-0333): a canvas recorded or streamed unless said otherwise.
    #[must_use]
    pub fn with_sound_rank(mut self, rank: SoundRank) -> Self {
        self.sound_rank = rank;
        self
    }

    /// The same canvas, drawing the full-screen game in front instead of
    /// the scene while `game` asks for it (ADR-0364).
    #[must_use]
    pub fn with_game(mut self, game: Arc<GamePicture>) -> Self {
        self.game = Some(game);
        self
    }

    /// The same canvas, passing each layer's source through its item's
    /// filters with `filterer` before composing (ADR-0127). The filtered
    /// frames must be ones the composer draws: a filterer on the
    /// composer's device or CPU.
    #[must_use]
    pub fn with_filterer(mut self, filterer: Arc<dyn SceneFilterer>) -> Self {
        self.filterer = Some(filterer);
        self
    }

    /// The same canvas, showing the scenes as the user arranged them on
    /// the stage, whatever its size: drawn larger or smaller, and never cut
    /// to the pixels it has. To be asked before
    /// [`with_chat`](Self::with_chat).
    #[must_use]
    pub fn laid_out_as_on_the_stage(mut self) -> Self {
        let canvas = self.config.canvas;
        self.layout = Layout::of_stage(Size::new(canvas.width, canvas.height));
        self
    }

    /// The same canvas, drawing text sources with `text` (ADR-0139).
    #[must_use]
    pub fn with_text(mut self, text: Arc<dyn TextRasterizer>) -> Self {
        self.text = Some(text);
        self
    }

    /// The same canvas, drawing chat widget sources from `chat` with
    /// `renderer`, timed by the system's wall clock (ADR-0255).
    #[must_use]
    pub fn with_chat(
        mut self,
        chat: Arc<ChatService>,
        renderer: Arc<dyn ChatWidgetRenderer>,
    ) -> Self {
        self.chat = Some(ChatPorts {
            chat,
            renderer,
            wall: system_wall_clock(),
            canvas: self.layout.size,
        });
        self
    }

    /// The same canvas, drawing alert widget sources with the alerts of
    /// `alerts`, by `renderer` (ADR-0305).
    #[must_use]
    pub fn with_alerts(
        mut self,
        alerts: Arc<AlertService>,
        renderer: Arc<dyn AlertWidgetRenderer>,
    ) -> Self {
        self.alerts = Some(AlertPorts { alerts, renderer });
        self
    }

    /// The same canvas, showing the images of slideshow folders listed by
    /// `folders` (ADR-0165). Slideshows of files need nothing more.
    #[must_use]
    pub fn with_image_folders(mut self, folders: Arc<dyn ImageFolderReader>) -> Self {
        self.folders = Some(folders);
        self
    }

    /// The same canvas, playing video files read by `videos` (ADR-0193):
    /// each shows the picture of the canvas clock's time.
    #[must_use]
    pub fn with_video_files(mut self, videos: Arc<dyn VideoFileReader>) -> Self {
        self.videos = Some(videos);
        self
    }

    /// The same canvas, opening again the sources asked for through
    /// `reconnects` (ADR-0197).
    #[must_use]
    pub fn with_reconnects(mut self, reconnects: Arc<SourceReconnects>) -> Self {
        self.reconnects = Some(reconnects);
        self
    }

    /// The same canvas, capturing a display source that has a region
    /// through `regions`, which delivers only that part of the display
    /// (ADR-0107, ADR-0196). It must list the same sources as the
    /// canvas's capture port.
    #[must_use]
    pub fn with_region_capture(mut self, regions: Arc<dyn RegionCapturePort>) -> Self {
        self.regions = Some(regions);
        self
    }

    /// The same canvas, drawing cameras and capture cards from the
    /// sessions of `devices`, shared with the other views (ADR-0271). It
    /// is on air: its format wins over a preview's (ADR-0314).
    #[must_use]
    pub fn with_video_devices(mut self, devices: &VideoDeviceFeeds) -> Self {
        self.devices = Some(Arc::new(devices.on_air()));
        self
    }

    /// The same canvas, showing network sources through `network`
    /// (ADR-0304).
    #[must_use]
    pub fn with_network_videos(mut self, network: Arc<dyn NetworkVideoReader>) -> Self {
        self.network = Some(network);
        self
    }

    /// The same canvas, showing plugin sources with what `plugins` run
    /// (ADR-0306).
    #[must_use]
    pub fn with_plugins(mut self, plugins: Arc<dyn PluginPictures>) -> Self {
        self.plugins = Some(plugins);
        self
    }

    /// The same canvas, drawing the effects of plugins that `effects` makes
    /// ready, shared with the other views (ADR-0467).
    #[must_use]
    pub fn with_card_effects(mut self, effects: CardEffects) -> Self {
        self.card_effects = effects;
        self
    }

    /// The same canvas, showing sources filtered by plugins through
    /// `filtered`, shared with the other views (ADR-0451).
    #[must_use]
    pub fn with_filtered_sources(mut self, filtered: FilteredSources) -> Self {
        self.filtered = Some(filtered);
        self
    }

    /// The same canvas, drawing browser sources from the pages of
    /// `browsers`, shared with the other views (ADR-0313).
    #[must_use]
    pub fn with_browser_pages(mut self, browsers: Arc<BrowserPages>) -> Self {
        self.browsers = Some(browsers);
        self
    }

    /// The same canvas, composing the Program of `program` instead of the
    /// active scene, with its stinger played over its stinger transitions
    /// (TASK.md 5.7b, ADR-0141).
    #[must_use]
    pub fn with_program(mut self, program: FollowedProgram) -> Self {
        if program.is_fixed() {
            // The sound of a video is the main recording's and the stream's.
            self.sound_rank = SoundRank::Alone;
        }
        self.program = Some(program);
        self
    }

    /// The same canvas, recording into `metrics` the time each frame took
    /// to lay out and compose, and the time from each captured frame's
    /// capture to the first composed frame delivered with it (ADR-0240).
    #[must_use]
    pub fn with_render_metrics(mut self, metrics: Arc<dyn RenderMetrics>) -> Self {
        self.metrics = metrics;
        self
    }

    /// The one source this port offers.
    #[must_use]
    pub fn descriptor(&self) -> VideoCaptureSourceDescriptor {
        VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new(CANVAS_SOURCE_ID),
            kind: VideoSourceKind::Canvas,
            display_name: "Program".to_owned(),
            native_resolution: Some((self.config.canvas.width, self.config.canvas.height)),
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        }
    }

    /// What the last frame composed showed.
    #[must_use]
    pub fn shown(&self) -> CanvasShown {
        lock(&self.shown).clone()
    }

    /// A converter that hands the canvas's frames on unchanged, for the
    /// program pipeline: the frames are already in the encoder's format.
    #[must_use]
    pub fn pass_through(&self, storage: openrecord_media_core::FrameStorage) -> CanvasFrames {
        CanvasFrames {
            canvas: self.config.canvas,
            storage,
        }
    }
}

#[async_trait]
impl VideoCapturePort for ProgramCanvas {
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
        if source.id.as_str() != CANVAS_SOURCE_ID {
            return Err(CaptureError::UnsupportedConfig(
                "the program canvas has one source".into(),
            ));
        }
        if !config.frame_rate.is_valid() || config.frame_queue_capacity == 0 {
            return Err(CaptureError::UnsupportedConfig(
                "a frame rate and room for a frame are needed".into(),
            ));
        }
        let composer = self
            .make_composer()
            .map_err(CaptureError::InitializationFailed)?;
        let (frames_tx, frames) = bounded(config.frame_queue_capacity);
        let (_events_tx, events) = bounded(config.event_queue_capacity.max(1));
        let runner = Runner {
            scenes: Arc::clone(&self.scenes),
            ports: self.ports.clone(),
            config: self.config,
            layout: self.layout,
            frame_rate: config.frame_rate,
            clock: Arc::clone(&self.clock),
            text: self.text.clone(),
            chat: self.chat.clone(),
            alerts: self.alerts.clone(),
            folders: self.folders.clone(),
            videos: self.videos.clone(),
            filterer: self.filterer.clone(),
            program: self.program.clone(),
            reconnects: self.reconnects.as_ref().map(|hub| Mutex::new(hub.cursor())),
            regions: self.regions.clone(),
            devices: self.devices.clone(),
            network: self.network.clone(),
            plugins: self.plugins.clone(),
            filtered: self.filtered.clone(),
            card_effects: self.card_effects.clone(),
            browsers: self.browsers.clone(),
            metrics: Arc::clone(&self.metrics),
            composer,
            still: Still::new(self.kept_for),
            over: OverTrack::new(self.layers_of),
            stage: MotionStage::default(),
            filtered_at: None,
            filterer_kept_for: self.filterer_kept_for,
            frames: frames_tx,
            source: source.id.clone(),
            shown: Arc::clone(&self.shown),
            game: self.game.clone(),
            sound_rank: self.sound_rank,
            counts: Arc::default(),
        };
        Ok(VideoCaptureOpenResult {
            session: Box::new(CanvasSession {
                descriptor: source.clone(),
                counts: Arc::clone(&runner.counts),
                runner: Some(runner),
                running: None,
            }),
            frames,
            events,
        })
    }
}

/// Frames delivered and dropped.
#[derive(Debug, Default)]
struct Counts {
    delivered: AtomicU64,
    dropped: AtomicU64,
}

/// The canvas thread's state.
struct Runner {
    scenes: Arc<SceneService>,
    ports: CanvasPorts,
    config: CanvasConfig,
    layout: Layout,
    frame_rate: FrameRate,
    clock: Arc<dyn MediaClock>,
    text: Option<Arc<dyn TextRasterizer>>,
    chat: Option<ChatPorts>,
    alerts: Option<AlertPorts>,
    folders: Option<Arc<dyn ImageFolderReader>>,
    videos: Option<Arc<dyn VideoFileReader>>,
    browsers: Option<Arc<BrowserPages>>,
    filterer: Option<Arc<dyn SceneFilterer>>,
    /// The Reconnect requests this canvas has seen.
    reconnects: Option<Mutex<ReconnectCursor>>,
    regions: Option<Arc<dyn RegionCapturePort>>,
    devices: Option<Arc<VideoDeviceFeeds>>,
    network: Option<Arc<dyn NetworkVideoReader>>,
    plugins: Option<Arc<dyn PluginPictures>>,
    filtered: Option<FilteredSources>,
    /// The effects of plugins on the graphics card (ADR-0467).
    card_effects: CardEffects,
    program: Option<FollowedProgram>,
    metrics: Arc<dyn RenderMetrics>,
    composer: Composer,
    still: Still,
    /// The layers over all scenes (ADR-0464).
    over: OverTrack,
    /// Where the sources of a motion are (ADR-0463).
    stage: MotionStage,
    /// When the filterer last filtered, until it is told to rest.
    filtered_at: Option<Instant>,
    filterer_kept_for: Duration,
    frames: Sender<CapturedVideoFrame>,
    source: CaptureSourceId,
    shown: Arc<Mutex<CanvasShown>>,
    game: Option<Arc<GamePicture>>,
    sound_rank: SoundRank,
    counts: Arc<Counts>,
}

/// The canvas session: its thread runs between `start` and `stop`.
struct CanvasSession {
    descriptor: VideoCaptureSourceDescriptor,
    counts: Arc<Counts>,
    runner: Option<Runner>,
    running: Option<(Sender<()>, JoinHandle<()>)>,
}

impl fmt::Debug for CanvasSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CanvasSession")
            .field("running", &self.running.is_some())
            .finish_non_exhaustive()
    }
}

impl VideoCaptureSession for CanvasSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        let Some(runner) = self.runner.take() else {
            return Err(CaptureError::UnsupportedConfig(
                "the canvas session starts once".into(),
            ));
        };
        let (stop, stopped) = bounded::<()>(0);
        let thread = std::thread::Builder::new()
            .name("openrecord-canvas".into())
            .spawn(move || runner.run(&stopped))
            .map_err(|error| CaptureError::InitializationFailed(error.to_string()))?;
        self.running = Some((stop, thread));
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        self.runner = None;
        if let Some((stop, thread)) = self.running.take() {
            drop(stop);
            if thread.join().is_err() {
                warn!("the canvas thread panicked");
            }
        }
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot {
            frames_delivered: self.counts.delivered.load(Ordering::Relaxed),
            frames_dropped: self.counts.dropped.load(Ordering::Relaxed),
            signal_losses: 0,
        }
    }
}

impl Drop for CanvasSession {
    fn drop(&mut self) {
        let _ = VideoCaptureSession::stop(self);
    }
}

impl Runner {
    /// The inputs of the scenes composed, none open yet.
    fn inputs(&self) -> Inputs {
        Inputs::new(InputPorts {
            capture: self.ports.capture.clone(),
            capture_unavailable: self.ports.capture_unavailable.clone(),
            images: Arc::clone(&self.ports.images),
            frame_rate: self.frame_rate,
        })
        .with_text(self.text.clone())
        .with_chat(self.chat.clone())
        .with_alerts(self.alerts.clone())
        .with_folders(self.folders.clone())
        .with_video_files(self.videos.clone())
        .with_playlists(self.scenes.playlists())
        .with_sounds(SoundBoard::pen(self.scenes.sounds(), self.sound_rank))
        .with_regions(self.regions.clone())
        .with_video_devices(self.devices.clone())
        .with_network_videos(self.network.clone())
        .with_plugins(self.plugins.clone())
        .with_filtered_sources(self.filtered.as_ref(), true)
        .with_browser_pages(self.browsers.clone())
        .with_gpu_frames()
        // Slideshows and videos run on the clock that stamps the frames.
        .with_clock(Arc::clone(&self.clock))
    }

    /// What the filters of the scenes composed need, nothing loaded yet.
    fn filter_parts(&self) -> FilterParts {
        let mut effects = self.card_effects.view();
        effects.paced_at(frame_interval(self.frame_rate));
        FilterParts {
            masks: Masks::new(Arc::clone(&self.ports.images), self.filterer.is_some()),
            effects,
        }
    }

    /// What draws the full-screen game, when this canvas may.
    fn game_view(&self) -> Option<GameView> {
        let inputs = Inputs::new(InputPorts {
            capture: self.ports.capture.clone(),
            capture_unavailable: self.ports.capture_unavailable.clone(),
            images: Arc::clone(&self.ports.images),
            frame_rate: self.frame_rate,
        })
        .with_gpu_frames()
        .with_clock(Arc::clone(&self.clock));
        GameView::new(Arc::clone(self.game.as_ref()?), inputs)
    }

    /// Compose on every slot until told to stop or nobody reads.
    fn run(mut self, stop: &Receiver<()>) {
        let mut inputs = self.inputs();
        let mut parts = self.filter_parts();
        let mut game = self.game_view();
        let game_frame = CaptureSourceId::new(GAME_FRAME);
        let interval = frame_interval(self.frame_rate);
        let mut dropped_since_last = 0_u32;
        let mut failed = false;
        let mut filter_failed = false;
        let mut mix_failed = false;
        let mut track = self.program.as_ref().map(FollowedProgram::track);
        let mut slot = Instant::now();
        let mut holding = Some(slot + FIRST_FRAME_WAIT);
        info!("the program canvas started");
        loop {
            let began = Instant::now();
            inputs.poll();
            parts.masks.poll();
            // The grid begins with the first frame, and is taken up again
            // after a stop too long to catch up.
            let at = Instant::now();
            slot = if holding.is_some() {
                at
            } else {
                slot_begun(slot, at, interval)
            };
            // Transitions follow the clock; the picture has its slot's time.
            let pts = self.clock.now();
            let slot_pts = stamp(pts, at.saturating_duration_since(slot));
            let (showing, collection) =
                if let (Some(program), Some(track)) = (&self.program, track.as_mut()) {
                    program.on_air(track, pts, self.composer.mixes())
                } else {
                    let (active, collection) = CollectionOnAir::live(&self.scenes);
                    (Shot::of(active), collection)
                };
            follow(&mut inputs, &mut parts, &collection, filter_failed);
            let on_air = OnAir::new(&showing, &collection, pts);
            let (mut laid, waiting) =
                self.lay_out(&mut inputs, &mut parts, holding.is_some(), on_air);
            if let Some(until) = holding {
                if waiting > 0 && Instant::now() < until {
                    // The first frame waits for the sources still opening.
                    crossbeam_channel::select! {
                        recv(stop) -> _ => break,
                        default(Duration::from_millis(5)) => {}
                    }
                    continue;
                }
                holding = None;
                if waiting > 0 {
                    warn!(waiting, "the program canvas starts without every source");
                    // Laid out again, so the missing sources are said not
                    // drawn from the first frame on.
                    (laid, _) = self.lay_out(&mut inputs, &mut parts, false, on_air);
                }
            }
            // Drawn over nothing of the scene, its transition included.
            let size = Size::new(self.config.canvas.width, self.config.canvas.height);
            let in_front = game.as_mut().and_then(|game| game.lay_out(size, pts));
            let (laid, showing, source) = match in_front {
                Some(game) => (game, Shot::default(), &game_frame),
                None => (laid, showing, &self.source),
            };
            let source = source.clone();
            match self.compose_shot(laid, showing, pts, &mut filter_failed, &mut mix_failed) {
                Ok(frame) => {
                    failed = false;
                    let captured = CapturedVideoFrame {
                        frame: frame.with_pts(slot_pts),
                        source,
                        capture_pts: slot_pts,
                        dropped_since_last,
                    };
                    match self.frames.try_send(captured) {
                        Ok(()) => {
                            self.counts.delivered.fetch_add(1, Ordering::Relaxed);
                            dropped_since_last = 0;
                            self.record_delivered(&mut inputs, began, slot_pts);
                        }
                        Err(TrySendError::Full(_)) => {
                            self.counts.dropped.fetch_add(1, Ordering::Relaxed);
                            dropped_since_last = dropped_since_last.saturating_add(1);
                        }
                        Err(TrySendError::Disconnected(_)) => break,
                    }
                }
                Err(error) => {
                    if !failed {
                        warn!(%error, "the program canvas could not compose");
                    }
                    failed = true;
                    self.counts.dropped.fetch_add(1, Ordering::Relaxed);
                    dropped_since_last = dropped_since_last.saturating_add(1);
                }
            }
            game::lay_by(&mut inputs, game.as_mut());
            slot = next_slot(slot, Instant::now(), interval);
            if !wait_until(slot, stop) {
                break;
            }
        }
        inputs.close_all();
        if let Some(game) = &mut game {
            game.close();
        }
        info!("the program canvas stopped");
    }

    /// Record a frame delivered: its frame time since `began`, how long
    /// ago each captured frame first in it was captured, and how far that
    /// is from the time `shown` it has. A captured
    /// frame not delivered yet (the queue was full, the compose failed)
    /// counts at the next frame delivered, which shows it.
    fn record_delivered(&self, inputs: &mut Inputs, began: Instant, shown: Timestamp) {
        self.metrics.frame_composed(began.elapsed());
        let now = self.clock.now();
        let metrics = &*self.metrics;
        inputs.take_captured(|captured| {
            if let Some(since) = since(captured, now) {
                metrics.capture_composed(since);
            }
            if let (Ok(captured), Ok(shown)) = (captured.as_nanos(), shown.as_nanos()) {
                metrics.picture_placed(shown.saturating_sub(captured));
            }
        });
    }

    /// The scene given with its layers' sources passed through their filters, or
    /// unfiltered without a filterer or when it fails, but for those an
    /// effect hides, left out then; `failed` keeps the
    /// failure logged once until it filters again. A filterer with nothing to
    /// filter for a while is told to rest.
    fn filtered(
        &mut self,
        (scene, chains): (Scene, Vec<Vec<LayerFilter>>),
        sources: Vec<VideoFrame>,
        failed: &mut bool,
    ) -> (Scene, Vec<VideoFrame>) {
        if chains.is_empty() {
            let kept_for = self.filterer_kept_for;
            if self.filtered_at.is_some_and(|at| at.elapsed() >= kept_for) {
                self.filterer.iter().for_each(|filterer| filterer.rest());
                self.filtered_at = None;
            }
            return (scene, sources);
        }
        self.filtered_at = Some(Instant::now());
        let filterer = self.filterer.as_deref();
        let (scene, sources, error) = filtered(filterer, scene, chains, sources);
        if let Some(error) = error.as_ref().filter(|_| !*failed) {
            warn!(%error, "the program canvas draws its layers unfiltered");
        }
        *failed = error.is_some();
        (scene, sources)
    }

    /// `scene` with `overlay`, a stinger frame, as one more layer over the
    /// whole canvas, stretched to it.
    fn overlaid(
        &self,
        mut scene: Scene,
        mut sources: Vec<VideoFrame>,
        overlay: Option<VideoFrame>,
    ) -> (Scene, Vec<VideoFrame>) {
        if let Some(frame) = overlay {
            sources.push(frame);
            #[allow(clippy::cast_precision_loss)]
            let rect = Rect::new(
                0.0,
                0.0,
                self.config.canvas.width as f32,
                self.config.canvas.height as f32,
            );
            scene.layers.push(Layer::new(sources.len() - 1, rect));
        }
        (scene, sources)
    }

    /// The scene of `shot`, one of `collection`, laid out on the canvas
    /// with its sources' frames and its layers' filters, the mask images
    /// `parts` holds appended to the sources, and how many of its sources
    /// are still opening. While `holding`, such sources are said to be
    /// waiting; after, not drawn. The sources of the other scene of a
    /// stinger playing stay open; the outgoing scene of a fade or a wipe is
    /// laid out too, over the same sources.
    ///
    /// The layers over all scenes are laid out over the same sources too
    /// (ADR-0464).
    fn lay_out(
        &mut self,
        inputs: &mut Inputs,
        parts: &mut FilterParts,
        holding: bool,
        on_air: OnAir<'_>,
    ) -> (Laid, usize) {
        let over = self.over_now(inputs, on_air);
        let (shot, on_air) = (on_air.shot, on_air.collection);
        let collection = &*on_air.scenes;
        let background = Laid {
            scene: Scene {
                background: self.config.background,
                layers: Vec::new(),
            },
            chains: Vec::new(),
            sources: Vec::new(),
            outgoing: None,
            over: Over::default(),
        };
        let Some(active) = shot.scene else {
            inputs.reconcile(collection, &HashSet::new());
            self.stage.clear();
            *lock(&self.shown) = CanvasShown::default();
            return (background, 0);
        };
        let (canvas, scale) = (self.layout.size, self.layout.scale);
        let list = on_air.lay_out(active, canvas, &|source| inputs.size_of(source));
        let laid = match list {
            Ok(laid) => laid,
            Err(error) => {
                warn!(%error, "the active scene could not be laid out");
                *lock(&self.shown) = CanvasShown::default();
                return (background, 0);
            }
        };
        let own: HashSet<SourceId> = laid.0.sources().collect();
        let mut needed = own.clone();
        let mut other = Other::of(on_air, shot, canvas, &|source| inputs.size_of(source));
        needed.extend(other.iter().flat_map(Other::sources));
        needed.extend(over.iter().flat_map(|layer| layer.list.sources()));
        let outgoing = other.as_mut().map(Other::laid);
        let layout = self
            .stage
            .direct(on_air, shot.playing.as_ref(), (active, laid), outgoing);
        needed.extend(self.stage.sources());
        if let Some(reconnects) = &self.reconnects {
            // Closed here, opened again just below.
            lock(reconnects).close_asked(inputs, collection, &needed);
        }
        inputs.reconcile(collection, &needed);
        // One moment for every layer, those of an outgoing scene included.
        let all = over::masked(Other::masked(other.as_ref(), layout.effects()), &over);
        let card = parts.begin(&all);
        let drawn = Other::drawn(other.as_ref(), &layout);
        let over_drawn = LaidOver::drawn(&over);
        let (mut sources, placed) = inputs.frames_for(drawn.chain(over_drawn), &card);
        let mask_indices = parts.masks.append(&mut sources);
        let effects::EffectScene {
            scene,
            chains,
            mut skipped,
        } = effects::effect_scene_with(
            layout.list(),
            layout.effects(),
            scale,
            self.config.background,
            &|source, effects| placed.of(source, effects),
            &|path| mask_indices.get(path).copied(),
            &card,
        );
        let drawn_over = self.drawn_over(
            &over,
            &|source, effects| placed.of(source, effects),
            &|path| mask_indices.get(path).copied(),
            &card,
            &mut skipped,
        );
        let outgoing = other.and_then(|other| {
            other.outgoing(
                scale,
                self.config.background,
                &|source, effects| placed.of(source, effects),
                &|path| mask_indices.get(path).copied(),
                &card,
            )
        });
        // What leaves with a motion is not missing from the scene.
        let of_layers: HashSet<SourceId> = over.iter().flat_map(|one| one.list.sources()).collect();
        skipped.retain(|(source, _)| own.contains(source) || of_layers.contains(source));
        let not_sized: Vec<SourceId> = std::iter::once(layout.list())
            .chain(over.iter().map(|layer| &layer.list))
            .flat_map(|list| list.unsized_sources.iter().copied())
            .collect();
        let waiting = self.note_shown(
            inputs,
            collection,
            holding,
            scene.layers.len(),
            (&not_sized, &skipped),
        );
        let laid = Laid {
            scene,
            chains,
            sources,
            outgoing,
            over: Over::default(),
        };
        (over::with(laid, drawn_over, shot), waiting)
    }

    /// Say what a frame of `layers` layers shows of `collection`, the sources
    /// without a size and the `skipped` ones being those not drawn. Returns
    /// how many of them are still opening.
    fn note_shown(
        &self,
        inputs: &Inputs,
        collection: &SceneCollection,
        holding: bool,
        layers: usize,
        (not_sized, skipped): (&[SourceId], &[(SourceId, Skipped)]),
    ) -> usize {
        let mut not_drawn = reasons(inputs, skipped);
        let not_sized = not_sized.iter().copied();
        let unframed = skipped
            .iter()
            .filter(|(_, why)| *why == Skipped::NoFrame)
            .map(|(source, _)| *source);
        let mut opening: Vec<SourceId> = not_sized
            .chain(unframed)
            .filter(|source| !not_drawn.iter().any(|entry| entry.source == *source))
            .filter(|source| !heard_only(collection, *source))
            .collect();
        opening.sort_unstable();
        opening.dedup();
        let waiting = opening.len();
        if !holding {
            not_drawn.extend(opening.into_iter().map(|source| NotDrawn {
                source,
                reason: NO_PICTURE_YET.to_owned(),
            }));
        }
        *lock(&self.shown) = CanvasShown {
            layers,
            not_drawn,
            waiting: if holding { waiting } else { 0 },
        };
        waiting
    }
}

/// What is on air for one frame.
#[derive(Clone, Copy)]
struct OnAir<'a> {
    shot: &'a Shot,
    collection: &'a CollectionOnAir,
    /// The time of the frame, which transitions follow.
    now: Timestamp,
}

impl<'a> OnAir<'a> {
    const fn new(shot: &'a Shot, collection: &'a CollectionOnAir, now: Timestamp) -> Self {
        Self {
            shot,
            collection,
            now,
        }
    }
}

/// `inputs` and `parts` are of the scenes of `collection` from now on. The
/// filters of the last picture `failed` or not.
fn follow(
    inputs: &mut Inputs,
    parts: &mut FilterParts,
    collection: &CollectionOnAir,
    failed: bool,
) {
    parts.effects.ran(failed);
    inputs.follow_on_air(collection);
    parts.effects.follow_collection(collection.opened);
}

/// Whether `source` is an audio file, heard and never drawn: the canvas
/// waits for no picture of it, nor says that it is missing.
fn heard_only(collection: &SceneCollection, source: SourceId) -> bool {
    collection
        .source(source)
        .is_some_and(|found| matches!(found.kind, SourceKind::AudioFile(_)))
}

/// The slot to compose after the one at `slot`, its frame done at `now`.
/// One already due is composed at once, so a frame that takes a little
/// over `interval` costs no slot when the next ones take less; the slots
/// missed whole are skipped, not caught up.
fn next_slot(slot: Instant, now: Instant, interval: Duration) -> Instant {
    let next = slot + interval;
    let late = now.saturating_duration_since(next);
    if late < interval {
        return next;
    }
    last_begun(next, now, interval)
}

/// The slot of a round for the one at `slot` that begins at `now`: the same
/// one, unless it begins so late that its picture would only be repeated.
fn slot_begun(slot: Instant, now: Instant, interval: Duration) -> Instant {
    if now.saturating_duration_since(slot) < interval.max(DEFAULT_REPEAT_AFTER) {
        slot
    } else {
        last_begun(slot, now, interval)
    }
}

/// The last slot begun at `now`, on the grid of `slot`.
fn last_begun(slot: Instant, now: Instant, interval: Duration) -> Instant {
    let into_slot = now.saturating_duration_since(slot).as_nanos() % interval.as_nanos().max(1);
    let into_slot = Duration::from_nanos(u64::try_from(into_slot).unwrap_or(0));
    now.checked_sub(into_slot).unwrap_or(now)
}

/// The time of the slot of a round that begins `late` after it, at `now`.
/// Stamped with `now`, two rounds close together would give one slot two
/// pictures, one of them dropped, and leave the next slot without any
/// (ADR-0418).
fn stamp(now: Timestamp, late: Duration) -> Timestamp {
    now.as_nanos().map_or(now, |nanos| {
        let late = i64::try_from(late.as_nanos()).unwrap_or(i64::MAX);
        Timestamp::from_nanos(nanos.saturating_sub(late))
    })
}

/// Wait until `slot`; `false` once told to stop. The end of the wait is
/// slept, as a wait on a channel may end late ([`heard_before_a_tick`]).
fn wait_until(slot: Instant, stop: &Receiver<()>) -> bool {
    let left = slot.saturating_duration_since(Instant::now());
    crossbeam_channel::select! {
        recv(stop) -> _ => return false,
        default(heard_before_a_tick(left)) => {}
    }
    std::thread::sleep(slot.saturating_duration_since(Instant::now()));
    true
}

/// Time from `captured` to `now` on the media clock; `None` when either
/// cannot be read in nanoseconds. A capture stamped after `now` (another
/// clock's rounding) counts as no time at all.
fn since(captured: Timestamp, now: Timestamp) -> Option<Duration> {
    let captured = captured.as_nanos().ok()?;
    let now = now.as_nanos().ok()?;
    let nanos = now.saturating_sub(captured).max(0);
    Some(Duration::from_nanos(nanos.unsigned_abs()))
}

/// The active scene as laid out for one frame.
struct Laid {
    scene: Scene,
    /// One filter chain per layer of `scene`, or none at all.
    chains: Vec<Vec<LayerFilter>>,
    /// The frames the layers name.
    sources: Vec<VideoFrame>,
    /// The outgoing scene of a fade or a wipe, naming `sources` too.
    outgoing: Option<Outgoing>,
    /// The layers over all scenes, naming `sources` too, while a transition
    /// plays (ADR-0464); they are among those of `scene` otherwise.
    over: Over,
}

/// The program pipeline's converter over the canvas: the frames are
/// already composed in the encoder's format, so they are handed on.
#[derive(Debug, Clone, Copy)]
pub struct CanvasFrames {
    canvas: CanvasFormat,
    storage: openrecord_media_core::FrameStorage,
}

impl FrameConverter for CanvasFrames {
    fn canvas(&self) -> CanvasFormat {
        self.canvas
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        let (width, height) = frame.size();
        if (width, height) != (self.canvas.width, self.canvas.height)
            || frame.format() != self.canvas.pixel_format
        {
            return Err(CompositorError::InvalidFrame(
                "not a frame of the program canvas".into(),
            ));
        }
        Ok(frame.clone())
    }

    fn output_storage(&self) -> openrecord_media_core::FrameStorage {
        self.storage
    }
}
