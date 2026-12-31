//! Studio mode controls of the Production tab (TASK.md 5.7a, 5.7c;
//! ADR-0078, ADR-0416): the Studio mode button in the header of the
//! Preview and, while it is on, a strip under the Preview and the Program
//! with the canvases a Transition acts on (both by default, or PC 16:9 or
//! Mobile 9:16 alone), the Preview and the Program of each canvas, Swap
//! and Transition. A button says which transition the next Program change
//! uses, in the header out of studio mode and beside Transition in it, and
//! opens its settings over the canvases ([`TransitionPanel`], ADR-0291).
//! They are drawn in `controls.rs`.
//!
//! [`StudioBar`] drives the one [`StudioService`] of the run, from
//! [`UiServices::studio`], when it is over the scene service of
//! [`UiServices`]; otherwise it keeps one of its own (ADR-0194). With
//! the shared one it also owns the [`ProgramView`] of each canvas,
//! which the stage host shows beside the Preview while studio mode is
//! on. Picking a scene in the scenes rail makes it the active scene,
//! which the stage draws and the user edits; the bar follows it: in
//! studio mode it becomes the Preview of the chosen canvases, out of it
//! it goes on air on both with the current transition. Transition sends
//! each chosen canvas's Preview to its Program; Swap does too and puts
//! the former Program in the Preview, which then becomes the active
//! scene so the stage shows what the Preview holds. Turning studio mode
//! off keeps every Program on air and makes the PC canvas's the active
//! scene, so the stage shows what is on air; the canvas choice, shown
//! in studio mode only, goes back to both canvases.
//!
//! Studio mode is state only: no command here starts a capture, a
//! recording, a stream or the preview (the headless tests count them);
//! each Program view starts a preview of its own, whose captures are
//! shared with the stage's.
//! The bar's commands lock the studio service briefly and never wait on a
//! port, so they run on the UI thread.

mod controls;
mod motion_model;
pub(super) mod preview_switch;
pub(super) mod program_view;
#[cfg(test)]
mod program_view_tests;
mod transition_model;
mod transition_panel;
#[cfg(test)]
mod transition_panel_tests;

use std::sync::Arc;

use gpui::{prelude::*, App, Context, Entity, FocusHandle, Task};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::StudioService;
use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas, StudioError};

pub(super) use self::controls::HeaderRoom;
use self::program_view::ProgramView;
use self::transition_panel::TransitionPanel;
use super::hotkeys::observe_shortcuts;
use crate::locale::{say, say_with, Key, Reason};
use crate::services::UiServices;

/// The canvas choices, in the order of the control and of the Canvas
/// shortcut's cycle.
pub(super) const TARGETS: [CanvasTarget; 3] = [
    CanvasTarget::Both,
    CanvasTarget::One(StudioCanvas::Pc),
    CanvasTarget::One(StudioCanvas::Mobile),
];

/// What the canvas choices read.
const TARGET_LABELS: [Key; 3] = [
    Key::PanelBothCanvases,
    Key::SelectionPc,
    Key::SelectionMobile,
];

/// The name of a canvas as the bar writes it.
const fn canvas_name(canvas: StudioCanvas) -> Key {
    match canvas {
        StudioCanvas::Pc => Key::SelectionPc,
        StudioCanvas::Mobile => Key::SelectionMobile,
    }
}

/// The place of `canvas` in per-canvas arrays, PC first.
const fn canvas_index(canvas: StudioCanvas) -> usize {
    match canvas {
        StudioCanvas::Pc => 0,
        StudioCanvas::Mobile => 1,
    }
}

/// The choice after `target` in [`TARGETS`], wrapping around.
pub(super) fn next_target(target: CanvasTarget) -> CanvasTarget {
    let index = TARGETS
        .iter()
        .position(|choice| *choice == target)
        .unwrap_or_default();
    TARGETS[(index + 1) % TARGETS.len()]
}

/// The bar's Tab stops.
pub(super) struct StudioFocus {
    pub(super) mode: FocusHandle,
    pub(super) canvas: FocusHandle,
    pub(super) swap: FocusHandle,
    pub(super) transition: FocusHandle,
}

impl StudioFocus {
    fn new(cx: &App) -> Self {
        let stop = || cx.focus_handle().tab_stop(true);
        Self {
            mode: stop(),
            canvas: stop(),
            swap: stop(),
            transition: stop(),
        }
    }
}

/// The studio mode controls. See the module documentation.
pub(super) struct StudioBar {
    pub(super) service: Arc<StudioService>,
    scenes: Arc<SceneService>,
    /// The canvases the next pick, Transition or Swap acts on.
    pub(super) target: CanvasTarget,
    /// The active scene the bar followed last.
    followed: Option<SceneId>,
    /// Why the last command was refused, until the next one.
    error: Option<Reason>,
    pub(super) focus: StudioFocus,
    /// The Program view of each canvas drawn, PC first, with the shared
    /// studio only.
    pub(super) programs: Vec<Entity<ProgramView>>,
    /// The settings of the transitions.
    settings: Entity<TransitionPanel>,
    /// How much the controls in the Preview's header write.
    room: HeaderRoom,
    _watch: [Task<()>; 2],
}

impl StudioBar {
    /// A bar over the scene service of [`UiServices`]: the shared studio
    /// and its Program view when [`UiServices::studio`] has one over it,
    /// otherwise a studio of its own with studio mode off and both
    /// canvases on its active scene.
    pub(super) fn new(cx: &mut Context<'_, Self>) -> Self {
        // The switch and the buttons name the keys bound now.
        observe_shortcuts(cx).detach();
        let services = cx.global::<UiServices>();
        let scenes = Arc::clone(&services.scenes.service);
        let shared = services.studio.shared(&scenes).cloned();
        let stingers = services
            .studio
            .stingers
            .clone()
            .filter(|_| shared.is_some());
        let previews = [
            (StudioCanvas::Pc, Some(Arc::clone(&services.studio.program))),
            (StudioCanvas::Mobile, services.studio.mobile_program.clone()),
        ];
        let mut programs = Vec::new();
        if let Some(studio) = &shared {
            for (canvas, preview) in previews {
                if let Some(preview) = preview {
                    let studio = Arc::clone(studio);
                    programs.push(cx.new(|cx| ProgramView::new(preview, canvas, studio, cx)));
                }
            }
        }
        let service = shared.unwrap_or_else(|| Arc::new(StudioService::new(Arc::clone(&scenes))));
        let settings = {
            let service = Arc::clone(&service);
            cx.new(|cx| TransitionPanel::new(service, stingers, cx))
        };
        // The button that opens the settings says them.
        cx.observe(&settings, |_, _, cx| cx.notify()).detach();
        let mut scene_changes = scenes.subscribe();
        let scenes_watch = cx.spawn(async move |this, cx| {
            while scene_changes.changed().await.is_some() {
                if this.update(cx, Self::scenes_changed).is_err() {
                    break;
                }
            }
        });
        let mut studio_changes = service.subscribe();
        let studio_watch = cx.spawn(async move |this, cx| {
            while studio_changes.changed().await.is_some() {
                if this.update(cx, Self::studio_changed).is_err() {
                    break;
                }
            }
        });
        let bar = Self {
            followed: scenes.active(),
            service,
            scenes,
            target: CanvasTarget::Both,
            error: None,
            focus: StudioFocus::new(cx),
            programs,
            settings,
            room: HeaderRoom::Full,
            _watch: [scenes_watch, studio_watch],
        };
        bar.show_program(cx);
        bar
    }

    /// The studio changed, here or through another holder of the shared
    /// studio.
    fn studio_changed(&mut self, cx: &mut Context<'_, Self>) {
        self.show_program(cx);
        self.settings.update(cx, TransitionPanel::sync);
        cx.notify();
    }

    /// Show the Program views while studio mode is on; off, they stop. A
    /// view whose canvas's preview is switched off stops too, still shown.
    fn show_program(&self, cx: &mut App) {
        let on = self.service.is_enabled();
        for program in &self.programs {
            program.update(cx, |view, cx| view.set_on(on, cx));
        }
    }

    /// The Program views, PC first, while they are shown beside the
    /// Preview.
    pub(super) fn programs_shown(&self, cx: &App) -> Vec<Entity<ProgramView>> {
        self.programs
            .iter()
            .filter(|program| program.read(cx).is_on())
            .cloned()
            .collect()
    }

    /// Write as much as `room` allows in the Preview's header, which is
    /// being drawn: it draws the controls right after.
    pub(super) fn set_room(&mut self, room: HeaderRoom) {
        self.room = room;
    }

    /// The scene collection changed: drop references to removed scenes,
    /// and follow a newly picked active scene.
    fn scenes_changed(&mut self, cx: &mut Context<'_, Self>) {
        self.service.reconcile();
        let active = self.scenes.active();
        if active != self.followed {
            self.followed = active;
            if let Some(scene) = active {
                let result = self.service.pick_scene(self.target, scene);
                self.show(result.map(drop));
            }
        }
        // The settings name scenes (ADR-0463).
        self.settings.update(cx, TransitionPanel::sync);
        cx.notify();
    }

    /// The user picked `scene` in the rail. It can be the active scene
    /// already while the chosen canvases hold another one: picking it
    /// again puts it in their Previews, or on air out of studio mode.
    pub(super) fn picked(&mut self, scene: SceneId, cx: &mut Context<'_, Self>) {
        self.followed = Some(scene);
        let result = self.service.pick_scene(self.target, scene);
        self.show(result.map(drop));
        cx.notify();
    }

    /// Make `scene` the active scene, so the stage shows it, without
    /// picking it for the canvases.
    fn show_on_stage(&mut self, scene: Option<SceneId>) {
        if let Some(scene) = scene.filter(|scene| Some(*scene) != self.scenes.active()) {
            self.followed = Some(scene);
            if let Err(error) = self.scenes.set_active(scene) {
                self.error = Some(Reason::of(&error));
            }
        }
    }

    fn show(&mut self, result: Result<(), StudioError>) {
        self.error = result.err().map(|error| Reason::of(&error));
    }

    /// Turn studio mode on, or off keeping every Program on air. The
    /// stage then shows the PC canvas's Preview, or its Program.
    pub(super) fn toggle_mode(&mut self, cx: &mut Context<'_, Self>) {
        self.error = None;
        if self.service.is_enabled() {
            self.service.leave();
            self.target = CanvasTarget::Both;
            self.show_on_stage(self.service.program(StudioCanvas::Pc));
        } else {
            self.service.enter();
            self.show_on_stage(self.service.preview(StudioCanvas::Pc));
        }
        self.show_program(cx);
        cx.notify();
    }

    /// Send the Preview to the Program on the chosen canvases. Nothing
    /// outside studio mode.
    pub(super) fn transition(&mut self, cx: &mut Context<'_, Self>) {
        if !self.service.is_enabled() {
            return;
        }
        let result = self.service.transition(self.target);
        self.show(result.map(drop));
        cx.notify();
    }

    /// Swap the Preview and the Program on the chosen canvases. The new
    /// Preview becomes the active scene, so the stage shows it; the bar
    /// does not pick it again. Nothing outside studio mode.
    pub(super) fn swap(&mut self, cx: &mut Context<'_, Self>) {
        if !self.service.is_enabled() {
            return;
        }
        let result = self.service.swap(self.target);
        let failed = result.is_err();
        self.show(result.map(drop));
        if !failed {
            let shown = self
                .target
                .canvases()
                .next()
                .and_then(|canvas| self.service.preview(canvas));
            self.show_on_stage(shown);
        }
        cx.notify();
    }

    /// Choose `target` for the next pick, Transition or Swap.
    pub(super) fn set_target(&mut self, target: CanvasTarget, cx: &mut Context<'_, Self>) {
        if self.target != target {
            self.target = target;
            cx.notify();
        }
    }

    /// Choose the next canvas choice: both, PC, Mobile, both again.
    /// Nothing outside studio mode, where the choice is not shown.
    pub(super) fn cycle_target(&mut self, cx: &mut Context<'_, Self>) {
        if self.service.is_enabled() {
            self.set_target(next_target(self.target), cx);
        }
    }

    /// The name of `scene`, or that there is none.
    fn scene_name(&self, scene: Option<SceneId>) -> String {
        scene
            .and_then(|scene| {
                self.scenes
                    .snapshot()
                    .scene(scene)
                    .map(|scene| scene.name.clone())
            })
            .unwrap_or_else(|| say(Key::PanelNoScene).to_owned())
    }

    /// What a canvas shows, as one line: "PC: Preview Next, Program Live".
    pub(super) fn canvas_line(&self, canvas: StudioCanvas) -> String {
        say_with(
            Key::PanelCanvasLine,
            &[
                ("canvas", say(canvas_name(canvas))),
                ("preview", &self.scene_name(self.service.preview(canvas))),
                ("program", &self.scene_name(self.service.program(canvas))),
            ],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_canvas_shortcut_cycles_both_pc_and_mobile() {
        let mut target = CanvasTarget::Both;
        let mut seen = Vec::new();
        for _ in 0..4 {
            target = next_target(target);
            seen.push(target);
        }
        assert_eq!(
            seen,
            [
                CanvasTarget::One(StudioCanvas::Pc),
                CanvasTarget::One(StudioCanvas::Mobile),
                CanvasTarget::Both,
                CanvasTarget::One(StudioCanvas::Pc),
            ]
        );
        assert_eq!(TARGETS.len(), TARGET_LABELS.len());
    }
}
