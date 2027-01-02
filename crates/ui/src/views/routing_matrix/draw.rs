//! How the routing matrix is drawn (TASK.md 6.1a).
//!
//! The grid is four clipped panes over a fixed frame: the corner, the
//! track names along the top, the source names down the left and the
//! crosspoints. Only the crosspoints scroll freely; the top row follows
//! them sideways and the left column up and down, so the names stay in
//! place. Each pane builds only the rows and columns its scrolled view
//! shows. Under the grid, a line says what the cursor's crosspoint does,
//! with buttons for its gain.

use std::ops::Range;

use gpui::{
    canvas, div, prelude::*, ClickEvent, Context, Div, FontWeight, KeyDownEvent, Render, Role,
    ScrollEvent, SharedString, Stateful, Toggled, Window,
};

use super::grid::{
    self, Cell, Crosspoint, GainKey, CELL_HEIGHT, CELL_WIDTH, COLUMN_HEADER, GAIN_STEP_DB,
    ROW_HEADER,
};
use super::RoutingMatrixView;
use crate::components::{empty_state, ghost_button};
use crate::locale::{self, fill, service_words, text, Key, Language};
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, line_height, px, radius, spacing};

/// What the hint under the grid says.
pub(super) const HINT: Key = Key::MatrixHint;

/// The width of the coloured bar over a track's name.
const SWATCH: f32 = 3.0;
/// Size of a connected crosspoint's mark.
const MARK_WIDTH: f32 = 40.0;
const MARK_HEIGHT: f32 = 20.0;
/// Size of the ring that says a source reaches a track through a bus.
const RING: f32 = 8.0;

impl Render for RoutingMatrixView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        let root = div().flex().flex_col().gap(px(spacing::S)).w_full();
        if self.routing.is_none() {
            return root.child(empty_state(
                text(Key::MatrixUnavailable, language),
                service_words(&self.unavailable),
                &palette,
            ));
        }
        if !self.loaded {
            return root.child(empty_state(
                text(Key::MatrixReading, language),
                text(Key::MatrixReadingDetail, language),
                &palette,
            ));
        }
        if self.grid.is_empty() {
            return root.child(empty_state(
                text(Key::MatrixEmpty, language),
                text(Key::MatrixEmptyDetail, language),
                &palette,
            ));
        }
        self.clamp_offset();
        let focused = self.focus.is_focused(window);
        root.child(self.grid_frame(focused, language, &palette, window, cx))
            .children(self.rename_row(language, &palette))
            .child(self.footer(language, &palette, cx))
    }
}

impl RoutingMatrixView {
    /// The grid: its frame, headers and crosspoints.
    fn grid_frame(
        &self,
        focused: bool,
        language: Language,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let rows = self.grid.rows.len();
        let columns = self.grid.columns.len();
        let (content_width, _) = grid::content_size(rows, columns);
        let body_height = grid::body_height(rows);
        // The body is never wider than the window: what the window shows
        // bounds the columns to build, before the body was ever measured.
        // In design pixels, like the cells, at every interface scale.
        let cull_width = crate::tokens::design(window.viewport_size().width);
        let shown_columns = grid::visible(self.offset.0, cull_width, CELL_WIDTH, columns);
        let shown_rows = grid::visible(self.offset.1, body_height, CELL_HEIGHT, rows);
        let cursor = focused.then_some(self.cursor);

        let body_bounds = self.body.clone();
        let measure = canvas(
            move |bounds, _, _| body_bounds.set(Some(bounds)),
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        let mut body = div()
            .absolute()
            .left(px(ROW_HEADER))
            .top(px(COLUMN_HEADER))
            .right(px(0.0))
            .bottom(px(0.0))
            .overflow_hidden()
            .debug_selector(|| "matrix-body".to_owned())
            .child(measure);
        for row in shown_rows.clone() {
            for column in shown_columns.clone() {
                let at = Cell { row, column };
                if let Some(cell) = self.grid.cell(at) {
                    let current = cursor == Some(at);
                    body = body.child(self.crosspoint(at, cell, current, language, palette, cx));
                }
            }
        }

        let [top, left, corner] =
            self.headers(shown_rows, shown_columns, cursor, language, palette, cx);

        div()
            .id("routing-matrix")
            .debug_selector(|| "matrix-grid".to_owned())
            .track_focus(&self.focus)
            .key_context("RoutingMatrix")
            .role(Role::Grid)
            .aria_label(text(Key::MatrixName, language))
            .aria_row_count(rows + 1)
            .aria_column_count(columns + 1)
            .relative()
            .flex_none()
            .w_full()
            // Two for the frame's border.
            .max_w(px(ROW_HEADER + content_width + 2.0))
            .h(px(COLUMN_HEADER + body_height + 2.0))
            .rounded(px(radius::MD))
            .border_1()
            .border_color(if focused {
                palette.focus_ring
            } else {
                palette.border
            })
            .bg(palette.well)
            .overflow_hidden()
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                let keystroke = &event.keystroke;
                let modifiers = keystroke.modifiers;
                if modifiers.alt || modifiers.function {
                    return;
                }
                // F2 renames the cursor's track (ADR-0182).
                if keystroke.key == "f2" && !modifiers.modified() {
                    view.start_rename(view.cursor.column, window, cx);
                    cx.stop_propagation();
                    return;
                }
                let secondary = modifiers.secondary(cx);
                if view.key(
                    &keystroke.key,
                    keystroke.key_char.as_deref(),
                    secondary,
                    modifiers.shift,
                    event.is_held,
                    cx,
                ) {
                    cx.stop_propagation();
                }
            }))
            .on_scroll(cx.listener(|view, event: &ScrollEvent, window, cx| {
                let delta = event.delta.pixel_delta(window.line_height());
                let (mut dx, mut dy) = (-f32::from(delta.x), -f32::from(delta.y));
                // Shift turns the wheel sideways.
                if event.modifiers.shift && dx == 0.0 {
                    (dx, dy) = (dy, 0.0);
                }
                // At an edge the page around the grid scrolls instead.
                if view.scroll_by(dx, dy, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(body)
            .child(top)
            .child(left)
            .child(corner)
    }

    /// The track names along the top, the source names down the left and
    /// the corner between them, for the rows and columns shown.
    fn headers(
        &self,
        shown_rows: Range<usize>,
        shown_columns: Range<usize>,
        cursor: Option<Cell>,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> [Div; 3] {
        let mut top = div()
            .absolute()
            .left(px(ROW_HEADER))
            .top(px(0.0))
            .right(px(0.0))
            .h(px(COLUMN_HEADER))
            .overflow_hidden()
            .bg(palette.panel_strong)
            .border_b_1()
            .border_color(palette.border);
        for column in shown_columns {
            top = top.child(self.column_header(column, cursor, palette, cx));
        }
        let mut left = div()
            .absolute()
            .left(px(0.0))
            .top(px(COLUMN_HEADER))
            .w(px(ROW_HEADER))
            .bottom(px(0.0))
            .overflow_hidden()
            .bg(palette.panel_strong)
            .border_r_1()
            .border_color(palette.border);
        for row in shown_rows {
            left = left.child(self.row_header(row, cursor, palette));
        }
        let corner = div()
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w(px(ROW_HEADER))
            .h(px(COLUMN_HEADER))
            .flex()
            .items_end()
            .px(px(spacing::S))
            .pb(px(spacing::XS))
            .bg(palette.panel_strong)
            .border_r_1()
            .border_b_1()
            .border_color(palette.border)
            .text_size(px(font_size::CAPTION))
            .line_height(px(line_height::CAPTION))
            .text_color(palette.text_faint)
            .child(text(Key::MatrixCorner, language));

        [top, left, corner]
    }

    /// The crosspoint at `at`.
    fn crosspoint(
        &self,
        at: Cell,
        cell: &Crosspoint,
        cursor: bool,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let columns = self.grid.columns.len();
        let (row, column) = (at.row, at.column);
        let source = self.grid.rows[row].name.clone();
        let track = self.grid.columns[column].name.clone();
        let mark = if cell.on {
            let fill = if cell.muted {
                palette.text_faint
            } else {
                palette.shared.accent
            };
            Some(
                div()
                    .w(px(MARK_WIDTH))
                    .h(px(MARK_HEIGHT))
                    .rounded(px(radius::SM))
                    .bg(fill)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(font_size::CAPTION))
                    .line_height(px(line_height::CAPTION))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.shared.on_accent)
                    .children(grid::cell_gain_text(cell.gain)),
            )
        } else if !cell.via.is_empty() {
            Some(
                div()
                    .size(px(RING))
                    .rounded_full()
                    .border_1()
                    .border_color(palette.text_muted),
            )
        } else {
            None
        };
        let hover = palette.raised_hover;
        let mut element = div()
            .id(("matrix-cell", row * columns + column))
            .debug_selector(move || format!("matrix-cell-{row}-{column}"))
            .role(Role::GridCell)
            .aria_label(SharedString::from(fill(
                Key::MatrixCellName,
                language,
                &[("source", source.as_ref()), ("track", track.as_ref())],
            )))
            .aria_value(SharedString::from(cell_state(cell, language)))
            .aria_toggled(if cell.on {
                Toggled::True
            } else {
                Toggled::False
            })
            .aria_row_index(row + 1)
            .aria_column_index(column + 1)
            .absolute()
            .left(px(grid::start(column, CELL_WIDTH) - self.offset.0))
            .top(px(grid::start(row, CELL_HEIGHT) - self.offset.1))
            .w(px(CELL_WIDTH))
            .h(px(CELL_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .border_r_1()
            .border_b_1()
            .border_color(palette.border)
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .children(mark)
            .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                view.set_cursor(at, cx);
                view.toggle(at, cx);
                window.focus(&view.focus, cx);
            }));
        if cursor {
            element = element.aria_active_descendant().child(
                div()
                    .absolute()
                    .top(px(2.0))
                    .left(px(2.0))
                    .right(px(2.0))
                    .bottom(px(2.0))
                    .rounded(px(radius::SM))
                    .border_2()
                    .border_color(palette.focus_ring),
            );
        }
        element
    }

    /// The name of track `column`, under its colour; a double click
    /// renames the track.
    fn column_header(
        &self,
        column: usize,
        cursor: Option<Cell>,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let track = &self.grid.columns[column];
        let current = cursor.is_some_and(|at| at.column == column);
        div()
            .id(("matrix-column", column))
            .debug_selector(move || format!("matrix-column-{column}"))
            .role(Role::ColumnHeader)
            .aria_label(track.name.clone())
            .aria_column_index(column + 1)
            .aria_keyshortcuts("F2")
            .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                if event.click_count() >= 2 {
                    view.start_rename(column, window, cx);
                }
            }))
            .absolute()
            .left(px(grid::start(column, CELL_WIDTH) - self.offset.0))
            .top(px(0.0))
            .w(px(CELL_WIDTH))
            .h_full()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(palette.border)
            .child(div().h(px(SWATCH)).w_full().bg(track.color))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(spacing::XS))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(font_size::CAPTION))
                    .line_height(px(line_height::CAPTION))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if current {
                        palette.text
                    } else {
                        palette.text_muted
                    })
                    .child(track.name.clone()),
            )
    }

    /// The name of source `row`.
    fn row_header(&self, row: usize, cursor: Option<Cell>, palette: &Palette) -> Stateful<Div> {
        let source = &self.grid.rows[row];
        let current = cursor.is_some_and(|at| at.row == row);
        div()
            .id(("matrix-row", row))
            .debug_selector(move || format!("matrix-row-{row}"))
            .role(Role::RowHeader)
            .aria_label(source.name.clone())
            .aria_row_index(row + 1)
            .absolute()
            .left(px(0.0))
            .top(px(grid::start(row, CELL_HEIGHT) - self.offset.1))
            .w_full()
            .h(px(CELL_HEIGHT))
            .flex()
            .items_center()
            .px(px(spacing::S))
            .border_b_1()
            .border_color(palette.border)
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_size(px(font_size::LABEL))
            .line_height(px(line_height::LABEL))
            .text_color(if current {
                palette.text
            } else {
                palette.text_muted
            })
            .child(source.name.clone())
    }

    /// What the cursor's crosspoint does, its gain and mute buttons, the
    /// hint, the monitoring buses that feed what leaves the program, and
    /// the last error.
    fn footer(&self, language: Language, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let at = self.cursor;
        let cell = self.grid.cell(at);
        let on = cell.is_some_and(|c| c.on);
        let said = match (
            self.grid.rows.get(at.row),
            self.grid.columns.get(at.column),
            cell,
        ) {
            (Some(row), Some(column), Some(cell)) => fill(
                Key::MatrixSaid,
                language,
                &[
                    ("source", row.name.as_ref()),
                    ("track", column.name.as_ref()),
                    ("state", cell_state(cell, language).as_str()),
                ],
            ),
            _ => String::new(),
        };
        let gain_button = |id: &'static str, label: &'static str, change: GainKey| {
            let button = ghost_button(id, false, !on, palette)
                .debug_selector(move || id.to_owned())
                .role(Role::Button)
                .aria_label(text(
                    match change {
                        GainKey::Unity => Key::MatrixGainReset,
                        GainKey::Step(step) if step > 0.0 => Key::MatrixGainRaise,
                        GainKey::Step(_) => Key::MatrixGainLower,
                    },
                    language,
                ))
                .child(label);
            if on {
                button.on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                    view.gain_key(view.cursor, change, false, cx);
                }))
            } else {
                button
            }
        };
        let muted = cell.is_some_and(|c| c.on && c.muted);
        let hint = format!(
            "{} {}",
            text(HINT, language),
            text(Key::MatrixMuteHint, language)
        );
        let caption = |text: SharedString, color| {
            div()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(color)
                .child(text)
        };
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XS))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::S))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(font_size::LABEL))
                            .line_height(px(line_height::LABEL))
                            .text_color(palette.text)
                            .debug_selector(|| "matrix-said".to_owned())
                            .child(said),
                    )
                    .child(gain_button(
                        "matrix-gain-down",
                        "\u{2212}1 dB",
                        GainKey::Step(-GAIN_STEP_DB),
                    ))
                    .child(gain_button(
                        "matrix-gain-up",
                        "+1 dB",
                        GainKey::Step(GAIN_STEP_DB),
                    ))
                    .child(gain_button("matrix-gain-unity", "0 dB", GainKey::Unity))
                    .child(Self::mute_button(on, muted, language, palette, cx)),
            )
            .child(caption(hint.into(), palette.text_faint))
            .children(self.grid.leaks.iter().enumerate().map(|(index, leak)| {
                caption(leak.sentence(language).into(), palette.error_text)
                    .debug_selector(move || format!("matrix-leak-{index}"))
            }))
            .children(
                self.error
                    .clone()
                    .map(|error| caption(error, palette.error_text)),
            )
    }

    /// The button that mutes or unmutes the cursor's crosspoint, when it
    /// is connected.
    fn mute_button(
        on: bool,
        muted: bool,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let (label, name) = if muted {
            (Key::MatrixUnmute, Key::MatrixUnmuteName)
        } else {
            (Key::MatrixMute, Key::MatrixMuteName)
        };
        let button = ghost_button("matrix-mute", muted, !on, palette)
            .debug_selector(|| "matrix-mute".to_owned())
            .role(Role::Button)
            .aria_label(text(name, language))
            .aria_toggled(if muted { Toggled::True } else { Toggled::False })
            .child(text(label, language));
        if on {
            button.on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                view.toggle_mute(view.cursor, cx);
                window.focus(&view.focus, cx);
            }))
        } else {
            button
        }
    }
}

/// What a crosspoint does, in words of `language`.
pub(super) fn cell_state(cell: &Crosspoint, language: Language) -> String {
    let gain = grid::gain_text_in(cell.gain, language);
    match (cell.on, cell.muted, cell.via.is_empty()) {
        (true, false, _) => fill(Key::MatrixConnected, language, &[("gain", gain.as_str())]),
        (true, true, _) => fill(
            Key::MatrixConnectedMuted,
            language,
            &[("gain", gain.as_str())],
        ),
        (false, _, true) => text(Key::MatrixNotConnected, language).to_owned(),
        (false, _, false) => fill(Key::MatrixThrough, language, &[("bus", cell.via.as_ref())]),
    }
}
