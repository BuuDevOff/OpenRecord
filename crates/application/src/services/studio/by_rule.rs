//! What rules do with the studio (ADR-0466). A rule acts on what viewers
//! see: in studio mode on the Programs, without touching the Previews the
//! user works in.

use std::sync::atomic::Ordering;

use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{SceneError, SceneItem};
use openrecord_domain::studio::{CanvasTarget, ProgramChange, StudioCanvas, StudioError};

use super::StudioService;
use crate::services::scene::ItemChange;

impl StudioService {
    /// Put `scene` on air on the `target` canvases with their transitions,
    /// in studio mode or not. The Previews stay as they are.
    ///
    /// # Errors
    ///
    /// When the scene is not in the collection.
    pub fn put_on_air(
        &self,
        target: CanvasTarget,
        scene: SceneId,
    ) -> Result<Vec<ProgramChange>, StudioError> {
        self.apply_changes(Some(scene), None, |studio| {
            Ok(studio.put_on_air(target, scene))
        })
    }

    /// `item` of `scene` as viewers see it: in the copy a Program is
    /// composed from in studio mode, else in the live collection.
    #[must_use]
    pub fn item_on_air(&self, scene: SceneId, item: SceneItemId) -> Option<SceneItem> {
        StudioCanvas::ALL
            .into_iter()
            .filter(|canvas| self.program(*canvas) == Some(scene))
            .find_map(|canvas| self.program_scenes(canvas)?.item(scene, item).cloned())
            .or_else(|| self.scenes.snapshot().item(scene, item).cloned())
    }

    /// Change `item` of `scene` for a rule, in the live collection and in
    /// the copies the Programs are composed from, where it may still be
    /// when the user took it out of the Preview.
    ///
    /// # Errors
    ///
    /// When it is in none of them.
    pub fn change_by_rule(
        &self,
        scene: SceneId,
        item: SceneItemId,
        change: &ItemChange,
    ) -> Result<(), SceneError> {
        // A copy of a collection that is no longer open goes first.
        self.reconcile();
        let live = self.scenes.change_by_rule(scene, item, change);
        let mut on_air = false;
        let mut state = self.state();
        let changed = state.frozen.change(|collection| {
            let done = change.apply(collection, scene, item).is_ok();
            on_air |= done;
            done
        });
        if changed {
            self.revision.fetch_add(1, Ordering::AcqRel);
        }
        drop(state);
        if changed {
            self.notify();
        }
        if on_air {
            Ok(())
        } else {
            live.map(drop)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_domain::canvas::Size;
    use openrecord_domain::source::SourceKind;

    use super::*;
    use crate::services::scene::SceneService;

    const COLOR: SourceKind = SourceKind::Color {
        rgba: 0xff,
        size: Size::new(64, 64),
    };

    fn rig() -> (Arc<SceneService>, StudioService, [SceneId; 2], SceneItemId) {
        let scenes = Arc::new(SceneService::in_memory());
        let game = scenes.add_scene(Some("Game")).unwrap();
        let (_, item) = scenes.add_source(game, COLOR, None).unwrap();
        let chat = scenes.add_scene(Some("Chat")).unwrap();
        scenes.set_active(game).unwrap();
        let studio = StudioService::new(Arc::clone(&scenes));
        (scenes, studio, [game, chat], item)
    }

    #[test]
    fn a_rule_puts_a_scene_on_air_and_leaves_the_preview() {
        let (_, studio, [game, chat], _) = rig();
        studio.enter();
        let changes = studio.put_on_air(CanvasTarget::Both, chat).unwrap();
        assert_eq!(changes.len(), 2);
        for canvas in StudioCanvas::ALL {
            assert_eq!(studio.program(canvas), Some(chat));
            assert_eq!(studio.preview(canvas), Some(game));
        }
        assert!(studio.is_enabled());
        let gone = SceneId::from_raw(99);
        assert_eq!(
            studio.put_on_air(CanvasTarget::Both, gone),
            Err(StudioError::UnknownScene(gone))
        );
    }

    #[test]
    fn a_rule_hides_an_item_that_is_on_air_in_studio_mode() {
        let (scenes, studio, [game, _], item) = rig();
        studio.enter();
        let shown = |studio: &StudioService| {
            let program = studio.program_scenes(StudioCanvas::Pc).unwrap();
            program.item(game, item).unwrap().visible
        };
        // What the user does stays in the Preview; what a rule does does not.
        scenes.set_item_visible(game, item, false).unwrap();
        assert!(shown(&studio));
        assert!(studio.item_on_air(game, item).unwrap().visible);
        let revision = studio.revision();
        studio
            .change_by_rule(game, item, &ItemChange::Visible(false))
            .unwrap();
        assert!(!shown(&studio));
        assert!(studio.revision() > revision);
        // Taken out of the Preview, it is still on air.
        scenes.remove_items(game, &[item]).unwrap();
        studio
            .change_by_rule(game, item, &ItemChange::Visible(true))
            .unwrap();
        assert!(shown(&studio));
        assert!(studio
            .change_by_rule(game, SceneItemId::from_raw(99), &ItemChange::Visible(true))
            .is_err());
    }
}
