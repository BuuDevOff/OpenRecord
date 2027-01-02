//! The program preview (ADR-0028): the active scene drawn at the size of
//! the preview well, on a thread of its own.
//!
//! The thread runs only between [`ProgramPreview::start`] and
//! [`ProgramPreview::stop`], which the preview stage calls as it is shown
//! and hidden. It wakes at the frame rate of the canvas it shows, which it
//! follows as it changes ([`rate`], ADR-0372), to take the newest frame of
//! every input, and at once when the scenes change, so an edit is drawn
//! as soon as the frame being drawn is done. It draws one frame at a time;
//! edits made meanwhile are drawn together in the next. It draws again
//! only when the scenes, the size or an input changed, so a still scene
//! costs nothing after its first frame, and wakes the subscribers of
//! [`ProgramPreview::subscribe`] with each frame. Captures are opened for
//! the sources the active scene shows, and closed as soon as it stops
//! showing them. A preview that follows a Program draws its fades and
//! wipes with a transition renderer when given one (ADR-0195).
//!
//! Given the readers, it plays video files (ADR-0193) and shows the
//! images of slideshow folders (ADR-0165) as the program canvas does;
//! given a region capture port, it captures only the region of a display
//! source that has one (ADR-0196); given the Reconnect requests
//! (ADR-0197), it closes and opens again, within a frame interval, each
//! source asked for that it shows; given the video device feeds, it shows
//! cameras and capture cards through their shared sessions (ADR-0271);
//! given the chat and the alerts, it draws their widgets (ADR-0305).

mod effects;
mod masks;
mod only;
mod over;
mod program;
pub mod rate;
#[cfg(test)]
mod tests;
mod timings;

use std::collections::{HashMap, HashSet};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use futures::channel::mpsc;
use futures::{Stream, StreamExt};
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SourceId};
use openrecord_domain::scene::{LayerEffects, RenderList};
use openrecord_domain::source::{CaptureTarget, VideoModeChoice};
use openrecord_domain::studio::StudioCanvas;
use openrecord_media_core::{FrameRate, MediaClock, VideoFrame};
use tracing::warn;

use self::effects::{effect_scene_with, EffectScene, FilterParts};
use self::masks::Masks;
use self::only::Only;
use self::over::HeldLayers;
use self::program::{Mix, ProgramSource, Shot};
use self::rate::{PreviewRates, RateSource};
use self::timings::PreviewTimings;
use crate::ports::alert::AlertWidgetRenderer;
use crate::ports::capture::{RegionCapturePort, VideoCapturePort, VideoSourceKind};
use crate::ports::chat::ChatWidgetRenderer;
use crate::ports::compositor::{
    Layer, PreviewTransition, PreviewTransitionRenderer, Rect, Scene, SceneFilterer, StingerOverlay,
};
use crate::ports::network_video::NetworkVideoReader;
use crate::ports::plugin_pictures::PluginPictures;
use crate::ports::program::{
    CaptureTargets, DrawnFrame, FrameSubscription, ImageFolderReader, NotDrawn, PreviewFrame,
    PreviewRenderer, PreviewRows, PreviewStatus, ProgramPreview, Rendered, RowsKeeper,
    StillImageLoader, VideoFileReader,
};
use crate::ports::resources::RenderMetrics;
use crate::ports::text::TextRasterizer;
use crate::services::alerts::AlertService;
use crate::services::browser_pages::BrowserPages;
use crate::services::card_effects::{any_moves, filtered, CardEffects};
use crate::services::chat::ChatService;
use crate::services::filtered_sources::FilteredSources;
use crate::services::scene::sounds::{SoundBoard, SoundRank};
use crate::services::scene::SceneService;
use crate::services::scene_sources::inputs::alert_widget::AlertPorts;
use crate::services::scene_sources::inputs::chat_widget::{system_wall_clock, ChatPorts};
use crate::services::scene_sources::inputs::{InputPorts, Inputs};
use crate::services::scene_sources::over::{LaidOver, Over, Shown};
use crate::services::scene_sources::{frame_interval, heard_before_a_tick, reasons};
use crate::services::source_status::SourceReconnects;
use crate::services::studio::motion::{LaidOut, Layout, MotionStage};
use crate::services::studio::{CollectionOnAir, ProgramTrack, StudioService};
use crate::services::video_devices::VideoDeviceFeeds;

/// How the preview draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreviewConfig {
    /// Size of the program canvas the scenes are laid out on.
    pub canvas: Size,
    /// Largest preview drawn; larger requests are scaled down to fit.
    pub max_size: Size,
    /// Frame rate of the preview and of the captures it opens, unless it
    /// follows a canvas ([`ProgramPreviewService::with_rates`]).
    pub frame_rate: FrameRate,
    /// R'G'B' under every layer.
    pub background: [u8; 3],
}

impl PreviewConfig {
    /// The standard PC canvas, 1920 × 1080 at 60 frames per second,
    /// previewed at up to its size, over black.
    pub const DEFAULT: Self = Self {
        canvas: Size::new(1920, 1080),
        max_size: Size::new(1920, 1080),
        frame_rate: FrameRate::FPS_60,
        background: [0, 0, 0],
    };
}

/// What the preview is built from.
pub struct PreviewPorts {
    /// Display capture, if this build has it.
    pub capture: Option<Arc<dyn VideoCapturePort>>,
    /// Why there is no display capture, in one sentence for the user.
    pub capture_unavailable: String,
    /// Still images.
    pub images: Arc<dyn StillImageLoader>,
    /// Draws the layers.
    pub renderer: Arc<dyn PreviewRenderer>,
}

impl std::fmt::Debug for PreviewPorts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewPorts")
            .field("capture", &self.capture.is_some())
            .finish_non_exhaustive()
    }
}

/// What the stage reads, under a short lock.
struct Shared {
    status: PreviewStatus,
    /// The newest frame and what it was drawn from.
    drawn: Option<DrawnFrame>,
    /// The cameras drawn in the format of another source (ADR-0296).
    other_formats: HashMap<SourceId, VideoModeChoice>,
    size: Size,
    /// The refresh rate of the display the preview is shown on, when known.
    refresh: Option<FrameRate>,
    /// Pictures a second its window presents for now, when fewer.
    presented: Option<FrameRate>,
    sequence: u64,
    /// Woken with every frame published, but for those a surface shows that
    /// say nothing new ([`Shared::says_something`]).
    subscribers: Vec<mpsc::Sender<()>>,
    /// Who waits for a picture at the size of the canvas
    /// ([`ProgramPreview::picture`]).
    pictures: Vec<Sender<Arc<PreviewFrame>>>,
}

impl Shared {
    /// Whether `next`, published with `status` and `other_formats`, tells a
    /// view anything: always for rows, which the view draws. A frame on the
    /// surface of the one before, drawn from the same scenes at the same
    /// sizes, is on screen already, and the view draws nothing for it.
    fn says_something(
        &self,
        next: &DrawnFrame,
        status: &PreviewStatus,
        other_formats: &HashMap<SourceId, VideoModeChoice>,
    ) -> bool {
        let (Some(before), Some(surface)) = (&self.drawn, next.frame.bgra.surface()) else {
            return true;
        };
        let size = |frame: &PreviewFrame| (frame.width, frame.height);
        before.frame.bgra.surface().map(|on| on.id) != Some(surface.id)
            || size(&before.frame) != size(&next.frame)
            || (before.scene, before.revision) != (next.scene, next.revision)
            || !Arc::ptr_eq(&before.sizes, &next.sizes)
            || self.status != *status
            || self.other_formats != *other_formats
    }

    /// `sizes`, in the allocation of the frame before when they are the
    /// same.
    fn kept_sizes(&self, sizes: HashMap<SourceId, Size>) -> Arc<HashMap<SourceId, Size>> {
        match &self.drawn {
            Some(drawn) if *drawn.sizes == sizes => Arc::clone(&drawn.sizes),
            _ => Arc::new(sizes),
        }
    }
}

struct Worker {
    stop: Sender<()>,
    thread: JoinHandle<()>,
}

/// Longest a picture at the size of the canvas is waited for before the
/// newest frame is given instead.
const PICTURE_WAIT: Duration = Duration::from_secs(1);

/// How many ticks in a row with nothing to draw make a preview rest: few, as
/// what ends the rest is drawn when it would have been without one, but more
/// than a video at half the rate of the preview has between two pictures.
const REST_AFTER: u32 = 3;

/// How often a running preview draws, and when next.
struct Pace {
    /// The rates of the canvas, as last read.
    canvas: PreviewRates,
    /// Those the preview runs at.
    rates: PreviewRates,
    /// The time between two ticks.
    interval: Duration,
    /// When the rates were last read.
    read: Instant,
    tick: Instant,
}

struct Inner {
    scenes: Arc<SceneService>,
    capture: Option<Arc<dyn VideoCapturePort>>,
    capture_unavailable: String,
    images: Arc<dyn StillImageLoader>,
    renderer: Arc<dyn PreviewRenderer>,
    /// Draws text sources (ADR-0139); without it they are reported as
    /// not drawn.
    text: Option<Arc<dyn TextRasterizer>>,
    /// Draws chat widgets from the chat, and alert widgets from the alerts
    /// (ADR-0305); without them they are reported as not drawn.
    chat: Option<ChatPorts>,
    alerts: Option<AlertPorts>,
    /// Passes layers through their filter chains (ADR-0127); without it
    /// they are drawn unfiltered.
    filters: Option<Arc<dyn SceneFilterer>>,
    /// Whether the filterer has filtered since it last rested.
    filtering: AtomicBool,
    /// Whether captures may hand textures of the renderer's device.
    gpu_frames: bool,
    /// Draws the fades and wipes of the Program (ADR-0195); without it
    /// they are shown as cuts.
    transitions: Option<Arc<dyn PreviewTransitionRenderer>>,
    /// Lists slideshow folders (ADR-0165); without it they are not drawn.
    folders: Option<Arc<dyn ImageFolderReader>>,
    /// Reads video files (ADR-0193); without it they are not drawn.
    videos: Option<Arc<dyn VideoFileReader>>,
    /// Captures the region of a display source (ADR-0196); without it
    /// such a source is not drawn.
    regions: Option<Arc<dyn RegionCapturePort>>,
    /// Sessions of cameras and capture cards.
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
    /// Whether the last frame drawn has an effect that moves.
    moving_effects: AtomicBool,
    /// Whether a layer of the last frame laid out has a filter of a plugin.
    plugin_filters: AtomicBool,
    /// The pages of browser sources (ADR-0313); without them they are not
    /// drawn.
    browsers: Option<Arc<BrowserPages>>,
    /// Reconnect asked from the views (ADR-0197); without it a lost
    /// source stays lost until the scene stops and starts showing it.
    reconnects: Option<Arc<SourceReconnects>>,
    /// The Program shown instead of the active scene, if any.
    program: Option<ProgramSource>,
    /// The scene shown instead of the active one, if any (ADR-0334): one
    /// scene, or the one prepared for a canvas of the studio.
    only: Option<Only>,
    /// The clock of the engine that plays the videos' sound (ADR-0333);
    /// without it they are silent.
    sound_clock: Option<Arc<dyn MediaClock>>,
    /// Where capture to preview is recorded (ADR-0240); nowhere by
    /// default.
    timings: PreviewTimings,
    /// Where the rate of the canvas shown is read; without it the
    /// preview runs at its configuration's.
    rates: Option<RateSource>,
    /// Makes what holds the rows of each frame; the buffer itself without.
    keeper: Option<RowsKeeper>,
    /// Whether a window shows the frames from the surface they are
    /// presented on: the renderer is then asked to keep them there.
    on_surface: AtomicBool,
    config: PreviewConfig,
    shared: Mutex<Shared>,
}

/// The program preview.
pub struct ProgramPreviewService {
    inner: Arc<Inner>,
    worker: Mutex<Option<Worker>>,
}

impl std::fmt::Debug for ProgramPreviewService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProgramPreviewService")
            .field("config", &self.inner.config)
            .finish_non_exhaustive()
    }
}

impl ProgramPreviewService {
    /// A stopped preview of the active scene of `scenes`.
    #[must_use]
    pub fn new(scenes: Arc<SceneService>, ports: PreviewPorts, config: PreviewConfig) -> Self {
        Self {
            inner: Arc::new(Inner {
                scenes,
                capture: ports.capture,
                capture_unavailable: ports.capture_unavailable,
                images: ports.images,
                renderer: ports.renderer,
                text: None,
                chat: None,
                alerts: None,
                filters: None,
                filtering: AtomicBool::new(false),
                gpu_frames: false,
                transitions: None,
                folders: None,
                videos: None,
                regions: None,
                devices: None,
                network: None,
                plugins: None,
                filtered: None,
                card_effects: CardEffects::default(),
                moving_effects: AtomicBool::new(false),
                plugin_filters: AtomicBool::new(false),
                browsers: None,
                reconnects: None,
                program: None,
                only: None,
                sound_clock: None,
                timings: PreviewTimings::default(),
                rates: None,
                keeper: None,
                on_surface: AtomicBool::new(false),
                config,
                shared: Mutex::new(Shared {
                    status: PreviewStatus::Stopped,
                    drawn: None,
                    other_formats: HashMap::new(),
                    size: Size::new(0, 0),
                    refresh: None,
                    presented: None,
                    sequence: 0,
                    subscribers: Vec::new(),
                    pictures: Vec::new(),
                }),
            }),
            worker: Mutex::new(None),
        }
    }

    /// The same preview, drawing text sources with `text` (ADR-0139). A
    /// running preview is stopped first.
    #[must_use]
    pub fn with_text(mut self, text: Arc<dyn TextRasterizer>) -> Self {
        self.inner_mut().text = Some(text);
        self
    }

    /// The same preview, drawing chat widget sources from `chat` with
    /// `renderer`, timed by the system's wall clock (ADR-0305). A running
    /// preview is stopped first.
    #[must_use]
    pub fn with_chat(
        mut self,
        chat: Arc<ChatService>,
        renderer: Arc<dyn ChatWidgetRenderer>,
    ) -> Self {
        let canvas = self.inner.config.canvas;
        self.inner_mut().chat = Some(ChatPorts {
            chat,
            renderer,
            wall: system_wall_clock(),
            canvas,
        });
        self
    }

    /// The same preview, drawing alert widget sources with the alerts of
    /// `alerts`, by `renderer` (ADR-0305). A running preview is stopped
    /// first.
    #[must_use]
    pub fn with_alerts(
        mut self,
        alerts: Arc<AlertService>,
        renderer: Arc<dyn AlertWidgetRenderer>,
    ) -> Self {
        self.inner_mut().alerts = Some(AlertPorts { alerts, renderer });
        self
    }

    /// The same preview, passing every layer's source through its filter
    /// chain with `filters` before drawing it (ADR-0127). A running
    /// preview is stopped first.
    #[must_use]
    pub fn with_filters(mut self, filters: Arc<dyn SceneFilterer>) -> Self {
        self.inner_mut().filters = Some(filters);
        self
    }

    /// The same preview, whose captures may deliver GPU frames (ADR-0355):
    /// the renderer, the filters and the transition renderer it is given
    /// must then read textures of the device the captures use. A running
    /// preview is stopped first.
    #[must_use]
    pub fn with_gpu_frames(mut self) -> Self {
        self.inner_mut().gpu_frames = true;
        self
    }

    /// The same preview, showing the Program of `canvas` in `studio` and
    /// its transitions, timed on `clock` as the canvas's outputs are,
    /// instead of the active scene. A stinger is drawn once given by
    /// [`set_stinger`](Self::set_stinger); a fade or a wipe once given a
    /// renderer by [`with_transitions`](Self::with_transitions), and as a
    /// cut until then. A running preview is stopped first.
    #[must_use]
    pub fn with_program(
        mut self,
        studio: Arc<StudioService>,
        canvas: StudioCanvas,
        clock: Arc<dyn MediaClock>,
    ) -> Self {
        self.inner_mut().program = Some(ProgramSource {
            studio,
            canvas,
            clock,
            stinger: Mutex::new(None),
        });
        self
    }

    /// The same preview, drawing the fades and wipes of the Program it
    /// follows with `transitions`: both scenes, mixed, on every tick until
    /// the transition ends (ADR-0195). A running preview is stopped first.
    #[must_use]
    pub fn with_transitions(mut self, transitions: Arc<dyn PreviewTransitionRenderer>) -> Self {
        self.inner_mut().transitions = Some(transitions);
        self
    }

    /// The same preview, showing the images of slideshow folders listed
    /// by `folders` (ADR-0165). Slideshows of files need nothing more. A
    /// running preview is stopped first.
    #[must_use]
    pub fn with_image_folders(mut self, folders: Arc<dyn ImageFolderReader>) -> Self {
        self.inner_mut().folders = Some(folders);
        self
    }

    /// The same preview, with the sound of its videos and playlists
    /// (ADR-0333): they are timed on `clock`, the audio engine's. What a
    /// recording or a stream shows is heard rather than what it shows. A
    /// running preview is stopped first.
    #[must_use]
    pub fn with_sound_clock(mut self, clock: Arc<dyn MediaClock>) -> Self {
        self.inner_mut().sound_clock = Some(clock);
        self
    }

    /// The same preview, playing video files read by `videos` (ADR-0193).
    /// A running preview is stopped first.
    #[must_use]
    pub fn with_video_files(mut self, videos: Arc<dyn VideoFileReader>) -> Self {
        self.inner_mut().videos = Some(videos);
        self
    }

    /// The same preview, capturing a display source that has a region
    /// through `regions`, which delivers only that part of the display
    /// (ADR-0107, ADR-0196). It must list the same sources as the
    /// preview's capture port. A running preview is stopped first.
    #[must_use]
    pub fn with_region_capture(mut self, regions: Arc<dyn RegionCapturePort>) -> Self {
        self.inner_mut().regions = Some(regions);
        self
    }

    /// The same preview, showing cameras and capture cards through the
    /// sessions of `devices`, shared with the other views (ADR-0271). A
    /// running preview is stopped first.
    #[must_use]
    pub fn with_video_devices(mut self, devices: &Arc<VideoDeviceFeeds>) -> Self {
        self.inner_mut().devices = Some(Arc::clone(devices));
        self
    }

    /// The same preview, showing network sources through `network`
    /// (ADR-0304). A running preview is stopped first.
    #[must_use]
    pub fn with_network_videos(mut self, network: Arc<dyn NetworkVideoReader>) -> Self {
        self.inner_mut().network = Some(network);
        self
    }

    /// The same preview, drawing the effects of plugins that `effects` makes
    /// ready, shared with the other views (ADR-0467).
    #[must_use]
    pub fn with_card_effects(mut self, effects: CardEffects) -> Self {
        self.inner_mut().card_effects = effects;
        self
    }

    /// The same preview, showing sources filtered by plugins through
    /// `filtered`, shared with the other views (ADR-0451).
    #[must_use]
    pub fn with_filtered_sources(mut self, filtered: FilteredSources) -> Self {
        self.inner_mut().filtered = Some(filtered);
        self
    }

    /// The same preview, showing plugin sources with what `plugins` run
    /// (ADR-0306). A running preview is stopped first.
    #[must_use]
    pub fn with_plugins(mut self, plugins: Arc<dyn PluginPictures>) -> Self {
        self.inner_mut().plugins = Some(plugins);
        self
    }

    /// The same preview, showing browser sources through the pages of
    /// `browsers`, shared with the other views (ADR-0313). A running
    /// preview is stopped first.
    #[must_use]
    pub fn with_browser_pages(mut self, browsers: Arc<BrowserPages>) -> Self {
        self.inner_mut().browsers = Some(browsers);
        self
    }

    /// The same preview, opening again the sources asked for through
    /// `reconnects` (ADR-0197). A running preview is stopped first.
    #[must_use]
    pub fn with_reconnects(mut self, reconnects: Arc<SourceReconnects>) -> Self {
        self.inner_mut().reconnects = Some(reconnects);
        self
    }

    /// The same preview, recording into `metrics` the time from the
    /// capture of each display or window frame to the first preview
    /// frame published that shows it, read on `clock`, the clock that
    /// stamps the preview's captures (ADR-0240). A running preview is
    /// stopped first.
    #[must_use]
    pub fn with_render_metrics(
        mut self,
        metrics: Arc<dyn RenderMetrics>,
        clock: Arc<dyn MediaClock>,
    ) -> Self {
        self.inner_mut().timings = PreviewTimings::new(metrics, clock);
        self
    }

    /// The same preview, drawing as often as `rates` says, read as it
    /// starts and again while it runs (ADR-0372). A running preview is
    /// stopped first.
    #[must_use]
    pub fn with_rates(mut self, rates: RateSource) -> Self {
        self.inner_mut().rates = Some(rates);
        self
    }

    /// The same preview, the rows of each frame held by what `keeper`
    /// makes of their buffer: the one who shows them then copies nothing.
    #[must_use]
    pub fn with_kept_rows(mut self, keeper: RowsKeeper) -> Self {
        self.inner_mut().keeper = Some(keeper);
        self
    }

    /// Play `stinger` over the Program changes whose transition is a
    /// stinger, or none: such a change is then shown as a cut. Does
    /// nothing on a preview that does not follow a Program.
    pub fn set_stinger(&self, stinger: Option<Arc<dyn StingerOverlay>>) {
        if let Some(program) = &self.inner.program {
            *program
                .stinger
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = stinger;
        }
    }

    /// The preview's state, to set it up: the preview is stopped first, so
    /// no thread holds it.
    fn inner_mut(&mut self) -> &mut Inner {
        self.stop();
        Arc::get_mut(&mut self.inner).expect("a stopped preview's state is held by nothing else")
    }

    fn worker(&self) -> MutexGuard<'_, Option<Worker>> {
        self.worker.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for ProgramPreviewService {
    fn drop(&mut self) {
        self.stop();
    }
}

impl ProgramPreview for ProgramPreviewService {
    fn status(&self) -> PreviewStatus {
        self.inner.shared().status.clone()
    }

    fn start(&self, width: u32, height: u32) {
        let size = fit(Size::new(width, height), self.inner.config.max_size);
        self.inner.shared().size = size;
        let mut worker = self.worker();
        if worker
            .as_ref()
            .is_some_and(|running| !running.thread.is_finished())
        {
            return;
        }
        // Before the thread, which tells at once what it cannot draw.
        self.inner.shared().status = PreviewStatus::Running {
            not_drawn: Vec::new(),
            problem: None,
        };
        let (stop, stopped) = crossbeam_channel::bounded(1);
        let inner = Arc::clone(&self.inner);
        let spawned = std::thread::Builder::new()
            .name("openrecord-preview".into())
            .spawn(move || inner.run(&stopped));
        match spawned {
            Ok(thread) => *worker = Some(Worker { stop, thread }),
            Err(error) => {
                warn!(%error, "could not start the preview thread");
                self.inner.shared().status = PreviewStatus::Unavailable {
                    reason: "The preview could not start.".into(),
                };
            }
        }
    }

    fn shown_at(&self, refresh: Option<FrameRate>) {
        self.inner.shared().refresh = refresh;
    }

    fn presented_at(&self, limit: Option<FrameRate>) {
        self.inner.shared().presented = limit;
    }

    fn stop(&self) {
        // The worker lock is held until the thread is joined and the state
        // reset, so a start that comes meanwhile waits and is not undone.
        let mut worker = self.worker();
        let Some(running) = worker.take() else {
            return;
        };
        let _ = running.stop.send(());
        if running.thread.join().is_err() {
            warn!("the preview thread panicked");
        }
        let mut shared = self.inner.shared();
        shared.status = PreviewStatus::Stopped;
        shared.drawn = None;
        shared.pictures.clear();
        shared.other_formats.clear();
        drop(shared);
        drop(worker);
    }

    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        self.inner
            .shared()
            .drawn
            .as_ref()
            .map(|drawn| Arc::clone(&drawn.frame))
    }

    fn picture(&self) -> Option<Arc<PreviewFrame>> {
        let full = self.inner.full_size();
        let (sender, drawn) = crossbeam_channel::bounded(1);
        {
            let mut shared = self.inner.shared();
            let latest = Arc::clone(&shared.drawn.as_ref()?.frame);
            if (latest.width, latest.height) == (full.width, full.height) {
                return Some(latest);
            }
            shared.pictures.push(sender);
        }
        drawn
            .recv_timeout(PICTURE_WAIT)
            .ok()
            .or_else(|| self.latest())
    }

    fn source_sizes(&self) -> Arc<HashMap<SourceId, Size>> {
        self.inner
            .shared()
            .drawn
            .as_ref()
            .map_or_default(|drawn| Arc::clone(&drawn.sizes))
    }

    fn drawn(&self) -> Option<DrawnFrame> {
        self.inner.shared().drawn.clone()
    }

    fn other_formats(&self) -> HashMap<SourceId, VideoModeChoice> {
        self.inner.shared().other_formats.clone()
    }

    fn shown_from_surface(&self, shown: bool) {
        self.inner.on_surface.store(shown, Ordering::Relaxed);
    }

    fn subscribe(&self) -> FrameSubscription {
        let (sender, subscription) = FrameSubscription::channel();
        self.inner.shared().subscribers.push(sender);
        subscription
    }
}

impl CaptureTargets for ProgramPreviewService {
    fn displays(&self) -> Result<Vec<CaptureTarget>, String> {
        self.targets(VideoSourceKind::Display, "displays")
    }

    fn windows(&self) -> Result<Vec<CaptureTarget>, String> {
        self.targets(VideoSourceKind::Window, "windows")
    }
}

impl ProgramPreviewService {
    /// The capture sources of `kind`, in the adapter's order. `what` names
    /// them in the log and the message; labels are never logged.
    fn targets(&self, kind: VideoSourceKind, what: &str) -> Result<Vec<CaptureTarget>, String> {
        let Some(capture) = &self.inner.capture else {
            return Err(self.inner.capture_unavailable.clone());
        };
        let sources = futures::executor::block_on(capture.enumerate()).map_err(|error| {
            warn!(%error, what, "listing capture sources failed");
            crate::ports::capture::desktop_problem(&error)
                .map_or_else(|| format!("The {what} could not be listed."), str::to_owned)
        })?;
        Ok(sources
            .into_iter()
            .filter(|source| {
                // A window source may also follow the full-screen game.
                source.kind == kind
                    || (kind == VideoSourceKind::Window && source.kind == VideoSourceKind::Game)
            })
            .map(|source| CaptureTarget {
                key: source.id.as_str().to_owned(),
                label: source.display_name,
            })
            .collect())
    }
}

/// The first tick after `now` of the clock all previews share: those on
/// screen draw at the same moments, so the window shows their pictures
/// with one redraw instead of one for each (ADR-0358).
fn next_tick(now: Instant, interval: Duration) -> Instant {
    static FIRST: OnceLock<Instant> = OnceLock::new();
    let since = now.saturating_duration_since(*FIRST.get_or_init(|| now));
    let into = since.as_nanos() % interval.as_nanos().max(1);
    let left = interval.as_nanos().saturating_sub(into);
    now + Duration::from_nanos(u64::try_from(left).unwrap_or(u64::MAX))
}

/// What the preview says when its filters fail.
const NOT_FILTERED: &str = "The filters could not be drawn.";

/// What the last drawn frame was drawn from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Drawn {
    revision: u64,
    size: Size,
    generation: u64,
    /// The generation of the mask images.
    masks: u64,
    /// The scene shown.
    scene: Option<openrecord_domain::ids::SceneId>,
    /// Whether a stinger was playing: the frame after it is drawn again
    /// without it.
    moving: bool,
    /// The revision of the studio followed: a Transition that sends the
    /// scene already on air takes the Preview's edits without changing
    /// the scene (ADR-0273).
    studio: u64,
    /// The generation of the effects of plugins.
    effects: u64,
}

impl Inner {
    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The size of a picture kept as an image: the canvas's.
    fn full_size(&self) -> Size {
        fit(self.config.canvas, self.config.max_size)
    }

    /// The size to draw at now, and who waits for a picture: with someone
    /// waiting, the canvas's for this one frame; the next is drawn at the
    /// size of the view again.
    fn next_size(&self) -> (Size, Vec<Sender<Arc<PreviewFrame>>>) {
        let mut shared = self.shared();
        let pictures = std::mem::take(&mut shared.pictures);
        let size = if pictures.is_empty() {
            shared.size
        } else {
            self.full_size()
        };
        (size, pictures)
    }

    /// Give the newest frame to those who wait for a picture; when it
    /// could not be drawn, they take the newest there is.
    fn hand_pictures(&self, pictures: Vec<Sender<Arc<PreviewFrame>>>) {
        if pictures.is_empty() {
            return;
        }
        let Some(frame) = self
            .shared()
            .drawn
            .as_ref()
            .map(|drawn| Arc::clone(&drawn.frame))
        else {
            return;
        };
        for waiting in pictures {
            let _ = waiting.send(Arc::clone(&frame));
        }
    }

    /// The inputs of a preview starting, none opened yet.
    fn inputs(&self) -> Inputs {
        // The studio's Program view shows what is on air: its formats win
        // over a preview's (ADR-0314).
        let devices = self.devices.as_ref().map(|devices| match self.program {
            Some(_) => Arc::new(devices.on_air()),
            None => Arc::clone(devices),
        });
        let mut inputs = Inputs::new(InputPorts {
            capture: self.capture.clone(),
            capture_unavailable: self.capture_unavailable.clone(),
            images: Arc::clone(&self.images),
            frame_rate: self.config.frame_rate,
        })
        .with_text(self.text.clone())
        .with_chat(self.chat.clone())
        .with_alerts(self.alerts.clone())
        .with_folders(self.folders.clone())
        .with_video_files(self.videos.clone())
        .with_playlists(self.scenes.playlists())
        .with_regions(self.regions.clone())
        .with_video_devices(devices)
        .with_network_videos(self.network.clone())
        .with_plugins(self.plugins.clone())
        .with_filtered_sources(self.filtered.as_ref(), false)
        .with_browser_pages(self.browsers.clone());
        if self.gpu_frames {
            inputs = inputs.with_gpu_frames();
        }
        if let Some(clock) = &self.sound_clock {
            let pen = SoundBoard::pen(self.scenes.sounds(), self.sound_rank());
            inputs = inputs.with_clock(Arc::clone(clock)).with_sounds(pen);
        }
        inputs
    }

    /// How much the sound of what this preview shows matters: by whether it
    /// shows a Program, and of which canvas of the studio.
    fn sound_rank(&self) -> SoundRank {
        match (&self.program, &self.only) {
            (Some(program), _) => match program.canvas {
                StudioCanvas::Pc => SoundRank::ProgramView,
                StudioCanvas::Mobile => SoundRank::MobileProgramView,
            },
            (None, Some(Only::Prepared(_, StudioCanvas::Mobile))) => SoundRank::MobilePreview,
            (None, _) => SoundRank::Preview,
        }
    }

    /// The rates to run at now, `canvas` being those of the canvas shown
    /// when they were last read: as the canvas has them, and no faster than
    /// the display the preview's window is on, or than the window presents.
    fn rates(&self, canvas: &mut PreviewRates) -> PreviewRates {
        if let Some(read) = self.rates.as_ref().and_then(|rates| rates()) {
            *canvas = read;
        }
        let shared = self.shared();
        canvas
            .shown_at(shared.refresh)
            .presented_at(shared.presented)
    }

    /// The pace of a preview starting, its first tick now.
    fn start_pace(&self, inputs: &mut Inputs) -> Pace {
        let mut canvas = PreviewRates::both(self.config.frame_rate);
        let rates = self.rates(&mut canvas);
        let now = Instant::now();
        Pace {
            canvas,
            rates,
            interval: self.run_at(rates, inputs),
            read: now,
            tick: now,
        }
    }

    /// Run at `rates` from now on: the captures, and what the renderer
    /// takes a frame to last. Returns the time between two ticks.
    fn run_at(&self, rates: PreviewRates, inputs: &mut Inputs) -> Duration {
        inputs.set_rates(rates.drawn, rates.captured);
        let interval = frame_interval(rates.drawn);
        self.renderer.paced_at(interval);
        interval
    }

    /// Wait for the next tick, or for a change of the scenes. The rates are
    /// read again meanwhile, also between two ticks of a slow canvas.
    /// With `arrivals`, for a preview at rest, the ticks until a frame comes
    /// are left out, but for one every [`rate::READ_EVERY`].
    /// `false` once told to stop.
    fn wait(
        &self,
        pace: &mut Pace,
        inputs: &mut Inputs,
        stop: &crossbeam_channel::Receiver<()>,
        woken: &crossbeam_channel::Receiver<()>,
        arrivals: Option<&crossbeam_channel::Receiver<()>>,
    ) -> bool {
        let none = crossbeam_channel::never();
        let resting = arrivals.is_some();
        let mut arrivals = arrivals.unwrap_or(&none);
        let mut now = Instant::now();
        if pace.tick <= now {
            pace.tick = next_tick(now, pace.interval);
        }
        // A message already there is of a frame that came since the last tick.
        if resting && arrivals.try_recv().is_err() {
            pace.tick = pace
                .tick
                .max(next_tick(now + rate::READ_EVERY, pace.interval));
        }
        while now < pace.tick {
            let until = pace.tick.min(pace.read + rate::READ_EVERY);
            let mut left = until.saturating_duration_since(now);
            // A tick is kept to the millisecond, with a sleep of its own
            // at the end; a look at the rates may come late, and one
            // wake-up is enough for it.
            let exact = until == pace.tick;
            if exact && heard_before_a_tick(left).is_zero() {
                std::thread::sleep(left);
                left = Duration::ZERO;
            }
            let edited = crossbeam_channel::select! {
                recv(stop) -> _ => return false,
                recv(woken) -> _ => true,
                recv(arrivals) -> _ => {
                    // Drawn at the tick it would have been drawn at.
                    arrivals = &none;
                    pace.tick = next_tick(Instant::now(), pace.interval);
                    false
                }
                default(if exact { heard_before_a_tick(left) } else { left }) => false,
            };
            now = Instant::now();
            if now.saturating_duration_since(pace.read) >= rate::READ_EVERY {
                pace.read = now;
                let rates = self.rates(&mut pace.canvas);
                if rates != pace.rates {
                    pace.rates = rates;
                    pace.interval = self.run_at(rates, inputs);
                    pace.tick = next_tick(now, pace.interval);
                }
            }
            if edited {
                break;
            }
        }
        true
    }

    /// Wake the views that wait for a frame, once it can be read: a view
    /// that wakes while this thread still holds what it reads waits for
    /// it, and is woken twice for one frame.
    fn wake_views(&self) {
        let mut subscribers = std::mem::take(&mut self.shared().subscribers);
        wake_subscribers(&mut subscribers);
        // Those who subscribed meanwhile come after.
        let mut shared = self.shared();
        subscribers.append(&mut shared.subscribers);
        shared.subscribers = subscribers;
    }

    /// The rows of a frame, held by the keeper the preview was given.
    /// The rows of a frame: those of a mix, or `scene` drawn, kept where
    /// the renderer presents it when the views show it from there, so
    /// that nothing is read back. `None`, and `problem` says so, when the
    /// scene could not be drawn.
    fn rows_of(
        &self,
        mixed: Option<Vec<u8>>,
        scene: &Scene,
        frames: &[VideoFrame],
        size: Size,
        problem: &mut Option<String>,
    ) -> Option<PreviewRows> {
        let drawn = match mixed {
            Some(bgra) => Ok(Rendered::Rows(bgra)),
            None if self.on_surface.load(Ordering::Relaxed) => {
                self.renderer
                    .render_kept(scene, frames, size.width, size.height)
            }
            None => self
                .renderer
                .render(scene, frames, size.width, size.height)
                .map(Rendered::Rows),
        };
        match drawn {
            Ok(Rendered::Rows(bgra)) => Some(self.keep(bgra, size.width, size.height)),
            Ok(Rendered::Kept(rows)) => Some(rows),
            Err(error) => {
                warn!(%error, "the preview could not be drawn");
                *problem = Some("The preview could not be drawn.".to_owned());
                None
            }
        }
    }

    fn keep(&self, bgra: Vec<u8>, width: u32, height: u32) -> PreviewRows {
        match &self.keeper {
            Some(keeper) => keeper(bgra, width, height),
            None => bgra.into(),
        }
    }

    /// Whether a fade or a wipe plays now. One that has ended held canvases
    /// of its own, which nothing needs until the next one: they are let go.
    fn mixing(&self, was: bool, now: bool) -> bool {
        if was && !now {
            if let Some(transitions) = &self.transitions {
                transitions.rest();
            }
        }
        now
    }

    /// The preview thread: draw what changed, then wait for the next tick
    /// of the frame rate or a change of the scenes, until told to stop.
    /// While a stinger plays, every tick draws.
    fn run(&self, stop: &crossbeam_channel::Receiver<()>) {
        let mut inputs = self.inputs();
        let mut pace = self.start_pace(&mut inputs);
        // Requests made while the preview was stopped are not looked at:
        // its inputs open afresh when it starts.
        let mut reconnects = self.reconnects.as_ref().map(SourceReconnects::cursor);
        let (wake, woken) = crossbeam_channel::bounded(1);
        let waker = Waker::from(Arc::new(ChannelWaker(wake)));
        let (arrived, arrivals) = crossbeam_channel::bounded(1);
        // Ticks in a row with nothing to draw.
        let mut idle = 0_u32;
        let mut context = Context::from_waker(&waker);
        // Masks are loaded only for a preview that filters.
        let mut parts = FilterParts {
            masks: Masks::new(
                Arc::clone(&self.images),
                waker.clone(),
                self.filters.is_some(),
            ),
            effects: self.card_effects.view(),
        };
        let mut changes = self.changes();
        let mut studio_changes = self
            .program
            .as_ref()
            .map(|program| studio_changes(&program.studio));
        let mut track = self
            .program
            .as_ref()
            .map(|program| ProgramTrack::new(program.canvas, &program.studio));
        let mut drawn: Option<Drawn> = None;
        let mut kept = self.kept();
        let mut mixing = false;
        loop {
            // Take the changes so far; the next one wakes this thread.
            while let Poll::Ready(Some(())) = changes.poll_next_unpin(&mut context) {}
            if let Some(studio_changes) = &mut studio_changes {
                while let Poll::Ready(Some(())) = studio_changes.poll_next_unpin(&mut context) {}
            }
            inputs.poll();
            parts.masks.poll();
            let asked: HashSet<SourceId> = reconnects
                .as_mut()
                .map_or_default(|cursor| cursor.take().into_iter().collect());
            // Before what they count is read: a change in between is drawn
            // at the next tick rather than missed.
            let revision = self.scenes.revision();
            let studio = self
                .program
                .as_ref()
                .map_or(0, |program| program.studio.revision());
            let (mut shot, collection) = self.shown(track.as_mut());
            let over = kept.over.follow(&mut shot, &collection, self.config.canvas);
            mixing = self.mixing(mixing, shot.mix.is_some());
            let (size, pictures) = self.next_size();
            let effects = self.card_effects.generation();
            let wanted = self.wanted(&inputs, &parts, &shot, size, (revision, studio, effects));
            idle = idle.saturating_add(1);
            if shot.moving
                || self.moving_effects.load(Ordering::Relaxed)
                || !asked.is_empty()
                || drawn != Some(wanted)
            {
                idle = 0;
                // Anything but new pictures of the sources, which alone
                // may wait for a renderer under load.
                let at_once = !asked.is_empty()
                    || drawn.is_none_or(|last| {
                        last != Drawn {
                            generation: last.generation,
                            ..wanted
                        }
                    });
                let frame = Frame {
                    at_once,
                    size: wanted.size,
                    revision: wanted.revision,
                    asked: &asked,
                    on_air: &collection,
                    over: &over,
                };
                follow(&mut inputs, &mut parts, &collection, pace.interval);
                // A frame put off is asked again at the next tick.
                if self.draw(&mut inputs, &mut parts, &frame, shot, &mut kept) {
                    drawn = Some(Drawn {
                        generation: inputs.generation(),
                        masks: parts.masks.generation(),
                        effects: self.followed(effects),
                        ..wanted
                    });
                }
            }
            self.hand_pictures(pictures);
            let resting = idle >= REST_AFTER && inputs.only_wait_for_frames(&arrived);
            let arrivals = resting.then_some(&arrivals);
            inputs.lay_by();
            if !self.wait(&mut pace, &mut inputs, stop, &woken, arrivals) {
                break;
            }
        }
        inputs.close_all();
        // Hidden, minimised or gone: nothing stays on the card for it.
        self.renderer.rest();
        if let Some(filters) = &self.filters {
            filters.rest();
        }
        if let Some(transitions) = &self.transitions {
            transitions.rest();
        }
    }

    /// The changes of the scenes and of the effects of plugins.
    fn changes(&self) -> Pin<Box<dyn Stream<Item = ()>>> {
        let effects = self.card_effects.changes();
        Box::pin(futures::stream::select(
            scene_changes(&self.scenes),
            effects,
        ))
    }

    /// What a frame of `shot` at `size` is drawn from now, with the
    /// revisions of the scenes and of the studio read before.
    fn wanted(
        &self,
        inputs: &Inputs,
        parts: &FilterParts,
        shot: &Shot,
        size: Size,
        (revision, studio, effects): (u64, u64, u64),
    ) -> Drawn {
        Drawn {
            revision,
            size,
            generation: inputs.generation(),
            masks: parts.masks.generation(),
            scene: shot.scene,
            moving: shot.moving,
            studio,
            effects: self.followed(effects),
        }
    }

    /// `generation`, of the effects of plugins, for a view that draws a
    /// filter of a plugin; 0 for one that draws none. A still scene
    /// without one is then not drawn again each time an effect is made
    /// ready, fails or is pressed somewhere else.
    fn followed(&self, generation: u64) -> u64 {
        if self.plugin_filters.load(Ordering::Relaxed) {
            generation
        } else {
            0
        }
    }

    /// What to show now, with the collection its scenes are of: the
    /// Program as `track` follows it, or else the one scene this preview
    /// is of, or the active one.
    fn shown(&self, track: Option<&mut ProgramTrack>) -> (Shot, CollectionOnAir) {
        let (mut shot, collection) = if let (Some(program), Some(track)) = (&self.program, track) {
            program.on_air(track, self.transitions.is_some())
        } else {
            let (scene, collection) = CollectionOnAir::live(&self.scenes);
            let shot = match &self.only {
                Some(only) => only.shot(scene, &collection),
                None => Shot {
                    scene,
                    ..Shot::default()
                },
            };
            (shot, collection)
        };
        // An item on its way on the canvas shown: the next tick draws again.
        let canvas = StudioCanvas::of_shape(self.config.canvas);
        shot.moving |= shot.laid_out().any(|scene| collection.moves(scene, canvas));
        (shot, collection)
    }

    /// Draw what `shot` shows at the size of `frame` and publish it, or
    /// say `false` when the renderer puts it off. `kept` is what is kept of
    /// the last frame.
    fn draw(
        &self,
        inputs: &mut Inputs,
        parts: &mut FilterParts,
        frame: &Frame<'_>,
        shot: Shot,
        kept: &mut Kept,
    ) -> bool {
        let Frame {
            at_once,
            size,
            revision,
            asked,
            on_air,
            over,
        } = *frame;
        let mut problem = None;
        let moving = shot.moving;
        let scale = scale_of(size, self.config.canvas);
        let mut scene = Scene {
            background: self.config.background,
            layers: Vec::new(),
        };
        let Prepared {
            scenes: mut built,
            frames,
            sizes,
            not_drawn,
            mut over,
        } = self.prepare(
            inputs,
            parts,
            (over, kept),
            (on_air, &shot, asked),
            scale,
            &mut problem,
        );
        over::merged(&mut over, &shot, &mut built);
        self.note_moves(&built);
        let plain = scenes_of(&built);
        // A fade or a wipe has a renderer of its own, which is not asked.
        if shot.mix.is_none() && !self.renderer.admits(at_once || kept.laid != plain) {
            return false;
        }
        kept.laid = plain;
        let (mut scenes, frames) = self.all_filtered(built, frames, parts, &mut problem);
        let (over, mut frames) = self.filtered_over(over, frames, &mut problem);
        // The scene shown, and before it the outgoing one of a mix; a
        // shown scene that could not be laid out is drawn empty.
        let mut outgoing = None;
        if let Some((id, shown)) = scenes.pop() {
            if Some(id) == shot.scene {
                scene = shown;
                outgoing = scenes.pop().map(|(_, from)| from);
            }
        }
        let stinger = shot.overlay.is_some();
        over::under_stinger(&over, stinger, &mut scene);
        if let Some(overlay) = shot.overlay {
            place_overlay(&mut scene, &mut frames, overlay, self.config.canvas, scale);
        }
        over::in_front(&over, stinger, &mut scene, outgoing.as_mut());
        let mixed = shot.mix.zip(outgoing).and_then(|(mix, outgoing)| {
            let canvas = drawn_canvas(self.config.canvas, scale, size);
            self.mix(
                &mix,
                (&outgoing, &scene),
                &frames,
                size,
                canvas,
                &mut problem,
            )
        });
        let bgra = self.rows_of(mixed, &scene, &frames, size, &mut problem);
        let status = PreviewStatus::Running { not_drawn, problem };
        let other_formats = inputs.other_formats();
        let mut shared = self.shared();
        let published = bgra.is_some();
        // An item that moves is outlined where it is: each frame tells.
        let mut tells = moving;
        if let Some(bgra) = bgra {
            let sizes = shared.kept_sizes(sizes);
            shared.sequence += 1;
            let next = DrawnFrame {
                frame: Arc::new(PreviewFrame {
                    width: size.width,
                    height: size.height,
                    bgra,
                    sequence: shared.sequence,
                }),
                collection: Arc::clone(&on_air.scenes),
                scene: shot.scene,
                sizes,
                revision,
            };
            tells |= shared.says_something(&next, &status, &other_formats);
            shared.drawn = Some(next);
        }
        shared.status = status;
        shared.other_formats = other_formats;
        drop(shared);
        if published && tells {
            self.wake_views();
        }
        if published {
            self.timings.published(inputs);
        }
        true
    }
}

impl Inner {
    /// Lay out the scenes of `shot`, of the collection `on_air`, the outgoing
    /// one of a fade or a wipe first, on a preview `scale` times
    /// the canvas, with the newest frame of every source they show: the
    /// captures and masks of all of them are wanted at once, so none
    /// closes what another draws. The sources `asked` to reconnect that
    /// they show are closed and opened again. A scene that cannot be laid
    /// out is left out, and `problem` says so. The two scenes of a motion
    /// give one, its sources placed by `stage`.
    fn prepare(
        &self,
        inputs: &mut Inputs,
        parts: &mut FilterParts,
        (shown, kept): (&[Shown], &mut Kept),
        (on_air, shot, asked): (&CollectionOnAir, &Shot, &HashSet<SourceId>),
        scale: f64,
        problem: &mut Option<String>,
    ) -> Prepared {
        let collection = &*on_air.scenes;
        let mut laid = Vec::with_capacity(2);
        for id in shot.laid_out() {
            let list = on_air.lay_out(id, self.config.canvas, &|source| inputs.size_of(source));
            match list {
                Ok(list) => laid.push((id, list)),
                Err(error) => {
                    warn!(%error, "the active scene could not be laid out");
                    *problem = Some("The scene could not be laid out.".to_owned());
                }
            }
        }
        let over = kept.over.lay_out(shown, on_air, self.config.canvas, inputs);
        let lists = laid.iter().map(|(_, (list, _))| list);
        let mut needed: HashSet<SourceId> = lists
            .chain(over.iter().map(|layer| &layer.list))
            .flat_map(RenderList::sources)
            .collect();
        let own = own_sources(&laid);
        let laid = directed(&mut kept.stage, on_air, shot, laid);
        needed.extend(kept.stage.sources());
        if needed.iter().any(|source| asked.contains(source)) {
            // Closed here, opened again just below.
            let kept: HashSet<SourceId> = needed.difference(asked).copied().collect();
            inputs.reconcile(collection, &kept);
        }
        inputs.reconcile(collection, &needed);
        let effects: Vec<_> = laid
            .iter()
            .flat_map(|(_, layout)| layout.effects())
            .chain(over.iter().flat_map(|layer| &layer.effects))
            .cloned()
            .collect();
        let plugin = |filter: &openrecord_domain::scene::SourceFilter| {
            matches!(filter, openrecord_domain::scene::SourceFilter::Plugin(_))
        };
        let plugins = effects.iter().any(|one| one.filters.iter().any(plugin));
        self.plugin_filters.store(plugins, Ordering::Relaxed);
        // One moment for every layer of both scenes of a transition.
        let card = parts.begin(&effects);
        let mut prepared = Prepared::default();
        if laid.is_empty() {
            return prepared;
        }
        let layers = laid.iter().flat_map(|(_, layout)| {
            let sources = layout.list().layers.iter().map(|layer| layer.source);
            sources.zip(layout.effects())
        });
        let drawn = layers.chain(LaidOver::drawn(&over));
        let (mut sources, placed) = inputs.frames_for(drawn, &card);
        let mask_indices = parts.masks.append(&mut sources);
        let mut skipped = Vec::new();
        let mut build = |list: &RenderList, effects: &[LayerEffects]| {
            prepared.sizes.extend(
                list.layers
                    .iter()
                    .map(|layer| (layer.source, layer.source_size)),
            );
            // A source its crop leaves nothing of has a size all the same.
            prepared.sizes.extend(
                list.undrawn_sources
                    .iter()
                    .filter_map(|&source| Some((source, inputs.size_of(source)?))),
            );
            let mut built = effect_scene_with(
                list,
                effects,
                scale,
                self.config.background,
                &|source, effects| placed.of(source, effects),
                &|path| mask_indices.get(path).copied(),
                &card,
            );
            skipped.append(&mut built.skipped);
            built
        };
        for (id, layout) in &laid {
            let scene = build(layout.list(), layout.effects());
            prepared.scenes.push((*id, scene));
        }
        let size = over::drawn_size(self.config.canvas, scale);
        for layer in &over {
            let drawn = build(&layer.list, &layer.effects);
            prepared.over.push(layer, drawn.scene, drawn.chains, size);
        }
        if shot.is_motion() {
            // What leaves with a motion is not missing from the scene.
            let of_layer = |source| {
                over.iter()
                    .any(|one| one.list.sources().any(|own| own == source))
            };
            skipped.retain(|(source, _)| own.contains(source) || of_layer(*source));
        }
        prepared.not_drawn = reasons(inputs, &skipped);
        prepared.frames = sources;
        prepared
    }

    /// The BGRA rows of the fade or wipe `mix` from `scenes.0` to
    /// `scenes.1` at `size`, over the `canvas` drawn from the top-left
    /// corner; `None` when there is no transition renderer or it fails,
    /// which `problem` then says, so the incoming scene is drawn alone.
    fn mix(
        &self,
        mix: &Mix,
        (from, to): (&Scene, &Scene),
        frames: &[VideoFrame],
        size: Size,
        canvas: (u32, u32),
        problem: &mut Option<String>,
    ) -> Option<Vec<u8>> {
        let renderer = self.transitions.as_ref()?;
        let frame = PreviewTransition {
            from,
            to,
            transition: mix.transition,
            start: mix.start,
            now: mix.now,
            canvas,
        };
        match renderer.render_transition(&frame, frames, size.width, size.height) {
            Ok(bgra) => Some(bgra),
            Err(error) => {
                warn!(%error, "the preview's transition could not be drawn");
                *problem = Some("The transition could not be drawn.".to_owned());
                None
            }
        }
    }

    /// Whether `built` has an effect that moves, for the next tick.
    fn note_moves(&self, built: &[(SceneId, EffectScene)]) {
        let moves = built.iter().any(|(_, one)| any_moves(&one.chains));
        let drawn = self.filters.is_some();
        self.moving_effects.store(moves && drawn, Ordering::Relaxed);
    }

    /// The scenes of `built`, each [`filtered`](Self::filtered), and the
    /// sources they name: each scene's filtered copies follow the sources
    /// the scenes before it name, which keep their indices.
    fn all_filtered(
        &self,
        built: Vec<(SceneId, EffectScene)>,
        mut sources: Vec<VideoFrame>,
        parts: &mut FilterParts,
        problem: &mut Option<String>,
    ) -> (Vec<(SceneId, Scene)>, Vec<VideoFrame>) {
        if let Some(filters) = &self.filters {
            let filtering = built.iter().any(|(_, scene)| !scene.chains.is_empty());
            if self.filtering.swap(filtering, Ordering::Relaxed) && !filtering {
                // No layer has a filter any more: its copies and textures
                // are for nothing.
                filters.rest();
            }
        }
        let mut scenes = Vec::with_capacity(built.len());
        for (id, built) in built {
            let scene;
            (scene, sources) = self.filtered(built, sources, problem);
            scenes.push((id, scene));
        }
        parts.effects.ran(problem.as_deref() == Some(NOT_FILTERED));
        (scenes, sources)
    }

    /// The scene of `built` and the sources it names: its layers pointed
    /// at filtered copies of `sources` when a layer has a chain and the
    /// preview has a filterer. When filtering fails the scene is drawn
    /// unfiltered and `problem` says so.
    fn filtered(
        &self,
        built: EffectScene,
        sources: Vec<VideoFrame>,
        problem: &mut Option<String>,
    ) -> (Scene, Vec<VideoFrame>) {
        let filterer = self.filters.as_deref();
        let (scene, sources, error) = filtered(filterer, built.scene, built.chains, sources);
        if let Some(error) = error {
            warn!(%error, "the preview's filters could not be drawn");
            *problem = Some(NOT_FILTERED.to_owned());
        }
        (scene, sources)
    }
}

/// The sources of the last scene of `laid`, the one shown.
fn own_sources(laid: &[(SceneId, LaidOut)]) -> HashSet<SourceId> {
    laid.last()
        .map_or_default(|(_, (list, _))| list.sources().collect())
}

/// The scenes to draw of those of `shot` as they were `laid` out: the one
/// shown as `stage` places it, last, and before it the outgoing one of a
/// fade or a wipe.
fn directed(
    stage: &mut MotionStage,
    on_air: &CollectionOnAir,
    shot: &Shot,
    mut laid: Vec<(SceneId, LaidOut)>,
) -> Vec<(SceneId, Layout)> {
    let shown = laid.pop_if(|(id, _)| Some(*id) == shot.scene);
    let mut outgoing = laid.pop();
    let mut scenes = Vec::with_capacity(2);
    let Some(shown) = shown else {
        stage.clear();
        scenes.extend(outgoing.map(|(id, laid)| (id, Layout::Rest(id, laid))));
        return scenes;
    };
    let id = shown.0;
    let other = outgoing.as_mut().map(|(_, laid)| laid);
    let layout = stage.direct(on_air, shot.playing.as_ref(), shown, other);
    if !shot.is_motion() {
        scenes.extend(outgoing.map(|(id, laid)| (id, Layout::Rest(id, laid))));
    }
    scenes.push((id, layout));
    scenes
}

/// `inputs` and `parts` are of the scenes of `collection` from now on, drawn
/// every `interval`.
fn follow(
    inputs: &mut Inputs,
    parts: &mut FilterParts,
    collection: &CollectionOnAir,
    interval: Duration,
) {
    inputs.follow_on_air(collection);
    parts.effects.follow_collection(collection.opened);
    parts.effects.paced_at(interval);
}

/// The scenes of `built` as laid out, before their filters.
fn scenes_of(built: &[(SceneId, EffectScene)]) -> Vec<(SceneId, Scene)> {
    built
        .iter()
        .map(|(id, built)| (*id, built.scene.clone()))
        .collect()
}

/// What a preview keeps of its last frame.
struct Kept {
    /// The scenes as they were laid out.
    laid: Vec<(SceneId, Scene)>,
    /// Where the sources of a motion are (ADR-0463).
    stage: MotionStage,
    /// The layers over the scenes (ADR-0464).
    over: HeldLayers,
}

/// What one preview frame is drawn for.
#[derive(Clone, Copy)]
struct Frame<'a> {
    /// Whether anything but the sources' pictures changed since the last
    /// frame drawn: it is drawn at once.
    at_once: bool,
    /// The size of the preview.
    size: Size,
    /// The revision of the scenes read before drawing.
    revision: u64,
    /// The sources asked to reconnect since the previous frame.
    asked: &'a HashSet<SourceId>,
    /// The scenes to draw from: in studio mode the Program's own copy,
    /// so edits made in the Preview stay off it until a transition
    /// (ADR-0273).
    on_air: &'a CollectionOnAir,
    /// The layers shown over them (ADR-0464).
    over: &'a [Shown],
}

/// The scenes of one preview frame, laid out, and what they are drawn
/// from.
#[derive(Default)]
struct Prepared {
    /// Each scene laid out, in the order asked, its filters not run yet.
    scenes: Vec<(SceneId, EffectScene)>,
    /// The sources their layers name.
    frames: Vec<VideoFrame>,
    /// The size of every source they show.
    sizes: HashMap<SourceId, Size>,
    /// The sources not drawn, and why.
    not_drawn: Vec<NotDrawn>,
    /// The layers over them, naming the same sources.
    over: Over,
}

/// Wakes the preview thread through a channel with one slot: wakes that
/// come while one is pending merge into it.
struct ChannelWaker(Sender<()>);

impl Wake for ChannelWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        let _ = self.0.try_send(());
    }
}

/// The changes of `scenes`, one item each wake, until the service is
/// gone; polled after that, it stays ended.
fn scene_changes(scenes: &SceneService) -> Pin<Box<dyn Stream<Item = ()>>> {
    Box::pin(
        futures::stream::unfold(scenes.subscribe(), |mut subscription| async move {
            subscription.changed().await.map(|_| ((), subscription))
        })
        .fuse(),
    )
}

/// `overlay` drawn over the whole of a `canvas` drawn `scale` times its
/// size, as the outputs draw a stinger frame (ADR-0141): one more layer
/// over `scene`, its frame after `frames`.
fn place_overlay(
    scene: &mut Scene,
    frames: &mut Vec<VideoFrame>,
    overlay: VideoFrame,
    canvas: Size,
    scale: f64,
) {
    scene.layers.push(Layer::new(
        frames.len(),
        Rect::new(
            0.0,
            0.0,
            narrow(f64::from(canvas.width) * scale),
            narrow(f64::from(canvas.height) * scale),
        ),
    ));
    frames.push(overlay);
}

/// Wake every subscriber of a published frame, forgetting those gone.
fn wake_subscribers(subscribers: &mut Vec<mpsc::Sender<()>>) {
    subscribers.retain_mut(|subscriber| match subscriber.try_send(()) {
        Ok(()) => true,
        // Full: a wake is pending already.
        Err(error) => !error.is_disconnected(),
    });
}

/// The changes of `studio`, one item each wake, until the service is
/// gone; polled after that, it stays ended.
fn studio_changes(studio: &StudioService) -> Pin<Box<dyn Stream<Item = ()>>> {
    Box::pin(
        futures::stream::unfold(studio.subscribe(), |mut subscription| async move {
            subscription.changed().await.map(|_| ((), subscription))
        })
        .fuse(),
    )
}

/// `value` as the compositor's `f32`. Canvas sizes are far inside its
/// range.
#[allow(clippy::cast_possible_truncation)]
fn narrow(value: f64) -> f32 {
    value as f32
}

/// `size` scaled down, keeping its aspect ratio, to fit `max`; at least
/// 2 × 2.
fn fit(size: Size, max: Size) -> Size {
    let width = size.width.max(2);
    let height = size.height.max(2);
    if width <= max.width && height <= max.height {
        return Size::new(width, height);
    }
    let scale =
        (f64::from(max.width) / f64::from(width)).min(f64::from(max.height) / f64::from(height));
    Size::new(scaled(width, scale), scaled(height, scale))
}

/// `value · scale`, floored, at least 2.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn scaled(value: u32, scale: f64) -> u32 {
    ((f64::from(value) * scale).floor() as u32).max(2)
}

/// The width and height of a `canvas` drawn `scale` times its size on a
/// preview of `size`, from its top-left corner: rounded, at least 1, and
/// no larger than the preview.
fn drawn_canvas(canvas: Size, scale: f64, size: Size) -> (u32, u32) {
    let fitted =
        |extent: u32, preview: u32| rounded(f64::from(extent) * scale).clamp(1, preview.max(1));
    (
        fitted(canvas.width, size.width),
        fitted(canvas.height, size.height),
    )
}

/// `value` rounded to the nearest whole number, 0 below zero.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn rounded(value: f64) -> u32 {
    value.round().max(0.0) as u32
}

/// How much smaller than the canvas the preview is drawn: the largest
/// scale at which the canvas fits in `size`.
fn scale_of(size: Size, canvas: Size) -> f64 {
    let x = f64::from(size.width) / f64::from(canvas.width.max(1));
    let y = f64::from(size.height) / f64::from(canvas.height.max(1));
    x.min(y)
}
