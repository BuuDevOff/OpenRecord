//! Program preview ports (ADR-0028).
//!
//! The preview stage reads [`ProgramPreview`]: a status, start and stop,
//! and the newest frame, which it never waits for; a [`FrameSubscription`]
//! tells it when a frame is published. Behind it,
//! [`crate::services::program_preview::ProgramPreviewService`] draws the
//! active scene with a [`PreviewRenderer`] and the still images a
//! [`StillImageLoader`] decodes. [`CaptureTargets`] lists what a capture
//! source can point at, for the source's menu. The preview also tells
//! what each frame was drawn from, so the stage can place items on the
//! canvas where the frame shows them (ADR-0029). Video file sources
//! are read through a [`VideoFileReader`] (ADR-0193).

use std::any::Any;
use std::collections::HashMap;
use std::fmt;
use std::ops::Deref;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures::channel::mpsc;
use futures::StreamExt;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SourceId};
use openrecord_domain::scene::SceneCollection;
use openrecord_domain::source::{CaptureTarget, VideoModeChoice};
use openrecord_media_core::{FrameRate, VideoFrame};

use crate::ports::compositor::{CompositorError, Scene};

pub mod video_file;

pub use video_file::{VideoFileInfo, VideoFilePicture, VideoFileReader, VideoFileStream};

/// One frame of the program as the preview shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct PreviewFrame {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Opaque BGRA8 rows, `width * 4` bytes each, top to bottom. The
    /// buffer the picture was read back into, never copied to share it.
    pub bgra: PreviewRows,
    /// Grows by one with every frame the preview publishes.
    pub sequence: u64,
}

/// What holds the rows of a frame: the buffer they were read back into,
/// or whatever the one who shows them made of that buffer, so that showing
/// a frame copies nothing.
pub trait KeptRows: Any + Send + Sync {
    /// The BGRA rows.
    fn rows(&self) -> &[u8];
    /// Itself, for the one who made it to find it again.
    fn as_any(&self) -> &(dyn Any + Send + Sync);
    /// The surface of the platform that shows the frame already, when it
    /// was presented there and never read back (ADR-0474): whoever can put
    /// that surface in its window needs no rows. [`rows`](Self::rows) then
    /// reads them from the graphics card, when first asked. None by default.
    fn surface(&self) -> Option<ShownSurface> {
        None
    }
}

/// Where a preview presents its frames without reading them back: a
/// surface of the platform, which a window that can shows as it is.
#[derive(Clone)]
pub struct ShownSurface {
    /// One number for each surface made, never given twice.
    pub id: u64,
    /// Gives the surface as the toolkit of the window takes it (on
    /// Windows, the COM object GPUI makes a native view from), on the
    /// thread that asks. The surface lives while this value does.
    pub content: Arc<dyn Fn() -> Box<dyn Any> + Send + Sync>,
}

impl fmt::Debug for ShownSurface {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ShownSurface({})", self.id)
    }
}

/// What a renderer drew.
#[derive(Debug, Clone)]
pub enum Rendered {
    /// Read back: opaque BGRA8 rows, `width * 4` bytes each.
    Rows(Vec<u8>),
    /// Kept by the renderer, as on a [`ShownSurface`].
    Kept(PreviewRows),
}

impl Rendered {
    /// The rows, read back now if they were not.
    #[must_use]
    pub fn into_rows(self) -> Vec<u8> {
        match self {
            Self::Rows(rows) => rows,
            Self::Kept(rows) => rows.to_vec(),
        }
    }
}

/// What a renderer can be asked for: rows read back, or what it drew
/// wherever it keeps it. Lets a renderer that wraps another draw either
/// with one body.
pub trait RenderOutput: Clone + Send + Sized + 'static {
    /// Ask `renderer` for a frame of this kind.
    ///
    /// # Errors
    ///
    /// Those of the renderer.
    fn draw(
        renderer: &dyn PreviewRenderer,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Self, CompositorError>;
}

impl RenderOutput for Vec<u8> {
    fn draw(
        renderer: &dyn PreviewRenderer,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Self, CompositorError> {
        renderer.render(scene, sources, width, height)
    }
}

impl RenderOutput for Rendered {
    fn draw(
        renderer: &dyn PreviewRenderer,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Self, CompositorError> {
        renderer.render_kept(scene, sources, width, height)
    }
}

impl KeptRows for Vec<u8> {
    fn rows(&self) -> &[u8] {
        self
    }

    fn as_any(&self) -> &(dyn Any + Send + Sync) {
        self
    }
}

/// The rows of a frame, shared and never copied. Read as a byte slice.
#[derive(Clone)]
pub struct PreviewRows(Arc<dyn KeptRows>);

impl PreviewRows {
    /// Rows held by `kept`.
    #[must_use]
    pub fn kept(kept: Arc<dyn KeptRows>) -> Self {
        Self(kept)
    }

    /// The surface that shows them already, when they were never read
    /// back ([`KeptRows::surface`]).
    #[must_use]
    pub fn surface(&self) -> Option<ShownSurface> {
        self.0.surface()
    }

    /// What holds them, as `T`, when that is what does.
    #[must_use]
    pub fn held_as<T: Any>(&self) -> Option<&T> {
        self.0.as_any().downcast_ref()
    }
}

impl Deref for PreviewRows {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.0.rows()
    }
}

impl KeptRows for Arc<Vec<u8>> {
    fn rows(&self) -> &[u8] {
        self
    }

    fn as_any(&self) -> &(dyn Any + Send + Sync) {
        self
    }
}

impl From<Arc<Vec<u8>>> for PreviewRows {
    fn from(rows: Arc<Vec<u8>>) -> Self {
        Self(Arc::new(rows))
    }
}

impl From<Vec<u8>> for PreviewRows {
    fn from(rows: Vec<u8>) -> Self {
        Self(Arc::new(rows))
    }
}

impl PartialEq for PreviewRows {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for PreviewRows {}

impl fmt::Debug for PreviewRows {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PreviewRows({} bytes)", self.len())
    }
}

/// Makes what holds the rows of a `width` × `height` frame from the buffer
/// they were read back into.
pub type RowsKeeper = Arc<dyn Fn(Vec<u8>, u32, u32) -> PreviewRows + Send + Sync>;

impl fmt::Debug for PreviewFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreviewFrame")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("sequence", &self.sequence)
            .finish_non_exhaustive()
    }
}

/// A frame of the preview and what it was drawn from, read together.
#[derive(Debug, Clone)]
pub struct DrawnFrame {
    /// The frame.
    pub frame: Arc<PreviewFrame>,
    /// The scenes the frame was drawn from.
    pub collection: Arc<SceneCollection>,
    /// The scene drawn; `None` when there was none.
    pub scene: Option<SceneId>,
    /// The size, in pixels, every source drawn was laid out with.
    pub sizes: Arc<HashMap<SourceId, Size>>,
    /// Revision of the scenes when the drawing began: `collection` is at
    /// this revision or a later one.
    pub revision: u64,
}

/// Wakes when the preview publishes a frame that tells something (see
/// [`ProgramPreview::subscribe`]). Frames published while nobody waits
/// wake once.
#[derive(Debug)]
pub struct FrameSubscription {
    receiver: mpsc::Receiver<()>,
    /// Holds the channel of a subscription that never wakes open.
    _open: Option<mpsc::Sender<()>>,
}

impl FrameSubscription {
    /// A subscription, and the sender a preview wakes it with.
    pub(crate) fn channel() -> (mpsc::Sender<()>, Self) {
        // No buffer: the one sender has one slot, so frames published
        // while a wake is pending merge into it.
        let (sender, receiver) = mpsc::channel(0);
        (
            sender,
            Self {
                receiver,
                _open: None,
            },
        )
    }

    /// A subscription, and what wakes it: for previews outside this crate,
    /// those of tests among them.
    pub fn with_waker() -> (Box<dyn Fn() + Send + Sync>, Self) {
        let (sender, subscription) = Self::channel();
        let sender = Mutex::new(sender);
        let wake = move || {
            let mut sender = sender.lock().unwrap_or_else(PoisonError::into_inner);
            // Full: a wake is pending already.
            let _ = sender.try_send(());
        };
        (Box::new(wake), subscription)
    }

    /// A subscription that never wakes.
    #[must_use]
    pub fn never() -> Self {
        let (sender, receiver) = mpsc::channel(0);
        Self {
            receiver,
            _open: Some(sender),
        }
    }

    /// Wait for the next frame: `true` when one was published, `false`
    /// once the preview is gone.
    pub async fn next(&mut self) -> bool {
        self.receiver.next().await.is_some()
    }
}

/// A source of the active scene that the preview does not draw, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotDrawn {
    /// The source.
    pub source: SourceId,
    /// Why, in one sentence for the user.
    pub reason: String,
}

/// What the preview is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewStatus {
    /// Nothing can be previewed in this build or on this computer.
    Unavailable {
        /// Why, in one sentence for the user.
        reason: String,
    },
    /// Not running.
    Stopped,
    /// Running.
    Running {
        /// Sources of the active scene that are not drawn.
        not_drawn: Vec<NotDrawn>,
        /// Why the last frame could not be drawn, until one is.
        problem: Option<String>,
    },
}

/// The preview stage's port.
pub trait ProgramPreview: Send + Sync {
    /// What the preview is doing. Cheap: read under a short lock.
    fn status(&self) -> PreviewStatus;

    /// Run, drawing frames of `width` × `height` pixels, the size of the
    /// canvas well on screen. Calling it again while running changes the
    /// size. Returns at once: the work happens on the preview's thread.
    fn start(&self, width: u32, height: u32);

    /// The window the preview is shown in is on a display that shows
    /// `refresh` pictures a second, or on one whose rate is not known: no
    /// more than that are drawn from now on (ADR-0372). Cheap, so it can be
    /// said at every look. Ignored by default.
    fn shown_at(&self, refresh: Option<FrameRate>) {
        let _ = refresh;
    }

    /// The window the preview is shown in presents no more than `limit`
    /// pictures a second for now, or as many as its display (ADR-0431): no
    /// more than that are drawn, while the captures keep their rate, so
    /// that the change opens none again. Cheap, as
    /// [`ProgramPreview::shown_at`]. Ignored by default.
    fn presented_at(&self, limit: Option<FrameRate>) {
        let _ = limit;
    }

    /// Stop drawing and close every capture the preview opened. Returns
    /// once they are closed.
    fn stop(&self);

    /// The newest frame, if one was drawn since the last start.
    fn latest(&self) -> Option<Arc<PreviewFrame>>;

    /// What the preview shows now, drawn once at the size of the canvas
    /// rather than of the view, to be kept as an image. `None` when it
    /// draws nothing. May block for about a frame, and falls back to the
    /// newest frame: call it from a background executor. The newest frame
    /// by default.
    fn picture(&self) -> Option<Arc<PreviewFrame>> {
        self.latest()
    }

    /// The size, in pixels, of every source the newest frame was laid out
    /// with. Empty until a frame is drawn, and by default.
    fn source_sizes(&self) -> Arc<HashMap<SourceId, Size>> {
        Arc::default()
    }

    /// The newest frame and what it was drawn from, if one was drawn
    /// since the last start. `None` by default: a preview that draws
    /// frames tells it.
    fn drawn(&self) -> Option<DrawnFrame> {
        None
    }

    /// The cameras and capture cards drawn in another format than the one
    /// their source asks for, because Open Record already has the device
    /// open in it for another source, and that format (ADR-0296). None by
    /// default.
    fn other_formats(&self) -> HashMap<SourceId, VideoModeChoice> {
        HashMap::new()
    }

    /// Whether a window shows the frames from the surface they are
    /// presented on ([`KeptRows::surface`]): while one does, a preview
    /// that can presents them there and reads none back. Said by the view
    /// that shows the preview; ignored by default.
    fn shown_from_surface(&self, shown: bool) {
        let _ = shown;
    }

    /// Wakes whenever a frame is published, so that it can be shown at
    /// once, but for a frame on the surface of the one before
    /// ([`PreviewRows::surface`]) that was drawn from the same scenes at the
    /// same sizes: it is on screen already (ADR-0486). By default it never
    /// wakes.
    fn subscribe(&self) -> FrameSubscription {
        FrameSubscription::never()
    }
}

/// What capture sources can point at.
pub trait CaptureTargets: Send + Sync {
    /// The connected displays, in the capture adapter's order. May block
    /// briefly: call it from a background executor.
    ///
    /// # Errors
    ///
    /// Why the displays could not be listed, in one sentence for the user.
    fn displays(&self) -> Result<Vec<CaptureTarget>, String>;

    /// The top-level windows a window source can capture, front to back,
    /// without Open Record's own. A label is the window's title: user
    /// content, shown to the user and never logged (ADR-0026). May block
    /// briefly: call it from a background executor.
    ///
    /// # Errors
    ///
    /// Why the windows could not be listed, in one sentence for the user.
    fn windows(&self) -> Result<Vec<CaptureTarget>, String>;
}

/// Decodes still images for image sources.
pub trait StillImageLoader: Send + Sync {
    /// The image at `path` as a CPU frame in BGRA8 or RGBA8 with straight
    /// alpha. Implementations refuse oversized files and images before
    /// decoding them.
    ///
    /// # Errors
    ///
    /// Why the image cannot be shown, in one sentence for the user that
    /// does not repeat the path.
    fn load(&self, path: &Path) -> Result<VideoFrame, String>;

    /// [`load`](Self::load) for a view that shows the image for as long as
    /// its scene does: a picture another view shows already may be given
    /// again instead of decoded (ADR-0432). The default is `load`.
    ///
    /// # Errors
    ///
    /// As [`load`](Self::load).
    fn load_shown(&self, path: &Path) -> Result<VideoFrame, String> {
        self.load(path)
    }
}

/// Lists the image files of a folder, for slideshow sources (ADR-0165).
pub trait ImageFolderReader: Send + Sync {
    /// The image files of `folder` that [`StillImageLoader`] may accept
    /// (by extension), in the natural order of their names, at most
    /// `most` of them. Subfolders are not read.
    ///
    /// # Errors
    ///
    /// Why the folder cannot be shown, in one sentence for the user that
    /// repeats neither the path nor a file name: it is missing, it is a
    /// file, it cannot be read, it holds no image or more than `most`.
    fn list(&self, folder: &Path, most: usize) -> Result<Vec<std::path::PathBuf>, String>;
}

/// Draws a scene of layers into BGRA rows.
pub trait PreviewRenderer: Send + Sync {
    /// Frames are asked for every `interval` from now on: what a renderer
    /// that draws less often under load measures its load against. Said as
    /// a preview starts and when its rate changes (ADR-0372).
    fn paced_at(&self, interval: Duration) {
        let _ = interval;
    }

    /// Whether to draw a frame now, asked before the work it needs is done
    /// (filters, a copy). A renderer that draws less often than it is
    /// asked, under load, may refuse: the caller then keeps the frame it
    /// shows and asks again at its next tick. A frame that `changed` its
    /// scene or its size since the last one drawn is never refused. Yes is
    /// said to the [`render`](Self::render) that follows, which draws.
    fn admits(&self, changed: bool) -> bool {
        let _ = changed;
        true
    }

    /// Draw `scene`, whose layers name `sources` (CPU BGRA8 or RGBA8
    /// frames) by index, onto a `width` × `height` canvas. Returns opaque
    /// BGRA8 rows, `width * 4` bytes each.
    ///
    /// # Errors
    ///
    /// A source or a layer the renderer cannot draw.
    fn render(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError>;

    /// Draw as [`render`](Self::render) does, and keep the frame where it
    /// was drawn when the renderer can show it from there
    /// ([`KeptRows::surface`]): nothing is read back then. Rows read back
    /// by default.
    ///
    /// # Errors
    ///
    /// Those of [`render`](Self::render).
    fn render_kept(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Rendered, CompositorError> {
        self.render(scene, sources, width, height)
            .map(Rendered::Rows)
    }

    /// Nothing is drawn until further notice, as when the preview is
    /// hidden: let go of what is held on the graphics card. The next draw
    /// makes it again.
    fn rest(&self) {}
}
