//! Primitive edits with exact inverses (ADR-0026).
//!
//! Every change to a scene collection is one [`Edit`]. Applying an edit
//! returns its inverse, which holds the values the edit replaced, never a
//! difference, so undoing restores the collection exactly and the inverse
//! of an inverse redoes the edit with the same identifiers. Intents
//! (remove a scene, group items, import a file) compose primitives in a
//! [`Edit::Batch`].

use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{
    BlendMode, DisabledFilters, ScaleFilter, Scene, SceneCollection, SceneError, SceneItem,
    SceneLayer, SourceFilter, Timeline, Transform,
};
use openrecord_domain::source::{Source, SourceKind, SourceRegion};

/// One change to a scene collection.
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    /// Rename the collection.
    RenameCollection {
        /// The new name; trimmed when applied.
        name: String,
    },
    /// Insert a scene at a position of the scene list.
    InsertScene {
        /// Position, counted before the insertion.
        index: usize,
        /// The scene, with its items.
        scene: Scene,
    },
    /// Remove a scene that no item places.
    RemoveScene {
        /// The scene.
        scene: SceneId,
    },
    /// Move a scene in the scene list.
    MoveScene {
        /// The scene.
        scene: SceneId,
        /// New position, counted after the scene was taken out.
        to: usize,
    },
    /// Rename a scene.
    RenameScene {
        /// The scene.
        scene: SceneId,
        /// The new name; trimmed when applied.
        name: String,
    },
    /// Insert a source at a position of the source list.
    InsertSource {
        /// Position, counted before the insertion.
        index: usize,
        /// The source.
        source: Source,
    },
    /// Remove a source that no item places.
    RemoveSource {
        /// The source.
        source: SourceId,
    },
    /// Rename a source.
    RenameSource {
        /// The source.
        source: SourceId,
        /// The new name; trimmed when applied.
        name: String,
    },
    /// Replace the settings of a source, keeping its kind.
    SetSourceKind {
        /// The source.
        source: SourceId,
        /// The new settings.
        kind: SourceKind,
    },
    /// Keep a region of the display a display source captures, or the
    /// whole display (ADR-0196).
    SetSourceRegion {
        /// The source.
        source: SourceId,
        /// The region, or `None` for the whole display.
        region: Option<SourceRegion>,
    },
    /// Replace every item of the PC canvas of a scene.
    ReplaceItems {
        /// The scene.
        scene: SceneId,
        /// The new items, back to front.
        items: Vec<SceneItem>,
    },
    /// Replace the items of the Mobile canvas of a scene, or make it follow
    /// the PC canvas (ADR-0419).
    ReplaceMobileItems {
        /// The scene.
        scene: SceneId,
        /// Its own items, back to front, or `None` to follow.
        items: Option<Vec<SceneItem>>,
    },
    /// Name an item, or clear its name.
    SetItemName {
        /// The scene holding the item.
        scene: SceneId,
        /// The item.
        item: SceneItemId,
        /// The new name; trimmed when applied.
        name: Option<String>,
    },
    /// Show or hide an item.
    SetItemVisible {
        /// The scene holding the item.
        scene: SceneId,
        /// The item.
        item: SceneItemId,
        /// Whether it is drawn.
        visible: bool,
    },
    /// Lock or unlock an item.
    SetItemLocked {
        /// The scene holding the item.
        scene: SceneId,
        /// The item.
        item: SceneItemId,
        /// Whether it is locked.
        locked: bool,
    },
    /// Replace the transform of an item. Applies to locked items too: the
    /// lock is enforced on user intents, never on inverses.
    SetItemTransform {
        /// The scene holding the item.
        scene: SceneId,
        /// The item.
        item: SceneItemId,
        /// The new transform.
        transform: Transform,
    },
    /// Set how an item is mixed with the items under it (ADR-0127).
    SetItemBlend {
        /// The scene holding the item.
        scene: SceneId,
        /// The item.
        item: SceneItemId,
        /// The new mode.
        blend: BlendMode,
    },
    /// Replace the filter chain of an item and which of its filters are
    /// switched off (ADR-0127, ADR-0144).
    SetItemFilters {
        /// The scene holding the item.
        scene: SceneId,
        /// The item.
        item: SceneItemId,
        /// The new chain, in order.
        filters: Vec<SourceFilter>,
        /// Which filters of the new chain are switched off.
        disabled: DisabledFilters,
    },
    /// Set how an item's source is sampled at another size (ADR-0293).
    SetItemScaleFilter {
        /// The scene holding the item.
        scene: SceneId,
        /// The item.
        item: SceneItemId,
        /// The new filter.
        filter: ScaleFilter,
    },
    /// Give an item a blurred background, or take it away (ADR-0446).
    SetItemBlurredBackground {
        /// The scene holding the item.
        scene: SceneId,
        /// The item.
        item: SceneItemId,
        /// Whether it has one.
        blurred: bool,
    },
    /// Set the timeline of an item, or take it away (ADR-0463).
    SetItemTimeline {
        /// The scene holding the item.
        scene: SceneId,
        /// The item.
        item: SceneItemId,
        /// The new timeline.
        timeline: Option<Timeline>,
    },
    /// Set how much of an item shows (ADR-0458).
    SetItemOpacity {
        /// The scene holding the item.
        scene: SceneId,
        /// The item.
        item: SceneItemId,
        /// The new opacity, 0 to 1.
        opacity: f32,
    },
    /// Several edits applied in order, all or none.
    Batch(Vec<Edit>),
    /// Replace the layers over all scenes (ADR-0464).
    SetLayers {
        /// The new layers, back to front.
        layers: Vec<SceneLayer>,
    },
}

impl Edit {
    /// Apply the edit to `collection` and return its inverse. On error the
    /// collection is unchanged, batches included.
    #[allow(clippy::too_many_lines)] // one arm per edit
    pub fn apply(self, collection: &mut SceneCollection) -> Result<Self, SceneError> {
        Ok(match self {
            Self::RenameCollection { name } => {
                let name = collection.rename(&name)?;
                Self::RenameCollection { name }
            }
            Self::InsertScene { index, scene } => {
                let id = scene.id;
                collection.insert_scene(index, scene)?;
                Self::RemoveScene { scene: id }
            }
            Self::RemoveScene { scene } => {
                let (index, scene) = collection.remove_scene(scene)?;
                Self::InsertScene { index, scene }
            }
            Self::MoveScene { scene, to } => {
                let from = collection.move_scene(scene, to)?;
                Self::MoveScene { scene, to: from }
            }
            Self::RenameScene { scene, name } => {
                let name = collection.rename_scene(scene, &name)?;
                Self::RenameScene { scene, name }
            }
            Self::InsertSource { index, source } => {
                let id = source.id;
                collection.insert_source(index, source)?;
                Self::RemoveSource { source: id }
            }
            Self::RemoveSource { source } => {
                let (index, source) = collection.remove_source(source)?;
                Self::InsertSource { index, source }
            }
            Self::RenameSource { source, name } => {
                let name = collection.rename_source(source, &name)?;
                Self::RenameSource { source, name }
            }
            Self::SetSourceKind { source, kind } => {
                let kind = collection.set_source_kind(source, kind)?;
                Self::SetSourceKind { source, kind }
            }
            Self::SetSourceRegion { source, region } => {
                let region = collection.set_source_region(source, region)?;
                Self::SetSourceRegion { source, region }
            }
            Self::ReplaceItems { scene, items } => {
                let items = collection.replace_items(scene, items)?;
                Self::ReplaceItems { scene, items }
            }
            Self::ReplaceMobileItems { scene, items } => {
                let items = collection.replace_mobile_items(scene, items)?;
                Self::ReplaceMobileItems { scene, items }
            }
            Self::SetItemName { scene, item, name } => {
                let name = collection.set_item_name(scene, item, name.as_deref())?;
                Self::SetItemName { scene, item, name }
            }
            Self::SetItemVisible {
                scene,
                item,
                visible,
            } => {
                let visible = collection.set_item_visible(scene, item, visible)?;
                Self::SetItemVisible {
                    scene,
                    item,
                    visible,
                }
            }
            Self::SetItemLocked {
                scene,
                item,
                locked,
            } => {
                let locked = collection.set_item_locked(scene, item, locked)?;
                Self::SetItemLocked {
                    scene,
                    item,
                    locked,
                }
            }
            Self::SetItemTransform {
                scene,
                item,
                transform,
            } => {
                let transform = collection.set_item_transform(scene, item, transform)?;
                Self::SetItemTransform {
                    scene,
                    item,
                    transform,
                }
            }
            Self::SetItemBlend { scene, item, blend } => {
                let blend = collection.set_item_blend(scene, item, blend)?;
                Self::SetItemBlend { scene, item, blend }
            }
            Self::SetItemFilters {
                scene,
                item,
                filters,
                disabled,
            } => {
                let (filters, disabled) =
                    collection.set_item_filter_chain(scene, item, filters, disabled)?;
                Self::SetItemFilters {
                    scene,
                    item,
                    filters,
                    disabled,
                }
            }
            Self::SetItemScaleFilter {
                scene,
                item,
                filter,
            } => {
                let filter = collection.set_item_scale_filter(scene, item, filter)?;
                Self::SetItemScaleFilter {
                    scene,
                    item,
                    filter,
                }
            }
            Self::SetItemBlurredBackground {
                scene,
                item,
                blurred,
            } => {
                let blurred = collection.set_item_blurred_background(scene, item, blurred)?;
                Self::SetItemBlurredBackground {
                    scene,
                    item,
                    blurred,
                }
            }
            Self::SetItemTimeline {
                scene,
                item,
                timeline,
            } => {
                let timeline = collection.set_item_timeline(scene, item, timeline)?;
                Self::SetItemTimeline {
                    scene,
                    item,
                    timeline,
                }
            }
            Self::SetItemOpacity {
                scene,
                item,
                opacity,
            } => {
                let opacity = collection.set_item_opacity(scene, item, opacity)?;
                Self::SetItemOpacity {
                    scene,
                    item,
                    opacity,
                }
            }
            Self::Batch(edits) => {
                let mut work = collection.clone();
                let mut inverses = Vec::with_capacity(edits.len());
                for edit in edits {
                    inverses.push(edit.apply(&mut work)?);
                }
                inverses.reverse();
                *collection = work;
                Self::Batch(inverses)
            }
            Self::SetLayers { layers } => {
                let layers = collection.set_layers(layers)?;
                Self::SetLayers { layers }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::scene::{ItemContent, Vec2};
    use openrecord_domain::source::SourceKindTag;

    use super::*;

    fn collection() -> SceneCollection {
        let mut locked = SceneItem::new(
            SceneItemId::from_raw(3),
            ItemContent::Source(SourceId::from_raw(1)),
        );
        locked.locked = true;
        SceneCollection::from_parts(
            "Show".into(),
            vec![Source::new(
                SourceId::from_raw(1),
                "Color",
                SourceKindTag::Color.default_kind(),
            )],
            vec![Scene {
                id: SceneId::from_raw(2),
                name: "Main".into(),
                items: vec![locked],
                mobile_items: None,
            }],
        )
        .unwrap()
    }

    #[test]
    fn a_transform_edit_applies_to_a_locked_item() {
        let mut collection = collection();
        let original = collection.clone();
        let edit = Edit::SetItemTransform {
            scene: SceneId::from_raw(2),
            item: SceneItemId::from_raw(3),
            transform: Transform {
                position: Vec2::new(4.0, 5.0),
                ..Transform::IDENTITY
            },
        };
        let inverse = edit.clone().apply(&mut collection).unwrap();
        assert_ne!(collection, original);
        let redo = inverse.apply(&mut collection).unwrap();
        assert_eq!(collection, original);
        assert_eq!(redo, edit);
    }

    #[test]
    fn a_region_edit_gives_the_previous_region_back() {
        let mut collection = SceneCollection::from_parts(
            "Show".into(),
            vec![Source::new(
                SourceId::from_raw(1),
                "Screen",
                SourceKindTag::Display.default_kind(),
            )],
            Vec::new(),
        )
        .unwrap();
        let original = collection.clone();
        let edit = Edit::SetSourceRegion {
            source: SourceId::from_raw(1),
            region: Some(SourceRegion::new(0, 0, 640, 360)),
        };
        let inverse = edit.clone().apply(&mut collection).unwrap();
        assert_eq!(
            inverse,
            Edit::SetSourceRegion {
                source: SourceId::from_raw(1),
                region: None
            }
        );
        let redo = inverse.apply(&mut collection).unwrap();
        assert_eq!(collection, original);
        assert_eq!(redo, edit);
    }

    #[test]
    fn a_mobile_list_edit_gives_back_what_the_canvas_had() {
        let mut collection = collection();
        let original = collection.clone();
        let scene = SceneId::from_raw(2);
        // Following, an empty list and a list are three states.
        for items in [
            Some(Vec::new()),
            Some(vec![SceneItem::new(
                SceneItemId::from_raw(9),
                ItemContent::Source(SourceId::from_raw(1)),
            )]),
            None,
        ] {
            let before = collection.clone();
            let had = before.scene(scene).unwrap().mobile_items.clone();
            let edit = Edit::ReplaceMobileItems { scene, items };
            let inverse = edit.clone().apply(&mut collection).unwrap();
            assert_eq!(inverse, Edit::ReplaceMobileItems { scene, items: had });
            let mut undone = collection.clone();
            assert_eq!(inverse.apply(&mut undone).unwrap(), edit);
            assert_eq!(undone, before);
        }
        assert_eq!(collection, original);
    }

    #[test]
    fn a_failing_batch_changes_nothing() {
        let mut collection = collection();
        let original = collection.clone();
        let batch = Edit::Batch(vec![
            Edit::RenameScene {
                scene: SceneId::from_raw(2),
                name: "Renamed".into(),
            },
            Edit::RemoveSource {
                source: SourceId::from_raw(1),
            },
        ]);
        assert_eq!(batch.apply(&mut collection), Err(SceneError::SourceInUse));
        assert_eq!(collection, original);
    }

    #[test]
    fn a_batch_inverse_runs_backwards() {
        let mut collection = collection();
        let original = collection.clone();
        let batch = Edit::Batch(vec![
            Edit::ReplaceItems {
                scene: SceneId::from_raw(2),
                items: Vec::new(),
            },
            Edit::RemoveSource {
                source: SourceId::from_raw(1),
            },
            Edit::RenameScene {
                scene: SceneId::from_raw(2),
                name: " Empty ".into(),
            },
        ]);
        let inverse = batch.apply(&mut collection).unwrap();
        assert_eq!(collection.sources(), Vec::<Source>::new());
        assert_eq!(collection.scenes()[0].name, "Empty");
        let Edit::Batch(steps) = &inverse else {
            panic!("the inverse of a batch is a batch");
        };
        assert!(matches!(steps[0], Edit::RenameScene { .. }));
        assert!(matches!(steps[2], Edit::ReplaceItems { .. }));
        inverse.apply(&mut collection).unwrap();
        assert_eq!(collection, original);
    }
}
