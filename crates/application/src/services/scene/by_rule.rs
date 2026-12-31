//! Changes that rules make in the scenes (ADR-0466). They are not in the
//! undo history: undo gives back what the user did, not what a rule did
//! since.

use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{SceneCollection, SceneError, SourceFilter};

use super::service::SceneService;

/// A change of one item by a rule.
#[derive(Debug, Clone, PartialEq)]
pub enum ItemChange {
    /// Show it or hide it.
    Visible(bool),
    /// Turn its filter at this place on or off.
    FilterOn(usize, bool),
    /// Give its filter at this place these settings.
    Filter(usize, SourceFilter),
}

impl ItemChange {
    /// Make the change on `item` of `scene`.
    pub(crate) fn apply(
        &self,
        collection: &mut SceneCollection,
        scene: SceneId,
        item: SceneItemId,
    ) -> Result<(), SceneError> {
        if let Self::Visible(visible) = self {
            return collection.set_item_visible(scene, item, *visible).map(drop);
        }
        let current = collection
            .scene(scene)
            .ok_or(SceneError::UnknownScene(scene))?
            .item(item)
            .ok_or(SceneError::UnknownItem(item))?;
        let mut filters = current.filters.clone();
        let mut disabled = current.disabled_filters;
        match self {
            Self::Visible(_) => {}
            Self::FilterOn(place, on) => {
                filters.get(*place).ok_or(SceneError::IndexOutOfRange)?;
                disabled = disabled.with(*place, !on);
            }
            Self::Filter(place, filter) => {
                *filters.get_mut(*place).ok_or(SceneError::IndexOutOfRange)? = filter.clone();
            }
        }
        collection
            .set_item_filter_chain(scene, item, filters, disabled)
            .map(drop)
    }
}

impl SceneService {
    /// Change `item` of `scene`, on whichever canvas it is, for a rule.
    /// Returns whether something changed.
    ///
    /// # Errors
    ///
    /// When the scene, the item or the filter is gone.
    pub fn change_by_rule(
        &self,
        scene: SceneId,
        item: SceneItemId,
        change: &ItemChange,
    ) -> Result<bool, SceneError> {
        self.run_by_rule(|collection| change.apply(collection, scene, item))
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::canvas::Size;
    use openrecord_domain::scene::ChromaKey;
    use openrecord_domain::source::SourceKind;

    use super::*;
    const COLOR: SourceKind = SourceKind::Color {
        rgba: 0xff,
        size: Size::new(64, 64),
    };

    fn placed() -> (SceneService, SceneId, SceneItemId) {
        let service = SceneService::in_memory();
        let scene = service.add_scene(Some("Game")).unwrap();
        let (_, item) = service.add_source(scene, COLOR, None).unwrap();
        (service, scene, item)
    }

    #[test]
    fn a_rule_leaves_the_history_to_the_user() {
        let (service, scene, item) = placed();
        service.rename_scene(scene, "Main").unwrap();
        service.undo().unwrap();
        let depths = (service.undo_depth(), service.redo_depth());
        let revision = service.revision();
        let hide = ItemChange::Visible(false);
        assert!(service.change_by_rule(scene, item, &hide).unwrap());
        assert!(!service.change_by_rule(scene, item, &hide).unwrap());
        assert_eq!(service.revision(), revision + 1);
        assert_eq!((service.undo_depth(), service.redo_depth()), depths);
        assert!(!service.snapshot().item(scene, item).unwrap().visible);
        service.redo().unwrap();
        assert!(!service.snapshot().item(scene, item).unwrap().visible);
    }

    #[test]
    fn filters_are_switched_and_set() {
        let (service, scene, item) = placed();
        let key = ChromaKey::default();
        service
            .add_item_filter(scene, item, SourceFilter::ChromaKey(key))
            .unwrap();
        let wider = SourceFilter::ChromaKey(ChromaKey {
            similarity: 0.7,
            ..key
        });
        for change in [
            ItemChange::FilterOn(0, false),
            ItemChange::Filter(0, wider.clone()),
        ] {
            assert!(service.change_by_rule(scene, item, &change).unwrap());
        }
        let collection = service.snapshot();
        let changed = collection.item(scene, item).unwrap();
        assert_eq!(changed.filters, [wider]);
        assert!(changed.disabled_filters.contains(0));
        assert_eq!(
            service.change_by_rule(scene, item, &ItemChange::FilterOn(1, true)),
            Err(SceneError::IndexOutOfRange)
        );
    }

    #[test]
    fn what_only_rules_changed_can_wait() {
        let (service, scene, item) = placed();
        assert!(!service.only_rules_unsaved(), "the user added it");
        service.flush().unwrap();
        assert!(!service.only_rules_unsaved(), "nothing waits");
        service
            .change_by_rule(scene, item, &ItemChange::Visible(false))
            .unwrap();
        assert!(service.only_rules_unsaved());
        service.set_item_locked(scene, item, true).unwrap();
        assert!(!service.only_rules_unsaved());
        service.flush().unwrap();
        assert!(!service.only_rules_unsaved());
    }
}
