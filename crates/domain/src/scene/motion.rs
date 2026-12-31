//! The sources of two scenes part of the way from one to the other
//! (ADR-0463).
//!
//! A [`Pose`] is a scene as it is laid out: its [`RenderList`] with the
//! effects of each layer. [`between`] gives the pose at a moment of a
//! [`Motion`]: a pose like another, drawn as any scene and from which
//! another motion can start. A motion that is interrupted or reversed
//! therefore starts from what was shown, not from a scene at rest.
//!
//! - **Pairing** ([`pairing`]): layers of the same source go together, one
//!   to one, as the instances of a source do from one canvas to the other
//!   (ADR-0458): the same item first, then the same name, then the draw
//!   order.
//! - **Paired layers** move ([`geometry`]): what is interpolated is the
//!   center, the size, the angle and the lean of what shows on the canvas,
//!   read from the final map of the layer. The anchor, the bounds and the
//!   group that gave that map do not matter.
//! - **Layers of one scene only** come and go as the motion says
//!   ([`passage`]), those of one group or nested scene together.
//! - A source whose filters, blend mode or scale filter differ is drawn
//!   twice at the same place, one version over the other, while one gives
//!   way to the other.
//! - **Order** ([`order`]): that of the first scene for the first half of the
//!   time, that of the second after.

mod geometry;
mod order;
mod pairing;
mod passage;

use crate::canvas::Size;
use crate::ids::{SceneId, SceneItemId};
use crate::studio::Motion;

use super::collection::SceneCollection;
use super::effects::{LayerEffects, SourceFilter};
use super::item::ItemContent;
use super::limits::MAX_RENDER_LAYERS;
use super::render::{RenderLayer, RenderList};

use self::order::Step;

/// What the pairing knows of a layer beside the layer itself.
#[derive(Debug, Clone, PartialEq, Default)]
struct Mark {
    /// The name of its item, if the user gave one.
    name: Option<String>,
    /// Layers with the same number are versions of one source at one
    /// place, one of them giving way to another.
    version_of: Option<usize>,
}

/// A scene laid out, or a moment between two.
#[derive(Debug, Clone, PartialEq)]
pub struct Pose {
    list: RenderList,
    /// One per layer of `list`, as `marks`.
    effects: Vec<LayerEffects>,
    marks: Vec<Mark>,
}

impl Pose {
    /// The pose of `scene` of `collection`, laid out as `list` with the
    /// `effects` of its layers.
    #[must_use]
    pub fn of(
        collection: &SceneCollection,
        scene: SceneId,
        (list, mut effects): (RenderList, Vec<LayerEffects>),
    ) -> Self {
        effects.resize_with(list.layers.len(), LayerEffects::default);
        let marks = list
            .layers
            .iter()
            .map(|layer| Mark {
                name: name_of(collection, scene, &layer.path),
                version_of: None,
            })
            .collect();
        Self {
            list,
            effects,
            marks,
        }
    }

    /// Its layers.
    #[must_use]
    pub const fn list(&self) -> &RenderList {
        &self.list
    }

    /// The effects of its layers, in their order.
    #[must_use]
    pub fn effects(&self) -> &[LayerEffects] {
        &self.effects
    }

    /// Its layers and their effects.
    #[must_use]
    pub fn into_parts(self) -> (RenderList, Vec<LayerEffects>) {
        (self.list, self.effects)
    }

    fn piece(&self, index: usize) -> Piece {
        Piece {
            layer: self.list.layers[index].clone(),
            effects: self.effects[index].clone(),
            mark: self.marks[index].clone(),
        }
    }
}

/// The name of the item at `path`, from the scene `root` down.
fn name_of(collection: &SceneCollection, root: SceneId, path: &[SceneItemId]) -> Option<String> {
    let mut scene = collection.scene(root)?;
    let mut name = None;
    for id in path {
        let item = scene.item(*id)?;
        if let ItemContent::Scene(nested) = item.content {
            scene = collection.scene(nested)?;
        }
        name.clone_from(&item.name);
    }
    name
}

/// One layer of a pose being made.
struct Piece {
    layer: RenderLayer,
    effects: LayerEffects,
    mark: Mark,
}

impl Piece {
    /// The same at `opacity`, whatever the opacities of its filters.
    #[allow(clippy::cast_possible_truncation)] // an opacity, 0 to 1
    fn at_opacity(mut self, opacity: f64) -> Self {
        let opacity = opacity.clamp(0.0, 1.0) as f32;
        let item = std::mem::replace(&mut self.effects.item_opacity, 1.0);
        let of_filters = self.effects.opacity();
        if of_filters > 0.0 {
            self.effects.item_opacity = opacity / of_filters;
        } else if opacity > 0.0 {
            // A filter hides it whole: its opacity goes to the item.
            for filter in &mut self.effects.filters {
                if let SourceFilter::ColorCorrection(correction) = filter {
                    correction.opacity = 1.0;
                }
            }
            self.effects.item_opacity = opacity;
        } else {
            self.effects.item_opacity = item;
        }
        self
    }

    fn opacity(&self) -> f64 {
        f64::from(self.effects.opacity())
    }
}

/// Whether both are drawn the same way, their opacity aside.
fn drawn_alike(one: &Piece, other: &Piece) -> bool {
    let alike = |pair: (&SourceFilter, &SourceFilter)| match pair {
        (SourceFilter::ColorCorrection(one), SourceFilter::ColorCorrection(other)) => {
            let mut one = *one;
            one.opacity = other.opacity;
            one == *other
        }
        (one, other) => one == other,
    };
    one.effects.blend == other.effects.blend
        && one.layer.scale_filter == other.layer.scale_filter
        && one.effects.filters.len() == other.effects.filters.len()
        && one
            .effects
            .filters
            .iter()
            .zip(&other.effects.filters)
            .all(alike)
}

/// The share left of the version that gives way, `along` its way: whole for
/// the first half, so that nothing shows through while the other comes.
fn giving_way(along: f64) -> f64 {
    (2.0 * (1.0 - along)).min(1.0)
}

fn mix(from: f64, to: f64, at: f64) -> f64 {
    from + (to - from) * at
}

/// An opacity under this one cannot be seen in a picture of 8 bits.
const UNSEEN: f64 = 1.0 / 512.0;

/// The pose `time` of the way from `from` to `to`, 0 to 1, moving as
/// `motion` says; its delay is not counted here. At 0 it is `from` and at 1
/// `to`, exactly.
#[must_use]
pub fn between(from: &Pose, to: &Pose, motion: Motion, time: f64) -> Pose {
    if time.is_nan() || time <= 0.0 {
        return from.clone();
    }
    if time >= 1.0 {
        return to.clone();
    }
    let at = motion.easing.at(time);
    // A curve may go past the ends; opacities do not.
    let along = at.clamp(0.0, 1.0);
    let pairs = pairing::pairs(from, to);
    let coming = passage::Groups::of(&to.list, |index| pairs.source_of(index).is_none());
    let going = passage::Groups::of(&from.list, |index| pairs.goes(index));
    let mut made = Vec::with_capacity(to.list.layers.len());
    for step in order::steps(from, &pairs, to.list.layers.len(), time < 0.5) {
        match step {
            Step::Move(source, target) => {
                let (source, target) = (from.piece(source), (to.piece(target), target));
                moved(
                    &mut made,
                    source,
                    target,
                    to.list.canvas,
                    motion,
                    (at, along),
                );
            }
            Step::Follow(source, target) => {
                // Another version of a source that is paired: it goes with
                // it and gives way.
                let piece = from.piece(source);
                let opacity = piece.opacity() * giving_way(along);
                if opacity > UNSEEN {
                    let layer = geometry::between(
                        (&piece.layer, &to.list.layers[target]),
                        to.list.canvas,
                        motion.turn,
                        at,
                    );
                    let layer = RenderLayer {
                        path: piece.layer.path.clone(),
                        scale_filter: piece.layer.scale_filter,
                        ..layer
                    };
                    let mark = Mark {
                        version_of: Some(target),
                        ..piece.mark.clone()
                    };
                    made.push(
                        Piece {
                            layer,
                            mark,
                            ..piece
                        }
                        .at_opacity(opacity),
                    );
                }
            }
            Step::Come(target) => {
                let piece = to.piece(target);
                made.extend(coming.passing(piece, motion.enter, 1.0 - at));
            }
            Step::Go(source) => {
                let mut piece = from.piece(source);
                // Numbers of its own, apart from those of the targets.
                let apart = to.list.layers.len();
                piece.mark.version_of = piece.mark.version_of.map(|number| number + apart);
                made.extend(going.passing(piece, motion.leave, at));
            }
        }
    }
    let mut pose = Pose {
        list: RenderList {
            layers: Vec::with_capacity(made.len()),
            canvas: to.list.canvas,
            unsized_sources: to.list.unsized_sources.clone(),
            undrawn_sources: to.list.undrawn_sources.clone(),
            truncated: to.list.truncated || made.len() > MAX_RENDER_LAYERS,
        },
        effects: Vec::with_capacity(made.len()),
        marks: Vec::with_capacity(made.len()),
    };
    for piece in made.into_iter().take(MAX_RENDER_LAYERS) {
        pose.list.layers.push(piece.layer);
        pose.effects.push(piece.effects);
        pose.marks.push(piece.mark);
    }
    pose
}

/// Add the layer or the two layers of a source on its way from `source` to
/// `target`, the layer `index` of its pose.
fn moved(
    made: &mut Vec<Piece>,
    source: Piece,
    (target, index): (Piece, usize),
    canvas: Size,
    motion: Motion,
    (at, along): (f64, f64),
) {
    let layer = geometry::between((&source.layer, &target.layer), canvas, motion.turn, at);
    let (left, reached) = (source.opacity(), target.opacity());
    let mark = Mark {
        version_of: Some(index),
        ..target.mark.clone()
    };
    if drawn_alike(&source, &target) {
        let piece = Piece {
            layer,
            mark,
            ..target
        };
        made.push(piece.at_opacity(mix(left, reached, along)));
        return;
    }
    let under = Piece {
        layer: RenderLayer {
            path: source.layer.path.clone(),
            scale_filter: source.layer.scale_filter,
            ..layer.clone()
        },
        mark: Mark {
            version_of: Some(index),
            ..source.mark.clone()
        },
        ..source
    };
    made.push(under.at_opacity(left * giving_way(along)));
    let over = Piece {
        layer,
        mark,
        ..target
    };
    made.push(over.at_opacity(reached * (2.0 * along).min(1.0)));
}

#[cfg(test)]
mod tests;
