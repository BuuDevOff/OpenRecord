//! How the animation of the item inspected is drawn.

use std::rc::Rc;

use gpui::{
    div, prelude::*, relative, ClickEvent, Context, Div, FocusHandle, KeyDownEvent, Role,
    SharedString, Stateful, Toggled, Window,
};
use openrecord_domain::scene::Timeline;
use openrecord_domain::studio::Easing;

use super::super::super::transport::reachable;
use super::{AnimationEditor, Number, EASINGS};
use crate::components::{
    button, choice, field, focus_ring, toggle, ButtonKind, FieldMessage, OnChange,
};
use crate::locale::{self, say_with, text, Key, Sentence};
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, px, radius, spacing};

/// Width of a number field: three of them side by side.
const NUMBER_WIDTH: f32 = 96.0;
/// Height of the line of time, and size of a key on it.
const LINE_HEIGHT: f32 = 28.0;
const KEY_WIDTH: f32 = 10.0;

fn caption(said: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .text_size(px(font_size::CAPTION))
        .text_color(palette.text_muted)
        .child(said.into())
}

fn ringed(focus: &FocusHandle, window: &Window) -> bool {
    focus.is_focused(window) && window.last_input_was_keyboard()
}

impl AnimationEditor {
    fn command(
        id: &'static str,
        label: Key,
        focus: &FocusHandle,
        palette: &Palette,
        window: &Window,
        cx: &Context<'_, Self>,
        run: fn(&mut Self, &mut Context<'_, Self>),
    ) -> Stateful<Div> {
        let said = text(label, locale::language(cx));
        let command = button(id, said, ButtonKind::Secondary, false, palette)
            .role(Role::Button)
            .debug_selector(move || id.to_owned());
        reachable(command, focus, radius::MD, palette, window)
            .on_click(cx.listener(move |editor, _: &ClickEvent, _, cx| run(editor, cx)))
    }

    /// The keys where their times are, the chosen one lit.
    fn time_line(
        &self,
        line: &Timeline,
        palette: &Palette,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> Stateful<Div> {
        let count = line.keys.len();
        let mut bar = div()
            .id("animation-keys")
            .debug_selector(|| "animation-keys".to_owned())
            .track_focus(&self.focus.keys)
            .role(Role::RadioGroup)
            .aria_label(text(Key::AnimationKeys, locale::language(cx)))
            .relative()
            .flex_none()
            .w_full()
            .h(px(LINE_HEIGHT))
            .rounded(px(radius::MD))
            .bg(palette.well)
            .border_1()
            .border_color(palette.control_border)
            .on_key_down(cx.listener(move |editor, event: &KeyDownEvent, _, cx| {
                let next = match event.keystroke.key.as_str() {
                    "left" | "up" => editor.chosen.saturating_sub(1),
                    "right" | "down" => (editor.chosen + 1).min(count.saturating_sub(1)),
                    "home" => 0,
                    "end" => count.saturating_sub(1),
                    _ => return,
                };
                cx.stop_propagation();
                editor.choose(next, cx);
            }));
        for (index, key) in line.keys.iter().enumerate() {
            let chosen = index == self.chosen;
            #[allow(clippy::cast_precision_loss)] // ten minutes at most
            let at = key.at_ms as f32 / line.length_ms.max(1) as f32;
            let name = say_with(Key::AnimationKeyAt, &[("ms", &key.at_ms.to_string())]);
            // The last key stays in the line: its left side is at its time.
            bar = bar.child(
                div()
                    .id(("animation-key", index))
                    .debug_selector(move || format!("animation-key-{index}"))
                    .role(Role::RadioButton)
                    .aria_label(name)
                    .aria_toggled(Toggled::from(chosen))
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(at * 0.96))
                    .w(px(KEY_WIDTH))
                    .rounded(px(radius::SM))
                    .cursor_pointer()
                    .bg(if chosen {
                        palette.shared.accent
                    } else {
                        palette.text_muted
                    })
                    .on_click(cx.listener(move |editor, _: &ClickEvent, _, cx| {
                        editor.choose(index, cx);
                    })),
            );
        }
        if ringed(&self.focus.keys, window) {
            bar = bar.child(focus_ring(radius::MD, 1.0, palette));
        }
        bar
    }

    fn number(&self, number: Number, palette: &Palette, cx: &Context<'_, Self>) -> Div {
        let name = text(number.label(), locale::language(cx));
        let id = format!("animation-{number:?}");
        let control = div()
            .debug_selector(move || id)
            .w(px(NUMBER_WIDTH))
            .child(self.input(number).clone());
        field(name, control, FieldMessage::None, palette)
    }

    fn speed(
        &self,
        line: &Timeline,
        palette: &Palette,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let labels: Vec<SharedString> = EASINGS
            .iter()
            .map(|easing| {
                let key = match easing {
                    Easing::Linear => Key::MotionEasingLinear,
                    Easing::In => Key::MotionEasingIn,
                    Easing::Out => Key::MotionEasingOut,
                    Easing::InOut | Easing::Curve(_) => Key::MotionEasingInOut,
                };
                text(key, language).into()
            })
            .collect();
        let mut easings = EASINGS.iter();
        let selected = easings
            .position(|easing| *easing == line.easing)
            .unwrap_or(EASINGS.len());
        let editor = cx.weak_entity();
        let on_select: OnChange<usize> = Rc::new(move |index, _, cx| {
            // The editor goes away only with the inspector.
            let _ = editor.update(cx, |editor, cx| {
                if let Some(easing) = EASINGS.get(index) {
                    editor.change(|line| line.easing = *easing, cx);
                }
            });
        });
        let focus = &self.focus.easing;
        let name = text(Key::MotionEasing, language);
        let ring = ringed(focus, window);
        let control = choice(
            "animation-easing",
            &labels,
            selected,
            focus,
            ring,
            palette,
            &on_select,
        )
        .aria_label(name);
        field(name, control, FieldMessage::None, palette)
    }

    #[allow(clippy::too_many_arguments)]
    fn switch(
        id: &'static str,
        label: Key,
        on: bool,
        focus: &FocusHandle,
        palette: &Palette,
        window: &Window,
        cx: &Context<'_, Self>,
        flip: fn(&mut Timeline),
    ) -> Div {
        let said = text(label, locale::language(cx));
        let control = toggle(id, on, palette)
            .debug_selector(move || id.to_owned())
            .role(Role::Switch)
            .aria_label(said)
            .aria_toggled(Toggled::from(on));
        let control = reachable(control, focus, radius::MD, palette, window)
            .on_click(cx.listener(move |editor, _: &ClickEvent, _, cx| editor.change(flip, cx)));
        div()
            .flex()
            .items_center()
            .gap(px(spacing::S))
            .child(control)
            .child(caption(said, palette))
    }

    /// The animation of an item that has one.
    fn controls(
        &self,
        line: &Timeline,
        palette: &Palette,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> Vec<Div> {
        let row = || div().flex().flex_wrap().gap(px(spacing::S));
        let focus = &self.focus;
        let command = |id, label, focus: &FocusHandle, run| {
            Self::command(id, label, focus, palette, window, cx, run)
        };
        let commands = row()
            .child(command(
                "animation-play",
                Key::AnimationPlay,
                &focus.play,
                |editor, cx| editor.play(true, cx),
            ))
            .child(command(
                "animation-add",
                Key::AnimationAddKey,
                &focus.add,
                Self::add_key,
            ));
        let numbers = self.numbers();
        let mut parts = vec![commands];
        if !line.keys.is_empty() {
            parts.push(div().child(self.time_line(line, palette, window, cx)));
            let of_key = numbers.iter().filter(|number| **number != Number::Length);
            parts.push(row().children(of_key.map(|number| self.number(*number, palette, cx))));
            parts.push(caption(
                text(Key::AnimationHelp, locale::language(cx)),
                palette,
            ));
            parts.push(row().child(command(
                "animation-remove",
                Key::AnimationRemoveKey,
                &focus.remove,
                Self::remove_key,
            )));
        }
        parts.push(row().child(self.number(Number::Length, palette, cx)));
        parts.push(self.speed(line, palette, window, cx));
        parts.push(Self::switch(
            "animation-on-start",
            Key::AnimationOnStart,
            line.on_start,
            &focus.on_start,
            palette,
            window,
            cx,
            |line| line.on_start = !line.on_start,
        ));
        parts.push(Self::switch(
            "animation-repeats",
            Key::AnimationRepeats,
            line.repeats,
            &focus.repeats,
            palette,
            window,
            cx,
            |line| line.repeats = !line.repeats,
        ));
        parts.push(row().child(command(
            "animation-clear",
            Key::AnimationClear,
            &focus.clear,
            |editor, cx| {
                editor.start_over();
                editor.set(None, cx);
            },
        )));
        parts
    }
}

impl Render for AnimationEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        self.wire_window(window, cx);
        let language = locale::language(cx);
        let mut panel = div()
            .id("inspector-animation")
            .debug_selector(|| "inspector-animation".to_owned())
            .role(Role::Group)
            .aria_label(text(Key::AnimationTitle, language))
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(spacing::S))
            .child(caption(text(Key::AnimationTitle, language), &palette));
        panel = match self.line() {
            Some(line) => panel.children(self.controls(line, &palette, window, cx)),
            None => panel.child(div().flex().child(Self::command(
                "animation-add",
                Key::AnimationAdd,
                &self.focus.add,
                &palette,
                window,
                cx,
                Self::add_key,
            ))),
        };
        panel.children(self.notice.as_ref().map(Sentence::said).map(|said| {
            caption(said, &palette)
                .id("animation-notice")
                .debug_selector(|| "animation-notice".to_owned())
                .text_color(palette.error_text)
                .role(Role::Alert)
        }))
    }
}
