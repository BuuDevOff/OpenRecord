//! How the settings of a motion and the choice of two scenes are drawn.

use std::rc::Rc;

use gpui::{div, prelude::*, Context, Div, FocusHandle, Role, SharedString, Window};
use openrecord_domain::studio::{Easing, MotionPreset, PairTransition, Passage, Turn};

use super::super::super::transport::reachable;
use super::super::motion_model::{
    easing_index, easing_key, passage_key, preset_key, turn_key, EASINGS,
};
use super::super::transition_model::{canvas_key, summary};
use super::draw::{caption, Choice};
use super::{Number, TransitionPanel};
use crate::components::{button, field, select, ButtonKind, FieldMessage, OnChange};
use crate::locale::{self, fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};

/// The most pairs listed; the others are found by choosing their scenes.
const PAIRS_LISTED: usize = 20;

/// A drop-down of the panel.
struct List<'a> {
    id: &'static str,
    name: Key,
    labels: Vec<SharedString>,
    selected: usize,
    focus: &'a FocusHandle,
    pick: fn(&mut TransitionPanel, usize, &mut Context<'_, TransitionPanel>),
}

fn labels<T: Copy>(all: &[T], key: fn(T) -> Key, language: Language) -> Vec<SharedString> {
    let all = all.iter();
    all.map(|one| text(key(*one), language).into()).collect()
}

impl TransitionPanel {
    fn list(
        &self,
        list: List<'_>,
        palette: &Palette,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> Div {
        let List {
            id,
            name,
            labels,
            selected,
            focus,
            pick,
        } = list;
        let panel = cx.weak_entity();
        let on_select: OnChange<usize> = Rc::new(move |index, _, cx| {
            // The panel goes away only with its view.
            let _ = panel.update(cx, |panel, cx| pick(panel, index, cx));
        });
        let ringed = focus.is_focused(window) && window.last_input_was_keyboard();
        let name = text(name, locale::language(cx));
        let control = select(id, &labels, selected, focus, ringed, palette, &on_select)
            .aria_label(name)
            .telling(Rc::clone(&self.motion.listing));
        field(name, control, FieldMessage::None, palette)
            .min_w_0()
            .debug_selector(move || id.to_owned())
    }

    /// The two scenes the settings are about, and what that means.
    pub(super) fn scene_choices(
        &self,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let scenes = self.scenes();
        let any = std::iter::once(SharedString::from(text(Key::PairAny, language)));
        let labels: Vec<SharedString> = any
            .chain(scenes.iter().map(|(_, name)| name.clone().into()))
            .collect();
        let place = |side: usize| {
            let chosen = self.motion.scenes[side];
            let at = scenes.iter().position(|(scene, _)| Some(*scene) == chosen);
            at.map_or(0, |at| at + 1)
        };
        let from = List {
            id: "studio-pair-from",
            name: Key::PairFrom,
            labels: labels.clone(),
            selected: place(0),
            focus: &self.motion.focus.from,
            pick: |panel, index, cx| panel.choose_scene(0, index, cx),
        };
        let to = List {
            id: "studio-pair-to",
            name: Key::PairTo,
            labels,
            selected: place(1),
            focus: &self.motion.focus.to,
            pick: |panel, index, cx| panel.choose_scene(1, index, cx),
        };
        let row = div()
            .flex()
            .flex_wrap()
            .gap(px(spacing::M))
            .child(self.list(from, palette, window, cx))
            .child(self.list(to, palette, window, cx));
        let mut choices = div().flex().flex_col().gap(px(spacing::S)).child(row);
        if self.pair().is_some() {
            let own = self.has_own();
            let said = if own { Key::PairOwn } else { Key::PairShared };
            choices = choices.child(caption(text(said, language), palette));
            if own {
                choices = choices.child(self.forget_button(palette, window, cx));
            }
        }
        choices
    }

    fn forget_button(&self, palette: &Palette, window: &Window, cx: &Context<'_, Self>) -> Div {
        let id = "studio-pair-forget";
        let said = text(Key::PairForget, locale::language(cx));
        let forget = button(id, said, ButtonKind::Secondary, false, palette)
            .role(Role::Button)
            .debug_selector(move || id.to_owned());
        let forget = reachable(
            forget,
            &self.motion.focus.forget,
            radius::MD,
            palette,
            window,
        )
        .on_click(cx.listener(|panel, _, _, cx| panel.forget_pair(cx)));
        div().flex().child(forget)
    }

    /// The pairs that have a transition of their own, each a press away;
    /// `None` without any.
    pub(super) fn pair_list(&self, palette: &Palette, cx: &Context<'_, Self>) -> Option<Div> {
        let language = locale::language(cx);
        let scenes = self.scenes();
        let name = |id| {
            let mut scenes = scenes.iter();
            scenes.find(|(scene, _)| *scene == id).map(|(_, name)| name)
        };
        let pairs = self.service.pair_transitions();
        let mut rows = Vec::new();
        for pair in pairs.iter().take(PAIRS_LISTED) {
            let PairTransition {
                canvas,
                from,
                to,
                transition,
            } = *pair;
            let (Some(from), Some(to)) = (name(from), name(to)) else {
                continue;
            };
            let said = fill(
                Key::PairLine,
                language,
                &[
                    ("from", from),
                    ("to", to),
                    ("canvas", text(canvas_key(canvas), language)),
                    ("transition", &summary(transition, language)),
                ],
            );
            let pair = *pair;
            rows.push(
                caption(said.clone(), palette)
                    .id(("studio-pair", rows.len()))
                    .role(Role::Button)
                    .aria_label(said)
                    .truncate()
                    .cursor_pointer()
                    .on_click(cx.listener(move |panel, _, _, cx| panel.show_pair(pair, cx))),
            );
        }
        (!rows.is_empty()).then(|| {
            let title = text(Key::PairList, language);
            field(
                title,
                div().flex().flex_col().gap(px(spacing::XS)).children(rows),
                FieldMessage::None,
                palette,
            )
            .debug_selector(|| "studio-pairs".to_owned())
        })
    }

    /// The controls of a motion.
    pub(super) fn motion_controls(
        &self,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Vec<Div> {
        let language = locale::language(cx);
        let motion = self.motion_shown();
        let focus = &self.motion.focus;
        let presets = Choice {
            id: "studio-motion-preset",
            name: Key::MotionPreset,
            labels: labels(&MotionPreset::ALL, preset_key, language),
            selected: self.preset_shown(),
            focus: &focus.preset,
            pick: Self::set_preset,
        };
        let easings = List {
            id: "studio-motion-easing",
            name: Key::MotionEasing,
            labels: labels(&EASINGS, easing_key, language),
            selected: easing_index(motion.easing),
            focus: &focus.easing,
            pick: Self::set_easing,
        };
        let mut controls = vec![
            caption(text(Key::MotionHelp, language), palette),
            Self::choice(presets, palette, window, cx),
            self.number(Number::Duration, palette, cx),
            self.number(Number::Delay, palette, cx),
            self.list(easings, palette, window, cx),
        ];
        if matches!(motion.easing, Easing::Curve(_)) {
            controls.push(self.curve_field(palette, language));
        }
        let turns = List {
            id: "studio-motion-turn",
            name: Key::MotionTurn,
            labels: labels(&Turn::ALL, turn_key, language),
            selected: place(&Turn::ALL, &motion.turn),
            focus: &focus.turn,
            pick: |panel, index, cx| {
                if let Some(turn) = Turn::ALL.get(index) {
                    panel.set_motion(|motion| motion.turn = *turn, cx);
                }
            },
        };
        let enter = List {
            id: "studio-motion-enter",
            name: Key::MotionEnter,
            labels: labels(&Passage::ALL, passage_key, language),
            selected: place(&Passage::ALL, &motion.enter),
            focus: &focus.enter,
            pick: |panel, index, cx| {
                if let Some(passage) = Passage::ALL.get(index) {
                    panel.set_motion(|motion| motion.enter = *passage, cx);
                }
            },
        };
        let leave = List {
            id: "studio-motion-leave",
            name: Key::MotionLeave,
            labels: labels(&Passage::ALL, passage_key, language),
            selected: place(&Passage::ALL, &motion.leave),
            focus: &focus.leave,
            pick: |panel, index, cx| {
                if let Some(passage) = Passage::ALL.get(index) {
                    panel.set_motion(|motion| motion.leave = *passage, cx);
                }
            },
        };
        for list in [turns, enter, leave] {
            controls.push(self.list(list, palette, window, cx));
        }
        controls
    }

    fn curve_field(&self, palette: &Palette, language: Language) -> Div {
        let message = if self.motion.curve_refused {
            FieldMessage::Error(text(Key::MotionCurveWrong, language).into())
        } else {
            FieldMessage::Help(text(Key::MotionCurveHelp, language).into())
        };
        let control = div()
            .id("studio-motion-curve")
            .debug_selector(|| "studio-motion-curve".to_owned())
            .child(self.motion.curve.clone());
        field(text(Key::MotionCurve, language), control, message, palette).w_full()
    }
}

/// The place of `one` in `all`.
fn place<T: PartialEq>(all: &[T], one: &T) -> usize {
    all.iter().position(|other| other == one).unwrap_or(0)
}
