//! The scene model (ADR-0026): one collection of shared sources and
//! ordered scenes, the items scenes place, their transforms, and the flat
//! render list a compositor draws.
//!
//! - [`SceneCollection`] holds [`Source`](crate::source::Source)s and
//!   [`Scene`]s and keeps every invariant of [`check`]: unique
//!   identifiers across sources, scenes and items, references that
//!   resolve, no cycle of nested scenes and at most
//!   [`limits::MAX_NESTING_DEPTH`] levels, no group inside a group,
//!   finite floats, and the [`limits`].
//! - A [`Scene`] lists [`SceneItem`]s back to front. An item shows a
//!   source, another scene, or a group of items; it carries a
//!   [`Transform`], a visibility flag and a lock flag; an item showing a
//!   source also carries a [`BlendMode`] and a chain of
//!   [`SourceFilter`]s (ADR-0127), the [`ScaleFilter`] it is scaled
//!   with (ADR-0293) and an opacity (ADR-0458). Several items may show one
//!   source: they are its instances.
//! - [`render_list`] flattens a scene into ordered layers;
//!   [`render_list_with_effects`] also gives each layer's blend mode and
//!   filters.
//! - [`SceneLayer`]s are the scenes shown over all the others (ADR-0464).
//!
//! The model is pure: no serde, no I/O, no clock. Identifiers are
//! allocated by the application.

pub mod check;
mod collection;
mod effects;
mod item;
mod layers;
pub mod limits;
mod motion;
mod pairs;
mod render;
mod scale_filter;
mod timeline;
mod transform;

pub use check::{normalize_name, Limit, NameProblem, SceneError, SourceProblem, TransformProblem};
pub use collection::{Placement, SceneCollection};
pub use effects::{
    BlendMode, ChromaKey, ColorCorrection, DisabledFilters, EffectProblem, ImageMask, LayerEffects,
    MaskChannel, PluginFilter, SourceFilter,
};
pub use item::{find, locate, walk, ItemContent, ItemLocation, Scene, SceneItem};
pub use layers::{LayerOutput, LayerProblem, LayerTransitionKind, SceneLayer, MAX_LAYERS};
pub use motion::{between, Pose};
pub use render::{
    render_list, render_list_played, render_list_with_effects, Clip, RenderLayer, RenderList,
};
pub use scale_filter::ScaleFilter;
pub use timeline::{Keyframe, Timeline, TimelineProblem};
pub use transform::{Affine2, Alignment, Bounds, BoundsFit, Crop, PointF, RectF, Transform, Vec2};
