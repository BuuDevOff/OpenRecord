//! The selected items moved together on their canvas (TASK.md 5.4,
//! ADR-0272).
//!
//! A press on one of several selected items drags all of them, their
//! extent snapping as one box; the arrow keys nudge what is selected, one
//! item or several. Each drag and each held key is one undo step, through
//! `SceneService::set_item_transforms_on`. Locked items stay where they
//! are, and an item inside a selected group moves with its group.

use gpui::{App, Context};
use openrecord_application::services::scene::GestureId;
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::PointF;
use openrecord_domain::studio::StudioCanvas;

use super::super::arrange::{self, Action, Herd, Layout};
use super::PreviewStage;

/// Arrow-key moves of the selected items, merged into one entry until the
/// key is released.
#[derive(Debug, Clone)]
pub(super) struct Nudging {
    pub(super) on: StudioCanvas,
    pub(super) scene: SceneId,
    /// The items it moves, as the canvas names them now: a gesture must
    /// name the same items each time.
    pub(super) items: Vec<SceneItemId>,
    /// As `Dragging::opened`.
    pub(super) opened: u64,
    pub(super) gesture: GestureId,
}

impl PreviewStage {
    /// The drag of every item the selection of `on`, laid out as `layout`,
    /// acts on, for `action` pressed at `at`: a move of several items that
    /// can move, or none.
    pub(super) fn herd(
        &self,
        on: StudioCanvas,
        layout: &Layout,
        action: Action,
        at: PointF,
        cx: &App,
    ) -> Option<Herd> {
        if action != Action::Move {
            return None;
        }
        let rail = self.rail.read(cx);
        let herd = Herd::new(layout, rail.selected_on(on), at, on.stage())?;
        Some(if rail.safe_areas() {
            herd.with_safe_areas(on.stage())
        } else {
            herd
        })
    }

    /// Move the items the selection acts on by `delta` canvas pixels, on
    /// their canvas. Moves while the key is held merge into one entry.
    pub(super) fn nudge(&mut self, delta: (f64, f64), cx: &mut Context<'_, Self>) {
        if self.dragging() {
            return;
        }
        let on = self.keyboard_canvas(cx);
        let Some(scene) = self.scene_on(on, cx) else {
            return;
        };
        // Laid out from the scenes as they are now, so presses faster than
        // frames add up.
        let layout = self.layout_on(on, cx);
        let items = arrange::chosen(&layout, self.rail.read(cx).selected_on(on));
        let changes = arrange::shifted(&items, PointF::new(delta.0, delta.1));
        if changes.is_empty() {
            return;
        }
        let moving: Vec<SceneItemId> = changes.iter().map(|(item, _)| *item).collect();
        let service = Self::service(cx);
        let opened = service.opened();
        let gesture = match &self.nudge {
            Some(nudge)
                if nudge.on == on
                    && nudge.scene == scene
                    && nudge.items == moving
                    && nudge.opened == opened =>
            {
                nudge.gesture
            }
            _ => {
                self.end_nudge(cx);
                service.begin_gesture()
            }
        };
        let items = self
            .transform_items(on, scene, &changes, gesture, cx)
            .unwrap_or(moving);
        self.nudge = Some(Nudging {
            on,
            scene,
            items,
            opened,
            gesture,
        });
    }

    /// The arrow key was released, or something else began: its moves are
    /// one entry.
    pub(super) fn end_nudge(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(nudge) = self.nudge.take() {
            Self::service(cx).end_gesture(nudge.gesture);
        }
    }
}
