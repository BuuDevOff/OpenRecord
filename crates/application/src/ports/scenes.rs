//! Scene collection ports (TASK.md 5.1, ADR-0026).
//!
//! [`SceneCollectionRepository`] keeps the user's one scene collection
//! between runs. [`SceneCollectionFiles`] reads and writes collection
//! files the user picks, for import and export. Both exchange a
//! [`SceneDocument`]: the collection plus the bookkeeping that must
//! survive a restart (the active scene and the identifier allocator).
//!
//! Collections hold image paths and capture labels such as window
//! titles. Adapters must not log them, nor put them in error messages.

use std::path::{Path, PathBuf};

use openrecord_domain::ids::SceneId;
use openrecord_domain::scene::SceneCollection;

use crate::errors::ApplicationError;

/// A scene collection as it is saved.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneDocument {
    /// The collection.
    pub collection: SceneCollection,
    /// The scene shown in Production, `None` only when there is no scene.
    pub active: Option<SceneId>,
    /// The next identifier to hand out. Identifiers only grow, so one is
    /// never reused while the file lives.
    pub next_id: u64,
}

impl SceneDocument {
    /// An empty collection named `Untitled`.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            collection: SceneCollection::empty("Untitled").expect("a valid constant name"),
            active: None,
            next_id: 1,
        }
    }

    /// The document with its bookkeeping repaired: `next_id` is above
    /// every identifier in use (and at least 1), and `active` names an
    /// existing scene, the first one when it did not, or is `None` when
    /// there is no scene.
    #[must_use]
    pub fn repaired(mut self) -> Self {
        let floor = self.collection.max_id().saturating_add(1);
        self.next_id = self.next_id.max(floor).max(1);
        let active_exists = self
            .active
            .is_some_and(|id| self.collection.scene(id).is_some());
        if !active_exists {
            self.active = self.collection.scenes().first().map(|scene| scene.id);
        }
        self
    }
}

/// Where the user's scene collection is kept between runs.
///
/// Calls may block on the disk: the application calls them off the UI
/// thread (`SceneService::flush`, and once at startup).
pub trait SceneCollectionRepository: Send + Sync {
    /// The saved document, or `None` when nothing was saved yet.
    fn load(&self) -> Result<Option<SceneDocument>, ApplicationError>;

    /// Save `document`, replacing what was saved.
    fn save(&self, document: &SceneDocument) -> Result<(), ApplicationError>;
}

/// Collection files the user picks, for import and export.
///
/// `read` treats every file as untrusted: it checks the format, the
/// version, the size and every invariant, and never moves, renames or
/// changes the file. Calls may block on the disk.
pub trait SceneCollectionFiles: Send + Sync {
    /// Read the collection file at `path`.
    fn read(&self, path: &Path) -> Result<SceneDocument, ApplicationError>;

    /// Write `document` to `path`, replacing it atomically.
    fn write(&self, path: &Path, document: &SceneDocument) -> Result<(), ApplicationError>;

    /// The directory a file dialog should open in, if any.
    fn suggested_directory(&self) -> Option<PathBuf>;

    /// Why import and export are unavailable in this build, or `None`
    /// when they work.
    fn unavailable_reason(&self) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::ids::{SceneItemId, SourceId};
    use openrecord_domain::scene::{ItemContent, Scene, SceneItem};
    use openrecord_domain::source::{Source, SourceKindTag};

    use super::*;

    fn document(active: Option<u64>, next_id: u64) -> SceneDocument {
        let collection = SceneCollection::from_parts(
            "Show".into(),
            vec![Source::new(
                SourceId::from_raw(3),
                "Color",
                SourceKindTag::Color.default_kind(),
            )],
            vec![
                Scene {
                    id: SceneId::from_raw(1),
                    name: "One".into(),
                    items: vec![SceneItem::new(
                        SceneItemId::from_raw(7),
                        ItemContent::Source(SourceId::from_raw(3)),
                    )],
                },
                Scene::new(SceneId::from_raw(2), "Two"),
            ],
        )
        .unwrap();
        SceneDocument {
            collection,
            active: active.map(SceneId::from_raw),
            next_id,
        }
    }

    #[test]
    fn repair_raises_next_id_and_points_active_at_a_scene() {
        let repaired = document(Some(99), 2).repaired();
        assert_eq!(repaired.next_id, 8);
        assert_eq!(repaired.active, Some(SceneId::from_raw(1)));
        let missing = document(None, 50).repaired();
        assert_eq!(missing.next_id, 50);
        assert_eq!(missing.active, Some(SceneId::from_raw(1)));
        let kept = document(Some(2), 9).repaired();
        assert_eq!(kept, document(Some(2), 9));
        let empty = SceneDocument {
            next_id: 0,
            active: Some(SceneId::from_raw(4)),
            ..SceneDocument::empty()
        }
        .repaired();
        assert_eq!(empty.next_id, 1);
        assert_eq!(empty.active, None);
    }
}
