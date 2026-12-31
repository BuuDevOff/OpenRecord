//! The flat render list of a scene (ADR-0026).
//!
//! [`render_list`] turns the tree of a scene (items, groups, nested
//! scenes) into the ordered layers a compositor draws, back to front.
//! It is pure: source sizes come from a resolver the caller passes in.
//!
//! - Each layer carries the path of items that led to it, so a scene
//!   nested twice gives two distinct layers per source.
//! - Its `transform` maps the cropped content rectangle to canvas pixels,
//!   composed through every group and nested-scene ancestor.
//! - Each nested-scene ancestor adds a [`Clip`]: its canvas rectangle,
//!   minus its crop, in its own coordinates, with the map to the canvas.
//!   A rotated nested scene is therefore clipped exactly without an
//!   intermediate render target. Clips are listed outermost first.
//! - Hidden items and everything below them are dropped, as are layers
//!   whose cropped content is empty or whose transform is degenerate
//!   (a zero scale). The sources of such layers are listed in
//!   `undrawn_sources` once each: what they show can change size, so
//!   whoever opens sources keeps them open.
//! - Sources the resolver cannot size, and that have no size of their
//!   own, are listed in `unsized_sources` once each and not drawn.
//! - At most [`MAX_RENDER_LAYERS`] layers are produced and
//!   [`MAX_RENDER_VISITS`] items visited; past either, or past the
//!   nesting depth limit, the list is marked `truncated`.
//!
//! A canvas taller than wide draws the Mobile canvas's own items of each
//! scene that has them, nested scenes included, and the PC canvas's items
//! of the others ([`Scene::items_on`], ADR-0419).
//!
//! A chat widget with a layout of its own on a canvas taller than wide
//! ([`ChatWidget::place_on`](crate::source::ChatWidget::place_on)) is
//! drawn there instead of where its item's transform puts it, in the
//! coordinates of its group or nested scene. In a list of the Mobile
//! canvas's own, that layout gives only its size: the item says where.
//!
//! [`render_list_with_effects`] also gives, for each layer, the blend
//! mode, filter chain and opacity of the item that placed it (ADR-0127,
//! ADR-0458): only items showing a source carry them, so a layer's effects
//! are its own item's.
//!
//! An item with a blurred background gives two layers: the background, then
//! the item. The background is left out where the item covers the whole
//! canvas, or all of the nested scene it is in, as nothing of it would show (ADR-0446).

use crate::canvas::Size;
use crate::ids::{SceneId, SceneItemId, SourceId};
use crate::source::{SourceKind, WidgetRect};
use crate::studio::StudioCanvas;

use super::check::SceneError;
use super::collection::SceneCollection;
use super::effects::{BlendMode, LayerEffects};
use super::item::{ItemContent, Scene, SceneItem};
use super::limits::{MAX_NESTING_DEPTH, MAX_RENDER_LAYERS, MAX_RENDER_VISITS};
use super::scale_filter::ScaleFilter;
use super::transform::{Affine2, Crop, PointF, RectF};

/// A clip rectangle in some coordinate space, and the map from that space
/// to canvas pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clip {
    /// Map from the rectangle's space to canvas pixels.
    pub to_canvas: Affine2,
    /// The visible rectangle, in its own space.
    pub rect: RectF,
}

/// One source to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderLayer {
    /// Items from the rendered scene down to this one: the key of this
    /// instance of the source.
    pub path: Vec<SceneItemId>,
    /// The source.
    pub source: SourceId,
    /// Size of the source, before the crop.
    pub source_size: Size,
    /// Pixels cropped from each edge of the source.
    pub crop: Crop,
    /// Size of the source after the crop.
    pub content_size: Size,
    /// Map from the cropped content rectangle, `[0, width] × [0, height]`
    /// of `content_size`, to canvas pixels.
    pub transform: Affine2,
    /// Clips to apply, outermost first; empty when no nested scene is
    /// involved.
    pub clips: Vec<Clip>,
    /// How the source is sampled, as the item that placed it asks
    /// (ADR-0293).
    pub scale_filter: ScaleFilter,
    /// Whether this is the blurred background of the item, which covers the
    /// canvas under the layer that follows it: the rest of the layer is
    /// that of the item itself (ADR-0446).
    pub background: bool,
}

/// What to draw for one scene, back to front.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderList {
    /// Size of the canvas the list was made for.
    pub canvas: Size,
    /// Layers, back to front.
    pub layers: Vec<RenderLayer>,
    /// Sources that could not be sized, once each, in draw order.
    pub unsized_sources: Vec<SourceId>,
    /// Sources with a size of which an item draws nothing now, once each,
    /// in draw order: its crop leaves no pixel, or its transform flattens
    /// it. Another item may still draw one of them.
    pub undrawn_sources: Vec<SourceId>,
    /// Whether layers were dropped because a cap was reached.
    pub truncated: bool,
}

impl RenderList {
    /// Every source a visible item shows, drawn or not, each as many times
    /// as the list names it: the sources to keep open to draw the scene.
    /// It does not depend on the sizes the list was made with, so opening
    /// a source, which gives its size, never makes it leave.
    pub fn sources(&self) -> impl Iterator<Item = SourceId> + '_ {
        self.layers
            .iter()
            .map(|layer| layer.source)
            .chain(self.unsized_sources.iter().copied())
            .chain(self.undrawn_sources.iter().copied())
    }
}

/// The render list of the scene `scene` on a canvas of `canvas` pixels.
///
/// `size_of` returns the current size of a source's pixels, or `None`
/// when it is unknown; a source with a size of its own (a colour) is then
/// sized from its settings. Nested scenes are canvas-sized.
pub fn render_list(
    collection: &SceneCollection,
    scene: SceneId,
    canvas: Size,
    size_of: &dyn Fn(SourceId) -> Option<Size>,
) -> Result<RenderList, SceneError> {
    render_list_with_effects(collection, scene, canvas, size_of).map(|(list, _)| list)
}

/// [`render_list`], with the blend mode and filters of every layer: the
/// second value holds one [`LayerEffects`] per layer of the list, in the
/// same order (ADR-0127).
pub fn render_list_with_effects(
    collection: &SceneCollection,
    scene: SceneId,
    canvas: Size,
    size_of: &dyn Fn(SourceId) -> Option<Size>,
) -> Result<(RenderList, Vec<LayerEffects>), SceneError> {
    render_list_played(collection, scene, canvas, size_of, &|_| None)
}

/// [`render_list_with_effects`] while the timelines of its items play:
/// `playhead` says how many milliseconds ago that of an item started, or
/// `None` when it does not play (ADR-0463).
pub fn render_list_played(
    collection: &SceneCollection,
    scene: SceneId,
    canvas: Size,
    size_of: &dyn Fn(SourceId) -> Option<Size>,
    playhead: &dyn Fn(&SceneItem) -> Option<f64>,
) -> Result<(RenderList, Vec<LayerEffects>), SceneError> {
    let root = collection
        .scene(scene)
        .ok_or(SceneError::UnknownScene(scene))?;
    let mut walker = Walker {
        collection,
        canvas,
        size_of,
        playhead,
        visits: 0,
        list: RenderList {
            canvas,
            layers: Vec::new(),
            unsized_sources: Vec::new(),
            undrawn_sources: Vec::new(),
            truncated: false,
        },
        effects: Vec::new(),
    };
    let mut path = Vec::new();
    let mut clips = Vec::new();
    walker.scene(root, Affine2::IDENTITY, &mut path, &mut clips, 0);
    Ok((walker.list, walker.effects))
}

/// Where the walk is in the tree of nested scenes.
#[derive(Clone, Copy)]
struct Level {
    /// Nested scenes above this one.
    depth: usize,
    /// Whether the items are of the Mobile canvas's own list.
    own: bool,
}

struct Walker<'a> {
    collection: &'a SceneCollection,
    canvas: Size,
    size_of: &'a dyn Fn(SourceId) -> Option<Size>,
    playhead: &'a dyn Fn(&SceneItem) -> Option<f64>,
    visits: usize,
    list: RenderList,
    /// One per layer of `list`.
    effects: Vec<LayerEffects>,
}

fn usable(matrix: Affine2) -> bool {
    let det = matrix.determinant();
    det != 0.0 && det.is_finite()
}

/// Whether content of `content` pixels, placed by `transform`, leaves
/// nothing of `canvas` empty, nor of the innermost of `clips`.
fn covers(transform: Affine2, content: Size, canvas: Size, clips: &[Clip]) -> bool {
    /// Rounding of the maps, in content pixels: far below what shows.
    const SLACK: f64 = 1e-3;
    let Some(inverse) = transform.inverse() else {
        return false;
    };
    let (width, height) = extent(content);
    let (right, bottom) = extent(canvas);
    let whole = Clip {
        to_canvas: Affine2::IDENTITY,
        rect: RectF::new(0.0, 0.0, right, bottom),
    };
    let Clip { to_canvas, rect } = *clips.last().unwrap_or(&whole);
    let (right, bottom) = (rect.x + rect.width, rect.y + rect.height);
    [
        (rect.x, rect.y),
        (right, rect.y),
        (rect.x, bottom),
        (right, bottom),
    ]
    .into_iter()
    .all(|(x, y)| {
        let at = inverse.apply(to_canvas.apply(PointF::new(x, y)));
        (-SLACK..=width + SLACK).contains(&at.x) && (-SLACK..=height + SLACK).contains(&at.y)
    })
}

fn extent(size: Size) -> (f64, f64) {
    (f64::from(size.width), f64::from(size.height))
}

impl Walker<'_> {
    fn scene(
        &mut self,
        scene: &Scene,
        parent: Affine2,
        path: &mut Vec<SceneItemId>,
        clips: &mut Vec<Clip>,
        depth: usize,
    ) {
        let canvas = StudioCanvas::of_shape(self.canvas);
        let level = Level {
            depth,
            own: canvas == StudioCanvas::Mobile && scene.has_own_mobile_items(),
        };
        self.items(scene.items_on(canvas), parent, path, clips, level);
    }

    fn items(
        &mut self,
        items: &[SceneItem],
        parent: Affine2,
        path: &mut Vec<SceneItemId>,
        clips: &mut Vec<Clip>,
        level: Level,
    ) {
        for item in items {
            if self.list.layers.len() >= MAX_RENDER_LAYERS || self.visits >= MAX_RENDER_VISITS {
                self.list.truncated = true;
                return;
            }
            self.visits += 1;
            if !item.visible {
                continue;
            }
            let elapsed = item.timeline.as_ref().and_then(|_| (self.playhead)(item));
            let moved = elapsed.and_then(|elapsed| item.played(elapsed));
            let item = moved.as_ref().unwrap_or(item);
            path.push(item.id);
            match &item.content {
                ItemContent::Source(source) => {
                    self.source(item, *source, parent, path, clips, level.own);
                }
                ItemContent::Scene(nested) => {
                    self.nested(item, *nested, parent, path, clips, level.depth);
                }
                ItemContent::Group(members) => {
                    let matrix = parent.compose(item.transform.group_matrix());
                    if usable(matrix) {
                        self.items(members, matrix, path, clips, level);
                    }
                }
            }
            path.pop();
        }
    }

    fn source(
        &mut self,
        item: &SceneItem,
        source: SourceId,
        parent: Affine2,
        path: &[SceneItemId],
        clips: &[Clip],
        own: bool,
    ) {
        let place = self.own_place(source);
        let sized = place.map(|place| place.size);
        // On a list of the canvas's own, the item says where.
        let place = place.filter(|_| !own);
        let size = sized.or_else(|| (self.size_of)(source)).or_else(|| {
            self.collection
                .source(source)
                .and_then(|found| found.kind.intrinsic_size())
        });
        let Some(source_size) = size else {
            if !self.list.unsized_sources.contains(&source) {
                self.list.unsized_sources.push(source);
            }
            return;
        };
        let crop = place.map_or(item.transform.crop, |_| Crop::default());
        let drawn = crop.apply(source_size).and_then(|content_size| {
            let transform = parent.compose(match place {
                Some(place) => Affine2::translation(place.x.into(), place.y.into()),
                None => item.transform.matrix(extent(content_size)),
            });
            usable(transform).then_some((content_size, transform))
        });
        let Some((content_size, transform)) = drawn else {
            if !self.list.undrawn_sources.contains(&source) {
                self.list.undrawn_sources.push(source);
            }
            return;
        };
        let effects = LayerEffects {
            blend: item.blend,
            filters: item.enabled_filters().cloned().collect(),
            item_opacity: item.opacity,
        };
        let layer = RenderLayer {
            path: path.to_vec(),
            source,
            source_size,
            crop,
            content_size,
            transform,
            clips: clips.to_vec(),
            scale_filter: item.scale_filter,
            background: false,
        };
        if item.blurred_background && !covers(transform, content_size, self.canvas, clips) {
            self.list.layers.push(RenderLayer {
                background: true,
                ..layer.clone()
            });
            self.effects.push(LayerEffects {
                blend: BlendMode::Normal,
                ..effects.clone()
            });
        }
        self.list.layers.push(layer);
        self.effects.push(effects);
    }

    /// The place of its own `source` has on this canvas, if any.
    fn own_place(&self, source: SourceId) -> Option<WidgetRect> {
        match &self.collection.source(source)?.kind {
            SourceKind::ChatWidget(widget) => widget.place_on(self.canvas),
            _ => None,
        }
    }

    fn nested(
        &mut self,
        item: &SceneItem,
        nested: SceneId,
        parent: Affine2,
        path: &mut Vec<SceneItemId>,
        clips: &mut Vec<Clip>,
        depth: usize,
    ) {
        if depth + 1 > MAX_NESTING_DEPTH {
            self.list.truncated = true;
            return;
        }
        let Some(scene) = self.collection.scene(nested) else {
            return;
        };
        let crop = item.transform.crop;
        let Some(content) = crop.apply(self.canvas) else {
            return;
        };
        // Nested-scene pixel (x, y) is content pixel (x - left, y - top).
        let matrix = parent
            .compose(item.transform.matrix(extent(content)))
            .compose(Affine2::translation(
                -f64::from(crop.left),
                -f64::from(crop.top),
            ));
        if !usable(matrix) {
            return;
        }
        let (width, height) = extent(content);
        clips.push(Clip {
            to_canvas: matrix,
            rect: RectF::new(f64::from(crop.left), f64::from(crop.top), width, height),
        });
        self.scene(scene, matrix, path, clips, depth + 1);
        clips.pop();
    }
}

#[cfg(test)]
mod tests;
