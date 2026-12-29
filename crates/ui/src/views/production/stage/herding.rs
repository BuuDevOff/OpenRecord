//! Several selected items dragged and nudged together on the PC canvas
//! (TASK.md 5.4, ADR-0272).
//!
//! A press on one of several selected items drags all of them, their
//! extent snapping as one box; the arrow keys nudge all of them. Each
//! drag and each held key is one undo step, through
//! `SceneService::set_item_transforms`. Locked items stay where they
//! are, and an item inside a selected group moves with its group.

use std::rc::Rc;

use gpui::{App, Context};
use openrecord_application::services::scene::GestureId;
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::PointF;
use openrecord_domain::studio::StudioCanvas;

use super::super::arrange::{self, Action, Herd, Placed};
use super::{PreviewStage, CANVAS};

/// Arrow-key moves of several items, merged into one entry until the key
/// is released.
#[derive(Debug, Clone)]
pub(super) struct HerdNudge {
    scene: SceneId,
    /// The items it moves: a gesture must name the same items each time.
    items: Vec<SceneItemId>,
    /// As `Dragging::opened`.
    opened: u64,
    pub(super) gesture: GestureId,
}

impl PreviewStage {
    /// The drag of every item the selection acts on, for `action` pressed
    /// at `at`: a move of several items that can move, or none.
    pub(super) fn herd(
        &self,
        action: Action,
        at: PointF,
        safe_areas: bool,
        cx: &App,
    ) -> Option<Herd> {
        if action != Action::Move {
            return None;
        }
        let selected = self.rail.read(cx).selected_on(StudioCanvas::Pc);
        let herd = Herd::new(&self.layout, selected, at, CANVAS)?;
        Some(if safe_areas {
            herd.with_safe_areas(CANVAS)
        } else {
            herd
        })
    }

    /// Make the edits of the drag of several items with the pointer at
    /// `at`, if they change them.
    pub(super) fn apply_herd(&mut self, at: PointF, cx: &mut Context<'_, Self>) {
        let service = Self::service(cx);
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        let Some(herd) = drag.herd.as_ref() else {
            return;
        };
        let (changes, guides) = herd.to(at, drag.snap);
        drag.guides = guides;
        let snapshot = service.snapshot();
        let differs = changes.iter().any(|(item, transform)| {
            snapshot
                .item(drag.scene, *item)
                .map(|found| found.transform)
                != Some(*transform)
        });
        if differs {
            match service.set_item_transforms(drag.scene, &changes, Some(drag.gesture)) {
                Ok(()) => drag.applied = true,
                Err(_) => {
                    // One of them was locked or removed meanwhile: the
                    // drag is over.
                    self.release(cx);
                }
            }
        }
        if let Some(latency) = self.latency.as_mut() {
            latency.applied(service.revision());
        }
        self.request_redraw(cx);
    }

    /// Move the items the selection acts on by `delta` canvas pixels,
    /// when several are selected. Moves while the key is held merge into
    /// one entry. Returns whether several were selected.
    pub(super) fn nudge_several(&mut self, delta: (f64, f64), cx: &mut Context<'_, Self>) -> bool {
        let service = Self::service(cx);
        let Some(scene) = service.active() else {
            return false;
        };
        let selected = self.rail.read(cx).selected_on(StudioCanvas::Pc).to_vec();
        if selected.len() < 2 {
            return false;
        }
        let snapshot = service.snapshot();
        let layout = Rc::clone(&self.layout);
        // From the items' transforms now, so presses faster than frames
        // add up.
        let items: Vec<Placed> = arrange::chosen(&layout, &selected)
            .into_iter()
            .filter_map(|placed| {
                let current = snapshot.item(scene, placed.id)?;
                Some(Placed {
                    transform: current.transform,
                    locked: current.locked,
                    ..placed.clone()
                })
            })
            .collect();
        let items: Vec<&Placed> = items.iter().collect();
        let changes = arrange::shifted(&items, PointF::new(delta.0, delta.1));
        if changes.is_empty() {
            return true;
        }
        let moving: Vec<SceneItemId> = changes.iter().map(|(item, _)| *item).collect();
        let opened = service.opened();
        let gesture = match &self.herd_nudge {
            Some(nudge)
                if nudge.scene == scene && nudge.items == moving && nudge.opened == opened =>
            {
                nudge.gesture
            }
            _ => {
                self.end_nudge(cx);
                let gesture = service.begin_gesture();
                self.herd_nudge = Some(HerdNudge {
                    scene,
                    items: moving,
                    opened,
                    gesture,
                });
                gesture
            }
        };
        let _ = service.set_item_transforms(scene, &changes, Some(gesture));
        true
    }
}
