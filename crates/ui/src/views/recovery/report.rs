//! How the notice and the report are drawn.

use gpui::{
    div, prelude::*, AnyElement, Context, Div, FocusHandle, FontWeight, Role, Stateful, Window,
};

use super::model::{Notice, Row, RowAction};
use super::RecoveryView;
use crate::components::{
    button, focus_ring, ghost_button, glass_panel, rim, section_header, status_dot, ButtonKind,
};
use crate::locale::{fill, service_words, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Height of the notice when its text fits one line.
const NOTICE_HEIGHT: f32 = 40.0;
/// The tallest the list grows before it scrolls, so the tab keeps most of
/// the window.
const LIST_MAX_HEIGHT: f32 = 240.0;
/// Room above a status dot, to sit on the first line of its row.
const DOT_TOP: f32 = 6.0;

/// What a control needs to draw its focus ring: whether the keyboard
/// moved the focus last, the window that knows where the focus is, and
/// the palette.
pub(super) struct Ring<'a> {
    pub(super) keyboard: bool,
    pub(super) window: &'a Window,
    pub(super) palette: &'a Palette,
    /// The language the notice and the report speak.
    pub(super) language: Language,
}

impl Ring<'_> {
    /// `element` as a Tab stop tracking `focus`, with the focus ring while
    /// the keyboard moved the focus to it. `radius` is its corner radius.
    fn on(&self, element: Stateful<Div>, focus: &FocusHandle, radius: f32) -> Stateful<Div> {
        let element = element.relative().track_focus(focus);
        if self.keyboard && focus.is_focused(self.window) {
            element.child(focus_ring(radius, 1.0, self.palette))
        } else {
            element
        }
    }
}

impl RecoveryView {
    /// The notice: a dot in its tone, what was found, Review, Check again
    /// and Hide.
    pub(super) fn notice_strip(
        &self,
        notice: &Notice,
        ring: &Ring<'_>,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let palette = ring.palette;
        let language = ring.language;
        let open = self.ui.open;
        let strip = div()
            .id("recovery-notice")
            .role(Role::Status)
            .aria_label(notice.text.clone())
            .flex()
            .items_center()
            .gap(px(spacing::S))
            .min_h(px(NOTICE_HEIGHT))
            .py(px(spacing::XS))
            .pl(px(spacing::M))
            .pr(px(spacing::XS + 2.0))
            .rounded(px(radius::MD))
            .bg(palette.panel)
            .border_1()
            .border_color(palette.border)
            .shadow(vec![rim(palette.specular)])
            .child(status_dot(notice.tone, palette))
            .child(div().flex_1().min_w_0().child(notice.text.clone()));
        let strip = if notice.review {
            strip.child(
                ring.on(
                    ghost_button("recovery-review", open, false, palette),
                    &self.stops.review,
                    radius::SM,
                )
                .role(Role::Button)
                .aria_label(text(Key::RecoveryReviewName, language))
                .aria_expanded(open)
                .child(text(Key::RecoveryReview, language))
                .on_click(cx.listener(|view, _, _, cx| view.toggle(cx))),
            )
        } else {
            strip
        };
        let rescanning = self.ui.rescanning;
        let can_rescan = self.ui.can_rescan();
        let rescan = ghost_button("recovery-rescan", false, !can_rescan, palette)
            .role(Role::Button)
            .aria_label(text(Key::RecoveryRescanName, language))
            .child(text(
                if rescanning {
                    Key::RecoveryChecking
                } else {
                    Key::RecoveryCheckAgain
                },
                language,
            ));
        let rescan = if can_rescan {
            rescan.on_click(cx.listener(|view, _, _, cx| view.rescan(cx)))
        } else {
            rescan
        };
        strip
            .child(ring.on(rescan, &self.stops.rescan, radius::SM))
            .child(
                ring.on(
                    ghost_button("recovery-hide", false, false, palette),
                    &self.stops.hide,
                    radius::SM,
                )
                .role(Role::Button)
                .aria_label(text(Key::RecoveryHideName, language))
                .child(text(Key::RecoveryHide, language))
                .on_click(cx.listener(|view, _, _, cx| view.hide(cx))),
            )
    }

    /// The report: a heading, what a repair does, and one row per
    /// recording.
    pub(super) fn report(&self, ring: &Ring<'_>, cx: &mut Context<'_, Self>) -> Stateful<Div> {
        let palette = ring.palette;
        let language = ring.language;
        let rows = self.ui.rows(language);
        let waiting = rows
            .iter()
            .filter(|row| row.action.is_some() || row.question.is_some())
            .count();
        let meta = match waiting {
            0 => text(Key::RecoveryNothingLeft, language).to_owned(),
            count => fill(
                Key::RecoveryToReview,
                language,
                &[("count", &count.to_string())],
            ),
        };
        let caption = |text: String, color| {
            div()
                .text_size(px(font_size::CAPTION))
                .text_color(color)
                .child(text)
        };
        let mut panel = glass_panel(palette)
            .id("recovery-report")
            .role(Role::Dialog)
            .aria_label(text(Key::RecoveryTitle, language))
            .flex_none()
            .child(section_header(
                text(Key::RecoveryTitle, language),
                Some(meta.into()),
                palette,
            ))
            .child(caption(
                text(Key::RecoveryExplain, language).to_owned(),
                palette.text_muted,
            ));
        if let Some(refusal) = self.ui.refusal(language) {
            panel = panel.child(caption(refusal, palette.error_text));
        }
        if self.ui.busy() {
            panel = panel.child(caption(
                text(Key::RecoveryOneStep, language).to_owned(),
                palette.text_faint,
            ));
        }
        let list = div()
            .id("recovery-list")
            .role(Role::List)
            .aria_label(text(Key::RecoveryTitle, language))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .max_h(px(LIST_MAX_HEIGHT))
            .overflow_y_scroll()
            .children(rows.iter().enumerate().map(|(place, row)| {
                let stops = [
                    self.stops.rows.get(place),
                    self.stops.alternatives.get(place),
                    self.stops.extras.get(place),
                ];
                Self::row(row, stops, ring, cx)
            }));
        let panel = panel.child(list);
        // Under the list rather than in it, so the whole question shows
        // however far the list is scrolled.
        match rows
            .iter()
            .find_map(|row| row.question.as_ref().map(|question| (row, question)))
        {
            Some((row, question)) => panel.child(self.confirmation(
                (u64::from(row.key.index), row.dismissing),
                question,
                row.enabled,
                ring,
                cx,
            )),
            None => panel,
        }
    }

    /// One recording: its name, where it stands, what the scan found and
    /// its buttons, Tab stops on `stops` in their order. It takes the
    /// selected fill while a question about it is asked.
    fn row(
        row: &Row,
        stops: [Option<&FocusHandle>; 3],
        ring: &Ring<'_>,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let palette = ring.palette;
        let id = u64::from(row.key.index);
        let asking = row.question.is_some();
        // Faint text is too light on the selected fill.
        let detail_color = if asking {
            palette.text_muted
        } else {
            palette.text_faint
        };
        let text = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .truncate()
                    .child(row.name.clone()),
            )
            .child(
                div()
                    .text_color(palette.text_muted)
                    .child(row.state.clone()),
            )
            .children(row.details.iter().map(|detail| {
                div()
                    .text_size(px(font_size::CAPTION))
                    .text_color(detail_color)
                    .child(service_words(detail))
            }));
        let main = div()
            .flex()
            .items_start()
            .gap(px(spacing::M))
            .p(px(spacing::S))
            .child(div().pt(px(DOT_TOP)).child(status_dot(row.tone, palette)))
            .child(text)
            .children(
                [row.action, row.alternative, row.extra]
                    .into_iter()
                    .zip(stops)
                    .filter_map(|(action, stop)| {
                        action.map(|action| Self::row_button(row, action, stop, ring, cx))
                    }),
            );
        let item = div()
            .id(("recovery-row", id))
            .role(Role::ListItem)
            .aria_label(row.name.clone())
            .flex()
            .flex_col()
            .rounded(px(radius::MD))
            .child(main);
        if asking {
            item.bg(palette.selected)
        } else {
            let hover = palette.raised;
            item.hover(move |style| style.bg(hover))
        }
    }

    /// A button of a row doing `action`, a Tab stop on `stop`. A disabled
    /// button gets no click handler; the report says why it waits.
    fn row_button(
        row: &Row,
        action: RowAction,
        stop: Option<&FocusHandle>,
        ring: &Ring<'_>,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let palette = ring.palette;
        let language = ring.language;
        let id = u64::from(row.key.index);
        let key = row.key;
        let disabled = !row.enabled;
        let named = |key| fill(key, language, &[("name", &row.name)]);
        let (name, label, aria) = match action {
            RowAction::Repair(label) => {
                let label = text(label, language);
                (
                    "recovery-repair",
                    label,
                    fill(
                        Key::RecoveryActionName,
                        language,
                        &[("action", label), ("name", &row.name)],
                    ),
                )
            }
            RowAction::Remove => (
                "recovery-remove",
                text(Key::RecoveryRemoveOriginalAsk, language),
                named(Key::RecoveryRemoveOriginalName),
            ),
            RowAction::Keep => (
                "recovery-keep-as-is",
                text(Key::RecoveryKeepAsIs, language),
                named(Key::RecoveryKeepAsIsName),
            ),
            RowAction::RepairConfirmed => (
                "recovery-repair-confirmed",
                text(Key::RecoveryCopyConfirmed, language),
                named(Key::RecoveryCopyConfirmedName),
            ),
            RowAction::Dismiss => (
                "recovery-dismiss",
                text(Key::RecoveryDismissAsk, language),
                named(Key::RecoveryDismissName),
            ),
            RowAction::Working(label) => {
                let label = text(label, language);
                ("recovery-working", label, label.to_owned())
            }
        };
        let working = matches!(action, RowAction::Working(_));
        let element = button(
            (name, id),
            label,
            ButtonKind::Secondary,
            disabled || working,
            palette,
        );
        let element = if working {
            element
        } else {
            element.aria_label(aria)
        };
        let element = if disabled {
            element
        } else {
            match action {
                RowAction::Repair(_) => {
                    element.on_click(cx.listener(move |view, _, _, cx| view.repair(key, cx)))
                }
                RowAction::Remove => element.on_click(
                    cx.listener(move |view, _, window, cx| view.ask_removal(key, window, cx)),
                ),
                RowAction::Keep => {
                    element.on_click(cx.listener(move |view, _, _, cx| view.keep_as_is(key, cx)))
                }
                RowAction::RepairConfirmed => element
                    .on_click(cx.listener(move |view, _, _, cx| view.repair_confirmed(key, cx))),
                RowAction::Dismiss => element.on_click(
                    cx.listener(move |view, _, window, cx| view.ask_dismissal(key, window, cx)),
                ),
                RowAction::Working(_) => element,
            }
        };
        let element = match stop {
            Some(stop) => ring.on(element, stop, radius::MD),
            None => element,
        };
        element.into_any_element()
    }

    /// The question asked before an original is removed, or before a
    /// recording is dismissed, at the foot of the report on the selected
    /// fill of its row. Keep comes first; Escape keeps too.
    fn confirmation(
        &self,
        (id, dismissing): (u64, bool),
        question: &str,
        enabled: bool,
        ring: &Ring<'_>,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let palette = ring.palette;
        let language = ring.language;
        let keep = ring
            .on(
                button(
                    ("recovery-keep", id),
                    text(
                        if dismissing {
                            Key::RecoveryKeepListed
                        } else {
                            Key::RecoveryKeep
                        },
                        language,
                    ),
                    ButtonKind::Secondary,
                    false,
                    palette,
                ),
                &self.stops.keep,
                radius::MD,
            )
            .on_click(cx.listener(|view, _, window, cx| view.keep(window, cx)));
        let remove = if dismissing {
            ring.on(
                button(
                    ("recovery-confirm-dismiss", id),
                    text(Key::RecoveryDismiss, language),
                    ButtonKind::Primary,
                    !enabled,
                    palette,
                ),
                &self.stops.remove,
                radius::MD,
            )
        } else {
            ring.on(
                button(
                    ("recovery-confirm-remove", id),
                    text(Key::RecoveryRemoveOriginal, language),
                    ButtonKind::Danger,
                    !enabled,
                    palette,
                ),
                &self.stops.remove,
                radius::MD,
            )
        };
        let remove = match (enabled, dismissing) {
            (false, _) => remove,
            (true, true) => remove
                .on_click(cx.listener(|view, _, window, cx| view.confirm_dismissal(window, cx))),
            (true, false) => {
                remove.on_click(cx.listener(|view, _, window, cx| view.confirm_removal(window, cx)))
            }
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::M))
            .p(px(spacing::M))
            .rounded(px(radius::MD))
            .bg(palette.selected)
            .child(
                div()
                    .id(("recovery-question", id))
                    .role(Role::Alert)
                    .flex_1()
                    .min_w_0()
                    .child(question.to_owned()),
            )
            .child(keep)
            .child(remove)
    }
}
