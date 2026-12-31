//! The timelines of items while they play (ADR-0463).
//!
//! A timeline plays when its scene starts to show, or when it is asked for.
//! What is kept is only when: the scene service knows when its active scene
//! became so, and which items were asked for ([`Playback`]); the studio
//! knows when each Program changed. A view gives those to a [`PlayClock`] for
//! each frame, so every view shows an item at the same place at the same
//! time, whenever it was opened. Nothing here is saved, nor in the history.

use std::collections::HashMap;
use std::sync::{Arc, PoisonError};
use std::time::Instant;

use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{
    ItemContent, Scene, SceneCollection, SceneError, SceneItem, Timeline,
};
use openrecord_domain::studio::StudioCanvas;

use super::edit::Edit;
use super::history::EditLabel;
use super::service::SceneService;

/// When a timeline was asked for, or asked to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Asked {
    at: Instant,
    plays: bool,
}

/// What the scene service keeps of what plays.
#[derive(Debug, Default)]
pub(super) struct Playback {
    /// The active scene, the collection it is of and since when.
    active: Option<(Option<SceneId>, u64, Option<Instant>)>,
    asked: Arc<HashMap<SceneItemId, Asked>>,
}

impl Playback {
    /// The active scene is `active` of the collection `opened`: since `now`
    /// when it was another. The first one ever seen started before anyone
    /// looked.
    fn follow(&mut self, active: Option<SceneId>, opened: u64, now: Instant) -> Option<Instant> {
        match self.active {
            Some((known, of, since)) if (known, of) == (active, opened) => since,
            before => {
                if before.is_some_and(|(_, of, _)| of != opened) {
                    // The items of another collection have the same numbers.
                    self.asked = Arc::default();
                }
                let since = before.map(|_| now);
                self.active = Some((active, opened, since));
                since
            }
        }
    }
}

/// When what a view shows started, for one frame.
#[derive(Debug, Clone)]
pub(crate) struct PlayClock {
    now: Instant,
    /// The scenes that started, the last one first.
    started: Vec<(SceneId, Instant)>,
    asked: Arc<HashMap<SceneItemId, Asked>>,
}

impl PlayClock {
    /// The clock of a frame drawn at `now`, with the scenes `started`.
    pub(crate) fn new(
        now: Instant,
        started: Vec<(SceneId, Instant)>,
        asked: Arc<HashMap<SceneItemId, Asked>>,
    ) -> Self {
        Self {
            now,
            started,
            asked,
        }
    }

    /// How many milliseconds ago `item`, shown in the scene `root` or in one
    /// nested there, started; `None` when it does not play.
    pub(crate) fn elapsed(&self, root: SceneId, item: &SceneItem) -> Option<f64> {
        let line = item.timeline.as_ref()?;
        let scene = self
            .started
            .iter()
            .find(|(scene, _)| line.on_start && *scene == root)
            .map(|(_, at)| Asked {
                at: *at,
                plays: true,
            });
        let asked = self.asked.get(&item.id).copied();
        let last = scene
            .into_iter()
            .chain(asked)
            .max_by_key(|asked| asked.at)?;
        let elapsed = self.now.saturating_duration_since(last.at);
        last.plays.then_some(elapsed.as_secs_f64() * 1000.0)
    }

    /// Whether an item `canvas` draws of `root`, nested ones included, is
    /// on its way: a timeline of the other canvas's own items keeps no
    /// picture of this one drawn again. Asked at each round of a view:
    /// nothing is allocated for a scene that nests none.
    pub(crate) fn moves(
        &self,
        collection: &SceneCollection,
        root: SceneId,
        canvas: StudioCanvas,
    ) -> bool {
        let mut seen: Vec<SceneId> = Vec::new();
        let mut waiting: Vec<SceneId> = Vec::new();
        let mut next = Some(root);
        while let Some(scene) = next {
            let drawn = collection.scene(scene).into_iter();
            for item in drawn.flat_map(|scene| shown(scene, canvas)) {
                if self.item_moves(root, item) {
                    return true;
                }
                if let ItemContent::Scene(nested) = item.content {
                    if nested != root && !seen.contains(&nested) {
                        seen.push(nested);
                        waiting.push(nested);
                    }
                }
            }
            next = waiting.pop();
        }
        false
    }

    fn item_moves(&self, root: SceneId, item: &SceneItem) -> bool {
        let elapsed = self.elapsed(root, item);
        let line = item.timeline.as_ref();
        line.zip(elapsed)
            .is_some_and(|(line, elapsed)| line.plays_at(elapsed))
    }
}

/// The items of `scene` that `canvas` draws, as the render list picks them
/// ([`Scene::items_on`], ADR-0419): neither a hidden one nor a member of a
/// hidden group, whose timeline would keep a still picture drawn again.
fn shown(scene: &Scene, canvas: StudioCanvas) -> impl Iterator<Item = &SceneItem> + '_ {
    let visible = |item: &&SceneItem| item.visible;
    scene
        .items_on(canvas)
        .iter()
        .filter(visible)
        .flat_map(move |item| std::iter::once(item).chain(item.members().iter().filter(visible)))
}

impl SceneService {
    /// Since when the active scene is, and which items were asked for.
    pub(crate) fn playback(
        &self,
        (active, opened): (Option<SceneId>, u64),
        now: Instant,
    ) -> (Option<Instant>, Arc<HashMap<SceneItemId, Asked>>) {
        let mut playback = self.playback.lock().unwrap_or_else(PoisonError::into_inner);
        let since = playback.follow(active, opened, now);
        (since, Arc::clone(&playback.asked))
    }

    /// Note when the active scene started, for the views that look later.
    pub(super) fn note_active(&self) {
        let (active, _, opened) = self.on_air();
        self.playback((active, opened), Instant::now());
    }

    /// Play the timeline of `item` of `scene` from its start, on every view
    /// that shows it; or stop it, at its own place.
    ///
    /// # Errors
    ///
    /// When the scene or the item is gone.
    pub fn play_item(
        &self,
        scene: SceneId,
        item: SceneItemId,
        plays: bool,
    ) -> Result<(), SceneError> {
        let collection = self.snapshot();
        let host = collection
            .scene(scene)
            .ok_or(SceneError::UnknownScene(scene))?;
        host.item(item).ok_or(SceneError::UnknownItem(item))?;
        self.note_active();
        let asked = Asked {
            at: Instant::now(),
            plays,
        };
        let mut playback = self.playback.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::make_mut(&mut playback.asked).insert(item, asked);
        drop(playback);
        // The scenes did not change: the previews at rest are woken only.
        self.wake();
        Ok(())
    }

    /// Set the timeline of `item` of `scene`, or take it away, on `canvas`: a
    /// Mobile canvas that followed gets its list by it, and the item of that
    /// list is returned. Edits of one gesture are one entry of the history.
    ///
    /// # Errors
    ///
    /// When the scene or the item is gone, or for a timeline that is refused.
    pub fn set_item_timeline_on(
        &self,
        scene: SceneId,
        canvas: StudioCanvas,
        item: SceneItemId,
        timeline: Option<Timeline>,
    ) -> Result<SceneItemId, SceneError> {
        self.arrange_on(EditLabel::AnimateItem, scene, canvas, item, |list, _| {
            let item = list.id(item)?;
            let edit = Edit::SetItemTimeline {
                scene,
                item,
                timeline,
            };
            Ok((edit, None, item))
        })
    }
}

#[cfg(test)]
mod tests;
