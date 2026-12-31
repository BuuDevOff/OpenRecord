//! What feeds the preview and the program canvas: one input per source
//! of the active scene (ADR-0028, ADR-0061 section 14).
//!
//! A colour is a small uniform frame. An image is decoded once, on a
//! thread of its own. A display or a window is captured through the
//! capture port, opened on a thread of its own so the preview never waits
//! for it, and closed as soon as the active scene stops showing it or the
//! source goes away. It opens only the way the system allows it
//! (ADR-0132): when the system refuses the permission, nothing is opened
//! and the source says so, without retrying or trying another way to
//! capture it. A window whose saved key no longer names an open
//! window is found again by its identity and title (ADR-0140). A text
//! source is drawn once into a frame by the text rasterizer, on a thread
//! of its own, when the inputs were given one (ADR-0139). A display
//! source with a region is captured through the region capture port,
//! which delivers only that part of the display (ADR-0107, ADR-0196);
//! without such a port it is not drawn, rather than showing the parts of
//! the display the user left out. A slideshow
//! shows its images in turn, timed by the inputs' clock (ADR-0165), and
//! a video file plays the picture of the clock's time, read through the
//! video file reader when the inputs were given one (ADR-0193). A camera
//! or capture card shows the latest frame of its shared session, opened
//! by the video device feeds when the inputs were given them, and says
//! in words why it has none (ADR-0271). A chat widget draws the messages
//! of Chat Global, again as they change, when the inputs were given the
//! chat (ADR-0255), and an alert widget the alert shown now, when they
//! were given the alerts (ADR-0305). A plugin source shows the picture its
//! plugin draws for the clock's time, or the text it gives, when the
//! inputs were given the plugins (ADR-0306). A media playlist plays its video files one after
//! the other through the video file reader, and says what plays on the
//! playlist board when the inputs were given one (ADR-0274); an audio
//! file is heard through the audio engine, never drawn. A browser
//! source shows the latest picture of its page, opened by the shared
//! browser pages when the inputs were given them (ADR-0313). The other
//! kinds are reported as not drawn. A source edited while it is shown stays on
//! air, and what plays goes on ([`edits`], ADR-0295). A display or window
//! whose graphics device was lost opens again by itself ([`recovery`],
//! ADR-0106).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, TryRecvError};
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SourceId;
use openrecord_domain::scene::SceneCollection;
use openrecord_domain::source::{
    BrowserSource, CaptureTarget, SourceKind, SourceRegion, VideoModeChoice,
};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, Timestamp, VideoFrame,
};
use tracing::warn;

use self::alert_widget::{AlertFeed, AlertPorts};
use self::chat_widget::{ChatFeed, ChatPorts};
use self::device::{DeviceInput, CHOOSE_DEVICE, NO_DEVICES};
use self::edits::{Held, HeldRule};
use self::filtered::Filtered;
use self::network::NetworkFeed;
use self::newest::Newest;
use self::playlist::{PlaylistPlayer, PlaylistResume};
use self::plugin::PluginFeed;
use self::recovery::Recovery;
use self::slideshow::Player;
use self::sounds::{Playing, Sounds};
use self::video_file::{Resume, VideoPlayer};

use super::frame_interval;
use super::layers::FrameInfo;
use crate::ports::browser_page::PageProblem;
use crate::ports::capture::{
    open_with_consent, permission_for, CaptureError, CaptureEvent, CaptureEventReceiver,
    CaptureRegion, PermissionState, RegionCapturePort, VideoCaptureConfig, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use crate::ports::network_video::NetworkVideoReader;
use crate::ports::plugin_pictures::{PluginPictures, PluginSourceProblem};
use crate::ports::program::{ImageFolderReader, StillImageLoader, VideoFileReader};
use crate::ports::text::{TextLayout, TextRasterizer};
use crate::services::browser_pages::{BrowserPages, PageFeed};
use crate::services::scene::playlists::{PlaylistBoard, PlaylistPen};
use crate::services::scene::sounds::SoundPen;
use crate::services::video_devices::VideoDeviceFeeds;
use crate::services::window_keys;

/// Side of the uniform frame a colour source is drawn from.
const COLOR_FRAME_SIDE: u32 = 2;

/// What the inputs are built with.
pub(crate) struct InputPorts {
    /// Display capture, if this build has it.
    pub capture: Option<Arc<dyn VideoCapturePort>>,
    /// Why there is no display capture, for the user.
    pub capture_unavailable: String,
    /// Still images.
    pub images: Arc<dyn StillImageLoader>,
    /// Frame rate asked of captures.
    pub frame_rate: FrameRate,
}

/// What a helper thread hands back.
enum Opened {
    Image(VideoFrame),
    Capture(Box<Live>),
}

/// A running capture. Dropping it stops the session, wherever it is
/// dropped: in the input, or unread in a helper's channel when the input
/// was closed while the capture was opening.
struct Live {
    session: Box<dyn VideoCaptureSession>,
    frames: Newest,
    events: CaptureEventReceiver,
    /// Whether what it captures is there to be seen.
    signal: bool,
}

impl Live {
    /// `opened`, read once every `tick`.
    fn new(opened: VideoCaptureOpenResult, tick: Duration) -> Self {
        Self {
            session: opened.session,
            frames: Newest::follow(opened.frames, tick),
            events: opened.events,
            signal: true,
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        if let Err(error) = self.session.stop() {
            warn!(%error, "a preview capture did not stop cleanly");
        }
    }
}

enum State {
    /// Nothing more to wait for: a colour, a decoded image.
    Ready,
    /// A helper thread is decoding or opening.
    Waiting(Receiver<Result<Opened, String>>),
    /// A capture delivering frames.
    Live(Box<Live>),
    /// A slideshow showing its images in turn.
    Slideshow(Box<Player>),
    /// A chat widget drawn from the chat.
    Chat(Box<ChatFeed>),
    /// An alert widget drawn from the alerts.
    Alert(Box<AlertFeed>),
    /// A video file playing.
    Video(Box<VideoPlayer>),
    /// A media playlist playing.
    Playlist(Box<PlaylistPlayer>),
    /// A camera or capture card, through its shared session.
    Device(Box<DeviceInput>),
    /// What a plugin shows.
    Plugin(Box<PluginFeed>),
    /// A video of the network.
    Network(Box<NetworkFeed>),
    /// A web page, through its shared process.
    Browser(Box<PageFeed>),
    /// Not drawn, and why.
    Problem(String),
}

struct Input {
    /// The settings the input was built from; new settings rebuild it.
    kind: SourceKind,
    /// The part of the display it was built to capture; a new one
    /// rebuilds it.
    region: Option<SourceRegion>,
    state: State,
    frame: Option<VideoFrame>,
    /// Set while `frame` is still the last picture before an edit.
    held: Option<HeldRule>,
    /// Whether every pixel of `frame` has the same colour.
    uniform: bool,
    /// When `frame` was captured, while no one took it with
    /// [`Inputs::take_captured`]: set for a display or window frame
    /// just arrived, never for stills, slideshows or videos.
    captured: Option<Timestamp>,
    /// How often to read the capture being opened, when that changed since
    /// it was asked for.
    read_every: Option<Duration>,
    /// Opens a capture again whose graphics device was lost.
    recovery: Recovery,
}

/// The inputs of the sources the preview shows.
pub(crate) struct Inputs {
    /// The sources shown filtered by plugins (ADR-0451).
    filtered: Filtered,
    ports: InputPorts,
    /// Draws text sources; without it they are reported as not drawn.
    text: Option<Arc<dyn TextRasterizer>>,
    /// Draws chat widgets from the chat; without it they are reported as
    /// not drawn.
    chat: Option<ChatPorts>,
    /// Draws alert widgets from the alerts; without them they are
    /// reported as not drawn.
    alerts: Option<AlertPorts>,
    /// Lists slideshow folders; without it they are reported as not
    /// drawn.
    folders: Option<Arc<dyn ImageFolderReader>>,
    /// Reads video files; without it they are reported as not drawn.
    videos: Option<Arc<dyn VideoFileReader>>,
    /// Captures part of a display; without it a display source with a
    /// region is reported as not drawn.
    regions: Option<Arc<dyn RegionCapturePort>>,
    /// Opens cameras and capture cards; without them they are reported
    /// as not drawn.
    devices: Option<Arc<VideoDeviceFeeds>>,
    /// Reads the network; without it network sources are reported as not
    /// drawn.
    network: Option<Arc<dyn NetworkVideoReader>>,
    /// What the plugins show, if this view has them.
    plugins: Option<Arc<dyn PluginPictures>>,
    /// Opens the pages of browser sources; without them they are reported
    /// as not drawn.
    browsers: Option<Arc<BrowserPages>>,
    /// Where each video that does not restart goes on from when its
    /// scene is shown again.
    resume: HashMap<SourceId, Resume>,
    /// Where each playlist that does not restart goes on from.
    playlist_resume: HashMap<SourceId, PlaylistResume>,
    /// Where the playlists say what they play; without it they say it to
    /// no one.
    playlists: Option<PlaylistPen>,
    /// Where the videos and playlists say what they play, for their sound;
    /// without it they are silent (ADR-0333).
    sounds: Option<Sounds>,
    /// Whether what draws the inputs takes captured frames kept on the
    /// GPU.
    gpu_frames: bool,
    /// How often the inputs are read: once a frame of what draws them.
    read_every: Duration,
    /// Times slideshows and videos.
    clock: Arc<dyn MediaClock>,
    entries: HashMap<SourceId, Input>,
    /// The scene service's `opened()` of the collection to reconcile
    /// with, and of the one reconciled last.
    opened: u64,
    reconciled: u64,
    /// Grows whenever a frame, a state or the set of inputs changes.
    generation: u64,
    /// What tells these inputs from others, and the copy of the collection
    /// they show ([`places`]).
    view: u64,
    copy: u32,
}

impl Inputs {
    pub(crate) fn new(ports: InputPorts) -> Self {
        Self {
            filtered: Filtered::default(),
            read_every: frame_interval(ports.frame_rate),
            ports,
            text: None,
            chat: None,
            alerts: None,
            folders: None,
            videos: None,
            regions: None,
            devices: None,
            network: None,
            plugins: None,
            browsers: None,
            resume: HashMap::new(),
            playlist_resume: HashMap::new(),
            playlists: None,
            sounds: None,
            gpu_frames: false,
            clock: Arc::new(SystemMediaClock::new()),
            entries: HashMap::new(),
            opened: 0,
            reconciled: 0,
            generation: 0,
            view: places::new_view(),
            copy: 0,
        }
    }

    /// The same inputs, listing slideshow folders with `folders`
    /// (ADR-0165).
    #[must_use]
    pub(crate) fn with_folders(mut self, folders: Option<Arc<dyn ImageFolderReader>>) -> Self {
        self.folders = folders;
        self
    }

    /// The same inputs, saying on `playlists` what each media playlist
    /// plays (ADR-0274).
    #[must_use]
    pub(crate) fn with_playlists(mut self, playlists: Arc<PlaylistBoard>) -> Self {
        self.playlists = Some(PlaylistBoard::pen(playlists));
        self
    }

    /// The same inputs, writing with `pen` what the videos and playlists
    /// play, for the engine to play their sound (ADR-0333). The clock of
    /// the inputs must be the engine's.
    #[must_use]
    pub(crate) fn with_sounds(mut self, pen: SoundPen) -> Self {
        self.sounds = Some(Sounds::new(pen));
        self
    }

    /// Say what plays now, when it changed.
    fn tell_sounds(&mut self) {
        let Some(sounds) = &mut self.sounds else {
            return;
        };
        sounds.tell(self.entries.iter().filter_map(|(id, input)| {
            let playing: Playing<'_> = match &input.state {
                State::Video(player) => player.sounding(),
                State::Playlist(player) => player.sounding(),
                _ => return None,
            };
            Some((*id, playing))
        }));
    }

    /// The same inputs, playing video files read by `videos` (ADR-0193).
    #[must_use]
    pub(crate) fn with_video_files(mut self, videos: Option<Arc<dyn VideoFileReader>>) -> Self {
        self.videos = videos;
        self
    }

    /// The same inputs, capturing the region of a display source through
    /// `regions` (ADR-0107, ADR-0196). It must list the same sources as
    /// the capture port.
    #[must_use]
    pub(crate) fn with_regions(mut self, regions: Option<Arc<dyn RegionCapturePort>>) -> Self {
        self.regions = regions;
        self
    }

    /// The same inputs, showing cameras and capture cards through the
    /// sessions of `devices` (ADR-0271).
    #[must_use]
    pub(crate) fn with_video_devices(mut self, devices: Option<Arc<VideoDeviceFeeds>>) -> Self {
        self.devices = devices;
        self
    }

    /// The same inputs, showing network sources through `network`
    /// (ADR-0304).
    #[must_use]
    pub(crate) fn with_network_videos(
        mut self,
        network: Option<Arc<dyn NetworkVideoReader>>,
    ) -> Self {
        self.network = network;
        self
    }

    /// The same inputs, showing the plugins `plugins` runs (ADR-0306).
    #[must_use]
    pub(crate) fn with_plugins(mut self, plugins: Option<Arc<dyn PluginPictures>>) -> Self {
        self.plugins = plugins;
        self
    }

    /// The same inputs, showing browser sources through the pages of
    /// `browsers` (ADR-0313).
    #[must_use]
    pub(crate) fn with_browser_pages(mut self, browsers: Option<Arc<BrowserPages>>) -> Self {
        self.browsers = browsers;
        self
    }

    /// The same inputs, also taking captured frames kept on the GPU: for
    /// what composes on the device its captures deliver on (ADR-0061
    /// section 14). Without it only CPU frames are drawn (ADR-0030).
    #[must_use]
    pub(crate) fn with_gpu_frames(mut self) -> Self {
        self.gpu_frames = true;
        self
    }

    /// The same inputs, timing slideshows and videos by `clock` instead of
    /// a clock of their own started with them.
    #[must_use]
    pub(crate) fn with_clock(mut self, clock: Arc<dyn MediaClock>) -> Self {
        self.clock = clock;
        self
    }

    /// The same inputs, drawing text sources with `text` (ADR-0139).
    #[must_use]
    pub(crate) fn with_text(mut self, text: Option<Arc<dyn TextRasterizer>>) -> Self {
        self.text = text;
        self
    }

    /// The same inputs, drawing chat widgets from `chat` (ADR-0255).
    #[must_use]
    pub(crate) fn with_chat(mut self, chat: Option<ChatPorts>) -> Self {
        self.chat = chat;
        self
    }

    /// The same inputs, drawing alert widgets from `alerts` (ADR-0305).
    #[must_use]
    pub(crate) fn with_alerts(mut self, alerts: Option<AlertPorts>) -> Self {
        self.alerts = alerts;
        self
    }

    /// Grows whenever what the inputs would draw changes.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// Take what the helper threads and the captures delivered since the
    /// last call.
    pub(crate) fn poll(&mut self) {
        let now = self.clock.now();
        let mut changed = false;
        for (id, input) in &mut self.entries {
            if input.poll(now, self.gpu_frames) {
                changed = true;
                if let (State::Playlist(player), Some(board)) = (&input.state, &self.playlists) {
                    board.set(*id, player.now_playing());
                }
            }
        }
        let recovered = self.recover_captures(now);
        let filtered = self.filtered.poll(&self.entries);
        self.settle(recovered || changed || filtered);
    }

    /// The frames of this tick are drawn: those of captures go back as soon
    /// as newer ones come. Nothing reads them until the next [`poll`](Self::poll).
    pub(crate) fn lay_by(&mut self) {
        for input in self.entries.values_mut() {
            input.lay_by();
        }
    }

    /// Whether nothing the inputs draw changes with time alone: only a frame
    /// of a display or a window can, and `reader` is told of those from now
    /// on. What a capture says of itself is still to be polled now and then.
    pub(crate) fn only_wait_for_frames(&self, reader: &Sender<()>) -> bool {
        // A filtered picture comes when its plugin gives it.
        !self.filtered.any()
            && self.entries.values().all(|input| {
                if input.held.is_some() || input.recovers() {
                    return false;
                }
                match &input.state {
                    State::Ready | State::Problem(_) => true,
                    State::Live(live) => {
                        live.frames.tell(reader);
                        true
                    }
                    _ => false,
                }
            })
    }

    /// End a round: count what `changed`, and say what plays now.
    fn settle(&mut self, changed: bool) {
        self.generation += u64::from(changed);
        self.tell_sounds();
    }

    /// Open again the captures whose graphics device was lost and that
    /// are due at `now`; `true` when there was one.
    fn recover_captures(&mut self, now: Timestamp) -> bool {
        let mut any = false;
        for (id, input) in &mut self.entries {
            if input.recovery_due(now) {
                let opening = Opening {
                    source: *id,
                    opened: self.reconciled,
                    region: input.region,
                    text: None,
                    chat: None,
                    alerts: None,
                    folders: None,
                    videos: None,
                    regions: self.regions.as_ref(),
                    devices: None,
                    network: None,
                    plugins: None,
                    browsers: None,
                    resume: None,
                    playlist_resume: None,
                    read_every: self.read_every,
                    now,
                };
                input.recover(&self.ports, &opening);
                any = true;
            }
        }
        any
    }

    /// From now on the inputs are read `drawn` times a second, and captures
    /// run at `captured`. Those that run at another rate are opened again,
    /// their last picture shown until the new one comes; everything else
    /// goes on as it is.
    pub(crate) fn set_rates(&mut self, drawn: FrameRate, captured: FrameRate) {
        let read_every = frame_interval(drawn);
        let same_captures = captured == self.ports.frame_rate;
        if same_captures && read_every == self.read_every {
            return;
        }
        self.read_every = read_every;
        self.ports.frame_rate = captured;
        let now = self.clock.now();
        for (id, input) in &mut self.entries {
            if input.captures().is_none() {
                continue;
            }
            input.take_back();
            match &input.state {
                State::Live(live) if same_captures => live.frames.read_every(read_every),
                // It is opening at that rate already.
                State::Waiting(_) if same_captures => input.read_every = Some(read_every),
                State::Live(_) | State::Waiting(_) => {
                    let opening = Opening {
                        source: *id,
                        opened: self.reconciled,
                        region: input.region,
                        text: None,
                        chat: None,
                        alerts: None,
                        folders: None,
                        videos: None,
                        regions: self.regions.as_ref(),
                        devices: None,
                        network: None,
                        plugins: None,
                        browsers: None,
                        resume: None,
                        playlist_resume: None,
                        read_every,
                        now,
                    };
                    input.read_every = None;
                    input.open_at_new_rate(&self.ports, &opening);
                }
                _ => {}
            }
        }
    }

    /// Say which collection the next [`reconcile`](Self::reconcile) is
    /// given, by the scene service's `opened()`. Source identifiers are
    /// per collection (ADR-0129): a source of another one keeps no picture
    /// of the source that had its identifier, nor goes on from its place.
    pub(crate) fn follow_collection(&mut self, opened: u64) {
        self.opened = opened;
    }

    /// Keep exactly the inputs of `needed`, built from their settings in
    /// `collection`. A source edited since the last call stays on air: it
    /// follows the edit in place, or shows its last picture until the new
    /// one is ready ([`edits`]).
    pub(crate) fn reconcile(&mut self, collection: &SceneCollection, needed: &HashSet<SourceId>) {
        let before = self.entries.len();
        let now = self.clock.now();
        let mut changed = false;
        // The last pictures of the sources opened again below.
        let mut held: HashMap<SourceId, Held> = HashMap::new();
        let same_collection = self.reconciled == self.opened;
        self.reconciled = self.opened;
        if !same_collection {
            self.resume.clear();
            self.playlist_resume.clear();
        }
        let resume = &mut self.resume;
        let playlist_resume = &mut self.playlist_resume;
        let (playlists, videos) = (self.playlists.as_ref(), self.videos.as_ref());
        self.entries.retain(|id, input| {
            let source = collection.source(*id).filter(|_| needed.contains(id));
            if let Some(source) = source {
                if source.kind == input.kind && source.region == input.region {
                    // Another collection's source does not go on with what
                    // this one's played, even the same file.
                    if same_collection {
                        return true;
                    }
                    if !input.plays() {
                        changed |= input.drop_held();
                        return true;
                    }
                } else if same_collection {
                    if input.follow(source, now, videos) {
                        if let (State::Playlist(player), Some(board)) = (&input.state, playlists) {
                            let playing = player.now_playing();
                            if playing.is_some() || player.problem().is_some() {
                                board.set(*id, playing);
                            }
                        }
                        changed = true;
                        return true;
                    }
                    held.extend(input.hand_over(source, now).map(|held| (*id, held)));
                }
            }
            if let State::Playlist(player) = &input.state {
                match player.resume(now).filter(|_| same_collection) {
                    Some(place) => playlist_resume.insert(*id, place),
                    None => playlist_resume.remove(id),
                };
                if let Some(board) = playlists {
                    board.set(*id, None);
                }
            }
            if let State::Video(player) = &input.state {
                match player.resume(now).filter(|_| same_collection) {
                    Some(place) => resume.insert(*id, place),
                    None => resume.remove(id),
                };
            }
            input.close();
            false
        });
        self.forget_places(collection);
        changed |= self.entries.len() != before;
        // In the order they were added, not in the set's, which changes from
        // one time to the next: of two sources that want one device in two
        // formats, the first to ask has it (ADR-0296).
        let mut missing: Vec<&SourceId> = needed
            .iter()
            .filter(|id| !self.entries.contains_key(id))
            .collect();
        missing.sort_unstable();
        for id in missing {
            let Some(source) = collection.source(*id) else {
                continue;
            };
            let opening = Opening {
                source: *id,
                opened: self.opened,
                region: source.region,
                text: self.text.as_ref(),
                chat: self.chat.as_ref(),
                alerts: self.alerts.as_ref(),
                folders: self.folders.as_ref(),
                videos: self.videos.as_ref(),
                regions: self.regions.as_ref(),
                devices: self.devices.as_deref(),
                network: self.network.as_ref(),
                plugins: self.plugins.as_ref(),
                browsers: self.browsers.as_deref(),
                resume: self.resume.get(id),
                playlist_resume: self.playlist_resume.get(id),
                read_every: self.read_every,
                now: self.clock.now(),
            };
            let mut input = Input::open(&source.kind, &self.ports, &opening);
            if let Some(held) = held.remove(id) {
                input.keep_showing(held, now);
            }
            self.entries.insert(*id, input);
            changed = true;
        }
        self.place_plugins();
        self.settle(changed);
    }

    /// Forget where the videos and playlists `collection` no longer has
    /// were.
    fn forget_places(&mut self, collection: &SceneCollection) {
        self.resume.retain(|id, _| {
            collection
                .source(*id)
                .is_some_and(|source| matches!(source.kind, SourceKind::VideoFile(_)))
        });
        self.playlist_resume.retain(|id, _| {
            collection
                .source(*id)
                .is_some_and(|source| matches!(source.kind, SourceKind::MediaPlaylist(_)))
        });
    }

    /// Size of the pixels `source` delivers, for the sources that are not
    /// sized by their settings.
    pub(crate) fn size_of(&self, source: SourceId) -> Option<Size> {
        let input = self.entries.get(&source)?;
        if input.kind.intrinsic_size().is_some() {
            return None;
        }
        input.frame.as_ref().map(frame_size)
    }

    /// Hand `each` the capture time of every display or window frame
    /// that arrived since the previous call, and forget them: each
    /// captured frame is handed once, however many times it is drawn.
    /// Allocates nothing.
    pub(crate) fn take_captured(&mut self, mut each: impl FnMut(Timestamp)) {
        for input in self.entries.values_mut() {
            if let Some(at) = input.captured.take() {
                each(at);
            }
        }
    }

    /// The frames to draw, and where each source's frame is among them.
    pub(crate) fn frames(&self) -> (Vec<VideoFrame>, HashMap<SourceId, FrameInfo>) {
        let mut frames = Vec::with_capacity(self.entries.len());
        let mut infos = HashMap::with_capacity(self.entries.len());
        for (id, input) in &self.entries {
            if let Some(frame) = &input.frame {
                infos.insert(
                    *id,
                    FrameInfo {
                        index: frames.len(),
                        size: frame_size(frame),
                        uniform: input.uniform,
                    },
                );
                frames.push(frame.clone());
            }
        }
        (frames, infos)
    }

    /// The sources that are not drawn, and why.
    pub(crate) fn problems(&self) -> impl Iterator<Item = (SourceId, &str)> {
        self.entries
            .iter()
            .filter_map(|(id, input)| Some((*id, input.reason()?)))
    }

    /// The cameras and capture cards drawn in the format another source
    /// runs them in, and that format (ADR-0296).
    pub(crate) fn other_formats(&self) -> HashMap<SourceId, VideoModeChoice> {
        self.entries
            .iter()
            .filter_map(|(id, input)| match &input.state {
                State::Device(device) => Some((*id, device.other_format()?)),
                _ => None,
            })
            .collect()
    }

    /// Close every capture.
    pub(crate) fn close_all(&mut self) {
        for (id, input) in &mut self.entries {
            if let (State::Playlist(_), Some(board)) = (&input.state, &self.playlists) {
                board.set(*id, None);
            }
            input.close();
        }
        self.entries.clear();
        self.tell_sounds();
    }
}

impl Drop for Inputs {
    fn drop(&mut self) {
        self.close_all();
    }
}

/// What an input opens with, besides its settings and the ports.
struct Opening<'a> {
    source: SourceId,
    /// The collection it is of, by the scene service's `opened()`.
    opened: u64,
    /// The part of the display a display source keeps.
    region: Option<SourceRegion>,
    text: Option<&'a Arc<dyn TextRasterizer>>,
    chat: Option<&'a ChatPorts>,
    alerts: Option<&'a AlertPorts>,
    folders: Option<&'a Arc<dyn ImageFolderReader>>,
    videos: Option<&'a Arc<dyn VideoFileReader>>,
    regions: Option<&'a Arc<dyn RegionCapturePort>>,
    devices: Option<&'a VideoDeviceFeeds>,
    network: Option<&'a Arc<dyn NetworkVideoReader>>,
    plugins: Option<&'a Arc<dyn PluginPictures>>,
    browsers: Option<&'a BrowserPages>,
    /// Where a video that does not restart goes on from.
    resume: Option<&'a Resume>,
    /// Where a playlist that does not restart goes on from.
    playlist_resume: Option<&'a PlaylistResume>,
    /// How often what it shows is read.
    read_every: Duration,
    /// The clock's time: a slideshow or a video starts here.
    now: Timestamp,
}

impl Input {
    fn open(kind: &SourceKind, ports: &InputPorts, opening: &Opening<'_>) -> Self {
        let mut input = Self {
            kind: kind.clone(),
            region: opening.region,
            state: State::Ready,
            frame: None,
            held: None,
            uniform: false,
            captured: None,
            read_every: None,
            recovery: Recovery::default(),
        };
        input.state = match kind {
            SourceKind::Color { rgba, .. } => {
                input.frame = Some(solid_frame(*rgba));
                input.uniform = true;
                State::Ready
            }
            SourceKind::Image { file: None } => State::Problem("Choose an image file.".into()),
            SourceKind::Image { file: Some(path) } => {
                let images = Arc::clone(&ports.images);
                let path = PathBuf::from(path);
                helper("openrecord-preview-image", move || {
                    images.load_shown(&path).map(Opened::Image)
                })
            }
            SourceKind::Display { target: None, .. } => State::Problem("Choose a display.".into()),
            SourceKind::Window { target: None, .. } => State::Problem("Choose a window.".into()),
            SourceKind::Display {
                target: Some(target),
                cursor,
            } => match (opening.region, opening.regions) {
                (None, _) => open_capture(ports, opening, &DISPLAY, target, *cursor, None),
                (Some(region), Some(regions)) => {
                    let crop = Crop {
                        port: Arc::clone(regions),
                        region: CaptureRegion::new(region.x, region.y, region.width, region.height),
                    };
                    open_capture(ports, opening, &DISPLAY, target, *cursor, Some(crop))
                }
                (Some(_), None) => State::Problem(NO_REGIONS.into()),
            },
            SourceKind::Window {
                target: Some(target),
                cursor,
            } => open_capture(ports, opening, &WINDOW, target, *cursor, None),
            SourceKind::VideoDevice { device: None, .. } => State::Problem(CHOOSE_DEVICE.into()),
            SourceKind::VideoDevice {
                device: Some(target),
                mode,
            } => match opening.devices {
                Some(devices) => {
                    let device = DeviceInput::open(devices, target, *mode);
                    // A session already running has a picture at once.
                    input.frame = drawable(&device);
                    State::Device(Box::new(device))
                }
                None => State::Problem(NO_DEVICES.into()),
            },
            SourceKind::Plugin { .. } => open_plugin(kind, opening),
            SourceKind::Network(network) => open_network(network.address.as_deref(), opening),
            SourceKind::Text { .. } => match (opening.text, TextLayout::of(kind)) {
                (Some(text), Some(layout)) => {
                    let text = Arc::clone(text);
                    helper("openrecord-preview-text", move || {
                        text.rasterize(&layout).map(Opened::Image)
                    })
                }
                _ => State::Problem("Text is not drawn yet.".into()),
            },
            SourceKind::ChatWidget(widget) => match opening.chat {
                Some(chat) => State::Chat(Box::new(ChatFeed::open(widget, chat))),
                None => State::Problem("The chat widget is not drawn on the canvas yet.".into()),
            },
            SourceKind::AlertWidget(widget) => match opening.alerts {
                Some(alerts) => {
                    let key = (opening.opened, opening.source).into();
                    State::Alert(Box::new(AlertFeed::open(key, widget, alerts)))
                }
                None => State::Problem("The alert widget is not drawn on the canvas yet.".into()),
            },
            SourceKind::Browser(browser) => open_page(browser, opening, &mut input.frame),
            SourceKind::MediaPlaylist(playlist) => {
                State::Playlist(Box::new(PlaylistPlayer::start(playlist, opening)))
            }
            // Heard through the audio engine, never drawn: no frame and
            // nothing to report.
            SourceKind::AudioFile(_) => State::Ready,
            SourceKind::Slideshow(show) => {
                // Each slideshow shuffles its own way, and again each
                // time it starts.
                let started = opening.now.as_nanos().unwrap_or(0);
                let seed = opening.source.get() ^ started.unsigned_abs();
                State::Slideshow(Box::new(Player::open(
                    show,
                    seed,
                    opening.now,
                    Arc::clone(&ports.images),
                    opening.folders,
                )))
            }
            SourceKind::VideoFile(video) => {
                State::Video(Box::new(VideoPlayer::start(video, opening)))
            }
        };
        input
    }

    /// Take what arrived by `now`, captured frames on the GPU included
    /// with `gpu_frames`; `true` when something changed.
    fn take(&mut self, now: Timestamp, gpu_frames: bool) -> bool {
        match &mut self.state {
            State::Ready | State::Problem(_) => false,
            State::Chat(feed) => {
                let mut changed = false;
                if let Some(frame) = feed.poll(&mut changed) {
                    self.frame = Some(frame);
                    changed = true;
                }
                changed
            }
            State::Alert(feed) => feed.poll(&mut self.frame),
            State::Plugin(feed) => feed.poll(now, &mut self.frame),
            State::Network(feed) => {
                let changed = feed.poll(now);
                if changed {
                    self.frame = feed.frame().cloned();
                }
                changed
            }
            State::Slideshow(player) => {
                let changed = player.poll(now);
                if changed {
                    self.frame = player.frame().cloned();
                }
                changed
            }
            State::Video(player) => {
                let changed = player.poll(now);
                if changed {
                    self.frame = player.frame().cloned();
                }
                changed
            }
            State::Playlist(player) => {
                let changed = player.poll(now);
                if changed && (player.frame().is_some() || player.problem().is_some()) {
                    self.frame = player.frame().cloned();
                }
                changed
            }
            State::Device(device) => {
                let changed = device.poll();
                if changed {
                    self.frame = drawable(device);
                }
                changed
            }
            State::Browser(feed) => {
                let changed = feed.poll();
                if changed {
                    self.frame = feed.frame().cloned();
                }
                changed
            }
            State::Waiting(receiver) => match receiver.try_recv() {
                Err(TryRecvError::Empty) => false,
                Err(TryRecvError::Disconnected) => {
                    self.frame = None;
                    self.state = State::Problem("The source stopped before it was ready.".into());
                    true
                }
                Ok(Err(reason)) => {
                    self.read_every = None;
                    self.open_failed(reason, now);
                    true
                }
                Ok(Ok(Opened::Image(frame))) => {
                    self.frame = Some(frame);
                    self.state = State::Ready;
                    true
                }
                Ok(Ok(Opened::Capture(live))) => {
                    if let Some(every) = self.read_every.take() {
                        live.frames.read_every(every);
                    }
                    self.state = State::Live(live);
                    true
                }
            },
            State::Live(_) => self.take_live(now, gpu_frames),
        }
    }

    /// [`Self::take`] of a running capture.
    fn take_live(&mut self, now: Timestamp, gpu_frames: bool) -> bool {
        let State::Live(live) = &mut self.state else {
            return false;
        };
        let mut ended = false;
        let mut device_lost = false;
        let mut signal = None;
        for event in live.events.try_iter() {
            match event {
                CaptureEvent::SourceClosed => ended = true,
                CaptureEvent::DeviceLost => device_lost = true,
                CaptureEvent::SignalLost => signal = Some(false),
                CaptureEvent::SignalRestored => signal = Some(true),
                _ => {}
            }
        }
        if ended {
            let lost = self.captures().unwrap_or(&DISPLAY).lost;
            self.close();
            self.state = State::Problem(lost.into());
            return true;
        }
        if device_lost || (gpu_frames && live.session.is_device_lost()) {
            self.lose_device(now);
            return true;
        }
        live.signal = signal.unwrap_or(live.signal);
        if signal == Some(false) {
            // Nothing is left to show, and the last picture would
            // stay on air: a game that was closed.
            let mut shown = self.frame.take().is_some();
            while live.frames.take().is_some() {
                shown = true;
            }
            self.captured = None;
            return shown;
        }
        match live.frames.take() {
            Some(captured)
                if is_cpu_rgba(&captured.frame) || (gpu_frames && is_gpu_rgba(&captured.frame)) =>
            {
                live.signal = true;
                self.frame = Some(captured.frame);
                self.captured = Some(captured.capture_pts);
                self.recovered();
                true
            }
            Some(_) => {
                self.close();
                self.state =
                    State::Problem("The capture delivered frames the preview cannot draw.".into());
                true
            }
            None => false,
        }
    }

    /// Drop the frame and whatever is running; a capture stops as it is
    /// dropped.
    fn close(&mut self) {
        self.state = State::Ready;
        self.frame = None;
        self.held = None;
        self.captured = None;
    }
}

/// Follow what the plugin `target` names shows, or say why it cannot be.
fn open_plugin(kind: &SourceKind, opening: &Opening<'_>) -> State {
    let SourceKind::Plugin { plugin, settings } = kind else {
        return State::Problem(PluginSourceProblem::NotChosen.reason().into());
    };
    let feed = match (plugin, opening.plugins) {
        (Some(target), Some(plugins)) => PluginFeed::open(target, settings, plugins, opening.text)
            .ok_or(PluginSourceProblem::NotChosen),
        (None, _) => Err(PluginSourceProblem::NotChosen),
        (Some(_), None) => Err(PluginSourceProblem::NotInThisBuild),
    };
    match feed {
        Ok(feed) => State::Plugin(Box::new(feed)),
        Err(problem) => State::Problem(problem.reason().into()),
    }
}

/// Read the network video at `address`, or say why it cannot be.
fn open_network(address: Option<&str>, opening: &Opening<'_>) -> State {
    match (address, opening.network) {
        (None, _) => State::Problem(network::NO_ADDRESS.into()),
        (Some(_), None) => State::Problem(network::NOT_PLAYED.into()),
        (Some(address), Some(reader)) => {
            State::Network(Box::new(NetworkFeed::open(address, reader)))
        }
    }
}

/// The page of `browser` through the shared pages, its picture put in
/// `frame` when it is already open.
fn open_page(
    browser: &BrowserSource,
    opening: &Opening<'_>,
    frame: &mut Option<VideoFrame>,
) -> State {
    let Some(pages) = opening.browsers else {
        let reason = PageProblem::NotInThisBuild.reason();
        return State::Problem(reason.into());
    };
    let feed = pages.subscribe(browser);
    *frame = feed.frame().cloned();
    State::Browser(Box::new(feed))
}

/// Run `work` on a named thread; its result arrives on the returned state.
fn helper(name: &str, work: impl FnOnce() -> Result<Opened, String> + Send + 'static) -> State {
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let spawned = std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            // When the input was closed meanwhile, the result is dropped
            // here, which stops a capture.
            let _ = sender.send(work());
        });
    match spawned {
        Ok(_) => State::Waiting(receiver),
        Err(error) => {
            warn!(%error, "could not start a preview helper thread");
            State::Problem("The source could not be opened.".into())
        }
    }
}

/// A kind of capture source, and what the user is told about it.
struct CaptureKind {
    kind: VideoSourceKind,
    /// For logs: never the label, which can be a window title.
    noun: &'static str,
    not_listed: &'static str,
    missing: &'static str,
    failed: &'static str,
    /// The system refuses the permission this kind needs.
    refused: &'static str,
    lost: &'static str,
}

/// What to do about a refusal on macOS, which asks once and then leaves it
/// to System Settings (ADR-0385).
const SCREEN_RECORDING_REFUSED: &str = "Open Record may not record the screen yet. Allow it in \
     System Settings, Privacy & Security, then open it again.";

const DISPLAY: CaptureKind = CaptureKind {
    kind: VideoSourceKind::Display,
    noun: "display",
    not_listed: "The displays could not be listed.",
    missing: "This display is not connected.",
    failed: "The display could not be captured.",
    refused: if cfg!(target_os = "macos") {
        SCREEN_RECORDING_REFUSED
    } else {
        "The system does not allow displays to be captured."
    },
    lost: "The display is no longer available.",
};

const WINDOW: CaptureKind = CaptureKind {
    kind: VideoSourceKind::Window,
    noun: "window",
    not_listed: "The windows could not be listed.",
    missing: "This window is not open.",
    failed: "The window could not be captured.",
    refused: if cfg!(target_os = "macos") {
        SCREEN_RECORDING_REFUSED
    } else {
        "The system does not allow windows to be captured."
    },
    lost: "The window was closed.",
};

/// Why an open window is not captured: the system makes no capture of it,
/// though it does of others.
pub(crate) const WINDOW_REFUSED: &str = if cfg!(windows) {
    "This system does not allow this window to be captured."
} else {
    WINDOW.failed
};

/// Why a display source with a region is not drawn without a region
/// capture port: the whole display would show what the user left out.
const NO_REGIONS: &str = "This build cannot capture part of a display.";

/// Why a display's region could not be captured: it does not fit the
/// display, which may have become smaller.
const REGION_OUTSIDE: &str = "The chosen part does not fit the display.";

/// The part of a display to capture, and the port that crops to it.
struct Crop {
    port: Arc<dyn RegionCapturePort>,
    region: CaptureRegion,
}

/// Open the capture of `target` on a helper thread, if this build has
/// capture: only the region of `crop` when given. Its frames are read as
/// often as `opening` says.
fn open_capture(
    ports: &InputPorts,
    opening: &Opening<'_>,
    what: &'static CaptureKind,
    target: &CaptureTarget,
    cursor: bool,
    crop: Option<Crop>,
) -> State {
    let Some(capture) = &ports.capture else {
        return State::Problem(ports.capture_unavailable.clone());
    };
    let capture = Arc::clone(capture);
    let target = target.clone();
    let config = VideoCaptureConfig {
        frame_rate: ports.frame_rate,
        capture_cursor: cursor,
        frame_queue_capacity: 2,
        event_queue_capacity: 8,
    };
    let read_every = opening.read_every;
    helper("openrecord-preview-capture", move || {
        start_capture(capture.as_ref(), what, &target, config, crop.as_ref())
            .map(|opened| Opened::Capture(Box::new(Live::new(opened, read_every))))
    })
}

/// Find the display or window `target` names and start capturing it, or
/// only the region of `crop` of it.
fn start_capture(
    capture: &dyn VideoCapturePort,
    what: &CaptureKind,
    target: &CaptureTarget,
    config: VideoCaptureConfig,
    crop: Option<&Crop>,
) -> Result<VideoCaptureOpenResult, String> {
    let noun = what.noun;
    futures::executor::block_on(async {
        let sources = capture.enumerate().await.map_err(|error| {
            warn!(%error, noun, "listing capture sources for the preview failed");
            crate::ports::capture::desktop_problem(&error)
                .unwrap_or(what.not_listed)
                .to_owned()
        })?;
        // A window's key holds its handle, which a restart changes: the
        // same window is found again by its identity and title.
        let found = if what.kind == VideoSourceKind::Window {
            window_keys::find_window_source(&sources, &target.key, &target.label).cloned()
        } else {
            sources
                .into_iter()
                .find(|source| source.kind == what.kind && source.id.as_str() == target.key)
        };
        let descriptor = found.ok_or_else(|| what.missing.to_owned())?;
        let opened = match crop {
            None => open_with_consent(capture, &descriptor, config).await,
            Some(crop) => open_region_with_consent(capture, crop, &descriptor, config).await,
        };
        let mut opened = opened.map_err(|error| match error {
            CaptureError::PermissionDenied(_) => {
                warn!(noun, "the system refuses the permission to capture");
                what.refused.to_owned()
            }
            CaptureError::WindowRefused => {
                warn!(noun, "the system refuses to capture this window");
                WINDOW_REFUSED.to_owned()
            }
            CaptureError::UnsupportedConfig(_) if crop.is_some() => {
                warn!(%error, noun, "the region does not fit the source");
                REGION_OUTSIDE.to_owned()
            }
            error => {
                warn!(%error, noun, "the preview could not open a capture");
                what.failed.to_owned()
            }
        })?;
        opened.session.start().map_err(|error| {
            warn!(%error, noun, "the preview could not start a capture");
            what.failed.to_owned()
        })?;
        Ok(opened)
    })
}

/// Open the region of `crop` of `source` once, unless the system refuses
/// the permission it needs, as [`open_with_consent`] opens a whole
/// source: the permission is read from the capture port, which knows the
/// system's answer.
async fn open_region_with_consent(
    capture: &dyn VideoCapturePort,
    crop: &Crop,
    source: &VideoCaptureSourceDescriptor,
    config: VideoCaptureConfig,
) -> Result<VideoCaptureOpenResult, CaptureError> {
    if let Some(kind) = permission_for(source.kind) {
        if let Ok(PermissionState::Denied) = capture.permission_state(kind).await {
            return Err(CaptureError::PermissionDenied(kind));
        }
    }
    crop.port.open_region(source, config, crop.region).await
}

/// A uniform BGRA frame of `rgba` (`0xRRGGBBAA`, straight alpha).
fn solid_frame(rgba: u32) -> VideoFrame {
    let [red, green, blue, alpha] = rgba.to_be_bytes();
    let pixels = (COLOR_FRAME_SIDE * COLOR_FRAME_SIDE) as usize;
    let data: Vec<u8> = [blue, green, red, alpha].repeat(pixels);
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: COLOR_FRAME_SIDE,
        height: COLOR_FRAME_SIDE,
        stride: COLOR_FRAME_SIDE * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

/// The picture of `device`, when it is one the compositor takes.
fn drawable(device: &DeviceInput) -> Option<VideoFrame> {
    device.frame().filter(|frame| is_cpu_rgba(frame)).cloned()
}

fn is_cpu_rgba(frame: &VideoFrame) -> bool {
    matches!(
        frame,
        VideoFrame::Cpu {
            format: PixelFormat::Bgra8 | PixelFormat::Rgba8,
            ..
        }
    )
}

fn is_gpu_rgba(frame: &VideoFrame) -> bool {
    matches!(
        frame,
        VideoFrame::Gpu {
            format: PixelFormat::Bgra8 | PixelFormat::Rgba8,
            ..
        }
    )
}

fn frame_size(frame: &VideoFrame) -> Size {
    let (width, height) = frame.size();
    Size::new(width, height)
}

pub(crate) mod alert_widget;
pub(crate) mod chat_widget;
mod device;
mod drawer;
mod edits;
mod ending;
mod filtered;
mod network;
mod newest;
mod places;
mod playlist;
mod plugin;
mod recovery;
mod sized;
mod slideshow;
mod sounds;
mod video_file;

#[cfg(test)]
#[path = "inputs/alert_widget_tests.rs"]
mod alert_widget_tests;
#[cfg(test)]
#[path = "inputs/browser_tests.rs"]
mod browser_tests;
#[cfg(test)]
#[path = "inputs/chat_widget_tests.rs"]
mod chat_widget_tests;
#[cfg(test)]
#[path = "inputs/consent_tests.rs"]
mod consent_tests;
#[cfg(test)]
#[path = "inputs/device_tests.rs"]
mod device_tests;
#[cfg(test)]
#[path = "inputs/edits_tests.rs"]
mod edits_tests;
#[cfg(test)]
#[path = "inputs/newest_tests.rs"]
mod newest_tests;
#[cfg(test)]
#[path = "inputs/playlist_tests.rs"]
mod playlist_tests;
#[cfg(test)]
#[path = "inputs/plugin_tests.rs"]
mod plugin_tests;
#[cfg(test)]
#[path = "inputs/recovery_tests.rs"]
mod recovery_tests;
#[cfg(test)]
#[path = "inputs/region_tests.rs"]
mod region_tests;
#[cfg(test)]
#[path = "inputs/slideshow_tests.rs"]
mod slideshow_tests;
#[cfg(test)]
#[path = "inputs/text_tests.rs"]
mod text_tests;
#[cfg(test)]
#[path = "inputs/video_file_tests.rs"]
mod video_file_tests;
#[cfg(test)]
#[path = "inputs/window_tests.rs"]
mod window_tests;
