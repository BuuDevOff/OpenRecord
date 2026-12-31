//! How the Simple mode list is drawn (TASK.md 6.1z): one block per
//! source, under the heading of its group. The first line holds the
//! source's name, its volume slider and its mute switch; the second its
//! track checkboxes, which wrap when the panel is narrow.

use std::rc::Rc;

use gpui::{
    div, prelude::*, ClickEvent, Context, Div, FontWeight, KeyDownEvent, Render, Role,
    SharedString, Stateful, Toggled, Window,
};
use openrecord_domain::audio_routing::InputId;

use super::simple::{volume_of, Control, Reach, SimpleRoutingView, SourceGroup, SourceRow};
use crate::components::{
    empty_state, focus_ring, icon, slider, toggle, IconName, OnChange, SWITCH_RADIUS,
};
use crate::locale::{self, fill, service_words, text, Key, Language};
use crate::theme::{Appearance, Palette, Percent};
use crate::tokens::{font_size, line_height, px, radius, spacing};

/// Width of the column of source names.
const NAME_WIDTH: f32 = 168.0;
/// Width of a volume slider, its readout included.
const VOLUME_WIDTH: f32 = 260.0;
/// Size of a checkbox.
const BOX: f32 = 18.0;
/// Width of a checkbox's border.
const BOX_BORDER: f32 = 1.0;

impl Render for SimpleRoutingView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        let mut root = div().flex().flex_col().gap(px(spacing::M)).w_full();
        if self.routing.is_none() {
            return root.child(empty_state(
                text(Key::SimpleUnavailable, language),
                service_words(&self.unavailable),
                &palette,
            ));
        }
        if !self.loaded {
            return root.child(empty_state(
                text(Key::MatrixReading, language),
                text(Key::SimpleReadingDetail, language),
                &palette,
            ));
        }
        if self.list.rows.is_empty() {
            root = root.child(empty_state(
                text(Key::SimpleEmpty, language),
                text(Key::SimpleEmptyDetail, language),
                &palette,
            ));
        }
        let rows = self.list.rows.clone();
        let mut group = None;
        for (index, row) in rows.iter().enumerate() {
            if group != Some(row.group) {
                group = Some(row.group);
                root = root.child(group_heading(row.group, language, &palette));
            }
            root = root.child(self.source(index, row, &palette, window, cx));
        }
        if self.list.hidden > 0 {
            let count = self.list.hidden;
            root = root.child(
                div()
                    .text_size(px(font_size::LABEL))
                    .line_height(px(line_height::LABEL))
                    .text_color(palette.text_muted)
                    .child(fill(
                        if count == 1 {
                            Key::SimpleHiddenOne
                        } else {
                            Key::SimpleHiddenMany
                        },
                        language,
                        &[("count", &count.to_string())],
                    )),
            );
        }
        if let Some(error) = &self.error {
            root = root.child(
                div()
                    .id("simple-routing-error")
                    .role(Role::Alert)
                    .text_size(px(font_size::BODY))
                    .text_color(palette.error_text)
                    .child(error.clone()),
            );
        }
        root
    }
}

/// The heading of `group`.
fn group_heading(group: SourceGroup, language: Language, palette: &Palette) -> Stateful<Div> {
    div()
        .id(("simple-group", group as usize))
        .role(Role::Heading)
        .text_size(px(font_size::LABEL))
        .line_height(px(line_height::LABEL))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(palette.text_muted)
        .child(group.title(language))
}

impl SimpleRoutingView {
    /// The block of the source at `index`.
    fn source(
        &mut self,
        index: usize,
        row: &SourceRow,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let input = row.input;
        let name = div()
            .w(px(NAME_WIDTH))
            .flex_none()
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            .text_size(px(font_size::BODY))
            .line_height(px(line_height::BODY))
            .font_weight(FontWeight::MEDIUM)
            .text_color(palette.text)
            .child(row.name.clone());
        let volume = self.volume(index, row, palette, window, cx);
        let mute = self.mute(index, row, palette, window, cx);
        let first = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing::L))
            .child(name)
            .child(volume)
            .child(mute);
        let mut tracks = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(spacing::L))
            .gap_y(px(spacing::S))
            .pl(px(spacing::XS));
        for (column, reach) in row.reach.iter().enumerate() {
            let name = self
                .list
                .tracks
                .get(column)
                .map_or_else(SharedString::default, |track| track.name.clone());
            tracks = tracks.child(self.checkbox(
                (index, column),
                input,
                &row.name,
                name,
                reach,
                palette,
                window,
                cx,
            ));
        }
        div()
            .id(("simple-source", index))
            .debug_selector(move || format!("simple-source-{index}"))
            .role(Role::Group)
            .aria_label(row.name.clone())
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .p(px(spacing::S))
            .rounded(px(radius::MD))
            .border_1()
            .border_color(palette.border)
            .child(first)
            .when(!row.reach.is_empty(), |source| source.child(tracks))
    }

    /// The volume slider of the source at `index`.
    fn volume(
        &mut self,
        index: usize,
        row: &SourceRow,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let input = row.input;
        let focus = self.focus_of(input, Control::Volume, cx);
        let ringed = focus.is_focused(window);
        let view = cx.entity().downgrade();
        let on_change: OnChange<Percent> = Rc::new(move |volume, _, cx| {
            // The view only goes away with its window.
            let _ = view.update(cx, |view, cx| view.set_volume(input, volume, cx));
        });
        let name = SharedString::from(fill(
            Key::SimpleVolumeName,
            locale::language(cx),
            &[("name", row.name.as_ref())],
        ));
        div()
            .id(("simple-volume-box", index))
            .w(px(VOLUME_WIDTH))
            .flex_none()
            .child(
                slider(
                    SharedString::from(format!("simple-volume-{index}")),
                    volume_of(row.gain),
                    &focus,
                    ringed,
                    palette,
                    &on_change,
                    cx,
                )
                .aria_label(name),
            )
    }

    /// The mute switch of the source at `index`.
    fn mute(
        &mut self,
        index: usize,
        row: &SourceRow,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let input = row.input;
        let focus = self.focus_of(input, Control::Mute, cx);
        let muted = row.muted;
        let language = locale::language(cx);
        let mut switch = toggle(("simple-mute", index), muted, palette)
            .debug_selector(move || format!("simple-mute-{index}"))
            .role(Role::Switch)
            .aria_label(SharedString::from(fill(
                Key::SimpleMuteName,
                language,
                &[("name", row.name.as_ref())],
            )))
            .aria_toggled(if muted { Toggled::True } else { Toggled::False })
            .track_focus(&focus)
            .cursor_pointer()
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.toggle_mute(input, cx);
            }));
        if focus.is_focused(window) {
            switch = switch
                .relative()
                .child(focus_ring(SWITCH_RADIUS, 1.0, palette));
        }
        div()
            .flex()
            .items_center()
            .gap(px(spacing::S))
            .child(switch)
            .child(
                div()
                    .text_size(px(font_size::LABEL))
                    .line_height(px(line_height::LABEL))
                    .text_color(palette.text_muted)
                    .child(text(
                        if muted {
                            Key::SimpleMuted
                        } else {
                            Key::SimpleMute
                        },
                        language,
                    )),
            )
    }

    /// The checkbox of the source `input` and one track, at `at` (source
    /// index, track index).
    #[allow(clippy::too_many_arguments)]
    fn checkbox(
        &mut self,
        at: (usize, usize),
        input: InputId,
        source: &SharedString,
        track_name: SharedString,
        reach: &Reach,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let (row, column) = at;
        let track = reach.track;
        let ticked = reach.ticked();
        let editable = reach.editable();
        let mark = check_mark(ticked, editable, palette);
        let language = locale::language(cx);
        let label = match &reach.via {
            Some(bus) => fill(
                Key::SimpleThroughName,
                language,
                &[
                    ("source", source.as_ref()),
                    ("track", track_name.as_ref()),
                    ("bus", bus.as_ref()),
                ],
            ),
            None => fill(
                Key::MatrixCellName,
                language,
                &[("source", source.as_ref()), ("track", track_name.as_ref())],
            ),
        };
        let mut text = div()
            .text_size(px(font_size::LABEL))
            .line_height(px(line_height::LABEL))
            .text_color(if editable {
                palette.text
            } else {
                palette.text_muted
            })
            .child(track_name);
        if let Some(bus) = &reach.via {
            text = text.child(div().text_color(palette.text_muted).child(fill(
                Key::SimpleVia,
                language,
                &[("bus", bus.as_ref())],
            )));
        }
        let mut element = div()
            .id(("simple-track", row * 1024 + column))
            .debug_selector(move || format!("simple-track-{row}-{column}"))
            .role(Role::CheckBox)
            .aria_label(SharedString::from(label))
            .aria_toggled(if ticked {
                Toggled::True
            } else {
                Toggled::False
            })
            .flex()
            .items_center()
            .gap(px(spacing::XS))
            .px(px(spacing::XS))
            .py(px(2.0))
            .rounded(px(radius::SM))
            .child(mark)
            .child(text);
        if editable {
            let focus = self.focus_of(input, Control::Track(track), cx);
            if focus.is_focused(window) {
                element = element
                    .relative()
                    .child(focus_ring(radius::SM, 0.0, palette));
            }
            let hover = palette.raised_hover;
            element = element
                .track_focus(&focus)
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .on_key_down(cx.listener(move |view, event: &KeyDownEvent, _, cx| {
                    let keystroke = &event.keystroke;
                    if keystroke.modifiers.modified() || event.is_held {
                        return;
                    }
                    if matches!(keystroke.key.as_str(), "space" | "enter") {
                        cx.stop_propagation();
                        view.toggle_track(input, track, cx);
                    }
                }))
                .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                    // Space and Return reach the key handler first.
                    if event.is_keyboard() {
                        return;
                    }
                    view.toggle_track(input, track, cx);
                    let focus = view.focus_of(input, Control::Track(track), cx);
                    window.focus(&focus, cx);
                }));
        } else {
            element = element.cursor_default();
        }
        element
    }
}

/// The box of a checkbox: ticked in violet when it can be flipped, in
/// grey when a bus ticks it.
fn check_mark(ticked: bool, editable: bool, palette: &Palette) -> Div {
    let mark = div()
        .flex_none()
        .relative()
        .size(px(BOX))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .border(px(BOX_BORDER));
    if !ticked {
        return mark.bg(palette.well).border_color(palette.control_border);
    }
    let (fill, edge) = if editable {
        (palette.shared.accent, palette.lit_edge)
    } else {
        (palette.text_faint, palette.text_faint)
    };
    mark.bg(fill).border_color(edge).child(icon(
        IconName::Check,
        BOX - 4.0,
        palette.shared.on_accent,
    ))
}
