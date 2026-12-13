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
//!   [`Transform`], a visibility flag and a lock flag.
//! - [`render_list`] flattens a scene into ordered layers.
//!
//! The model is pure: no serde, no I/O, no clock. Identifiers are
//! allocated by the application.

pub mod check;
mod collection;
mod item;
pub mod limits;
mod render;
mod transform;

pub use check::{normalize_name, Limit, NameProblem, SceneError, SourceProblem, TransformProblem};
pub use collection::{Placement, SceneCollection};
pub use item::{find, locate, walk, ItemContent, ItemLocation, Scene, SceneItem};
pub use render::{render_list, Clip, RenderLayer, RenderList};
pub use transform::{Affine2, Alignment, Bounds, BoundsFit, Crop, PointF, RectF, Transform, Vec2};
