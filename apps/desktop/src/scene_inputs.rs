//! What every canvas of the app draws the sources of a scene with
//! (ADR-0332).
//!
//! The app builds several canvases over the same scenes: the Production
//! preview and the studio's Program view, the program Record and Go Live
//! encode, the canvases beside it and the virtual camera's. Each keeps
//! its own inputs, but all of them get what draws a kind of source from
//! [`SceneInputs`], through the one function [`SceneInputs::apply`]: a
//! kind drawn on one is drawn on all. A field added here that is not
//! handed on there does not compile, nor does a [`SceneView`] that does
//! not take it.
//!
//! Nothing here opens a file, a device, a font or a capture when built:
//! each acts once a running canvas shows a source that needs it.

use std::sync::Arc;

use openrecord_application::ports::audio_engine::AudioFileDecoder;
use openrecord_application::ports::capture::RegionCapturePort;
use openrecord_application::ports::network_video::NetworkVideoReader;
use openrecord_application::ports::plugin_pictures::PluginPictures;
use openrecord_application::ports::program::{ImageFolderReader, VideoFileReader};
use openrecord_application::ports::text::TextRasterizer;
use openrecord_application::services::browser_pages::BrowserPages;
use openrecord_application::services::card_effects::CardEffects;
use openrecord_application::services::filtered_sources::FilteredSources;
use openrecord_application::services::program_canvas::ProgramCanvas;
use openrecord_application::services::program_preview::ProgramPreviewService;
use openrecord_application::services::source_status::SourceReconnects;
use openrecord_application::services::video_devices::VideoDeviceFeeds;
use openrecord_capture::ImageFolderLister;
use openrecord_compositor::SystemFontText;

use crate::widgets::Widgets;

/// What draws the sources of a scene, besides a canvas's own capture
/// port, still images and compositor.
pub(crate) struct SceneInputs {
    /// Text sources (ADR-0139).
    pub(crate) text: Arc<dyn TextRasterizer>,
    /// Slideshows of a folder (ADR-0165).
    pub(crate) folders: Arc<dyn ImageFolderReader>,
    /// Video files (ADR-0193) and media playlists (ADR-0274); `None`
    /// where this build reads none.
    pub(crate) videos: Option<Arc<dyn VideoFileReader>>,
    /// The region of a display source (ADR-0196); `None` where this
    /// build has no display capture.
    pub(crate) regions: Option<Arc<dyn RegionCapturePort>>,
    /// Cameras and capture cards, through sessions every canvas shares
    /// (ADR-0271); `None` where this build has no camera capture.
    pub(crate) devices: Option<Arc<VideoDeviceFeeds>>,
    /// Web pages, each drawn once for every canvas by a process of its own
    /// (ADR-0313).
    pub(crate) pages: Arc<BrowserPages>,
    /// Where Reconnect on a lost source is asked (ADR-0197); `None`: a
    /// lost source stays lost until the scene stops showing it.
    pub(crate) reconnects: Option<Arc<SourceReconnects>>,
    /// The chat and the alerts the widgets draw (ADR-0331); `None`: they
    /// are said to be not drawn.
    pub(crate) widgets: Option<Widgets>,
    /// Network streams (ADR-0304); `None` where this build reads none.
    pub(crate) network: Option<Arc<dyn NetworkVideoReader>>,
    /// What the plugins show (ADR-0306), once the plugin host is open.
    pub(crate) plugins: Arc<dyn PluginPictures>,
    /// The sources filtered by plugins (ADR-0451).
    pub(crate) filtered: FilteredSources,
    /// The effects of plugins on the graphics card (ADR-0467).
    pub(crate) effects: CardEffects,
}

impl SceneInputs {
    /// The inputs of this system, with the parts a canvas brings itself:
    /// the region capture of its display backend, on its device, the
    /// sessions of the cameras, where Reconnect is asked, and what the
    /// widgets draw.
    pub(crate) fn of_system(
        regions: Option<Arc<dyn RegionCapturePort>>,
        devices: Option<Arc<VideoDeviceFeeds>>,
        reconnects: Option<Arc<SourceReconnects>>,
        widgets: Option<Widgets>,
    ) -> Self {
        Self {
            text: Arc::new(SystemFontText::new()),
            folders: Arc::new(ImageFolderLister::new()),
            videos: video_files(),
            regions,
            devices,
            pages: crate::browser_pages::pages(),
            reconnects,
            widgets,
            network: network_videos(),
            plugins: crate::plugin_pictures::shared(),
            filtered: crate::plugin_filters::shared(),
            effects: crate::card_effects::shared(),
        }
    }

    /// `view` drawing with all of them.
    pub(crate) fn apply<V: SceneView>(self, view: V) -> V {
        let Self {
            text,
            folders,
            videos,
            regions,
            devices,
            pages,
            reconnects,
            widgets,
            network,
            plugins,
            filtered,
            effects,
        } = self;
        let view = view
            .text(text)
            .folders(folders)
            .pages(pages)
            .plugins(plugins)
            .filtered(filtered)
            .effects(effects);
        let view = given(view, videos, V::videos);
        let view = given(view, network, V::network);
        let view = given(view, regions, V::regions);
        let view = given(view, devices, V::devices);
        let view = given(view, reconnects, V::reconnects);
        given(view, widgets, V::widgets)
    }
}

/// `view` with `part` when there is one.
fn given<V, P>(view: V, part: Option<P>, with: impl FnOnce(V, P) -> V) -> V {
    match part {
        Some(part) => with(view, part),
        None => view,
    }
}

/// Something of the app that draws a scene: it takes every part of
/// [`SceneInputs`].
pub(crate) trait SceneView: Sized {
    fn text(self, text: Arc<dyn TextRasterizer>) -> Self;
    fn folders(self, folders: Arc<dyn ImageFolderReader>) -> Self;
    fn videos(self, videos: Arc<dyn VideoFileReader>) -> Self;
    fn regions(self, regions: Arc<dyn RegionCapturePort>) -> Self;
    fn devices(self, devices: Arc<VideoDeviceFeeds>) -> Self;
    fn pages(self, pages: Arc<BrowserPages>) -> Self;
    fn reconnects(self, reconnects: Arc<SourceReconnects>) -> Self;
    fn widgets(self, widgets: Widgets) -> Self;
    fn network(self, network: Arc<dyn NetworkVideoReader>) -> Self;
    fn plugins(self, plugins: Arc<dyn PluginPictures>) -> Self;
    fn filtered(self, filtered: FilteredSources) -> Self;
    fn effects(self, effects: CardEffects) -> Self;
}

/// The preview and the program canvas name their builders alike, and
/// [`Widgets`] has a function for each.
macro_rules! scene_view {
    ($view:ty, $with_widgets:ident) => {
        impl SceneView for $view {
            fn text(self, text: Arc<dyn TextRasterizer>) -> Self {
                self.with_text(text)
            }

            fn folders(self, folders: Arc<dyn ImageFolderReader>) -> Self {
                self.with_image_folders(folders)
            }

            fn videos(self, videos: Arc<dyn VideoFileReader>) -> Self {
                self.with_video_files(videos)
            }

            fn regions(self, regions: Arc<dyn RegionCapturePort>) -> Self {
                self.with_region_capture(regions)
            }

            fn devices(self, devices: Arc<VideoDeviceFeeds>) -> Self {
                self.with_video_devices(&devices)
            }

            fn pages(self, pages: Arc<BrowserPages>) -> Self {
                self.with_browser_pages(pages)
            }

            fn reconnects(self, reconnects: Arc<SourceReconnects>) -> Self {
                self.with_reconnects(reconnects)
            }

            fn widgets(self, widgets: Widgets) -> Self {
                widgets.$with_widgets(self)
            }

            fn network(self, network: Arc<dyn NetworkVideoReader>) -> Self {
                self.with_network_videos(network)
            }

            fn plugins(self, plugins: Arc<dyn PluginPictures>) -> Self {
                self.with_plugins(plugins)
            }

            fn filtered(self, filtered: FilteredSources) -> Self {
                self.with_filtered_sources(filtered)
            }

            fn effects(self, effects: CardEffects) -> Self {
                self.with_card_effects(effects)
            }
        }
    };
}

scene_view!(ProgramPreviewService, on_preview);
scene_view!(ProgramCanvas, on_canvas);

/// The video file reader of this system.
#[allow(clippy::unnecessary_wraps)] // A canvas can be without one.
pub fn video_files() -> Option<Arc<dyn VideoFileReader>> {
    #[cfg(test)]
    if let Some(videos) = stand_ins::videos() {
        return Some(videos);
    }
    #[cfg(windows)]
    let videos = Arc::new(openrecord_capture::video_file::MediaFoundationVideoFiles::new());
    #[cfg(not(windows))]
    let videos = openrecord_capture::system_files::video_files();
    Some(videos)
}

/// The reader of network streams of this system. It connects to nothing
/// until a running canvas shows a network source.
#[allow(clippy::unnecessary_wraps)] // A canvas can be without one.
fn network_videos() -> Option<Arc<dyn NetworkVideoReader>> {
    #[cfg(windows)]
    let videos = Arc::new(openrecord_capture::network_video::MediaFoundationNetworkVideos::new());
    #[cfg(not(windows))]
    let videos = openrecord_capture::system_files::network_videos();
    Some(videos)
}

/// The decoder of sound files and of the sound of videos of this system.
pub fn sound_files() -> Arc<dyn AudioFileDecoder> {
    #[cfg(windows)]
    return Arc::new(openrecord_capture::audio_file::MediaFoundationAudioFiles::new());
    #[cfg(not(windows))]
    openrecord_capture::system_files::audio_files()
}

/// Fakes for what a test must not open or must hold back, given to the
/// canvases built on the test's own thread by the app's own functions.
#[cfg(test)]
pub(crate) mod stand_ins {
    use std::cell::RefCell;

    use super::{Arc, VideoDeviceFeeds, VideoFileReader};

    thread_local! {
        static DEVICES: RefCell<Option<Arc<VideoDeviceFeeds>>> = const { RefCell::new(None) };
        static VIDEOS: RefCell<Option<Arc<dyn VideoFileReader>>> = const { RefCell::new(None) };
    }

    pub(crate) fn devices() -> Option<Arc<VideoDeviceFeeds>> {
        DEVICES.with_borrow(Clone::clone)
    }

    pub(super) fn videos() -> Option<Arc<dyn VideoFileReader>> {
        VIDEOS.with_borrow(Clone::clone)
    }

    /// What `build` builds, showing cameras through `feeds`.
    pub(crate) fn with_devices<T>(feeds: Arc<VideoDeviceFeeds>, build: impl FnOnce() -> T) -> T {
        DEVICES.set(Some(feeds));
        let canvas = build();
        DEVICES.set(None);
        canvas
    }

    /// What `build` builds, reading video files through `reader`.
    pub(crate) fn with_videos<T>(reader: Arc<dyn VideoFileReader>, build: impl FnOnce() -> T) -> T {
        VIDEOS.set(Some(reader));
        let canvas = build();
        VIDEOS.set(None);
        canvas
    }
}
