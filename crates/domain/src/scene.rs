//! Scene and scene-collection domain types.

use crate::ids::{SceneId, SourceId};

/// A scene is an ordered list of sources that compose into a canvas.
#[derive(Debug, Clone)]
pub struct Scene {
    /// Identifier.
    pub id: SceneId,
    /// User-visible name.
    pub name: String,
    /// Ordered list of source references (back-to-front).
    pub sources: Vec<SourceId>,
    /// Whether the scene is locked against edits.
    pub locked: bool,
}
