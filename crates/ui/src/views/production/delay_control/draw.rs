//! How the Instant Delay panel is drawn: a floating panel with the look of
//! the transition settings, above its button.

use std::rc::Rc;

use gpui::{
    anchored, canvas, deferred, div, point, prelude::*, Anchor, AnyElement, BoxShadow, ClickEvent,
    Context, Div, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseUpEvent, Role, ScrollHandle, SharedString, Stateful, Window,
};
use openrecord_application::ports::instant_delay::DelayCommand;
use openrecord_domain::stream::delay::{DelayUnit, StreamDelay};

use super::super::actions::{Shortcut, DELAY_EMERGENCY, DELAY_RETURN};
use super::super::hotkeys::shown_shortcut;
use super::super::transport::reachable;
use super::panel::{COMMON, KEY_CONTEXT};
use super::words::delay_text;
use super::QuickDelay;
use crate::components::{
    button, chevron, floating_room, ghost_button, icon_button, kept_focus, menu_fill, rim,
    segmented, tooltip, ButtonKind, IconName, OnChange,
};
use crate::locale::{fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{control, font_size, icon_size, line_height, px, radius, spacing};
use crate::views::settings::{delay_slider, DelayScale, STOPS, THUMB};

/// Gap between the button and the panel above it.
const OFFSET: f32 = 4.0;
/// Room kept between the panel and the window's edges.
const MARGIN: f32 = 8.0;
/// Room kept for the transport bar under the panel.
const BAR: f32 = 56.0;
/// Width of the panel: its widest choice fits on one line in French.
pub(super) const WIDTH: f32 = 400.0;
/// Width of the field in seconds.
const FIELD_WIDTH: f32 = 84.0;
/// Width a tick's text is centred in.
const TICK: f32 = 48.0;
/// Scrolls `scroll` until the control this is laid over is inside: for the
/// one the keyboard is on, in a window too small for the whole panel.
pub(super) fn in_view(scroll: &ScrollHandle) -> impl IntoElement {
    let scroll = scroll.clone();
    canvas(
        move |item, window, cx| {
            let view = scroll.bounds();
            let room = px(MARGIN);
            let by = if item.top() - room < view.top() {
                view.top() - item.top() + room
            } else if item.bottom() + room > view.bottom() {
                view.bottom() - item.bottom() - room
            } else {
                return;
            };
            let from = scroll.offset();
            let to = (from.y + by).clamp(-scroll.max_offset().y, px(0.0));
            if (to - from.y).abs() > gpui::px(0.5) {
                scroll.set_offset(point(from.x, to));
                // Nothing asks for a frame while one is drawn.
                window.defer(cx, |window, _| window.refresh());
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

pub(super) fn caption(said: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .text_size(px(font_size::CAPTION))
        .line_height(px(line_height::CAPTION))
        .text_color(palette.text_muted)
        .child(said.into())
}

/// Whether the keyboard is on `focus`.
pub(super) fn on_keyboard(focus: &FocusHandle, window: &Window) -> bool {
    focus.is_focused(window) && window.last_input_was_keyboard()
}

/// The parts every piece of the panel is drawn with.
#[derive(Clone, Copy)]
pub(super) struct Look<'a> {
    pub(super) palette: &'a Palette,
    pub(super) language: Language,
}

impl QuickDelay {
    /// The panel, above the button.
    pub(super) fn render_panel(
        &self,
        palette: &Palette,
        language: Language,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let look = Look { palette, language };
        let room = floating_room(window, MARGIN);
        let shade = BoxShadow::new(px(0.0), px(8.0), palette.shared.drop).blur_radius(px(24.0));
        let title = text(Key::CategoryInstantDelay, language);
        let content = if self.question.is_some() {
            vec![self.question_parts(look, window, cx)]
        } else {
            self.parts(look, window, cx)
        };
        let panel = div()
            .id("delay-panel")
            .role(Role::Group)
            .aria_label(title)
            .debug_selector(|| "delay-panel".to_owned())
            .on_mouse_down_out(cx.listener(|control, _: &MouseDownEvent, window, cx| {
                // A press on the button is left to its click, which closes
                // the panel.
                if !control.button_hovered {
                    control.close_panel(window, cx);
                }
            }))
            .occlude()
            .w(px(WIDTH))
            .max_w(room.width)
            .max_h((room.height - px(BAR)).max(px(control::LG)))
            .overflow_y_scroll()
            .track_scroll(&self.panel.scroll)
            .p(px(spacing::M))
            .rounded(px(radius::MD))
            .bg(menu_fill(palette))
            .border_1()
            .border_color(palette.border)
            .shadow(vec![rim(palette.specular), shade])
            .text_color(palette.text)
            .flex()
            .flex_col()
            .gap(px(spacing::M))
            .child(self.title(title, look, window, cx))
            .children(content)
            .children(self.notice.clone().map(|notice| {
                div()
                    .id("delay-notice")
                    .debug_selector(|| "delay-notice".to_owned())
                    .flex_none()
                    .text_size(px(font_size::CAPTION))
                    .line_height(px(line_height::CAPTION))
                    .text_color(palette.error_text)
                    .role(Role::Alert)
                    .child(notice)
            }));
        div().absolute().top_0().left_0().child(
            deferred(
                anchored()
                    .anchor(Anchor::BottomLeft)
                    .offset(point(px(0.0), px(-OFFSET)))
                    .snap_to_window_with_margin(px(MARGIN))
                    .child(
                        // Around the panel, which is no control itself.
                        div()
                            .key_context(KEY_CONTEXT)
                            .track_focus(&self.panel.focus.root)
                            .on_action(cx.listener(Self::escape))
                            .child(panel),
                    ),
            )
            .with_priority(2),
        )
    }

    fn title(
        &self,
        title: &'static str,
        look: Look<'_>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let name = text(Key::DelayPanelClose, look.language);
        let focus = kept_focus("delay-close-focus", window, cx);
        let close = icon_button("delay-close", IconName::Close, false, look.palette)
            .aria_label(name)
            .debug_selector(|| "delay-close".to_owned())
            .on_click(cx.listener(|control, _: &ClickEvent, window, cx| {
                control.close_panel(window, cx);
            }));
        let close = self.stop(close, &focus, radius::SM, look, window);
        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(font_size::LABEL))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(close)
    }

    /// `element` as a Tab stop kept in view.
    pub(super) fn stop(
        &self,
        element: Stateful<Div>,
        focus: &FocusHandle,
        corner: f32,
        look: Look<'_>,
        window: &Window,
    ) -> Stateful<Div> {
        let shown = on_keyboard(focus, window).then(|| in_view(&self.panel.scroll));
        reachable(element, focus, corner, look.palette, window).children(shown)
    }

    /// The question before a large drop, the safe answer first.
    fn question_parts(
        &self,
        look: Look<'_>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let keep = button(
            "delay-keep",
            text(Key::DelayQuickKeep, look.language),
            ButtonKind::Primary,
            false,
            look.palette,
        )
        .flex_1()
        .debug_selector(|| "delay-keep".to_owned())
        .on_click(cx.listener(|control, _: &ClickEvent, window, cx| control.keep(window, cx)));
        let lower_focus = kept_focus("delay-lower-focus", window, cx);
        let lower = button(
            "delay-lower",
            text(Key::DelayQuickLower, look.language),
            ButtonKind::Secondary,
            false,
            look.palette,
        )
        .flex_1()
        .debug_selector(|| "delay-lower".to_owned())
        .on_click(cx.listener(|control, _: &ClickEvent, window, cx| control.lower(window, cx)));
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(spacing::M))
            .child(
                div()
                    .id("delay-question")
                    .debug_selector(|| "delay-question".to_owned())
                    .role(Role::Alert)
                    .text_size(px(font_size::BODY))
                    .line_height(px(line_height::BODY))
                    .child(self.question_text(look.language).unwrap_or_default()),
            )
            .child(
                div()
                    .flex()
                    .gap(px(spacing::S))
                    .child(self.stop(keep, &self.panel.focus.keep, radius::MD, look, window))
                    .child(self.stop(lower, &lower_focus, radius::MD, look, window)),
            )
            .into_any_element()
    }

    /// Everything the panel has while it asks nothing.
    fn parts(
        &self,
        look: Look<'_>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let mut parts = vec![
            self.value_line(look, window, cx).into_any_element(),
            self.slider(look, window, cx).into_any_element(),
            self.common(look, window, cx).into_any_element(),
            self.apply_to(look, window, cx).into_any_element(),
            self.status(look).into_any_element(),
            self.commands(look, window, cx).into_any_element(),
        ];
        if !self.entries().is_empty() {
            parts.push(self.more(look, window, cx).into_any_element());
        }
        parts
    }

    /// The delay in large, and its field in seconds.
    fn value_line(&self, look: Look<'_>, window: &Window, cx: &Context<'_, Self>) -> Div {
        let value = self.value();
        let shown = if value.is_off() {
            text(Key::DelayQuickPresetOff, look.language).to_owned()
        } else {
            self.words_of(value, look.language)
        };
        let typing = self.panel.field.focus_handle(cx);
        div()
            .flex_none()
            .flex()
            .items_end()
            .gap(px(spacing::M))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .debug_selector(|| "delay-value".to_owned())
                    .text_size(px(font_size::DISPLAY))
                    .line_height(px(line_height::DISPLAY))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(shown),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(spacing::S))
                    .child(
                        div()
                            .debug_selector(|| "delay-field".to_owned())
                            .w(px(FIELD_WIDTH))
                            .child(self.panel.field.clone()),
                    )
                    .child(caption(
                        text(Key::DelayPanelSeconds, look.language),
                        look.palette,
                    ))
                    .children(on_keyboard(&typing, window).then(|| in_view(&self.panel.scroll))),
            )
    }

    /// The slider over its ticks.
    fn slider(&self, look: Look<'_>, window: &Window, cx: &Context<'_, Self>) -> Div {
        let value = self.value();
        let readout: SharedString = self.words_of(value, look.language).into();
        let control = cx.weak_entity();
        // The pointer and the steps of a screen reader come here; the keys
        // are taken before.
        let on_change: OnChange<StreamDelay> = Rc::new(move |next, _, cx| {
            // The control goes away only with its view.
            let dragged = cx.has_active_drag();
            let _ = control.update(cx, |control, cx| {
                // Escape gave the drag up: it chooses nothing more.
                if control.panel.sliding || !dragged {
                    control.draft(next, cx);
                }
            });
        });
        let focus = &self.panel.focus.slider;
        let ringed = on_keyboard(focus, window);
        let slider = delay_slider(
            "delay-slider",
            DelayScale::Stops,
            value,
            readout,
            text(Key::DelayPanelSlider, look.language).into(),
            focus,
            ringed,
            look.palette,
            &on_change,
        );
        // A press on the ticks is no press on the slider.
        let held = div()
            .capture_any_mouse_down(cx.listener(|control, event: &MouseDownEvent, _, cx| {
                if event.button == MouseButton::Left {
                    control.hold(cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|control, _: &MouseUpEvent, _, cx| control.release(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|control, _: &MouseUpEvent, _, cx| control.release(cx)),
            )
            .child(slider);
        let mut ticks = div()
            .relative()
            .h(px(line_height::CAPTION))
            .mx(px(spacing::XS + THUMB / 2.0));
        for seconds in STOPS {
            let delay = StreamDelay::OFF.stepped(i64::from(seconds));
            let tick = if delay.is_off() {
                "0".to_owned()
            } else {
                delay_text(delay, DelayUnit::Seconds, look.language)
            };
            ticks = ticks.child(
                caption(tick, look.palette)
                    .absolute()
                    .left(gpui::relative(DelayScale::Stops.place(delay)))
                    .ml(px(-TICK / 2.0))
                    .w(px(TICK))
                    .text_center()
                    .whitespace_nowrap(),
            );
        }
        div()
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .capture_key_down(Self::choosing(false, cx))
            .child(held)
            .child(ticks)
            .children(ringed.then(|| in_view(&self.panel.scroll)))
    }

    /// What takes the keys that choose a delay before the control does:
    /// the arrows choose, Enter sends.
    fn choosing(
        common: bool,
        cx: &Context<'_, Self>,
    ) -> impl Fn(&KeyDownEvent, &mut Window, &mut gpui::App) + 'static + use<> {
        let control = cx.weak_entity();
        move |event, _, cx| {
            if event.keystroke.modifiers.modified() {
                return;
            }
            let key = event.keystroke.key.as_str();
            let used = control.update(cx, |control, cx| control.choose_by_key(key, common, cx));
            if used.unwrap_or(false) {
                cx.stop_propagation();
            }
        }
    }

    /// Off, 15 s, 30 s, 60 s and 300 s.
    fn common(&self, look: Look<'_>, window: &Window, cx: &Context<'_, Self>) -> Stateful<Div> {
        let labels = COMMON.map(|seconds| {
            SharedString::from(if seconds == 0 {
                text(Key::DelayQuickPresetOff, look.language).to_owned()
            } else {
                fill(
                    Key::DelaySecondsValue,
                    look.language,
                    &[("seconds", &seconds.to_string())],
                )
            })
        });
        let control = cx.weak_entity();
        let on_select: OnChange<usize> = Rc::new(move |index, _, cx| {
            let Some(seconds) = COMMON.get(index) else {
                return;
            };
            let delay = StreamDelay::OFF.stepped(i64::from(*seconds));
            let _ = control.update(cx, |control, cx| control.apply(delay, cx));
        });
        let focus = &self.panel.focus.common;
        let ringed = on_keyboard(focus, window);
        div()
            .id("delay-common-part")
            .relative()
            .flex_none()
            .flex()
            .debug_selector(|| "delay-common".to_owned())
            .on_click(cx.listener(|control, _: &ClickEvent, _, cx| control.press_common(cx)))
            .capture_key_down(Self::choosing(true, cx))
            .child(
                segmented(
                    "delay-common",
                    &labels,
                    self.common_place(),
                    focus,
                    ringed,
                    look.palette,
                    &on_select,
                )
                .aria_label(text(Key::DelayPanelCommon, look.language)),
            )
            .children(ringed.then(|| in_view(&self.panel.scroll)))
    }

    /// What the delay does now, what waits for Enter or what is wrong, and
    /// what there is to know of the stream's channels.
    fn status(&self, look: Look<'_>) -> Div {
        let (said, problem) = self.said(look.language);
        let color = if problem {
            look.palette.error_text
        } else {
            look.palette.text_muted
        };
        let mut status = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(spacing::XS))
            .child(
                caption(said, look.palette)
                    .text_color(color)
                    .id("delay-said")
                    .debug_selector(|| "delay-said".to_owned())
                    .role(if problem { Role::Alert } else { Role::Status }),
            );
        for (index, note) in self.notes(look.language).into_iter().enumerate() {
            status = status.child(
                caption(note, look.palette)
                    .id(("delay-note", index))
                    .role(Role::Alert),
            );
        }
        status
    }

    /// Return to live and Emergency protection.
    fn commands(&self, look: Look<'_>, window: &mut Window, cx: &mut Context<'_, Self>) -> Div {
        div()
            .flex_none()
            .flex()
            .flex_wrap()
            .gap(px(spacing::S))
            .child(self.command(
                "delay-return",
                Key::DelayQuickReturnToLive,
                DELAY_RETURN,
                DelayCommand::ReturnToLive,
                look,
                window,
                cx,
            ))
            .child(self.command(
                "delay-emergency",
                Key::DelayQuickEmergency,
                DELAY_EMERGENCY,
                DelayCommand::EmergencyProtection,
                look,
                window,
                cx,
            ))
    }

    /// A button that sends `command` for all the channels. Its tooltip names
    /// the keys bound to it now (ADR-0248).
    #[allow(clippy::too_many_arguments)] // two buttons, each part named
    fn command(
        &self,
        id: &'static str,
        label: Key,
        shortcut: Shortcut,
        command: DelayCommand,
        look: Look<'_>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let label = text(label, look.language);
        let keys = shown_shortcut(cx, shortcut);
        let focus = kept_focus((id, 0_usize), window, cx);
        let element = button(id, label, ButtonKind::Secondary, false, look.palette)
            .flex_1()
            .px(px(spacing::S))
            .whitespace_nowrap()
            .debug_selector(move || id.to_owned())
            .aria_keyshortcuts(keys.aria)
            .on_click(cx.listener(move |control, _: &ClickEvent, _, cx| {
                control.command_all(command, cx);
            }));
        let element = tooltip(
            element,
            (id, 1_usize),
            format!("{label} ({})", keys.label),
            &focus,
            look.palette,
            window,
            cx,
        );
        self.stop(element, &focus, radius::MD, look, window)
    }

    /// The last part, folded or not.
    fn more(&self, look: Look<'_>, window: &mut Window, cx: &mut Context<'_, Self>) -> Div {
        let open = self.panel.more;
        let color = if open {
            look.palette.accent_text
        } else {
            look.palette.text_muted
        };
        let focus = kept_focus("delay-more-focus", window, cx);
        let label = text(Key::DelayPanelMore, look.language);
        let fold = ghost_button("delay-more", open, false, look.palette)
            .aria_label(label)
            .aria_expanded(open)
            .debug_selector(|| "delay-more".to_owned())
            .child(label)
            .child(chevron(!open, icon_size::SM, color))
            .on_click(cx.listener(|control, _: &ClickEvent, _, cx| control.toggle_more(cx)));
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(
                div()
                    .flex()
                    .child(self.stop(fold, &focus, radius::SM, look, window)),
            )
            .children(open.then(|| self.draw_entries(look.palette, look.language, window, cx)))
    }
}
