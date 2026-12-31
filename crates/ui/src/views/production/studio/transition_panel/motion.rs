//! The settings of a motion in the transition panel, and the choice of two
//! scenes that have a transition of their own (ADR-0463).
//!
//! With two scenes chosen, every control of the panel is about the change
//! from the first to the second: it shows the canvas's transition until one
//! is changed, which gives the pair its own. Stinger is not offered for a
//! pair.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{Context, Entity, FocusHandle};
use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::{
    Bezier, CanvasTarget, Easing, Motion, MotionPreset, PairTransition, StudioCanvas, Transition,
    TransitionKind,
};

use super::super::canvas_index;
use super::super::motion_model::{curve_text, parse_curve, EASINGS};
use super::{refusal, TransitionPanel};
use crate::components::{FieldState, TextInput};
use crate::locale;

/// Most bytes the field of the curve takes.
pub(super) const CURVE_BYTES: usize = 64;

/// The Tab stops of the motion and of the two scenes.
pub(in super::super) struct MotionFocus {
    pub(in super::super) from: FocusHandle,
    pub(in super::super) to: FocusHandle,
    pub(in super::super) forget: FocusHandle,
    pub(in super::super) preset: FocusHandle,
    pub(in super::super) easing: FocusHandle,
    pub(in super::super) turn: FocusHandle,
    pub(in super::super) enter: FocusHandle,
    pub(in super::super) leave: FocusHandle,
}

/// What the panel keeps for motions and pairs.
pub(in super::super) struct MotionPart {
    /// The scenes chosen: the one left and the one shown.
    pub(in super::super) scenes: [Option<SceneId>; 2],
    pub(in super::super) curve: Entity<TextInput>,
    /// What the field of the curve was last filled with; `None` to fill it
    /// whatever it holds.
    written: Option<String>,
    pub(super) curve_refused: bool,
    /// Whether the list of a drop-down is open: a press outside the panel
    /// closes that list first.
    pub(super) listing: Rc<Cell<bool>>,
    pub(in super::super) focus: MotionFocus,
}

impl MotionPart {
    pub(super) fn new(curve: Entity<TextInput>, cx: &Context<'_, TransitionPanel>) -> Self {
        let stop = || cx.focus_handle().tab_stop(true);
        Self {
            scenes: [None; 2],
            curve,
            written: None,
            curve_refused: false,
            listing: Rc::default(),
            focus: MotionFocus {
                from: stop(),
                to: stop(),
                forget: stop(),
                preset: stop(),
                easing: stop(),
                turn: stop(),
                enter: stop(),
                leave: stop(),
            },
        }
    }

    /// Fill the field of the curve at the next sync, typed in or not.
    pub(super) fn start_over(&mut self) {
        self.written = None;
        self.curve_refused = false;
    }
}

impl TransitionPanel {
    /// The two scenes the settings are about, when both are chosen.
    pub(in super::super) fn pair(&self) -> Option<(SceneId, SceneId)> {
        let [from, to] = self.motion.scenes;
        from.zip(to).filter(|(from, to)| from != to)
    }

    /// The transition the settings show for `canvas`: that of the two
    /// scenes chosen, or the canvas's.
    pub(super) fn transition_on(&self, canvas: StudioCanvas) -> Transition {
        self.own_on(canvas)
            .unwrap_or_else(|| self.service.transition_for(canvas))
    }

    /// The transition the two scenes chosen have of their own on `canvas`.
    fn own_on(&self, canvas: StudioCanvas) -> Option<Transition> {
        let (from, to) = self.pair()?;
        self.service.pair_transition(canvas, from, to)
    }

    /// Whether the two scenes chosen have a transition of their own on one
    /// of the canvases the settings are for.
    pub(super) fn has_own(&self) -> bool {
        self.target
            .canvases()
            .any(|canvas| self.own_on(canvas).is_some())
    }

    /// Use `transition` on the chosen canvases, for the two scenes chosen if
    /// there are.
    pub(super) fn use_transition(&mut self, transition: Transition, cx: &Context<'_, Self>) {
        let Some(pair) = self.pair() else {
            self.service.set_canvas_transition(self.target, transition);
            return;
        };
        let set = self
            .service
            .set_pair_transition(self.target, pair, Some(transition));
        if let Err(error) = set {
            self.notice = Some(refusal(error, locale::language(cx)).into());
        }
    }

    /// The scenes of the collection with their names, in their order.
    pub(super) fn scenes(&self) -> Vec<(SceneId, String)> {
        let collection = self.service.scenes().snapshot();
        let scenes = collection.scenes().iter();
        scenes.map(|scene| (scene.id, scene.name.clone())).collect()
    }

    /// Choose the scene at `index` of the list as the one left (`side` 0) or
    /// the one shown after (1); the list starts with any scene.
    pub(super) fn choose_scene(&mut self, side: usize, index: usize, cx: &mut Context<'_, Self>) {
        let scene = index
            .checked_sub(1)
            .and_then(|index| self.scenes().get(index).map(|(scene, _)| *scene));
        self.motion.scenes[side] = scene;
        // One scene does not follow itself.
        if scene.is_some() && self.motion.scenes[1 - side] == scene {
            self.motion.scenes[1 - side] = None;
        }
        self.start_over();
        self.sync(cx);
    }

    /// Show the settings of `pair`.
    pub(super) fn show_pair(&mut self, pair: PairTransition, cx: &mut Context<'_, Self>) {
        self.motion.scenes = [Some(pair.from), Some(pair.to)];
        self.target = CanvasTarget::One(pair.canvas);
        self.start_over();
        self.sync(cx);
    }

    /// Let the two scenes chosen use the transition of their canvases again.
    pub(super) fn forget_pair(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(pair) = self.pair() {
            let removed = self.service.set_pair_transition(self.target, pair, None);
            if let Err(error) = removed {
                self.notice = Some(refusal(error, locale::language(cx)).into());
            }
        }
        self.start_over();
        self.sync(cx);
    }

    /// Drop the choice of a scene that is gone.
    fn drop_gone_scenes(&mut self) {
        let collection = self.service.scenes().snapshot();
        for chosen in &mut self.motion.scenes {
            *chosen = chosen.filter(|scene| collection.scene(*scene).is_some());
        }
    }

    /// The motion the settings show: the one used, or the one used last.
    pub(in super::super) fn motion_shown(&self) -> Motion {
        self.current()
            .motion_settings()
            .unwrap_or(self.remembered[canvas_index(self.first())].motion)
    }

    /// Fill the field of the curve, and let go of scenes that are gone.
    pub(super) fn sync_motion(&mut self, cx: &mut Context<'_, Self>) {
        self.drop_gone_scenes();
        let Easing::Curve(curve) = self.motion_shown().easing else {
            return;
        };
        let fresh = curve_text(curve);
        let state = if self.motion.curve_refused {
            FieldState::Invalid
        } else {
            FieldState::Normal
        };
        let typing = self.is_curve_typed(cx);
        self.motion.curve.update(cx, |input, cx| {
            if !typing {
                input.set_text(&fresh, cx);
            }
            input.set_state(state, cx);
        });
        if !typing {
            self.motion.written = Some(fresh);
        }
    }

    /// Whether the field of the curve holds something typed and not taken.
    pub(super) fn is_curve_typed(&self, cx: &Context<'_, Self>) -> bool {
        self.motion
            .written
            .as_ref()
            .is_some_and(|written| self.motion.curve.read(cx).text() != written)
    }

    /// The text of the curve changed: it is no longer the one refused.
    pub(super) fn accept_curve(&mut self, cx: &mut Context<'_, Self>) {
        if self.motion.curve_refused {
            self.motion.curve_refused = false;
            self.motion
                .curve
                .update(cx, |input, cx| input.set_state(FieldState::Normal, cx));
            cx.notify();
        }
    }

    /// Take the curve typed.
    pub(super) fn commit_curve(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(curve) = parse_curve(self.motion.curve.read(cx).text()) {
            self.motion.start_over();
            self.set_motion(|motion| motion.easing = Easing::Curve(curve), cx);
        } else {
            self.motion.curve_refused = true;
            self.sync(cx);
        }
    }

    /// The focus left the field of the curve: take what was typed, or put
    /// the curve back when it is none.
    pub(super) fn leave_curve(&mut self, cx: &mut Context<'_, Self>) {
        if !self.is_open() || !self.is_curve_typed(cx) {
            return;
        }
        self.commit_curve(cx);
        if self.motion.curve_refused {
            self.motion.start_over();
            self.sync(cx);
        }
    }

    /// Change the motion shown as `change` says and use it.
    pub(super) fn set_motion(
        &mut self,
        change: impl FnOnce(&mut Motion),
        cx: &mut Context<'_, Self>,
    ) {
        let mut motion = self.motion_shown();
        change(&mut motion);
        let ms = self.remembered[canvas_index(self.first())].ms;
        self.use_motion(ms, motion, cx);
        self.sync(cx);
    }

    /// Use `motion` for `ms` on the chosen canvases.
    pub(super) fn use_motion(&mut self, ms: u32, motion: Motion, cx: &Context<'_, Self>) {
        match Transition::motion(ms, motion) {
            Ok(transition) => self.use_transition(transition, cx),
            Err(error) => self.notice = Some(refusal(error, locale::language(cx)).into()),
        }
    }

    /// Use the preset at `index`, the delay staying as it is.
    pub(super) fn set_preset(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(preset) = MotionPreset::ALL.get(index) else {
            return;
        };
        let (ms, motion) = preset.settings();
        let delay_ms = self.motion_shown().delay_ms;
        self.start_over();
        self.use_motion(ms, Motion { delay_ms, ..motion }, cx);
        self.sync(cx);
    }

    /// The place of the preset in use, past the last for none.
    pub(super) fn preset_shown(&self) -> usize {
        let shown = Motion {
            delay_ms: 0,
            ..self.motion_shown()
        };
        let now = (self.current().duration_ms(), shown);
        let mut presets = MotionPreset::ALL.iter();
        presets
            .position(|preset| preset.settings() == now)
            .unwrap_or(MotionPreset::ALL.len())
    }

    /// Use the speed at `index`; the curve is the last one used.
    pub(super) fn set_easing(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(easing) = EASINGS.get(index).copied() else {
            return;
        };
        let easing = match easing {
            Easing::Curve(_) => Easing::Curve(self.last_curve()),
            easing => easing,
        };
        self.motion.start_over();
        self.set_motion(|motion| motion.easing = easing, cx);
    }

    fn last_curve(&self) -> Bezier {
        self.remembered[canvas_index(self.first())].curve
    }

    /// Whether the panel shows a stinger's own controls.
    pub(super) fn shows_stinger(&self) -> bool {
        self.kind() == TransitionKind::Stinger && self.pair().is_none()
    }
}
