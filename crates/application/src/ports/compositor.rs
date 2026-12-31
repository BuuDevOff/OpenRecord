//! Compositor port (ADR-0011, ADR-0017, ADR-0028).
//!
//! [`FrameConverter`] renders one captured frame onto a canvas in the
//! encoder's format, for single-source recordings. [`SceneComposer`]
//! renders a whole scene onto a canvas in the encoder's format, for the
//! program canvas (ADR-0061 section 14). [`Scene`] and [`Layer`]
//! describe what the layer compositor draws: sources back to front, each
//! with a rectangle, a crop, a rotation, an opacity and a [`BlendMode`].
//! They are plain values so the program preview use case can build them;
//! the compositor adapter draws them. [`LayerFilter`]s, the source filters
//! of a layer (ADR-0127), are given beside a scene, one chain per layer,
//! since [`Layer`] is `Copy`. [`PreviewTransitionRenderer`] draws a fade
//! or a wipe between two scenes for the program preview (ADR-0195), and
//! [`TransitionComposer`] the same in the encoder's format for the program
//! canvas, so Record and Go Live show it (ADR-0260).

use std::fmt;
use std::sync::Arc;

use openrecord_media_core::{ColorSpace, FrameStorage, PixelFormat, VideoFrame};
use thiserror::Error;

/// Size, pixel format and color space of a canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanvasFormat {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Pixel format the canvas is rendered in.
    pub pixel_format: PixelFormat,
    /// Color space the canvas is rendered in.
    pub color_space: ColorSpace,
}

/// Errors raised by compositors.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CompositorError {
    /// The canvas or source format is not supported by this backend.
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// A frame does not match what it claims to be.
    #[error("invalid frame: {0}")]
    InvalidFrame(String),
}

impl From<openrecord_media_core::hdr::HdrError> for CompositorError {
    fn from(error: openrecord_media_core::hdr::HdrError) -> Self {
        let openrecord_media_core::hdr::HdrError::Unsupported(why) = error;
        Self::Unsupported(why)
    }
}

/// Renders a single source frame onto a canvas: scaled to fit while
/// keeping its aspect ratio, centered on black, and converted to the
/// canvas pixel format and color space. The output keeps the input's
/// presentation timestamp.
pub trait FrameConverter: Send + fmt::Debug {
    /// The canvas this converter renders.
    fn canvas(&self) -> CanvasFormat;

    /// Render `frame` onto the canvas.
    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError>;

    /// Where the frames returned by [`convert`](Self::convert) live. The
    /// encoder fed by this converter must take frames from the same
    /// storage ([`VideoEncoder::input_storage`]); a recording refuses
    /// plans where they differ (ADR-0017). CPU by default.
    ///
    /// [`VideoEncoder::input_storage`]: crate::ports::encoding::VideoEncoder::input_storage
    fn output_storage(&self) -> FrameStorage {
        FrameStorage::Cpu
    }
}

/// Renders a [`Scene`] onto a canvas in the encoder's format: the layers
/// back to front over the scene's background, converted to the canvas
/// pixel format and color space (ADR-0061 section 14).
pub trait SceneComposer: Send + fmt::Debug {
    /// The canvas this composer renders.
    fn canvas(&self) -> CanvasFormat;

    /// Render `scene`, whose layers name `sources` by index, into a frame
    /// of the canvas stamped `pts`.
    ///
    /// # Errors
    ///
    /// A source or a layer this composer cannot draw.
    fn compose(
        &mut self,
        scene: &Scene,
        sources: &[VideoFrame],
        pts: openrecord_media_core::Timestamp,
    ) -> Result<VideoFrame, CompositorError>;

    /// Where the frames returned by [`compose`](Self::compose) live; the
    /// encoder fed by them must take frames from the same storage
    /// (ADR-0017). CPU by default.
    fn output_storage(&self) -> FrameStorage {
        FrameStorage::Cpu
    }
}

/// How a layer is mixed with what lies under it (ADR-0103). With `s` the
/// layer pixel (premultiplied, times the layer opacity), `cs = s.rgb /
/// s.a` its straight colour and `d` the canvas under it, in 0..255:
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BlendMode {
    /// Source over: `color · alpha + below · (1 − alpha)`, where `alpha` is
    /// the source's straight alpha times the layer opacity.
    #[default]
    Normal,
    /// Linear dodge: `s + d`. Sums above 255 are kept until the canvas is
    /// quantized.
    Additive,
    /// `s.a · (cs · d / 255) + (1 − s.a) · d`: white keeps the canvas,
    /// black makes it black.
    Multiply,
    /// `s + d · (1 − s / 255)`: black keeps the canvas, white makes it
    /// white.
    Screen,
}

impl From<openrecord_domain::scene::BlendMode> for BlendMode {
    fn from(mode: openrecord_domain::scene::BlendMode) -> Self {
        use openrecord_domain::scene::BlendMode as Scene;
        match mode {
            Scene::Normal => Self::Normal,
            Scene::Additive => Self::Additive,
            Scene::Multiply => Self::Multiply,
            Scene::Screen => Self::Screen,
        }
    }
}

/// A filter applied to a layer's source before the layer is drawn
/// (ADR-0127). The parameters are those of the scene model, whose ranges
/// the compositors accept.
#[derive(Debug, Clone, PartialEq)]
pub enum LayerFilter {
    /// Colour correction.
    ColorCorrection(openrecord_domain::scene::ColorCorrection),
    /// Chroma key.
    ChromaKey(openrecord_domain::scene::ChromaKey),
    /// Image mask: the image is source `mask` of the slice given to the
    /// compositor (BGRA8 or RGBA8, any size, stretched over the layer's
    /// source).
    ImageMask {
        /// Index of the mask image among the sources.
        mask: usize,
        /// Which part of the image is the mask.
        channel: openrecord_domain::scene::MaskChannel,
        /// Show where the mask hides, and hide where it shows.
        invert: bool,
    },
    /// The blurred background of a layer (ADR-0446): `crop` of the source,
    /// the whole of it when `None`, averaged into a picture 96 pixels long
    /// and blurred, for the layer to draw enlarged. The only filter that
    /// changes the size of its source, so it comes last, and the layer has
    /// no crop of its own.
    Backdrop {
        /// The part of the source to blur.
        crop: Option<Crop>,
    },
    /// An effect of a plugin on the graphics card (ADR-0455). A compositor
    /// without one draws the source without it.
    Effect(Box<EffectRun>),
}

/// The shaders of a plugin's effect, made ready before anything draws them.
pub struct EffectProgram {
    /// Its passes, in order.
    pub passes: Vec<openrecord_domain::plugin::effect::EffectPass>,
    /// Whether it changes with time.
    pub moves: bool,
    /// Each shader, in the form the compositor runs.
    pub code: Vec<Arc<[u8]>>,
}

impl fmt::Debug for EffectProgram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EffectProgram")
            .field("passes", &self.passes)
            .field("moves", &self.moves)
            .finish_non_exhaustive()
    }
}

/// An effect as one layer has it.
#[derive(Debug, Clone)]
pub struct EffectRun {
    /// What runs.
    pub program: Arc<EffectProgram>,
    /// What its shaders are given.
    pub params: [[f32; 4]; openrecord_domain::plugin::settings::MAX_SETTINGS],
    /// Seconds it has been moving for; 0 when it does not move.
    pub time: f32,
}

impl PartialEq for EffectRun {
    /// Whether both give the same picture of the same source.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.program, &other.program)
            && self.params == other.params
            && self.time.to_bits() == other.time.to_bits()
    }
}

/// Makes the shaders of effects ready. It takes some milliseconds for each:
/// never on a thread that draws.
pub trait EffectCompiler: fmt::Debug + Send + Sync {
    /// `shader`, WGSL of a plugin, checked and in the form the compositor
    /// runs.
    ///
    /// # Errors
    ///
    /// Why it cannot run, with the line, for the plugin's author.
    fn compile(&self, shader: &str) -> Result<Arc<[u8]>, String>;
}

impl LayerFilter {
    /// The compositor filter of a scene item's `filter`. An image mask
    /// needs the index of its image among the sources, `mask`; without
    /// one (no image chosen, or it could not be read) there is no filter
    /// and `None` is returned, so the layer is drawn unmasked. Nor is there
    /// for the filter of a plugin: the layer is given its picture already
    /// filtered (ADR-0451).
    #[must_use]
    pub fn from_scene(
        filter: &openrecord_domain::scene::SourceFilter,
        mask: Option<usize>,
    ) -> Option<Self> {
        use openrecord_domain::scene::SourceFilter;
        match filter {
            SourceFilter::ColorCorrection(correction) => Some(Self::ColorCorrection(*correction)),
            SourceFilter::ChromaKey(key) => Some(Self::ChromaKey(*key)),
            SourceFilter::ImageMask(image) => mask.map(|mask| Self::ImageMask {
                mask,
                channel: image.channel,
                invert: image.invert,
            }),
            SourceFilter::Plugin(_) => None,
        }
    }
}

/// A rectangle on the canvas, in pixels. It may be fractional and may
/// extend past the canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width, greater than zero.
    pub width: f32,
    /// Height, greater than zero.
    pub height: f32,
}

impl Rect {
    /// The rectangle at `(x, y)` of `width` × `height`.
    #[must_use]
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// A rectangle of a source, in whole pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Crop {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width, at least 1.
    pub width: u32,
    /// Height, at least 1.
    pub height: u32,
}

/// A straight line a layer is cut along, in canvas pixels: the points `p`
/// with `normal · p >= offset` are kept.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ClipEdge {
    /// Unit vector towards the side that is kept.
    pub normal: [f32; 2],
    /// Distance of the line from the canvas origin along `normal`.
    pub offset: f32,
}

/// The lines a layer is cut along, by the edges of the nested scenes it is
/// in (ADR-0284): a canvas pixel is drawn when its center is kept by every
/// one of them. None by default.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LayerClip {
    edges: [ClipEdge; Self::MAX_EDGES],
    count: usize,
}

impl LayerClip {
    /// Most lines one layer can be cut along: the four sides of two nested
    /// scenes, each turned its own way.
    pub const MAX_EDGES: usize = 8;

    /// Cut along `edge` too; `false`, and nothing changed, when there is
    /// no room for it.
    #[must_use]
    pub fn push(&mut self, edge: ClipEdge) -> bool {
        let Some(slot) = self.edges.get_mut(self.count) else {
            return false;
        };
        *slot = edge;
        self.count += 1;
        true
    }

    /// The lines, in the order they were added.
    #[must_use]
    pub fn edges(&self) -> &[ClipEdge] {
        &self.edges[..self.count]
    }
}

/// One source drawn on the canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layer {
    /// Index of the layer's source in the slice given to `compose`.
    pub source: usize,
    /// Part of the source to draw; `None` draws all of it.
    pub crop: Option<Crop>,
    /// Where the cropped source lands before rotation. The crop is scaled
    /// to the rectangle's size.
    pub rect: Rect,
    /// Clockwise rotation about the rectangle's center, in degrees.
    pub rotation_degrees: f32,
    /// The cropped source drawn mirrored left to right inside the
    /// rectangle, before the rotation. With a half turn it mirrors top to
    /// bottom, so every mirrored item is drawn.
    pub mirrored: bool,
    /// How far the rectangle leans, before the rotation: a point `y` below
    /// the rectangle's center moves right by `skew * y`. 0 for a
    /// rectangle; an item turned inside a group stretched one way needs
    /// it.
    pub skew: f32,
    /// Where the layer is cut, after the rotation.
    pub clip: LayerClip,
    /// From 0 (invisible) to 1 (opaque); multiplies the source's alpha.
    pub opacity: f32,
    /// How the layer is mixed with the layers below.
    pub blend: BlendMode,
    /// How the source is sampled at the layer's size (ADR-0293). Every
    /// compositor and preview draws the same filter.
    pub scale_filter: openrecord_domain::scene::ScaleFilter,
}

impl Layer {
    /// All of source `source`, opaque and unrotated, scaled to `rect`.
    #[must_use]
    pub fn new(source: usize, rect: Rect) -> Self {
        Self {
            source,
            crop: None,
            rect,
            rotation_degrees: 0.0,
            mirrored: false,
            skew: 0.0,
            clip: LayerClip::default(),
            opacity: 1.0,
            blend: BlendMode::Normal,
            scale_filter: openrecord_domain::scene::ScaleFilter::Automatic,
        }
    }
}

/// Layers drawn back to front over a solid background.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    /// R'G'B' of the canvas under every layer.
    pub background: [u8; 3],
    /// Layers, back to front.
    pub layers: Vec<Layer>,
}

/// Passes the sources of a scene's layers through their filter chains, for
/// a renderer that takes a scene only, such as the program preview's
/// (ADR-0127). The scene it returns is then drawn as any other.
pub trait SceneFilterer: Send + Sync {
    /// `scene` with every layer that has a chain in `filters` pointed at a
    /// filtered copy of its source, and `sources` with those copies after
    /// them; the original sources keep their indices, so image masks name
    /// them. `filters` is empty or holds one chain per layer, in order.
    ///
    /// # Errors
    ///
    /// A chain count that is neither zero nor the layer count, a layer or
    /// mask naming a source that is not given, or a source the filters
    /// cannot read.
    fn filter_scene(
        &self,
        scene: &Scene,
        filters: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError>;

    /// Nothing is filtered until further notice, as when the preview is
    /// hidden or no layer has a filter any more: let go of what is held on the graphics card. The next draw
    /// makes it again.
    fn rest(&self) {}
}

/// What one canvas frame of a stinger transition shows (ADR-0141).
#[derive(Debug, Clone)]
pub struct StingerMoment {
    /// The stinger frame drawn over the whole canvas, stretched to it;
    /// `None` once the last one has played.
    pub overlay: Option<VideoFrame>,
    /// Whether the scene under it is the incoming one: the cut point is
    /// reached (always so once the stinger has played).
    pub incoming: bool,
}

/// The frames of a stinger and when each shows (ADR-0141), for a drawer
/// that places the overlay itself, such as the program preview.
pub trait StingerOverlay: Send + Sync {
    /// What the canvas frame stamped `now` shows, for a stinger that
    /// started on the frame stamped `start`, from media time alone.
    ///
    /// # Errors
    ///
    /// A time base of zero.
    fn moment(
        &self,
        start: openrecord_media_core::Timestamp,
        now: openrecord_media_core::Timestamp,
    ) -> Result<StingerMoment, CompositorError>;
}

/// One preview frame of a fade or a wipe between two scenes (ADR-0079,
/// ADR-0195). The layers of both scenes name the same sources.
#[derive(Debug, Clone, Copy)]
pub struct PreviewTransition<'a> {
    /// The outgoing scene.
    pub from: &'a Scene,
    /// The incoming scene.
    pub to: &'a Scene,
    /// The transition, as the studio holds it.
    pub transition: openrecord_domain::studio::Transition,
    /// Media time of the transition's first frame.
    pub start: openrecord_media_core::Timestamp,
    /// Media time of this frame.
    pub now: openrecord_media_core::Timestamp,
    /// Width and height, in preview pixels, of the canvas as drawn from
    /// the preview's top-left corner: the area a wipe crosses. The preview
    /// may be larger when its aspect is not the canvas's.
    pub canvas: (u32, u32),
}

/// Draws a fade or a wipe between two scenes into BGRA rows, for the
/// program preview (ADR-0195). A port of its own, beside the frozen
/// [`PreviewRenderer`](crate::ports::program::PreviewRenderer): the
/// preview draws with it only while a transition mixes two scenes.
pub trait PreviewTransitionRenderer: Send + Sync {
    /// Draw `frame` onto a `width` × `height` canvas as the compositor
    /// draws the transition: the two scenes mixed by the incoming one's
    /// weight at each pixel, at the progress of `frame.now` from
    /// `frame.start`. Returns opaque BGRA8 rows, `width * 4` bytes each.
    ///
    /// # Errors
    ///
    /// A source or a layer the renderer cannot draw, a transition that is
    /// not a cut, a fade or a wipe, or a time base of zero.
    fn render_transition(
        &self,
        frame: &PreviewTransition<'_>,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError>;

    /// Nothing is drawn until further notice, as when the preview is
    /// hidden: let go of what is held on the graphics card. The next draw
    /// makes it again.
    fn rest(&self) {}
}

/// One canvas frame of a fade or a wipe between two scenes, for the
/// program canvas (ADR-0260). The layers of both scenes name the same
/// sources.
#[derive(Debug, Clone, Copy)]
pub struct ProgramTransition<'a> {
    /// The outgoing scene.
    pub from: &'a Scene,
    /// The incoming scene.
    pub to: &'a Scene,
    /// The transition, as the studio holds it.
    pub transition: openrecord_domain::studio::Transition,
    /// Media time of the transition's first frame.
    pub start: openrecord_media_core::Timestamp,
}

/// A [`SceneComposer`] that also draws a fade or a wipe between two scenes
/// in the encoder's format, for the program canvas while a studio
/// transition plays (ADR-0260). A port of its own beside
/// [`SceneComposer`], so a composer that cannot mix is still a composer;
/// the program canvas draws such a transition as a cut without one.
pub trait TransitionComposer: SceneComposer {
    /// Render `frame` into a frame of the canvas stamped `pts`, as the
    /// compositor draws the transition: the two scenes mixed by the
    /// incoming one's weight at each pixel, at the progress of `pts` from
    /// `frame.start`, measured in media time. At a weight of 0 or 1
    /// everywhere the frame is that of [`compose`](SceneComposer::compose)
    /// of one scene.
    ///
    /// # Errors
    ///
    /// A source or a layer this composer cannot draw, a transition that is
    /// not a cut, a fade or a wipe, or a time base of zero.
    fn compose_transition(
        &mut self,
        frame: &ProgramTransition<'_>,
        sources: &[VideoFrame],
        pts: openrecord_media_core::Timestamp,
    ) -> Result<VideoFrame, CompositorError>;
}
