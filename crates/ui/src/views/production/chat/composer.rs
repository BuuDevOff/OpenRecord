//! Writing in the chat (ADR-0444): one card with the channels the message
//! goes to, the emoji button, the field and the button that sends, and what
//! became of the last message under it.

use gpui::{
    canvas, div, prelude::*, BoxShadow, Context, Div, Focusable, Role, SharedString, Stateful,
    Toggled, Window,
};
use openrecord_domain::chat::limits::MAX_OUTGOING_CHARS;

use super::draw::badge;
use super::toolbar::named;
use super::ChatPanel;
use crate::components::{
    focus_ring, icon, icon_button, icon_only_button, tab_stop, ButtonKind, IconName,
};
use crate::locale::{fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, icon_size, px, radius, spacing};

/// The characters left from which the field says how long the message is.
const COUNT_FROM: usize = 100;
/// Height of a channel's button.
const TARGET: f32 = 24.0;

impl ChatPanel {
    /// Where the message goes: a button a channel, or why there is none.
    fn target_buttons(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        if self.targets.is_empty() {
            return div()
                .px(px(spacing::XS))
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_muted)
                .child(text(Key::ChatNoTargets, language));
        }
        let mut row = div().flex().flex_wrap().gap(px(spacing::XS));
        for (index, target) in self.targets.iter().enumerate() {
            let destination = target.destination;
            let label = if target.can_send {
                target.label.clone()
            } else {
                format!("{} · {}", target.label, text(Key::ChatReadOnly, language))
            };
            let on = target.selected;
            let hover = palette.raised_hover;
            let ink = match (target.can_send, on) {
                (false, _) => palette.text_faint,
                (true, true) => palette.text,
                (true, false) => palette.text_muted,
            };
            let glyph = match (target.can_send, on) {
                (false, _) => Some(IconName::Lock),
                (true, true) => Some(IconName::Check),
                (true, false) => None,
            };
            let mut one = div()
                .id(("chat-target", index))
                .debug_selector(move || format!("chat-target-{index}"))
                .role(Role::Button)
                .aria_label(SharedString::from(label))
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .max_w_full()
                .flex()
                .items_center()
                .gap(px(5.0))
                .h(px(TARGET))
                .px(px(6.0))
                .rounded_full()
                .border_1()
                .border_color(if on {
                    palette.shared.accent_edge
                } else {
                    palette.control_border
                })
                .when(on, |one| one.bg(palette.selected))
                .text_size(px(font_size::CAPTION))
                .text_color(ink)
                .child(badge(&target.platform, 14.0))
                .child(
                    div()
                        .min_w(px(0.0))
                        .truncate()
                        .child(target.channel.clone()),
                )
                .children(glyph.map(|glyph| icon(glyph, icon_size::SM, ink)));
            if target.can_send {
                one = one
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_click(
                        cx.listener(move |panel, _, _, cx| panel.toggle_target(destination, cx)),
                    );
                one = tab_stop(
                    one,
                    ("chat-target", index),
                    TARGET / 2.0,
                    palette,
                    window,
                    cx,
                );
            }
            row = row.child(one);
        }
        row
    }

    /// The buttons at the ends of the field: the emoji and sending, which
    /// stands out once something is `typed`.
    fn composer_buttons(
        &self,
        typed: bool,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> (Stateful<Div>, Stateful<Div>) {
        let picking = self.picker.read(cx).is_open();
        let emoji = icon_button("chat-emoji", IconName::Smile, picking, palette)
            .debug_selector(|| "chat-emoji".to_owned())
            .on_click(cx.listener(|panel, _, _, cx| panel.toggle_picker(cx)));
        let emoji = named(
            emoji,
            "chat-emoji",
            text(Key::ChatEmoji, language),
            radius::SM,
            palette,
            window,
            cx,
        );
        let send = icon_only_button(
            "chat-send",
            IconName::Send,
            if typed {
                ButtonKind::Primary
            } else {
                ButtonKind::Secondary
            },
            false,
            palette,
        )
        .debug_selector(|| "chat-send".to_owned())
        .on_click(cx.listener(|panel, _, _, cx| panel.send(cx)));
        let send = named(
            send,
            "chat-send",
            text(Key::ChatSend, language),
            radius::MD,
            palette,
            window,
            cx,
        );
        (emoji, send)
    }

    /// The card, and what became of the last message.
    pub(super) fn composer(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let targets = self.target_buttons(language, palette, window, cx);
        let typed = self.message.read(cx).text().chars().count();
        let field_focus = self.message.focus_handle(cx);
        let focused = field_focus.is_focused(window);
        let count = (typed + COUNT_FROM >= MAX_OUTGOING_CHARS).then(|| {
            let slots = [
                ("count", &*typed.to_string()),
                ("max", &*MAX_OUTGOING_CHARS.to_string()),
            ];
            div()
                .flex_none()
                .text_size(px(font_size::CAPTION))
                .text_color(if typed > MAX_OUTGOING_CHARS {
                    palette.error_text
                } else {
                    palette.text_muted
                })
                .child(fill(Key::ChatCount, language, &slots))
        });
        let (emoji, send) = self.composer_buttons(typed > 0, language, palette, window, cx);
        let shared = palette.shared;
        let bounds = self.composer_bounds.clone();
        let card = div()
            .debug_selector(|| "chat-composer".to_owned())
            .relative()
            .flex()
            .flex_col()
            .gap(px(spacing::XS + 2.0))
            .p(px(6.0))
            .rounded(px(radius::LG))
            .bg(palette.well)
            .border_1()
            .border_color(palette.control_border)
            .when(focused, |card| {
                card.border_color(shared.accent_edge)
                    .shadow(vec![BoxShadow::new(px(0.0), px(0.0), shared.glow)
                        .blur_radius(shared.glow_radius)])
            })
            .child(
                canvas(move |at, _, _| bounds.set(Some(at)), |_, (), _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .child(targets)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::XS))
                    .child(emoji)
                    .child(div().flex_1().min_w(px(0.0)).child(self.message.clone()))
                    .children(count)
                    .child(send),
            )
            .when(focused && window.last_input_was_keyboard(), |card| {
                card.child(focus_ring(radius::LG, 1.0, palette))
            });
        let outcome = self.outcome.as_ref().map(|(lines, ok)| {
            div()
                .id("chat-outcome")
                .debug_selector(|| "chat-outcome".to_owned())
                .role(Role::Status)
                .aria_label(SharedString::from(lines.join(" ")))
                .px(px(spacing::XS))
                .text_size(px(font_size::CAPTION))
                .text_color(if *ok {
                    palette.text_muted
                } else {
                    palette.error_text
                })
                .children(lines.iter().map(|line| div().child(line.clone())))
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(spacing::XS))
            .child(card)
            .children(outcome)
    }
}
