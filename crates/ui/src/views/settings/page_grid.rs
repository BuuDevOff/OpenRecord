//! The columns of a Settings page: its header across the page, then its
//! panels in as many columns as the page has room for, so a wide window
//! is filled and a narrow one is not overrun.
//!
//! The panels keep their order down each column. While it leaves no large
//! hole, the first column holds the first ones and the next column those
//! that follow; otherwise each panel goes to the column with the most
//! room, so no column ends far above the others. The heights are the ones the panels had in the frame
//! before, so the split settles a frame after the page opens. It then
//! stays where it is: a panel that grows under the pointer (a list that
//! opens, a field that says what is wrong) never moves to another
//! column. It is split again when the page has another number of columns
//! or of panels, or when what it reads late leaves a hole far larger than
//! such a panel does.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, AnyElement, App, Window};

use super::rail;
use crate::tokens::{px, spacing, ui_scale};

/// Narrowest a column gets: a label and its control side by side.
const COLUMN_MIN: f32 = 430.0;
/// The most columns a page has.
const COLUMNS_MAX: usize = 4;
/// Widest a page with a single panel grows, so its lines stay readable.
const SINGLE_MAX: f32 = 1100.0;
/// How long after a page opened its columns may still be split again:
/// what a page reads off the UI thread arrives within it.
const SETTLING: Duration = Duration::from_millis(1_500);
/// How much shorter another split must make the page to be taken.
const WORTH: f32 = 24.0;
/// How much shorter the page must get for its panels to leave their
/// order.
const HOLE: f32 = 120.0;

/// The debug names of the columns, for tests.
#[cfg(test)]
pub(super) const COLUMN_TAGS: [&str; COLUMNS_MAX] = [
    "settings-column-0",
    "settings-column-1",
    "settings-column-2",
    "settings-column-3",
];

/// A page being built: a header, then panels.
#[derive(IntoElement, Default)]
pub(super) struct Page {
    /// Across the page, above the columns.
    wide: Vec<AnyElement>,
    panels: Vec<AnyElement>,
    /// Across the page, below the columns.
    foot: Vec<AnyElement>,
    headed: bool,
    max_width: Option<f32>,
}

/// An empty page. The first child is its header, across the page.
pub(super) fn column() -> Page {
    Page::default()
}

impl Page {
    /// The header first, then a panel.
    pub(super) fn child(mut self, child: impl IntoElement) -> Self {
        let child = child.into_any_element();
        if self.headed {
            self.panels.push(child);
        } else {
            self.headed = true;
            self.wide.push(child);
        }
        self
    }

    /// Panels, after those given before.
    pub(super) fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.panels
            .extend(children.into_iter().map(IntoElement::into_any_element));
        self
    }

    /// A line across the page, under its header.
    pub(super) fn wide(mut self, line: impl IntoElement) -> Self {
        self.wide.push(line.into_any_element());
        self
    }

    /// Lines across the page, under its header.
    pub(super) fn wides(mut self, lines: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.wide
            .extend(lines.into_iter().map(IntoElement::into_any_element));
        self
    }

    /// A panel across the page, below the columns: one whose content is as
    /// wide as the page lets it.
    pub(super) fn across(mut self, panel: impl IntoElement) -> Self {
        self.foot.push(panel.into_any_element());
        self
    }

    /// No wider than `width`: a form in one column.
    pub(super) fn narrow(mut self, width: f32) -> Self {
        self.max_width = Some(width);
        self
    }
}

/// How the panels of a page are split, between frames.
struct Split {
    opened: Instant,
    columns: usize,
    panels: usize,
    /// The column of each panel.
    places: Vec<usize>,
}

/// The columns a page `width` wide has for `panels` panels.
fn columns_for(width: f32, panels: usize) -> usize {
    let mut columns = 1;
    while columns < COLUMNS_MAX.min(panels.max(1)) && width >= columns_width(columns + 1) {
        columns += 1;
    }
    columns
}

/// The narrowest page with `columns` columns.
fn columns_width(columns: usize) -> f32 {
    let columns = f32::from(u8::try_from(columns).unwrap_or(u8::MAX));
    columns * COLUMN_MIN + (columns - 1.0) * spacing::L
}

/// `panels` split evenly by their number.
fn even(panels: usize, columns: usize) -> Vec<usize> {
    (0..columns)
        .map(|column| panels / columns + usize::from(column < panels % columns))
        .collect()
}

/// The column of each panel when the columns hold `counts` of them, one
/// after the other.
fn in_order(counts: &[usize]) -> Vec<usize> {
    let held = counts.iter().enumerate();
    held.flat_map(|(column, count)| std::iter::repeat_n(column, *count))
        .collect()
}

/// The heights of `columns` columns whose panels are at `places`.
fn column_heights(heights: &[f32], places: &[usize], columns: usize) -> Vec<f32> {
    let mut tall = vec![0.0_f32; columns];
    for (height, place) in heights.iter().zip(places) {
        if let Some(column) = tall.get_mut(*place) {
            let gap = if *column > 0.0 { spacing::L } else { 0.0 };
            *column += height + gap;
        }
    }
    tall
}

/// The height a page has with its panels at `places`.
fn page_height(heights: &[f32], places: &[usize], columns: usize) -> f32 {
    let tall = column_heights(heights, places, columns);
    tall.into_iter().fold(0.0, f32::max)
}

/// Each panel, the tallest first, in the column with the most room. The
/// columns are then put in the order of their first panels.
fn packed(heights: &[f32], columns: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..heights.len()).collect();
    order.sort_by(|a, b| heights[*b].total_cmp(&heights[*a]));
    let mut places = vec![0; heights.len()];
    let mut tall = vec![0.0_f32; columns];
    for panel in order {
        let shortest = (0..columns).min_by(|a, b| tall[*a].total_cmp(&tall[*b]));
        let column = shortest.unwrap_or_default();
        places[panel] = column;
        tall[column] += heights[panel] + spacing::L;
    }
    let mut met: Vec<usize> = Vec::with_capacity(columns);
    for place in &mut places {
        let known = met.iter().position(|column| column == place);
        *place = known.unwrap_or_else(|| {
            met.push(*place);
            met.len() - 1
        });
    }
    places
}

/// Where `heights` go in `columns` columns: in order, unless that leaves
/// a hole of [`HOLE`] that packing them fills.
fn placed(heights: &[f32], columns: usize) -> Vec<usize> {
    let ordered = in_order(&balanced(heights, columns));
    let packed = packed(heights, columns);
    let gain = page_height(heights, &ordered, columns) - page_height(heights, &packed, columns);
    if gain > HOLE {
        packed
    } else {
        ordered
    }
}

/// The height of the tallest column when `heights` are split by `counts`.
fn tallest(heights: &[f32], counts: &[usize]) -> f32 {
    let mut rest = heights;
    let mut tallest = 0.0_f32;
    for &count in counts {
        let (column, after) = rest.split_at(count.min(rest.len()));
        let gaps = column.iter().skip(1).map(|_| spacing::L).sum::<f32>();
        tallest = tallest.max(column.iter().sum::<f32>() + gaps);
        rest = after;
    }
    tallest
}

/// The split of `heights`, in order, into `columns` columns whose
/// tallest is the shortest, none empty.
fn balanced(heights: &[f32], columns: usize) -> Vec<usize> {
    if columns <= 1 || heights.len() <= columns {
        return even(heights.len(), columns.max(1));
    }
    let mut best = even(heights.len(), columns);
    let mut least = f32::INFINITY;
    for first in 1..=heights.len() + 1 - columns {
        let mut counts = vec![first];
        counts.extend(balanced(&heights[first..], columns - 1));
        let tall = tallest(heights, &counts);
        if tall < least {
            (best, least) = (counts, tall);
        }
    }
    best
}

impl RenderOnce for Page {
    #[allow(clippy::too_many_lines)] // the page, then the measure of its columns
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let count = self.panels.len();
        let page = div()
            .flex()
            .flex_col()
            .gap(px(spacing::L))
            .w_full()
            .min_w_0()
            .children(self.wide);
        if let Some(width) = self.max_width {
            return page
                .max_w(px(width))
                .children(self.panels)
                .children(self.foot);
        }
        if count == 0 {
            return page.children(self.foot);
        }
        // The page fills the window but the rail and the margins.
        let scale = ui_scale();
        let width =
            f32::from(window.viewport_size().width) / scale - rail::WIDTH - spacing::L * 3.0;
        let columns = columns_for(width, count);
        if columns == 1 {
            return page
                .max_w(px(SINGLE_MAX))
                .children(self.panels)
                .children(self.foot);
        }
        let split = window.use_keyed_state("settings-columns", cx, |_, _| Split {
            opened: Instant::now(),
            columns,
            panels: count,
            places: in_order(&even(count, columns)),
        });
        let places = split.update(cx, |split, _| {
            if (split.columns, split.panels) != (columns, count) {
                *split = Split {
                    opened: Instant::now(),
                    columns,
                    panels: count,
                    places: in_order(&even(count, columns)),
                };
            }
            split.places.clone()
        });
        let heights: Rc<std::cell::RefCell<Vec<Vec<f32>>>> =
            Rc::new(std::cell::RefCell::new(vec![Vec::new(); columns]));
        let mut held: Vec<Vec<AnyElement>> = (0..columns).map(|_| Vec::new()).collect();
        for (panel, place) in self.panels.into_iter().zip(&places) {
            held[*place].push(panel);
        }
        let mut row = div()
            .flex()
            .items_start()
            .gap(px(spacing::L))
            .w_full()
            .min_w_0();
        for (index, held) in held.into_iter().enumerate() {
            let heights = Rc::clone(&heights);
            let (split, places) = (split.clone(), places.clone());
            let column = div();
            #[cfg(test)]
            let column = column.debug_selector(|| COLUMN_TAGS[index].to_owned());
            row = row.child(
                column
                    .on_children_prepainted(move |children, window, _| {
                        heights.borrow_mut()[index] = children
                            .iter()
                            .map(|child| f32::from(child.size.height) / scale)
                            .collect();
                        if index + 1 < columns {
                            return;
                        }
                        let mut drawn: Vec<_> = heights
                            .borrow()
                            .iter()
                            .map(|c| c.clone().into_iter())
                            .collect();
                        let all: Vec<f32> = places
                            .iter()
                            .filter_map(|place| drawn[*place].next())
                            .collect();
                        let better = placed(&all, columns);
                        let gain = page_height(&all, &places, columns)
                            - page_height(&all, &better, columns);
                        if gain <= WORTH {
                            return;
                        }
                        let split = split.clone();
                        window.on_next_frame(move |_, cx| {
                            split.update(cx, |split, cx| {
                                if split.panels == all.len()
                                    && (gain > 2.0 * HOLE || split.opened.elapsed() < SETTLING)
                                {
                                    split.places = better;
                                    cx.notify();
                                }
                            });
                        });
                    })
                    .flex()
                    .flex_col()
                    .flex_1()
                    .flex_basis(px(0.0))
                    .min_w_0()
                    .gap(px(spacing::L))
                    .children(held),
            );
        }
        page.child(row).children(self.foot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_has_the_columns_it_has_room_and_panels_for() {
        assert_eq!(columns_for(690.0, 6), 1, "the smallest window");
        assert_eq!(columns_for(1_010.0, 6), 2, "a 1280 window");
        assert_eq!(columns_for(1_650.0, 6), 3, "a 1920 window");
        assert_eq!(columns_for(1_650.0, 2), 2, "never an empty column");
        assert_eq!(columns_for(3_200.0, 9), COLUMNS_MAX);
        assert_eq!(columns_for(1_650.0, 0), 1);
    }

    #[test]
    fn the_panels_leave_their_order_only_to_fill_a_hole() {
        // Close enough in order.
        assert_eq!(placed(&[300.0, 300.0, 300.0, 350.0], 2), [0, 0, 1, 1]);
        // The tallest in the middle: in order, one column would hold it
        // and all that is on one side of it.
        let heights = [500.0, 100.0, 900.0, 100.0, 500.0];
        let places = placed(&heights, 2);
        assert_eq!(places, [0, 1, 1, 1, 0]);
        assert_eq!(
            page_height(&heights, &places, 2),
            1_100.0 + 2.0 * spacing::L
        );
        // Fewer panels than columns, and none.
        assert_eq!(placed(&[500.0], 2), [0]);
        assert_eq!(placed(&[], 3), [] as [usize; 0]);
    }

    #[test]
    fn the_panels_keep_their_order_in_columns_of_like_heights() {
        assert_eq!(balanced(&[100.0, 100.0, 100.0, 300.0], 2), [3, 1]);
        assert_eq!(balanced(&[600.0, 50.0, 50.0, 50.0], 2), [1, 3]);
        assert_eq!(balanced(&[50.0, 50.0], 2), [1, 1]);
        let split = balanced(&[200.0, 100.0, 300.0, 120.0, 80.0, 90.0], 3);
        assert_eq!(split.iter().sum::<usize>(), 6);
        assert!(split.iter().all(|held| *held > 0), "{split:?}");
    }
}
