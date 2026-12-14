//! How the notice and the report are drawn.

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, Role, Stateful};

use super::model::{Notice, Row, RowAction};
use super::RecoveryView;
use crate::components::{
    button, ghost_button, glass_panel, rim, section_header, status_dot, ButtonKind,
};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Height of the notice when its text fits one line.
const NOTICE_HEIGHT: f32 = 40.0;
/// The tallest the list grows before it scrolls, so the tab keeps most of
/// the window.
const LIST_MAX_HEIGHT: f32 = 240.0;
/// Room above a status dot, to sit on the first line of its row.
const DOT_TOP: f32 = 6.0;

impl RecoveryView {
    /// The notice: a dot in its tone, what was found, Review, Check again
    /// and Hide.
    pub(super) fn notice_strip(
        &self,
        notice: &Notice,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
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
                ghost_button("recovery-review", open, false, palette)
                    .role(Role::Button)
                    .aria_label("Review earlier recordings")
                    .aria_expanded(open)
                    .child("Review")
                    .on_click(cx.listener(|view, _, _, cx| view.toggle(cx))),
            )
        } else {
            strip
        };
        let rescanning = self.ui.rescanning;
        let can_rescan = self.ui.can_rescan();
        let rescan = ghost_button("recovery-rescan", false, !can_rescan, palette)
            .role(Role::Button)
            .aria_label("Check the recordings folder again")
            .child(if rescanning {
                "Checking…"
            } else {
                "Check again"
            });
        let rescan = if can_rescan {
            rescan.on_click(cx.listener(|view, _, _, cx| view.rescan(cx)))
        } else {
            rescan
        };
        strip.child(rescan).child(
            ghost_button("recovery-hide", false, false, palette)
                .role(Role::Button)
                .aria_label("Hide until Open Record starts again")
                .child("Hide")
                .on_click(cx.listener(|view, _, _, cx| view.hide(cx))),
        )
    }

    /// The report: a heading, what a repair does, and one row per
    /// recording.
    pub(super) fn report(&self, palette: &Palette, cx: &mut Context<'_, Self>) -> Stateful<Div> {
        let rows = self.ui.rows();
        let waiting = rows
            .iter()
            .filter(|row| row.action.is_some() || row.question.is_some())
            .count();
        let meta = match waiting {
            0 => "Nothing left to do".to_owned(),
            1 => "1 to review".to_owned(),
            count => format!("{count} to review"),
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
            .aria_label("Earlier recordings")
            .flex_none()
            .child(section_header(
                "Earlier recordings",
                Some(meta.into()),
                palette,
            ))
            .child(caption(
                "A repair writes a new copy next to the recording and checks it. The original \
                 stays until you remove it."
                    .to_owned(),
                palette.text_muted,
            ));
        if let Some(refusal) = &self.ui.refusal {
            panel = panel.child(caption(refusal.clone(), palette.error_text));
        }
        if self.ui.busy() {
            panel = panel.child(caption(
                "One step at a time: the other buttons wait for this one to finish.".to_owned(),
                palette.text_faint,
            ));
        }
        let list = div()
            .id("recovery-list")
            .role(Role::List)
            .aria_label("Earlier recordings")
            .flex()
            .flex_col()
            .gap(px(2.0))
            .max_h(px(LIST_MAX_HEIGHT))
            .overflow_y_scroll()
            .children(rows.iter().map(|row| Self::row(row, palette, cx)));
        let panel = panel.child(list);
        // Under the list rather than in it, so the whole question shows
        // however far the list is scrolled.
        match rows
            .iter()
            .find_map(|row| row.question.as_ref().map(|question| (row, question)))
        {
            Some((row, question)) => panel.child(Self::confirmation(
                u64::from(row.key.index),
                question,
                row.enabled,
                palette,
                cx,
            )),
            None => panel,
        }
    }

    /// One recording: its name, where it stands, what the scan found and
    /// its button. It takes the selected fill while its removal is asked.
    fn row(row: &Row, palette: &Palette, cx: &mut Context<'_, Self>) -> Stateful<Div> {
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
                    .child(detail.clone())
            }));
        let main = div()
            .flex()
            .items_start()
            .gap(px(spacing::M))
            .p(px(spacing::S))
            .child(div().pt(px(DOT_TOP)).child(status_dot(row.tone, palette)))
            .child(text)
            .children(Self::row_button(row, palette, cx));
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

    /// The button of a row, if it has one. A disabled button gets no click
    /// handler; the report says why it waits.
    fn row_button(row: &Row, palette: &Palette, cx: &mut Context<'_, Self>) -> Option<AnyElement> {
        let id = u64::from(row.key.index);
        let key = row.key;
        let disabled = !row.enabled;
        let element = match row.action? {
            RowAction::Repair(label) => {
                let button = button(
                    ("recovery-repair", id),
                    label,
                    ButtonKind::Secondary,
                    disabled,
                    palette,
                )
                .aria_label(format!("{label}: {}", row.name));
                if disabled {
                    button
                } else {
                    button.on_click(cx.listener(move |view, _, _, cx| view.repair(key, cx)))
                }
            }
            RowAction::Remove => {
                let button = button(
                    ("recovery-remove", id),
                    "Remove the original…",
                    ButtonKind::Secondary,
                    disabled,
                    palette,
                )
                .aria_label(format!("Remove the original {}", row.name));
                if disabled {
                    button
                } else {
                    button.on_click(cx.listener(move |view, _, _, cx| view.ask_removal(key, cx)))
                }
            }
            RowAction::Working(label) => button(
                ("recovery-working", id),
                label,
                ButtonKind::Secondary,
                true,
                palette,
            ),
        };
        Some(element.into_any_element())
    }

    /// The question asked before an original is removed, at the foot of
    /// the report on the selected fill of its row. Keep comes first;
    /// Escape keeps too.
    fn confirmation(
        id: u64,
        question: &str,
        enabled: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let keep = button(
            ("recovery-keep", id),
            "Keep",
            ButtonKind::Secondary,
            false,
            palette,
        )
        .on_click(cx.listener(|view, _, _, cx| view.keep(cx)));
        let remove = button(
            ("recovery-confirm-remove", id),
            "Remove original",
            ButtonKind::Danger,
            !enabled,
            palette,
        );
        let remove = if enabled {
            remove.on_click(cx.listener(|view, _, _, cx| view.confirm_removal(cx)))
        } else {
            remove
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
