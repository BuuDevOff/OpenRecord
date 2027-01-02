//! The routing matrix as the view draws it (TASK.md 6.1a): what each
//! crosspoint shows, where the cursor goes on a key, and which part of
//! the grid a scrolled viewport shows.
//!
//! Nothing here draws or talks to the routing service, so it is tested on
//! its own. Sizes are logical pixels.

use std::ops::Range;

use gpui::{Hsla, SharedString};
use openrecord_domain::audio_routing::limits::MAX_GAIN;
use openrecord_domain::audio_routing::{InputId, Rgb, RoutingDocument};
use openrecord_domain::ids::AudioTrackId;

use super::separation::{leaks, Leak};
use crate::locale::{current, measured, Language};

/// Width of the column of source names.
pub const ROW_HEADER: f32 = 168.0;
/// Height of the row of track names.
pub const COLUMN_HEADER: f32 = 44.0;
/// Width of a crosspoint.
pub const CELL_WIDTH: f32 = 88.0;
/// Height of a crosspoint.
pub const CELL_HEIGHT: f32 = 32.0;
/// Tallest the grid's body grows before it scrolls: ten rows.
pub const MAX_BODY_HEIGHT: f32 = 10.0 * CELL_HEIGHT;

/// Step of the gain keys, in decibels.
pub const GAIN_STEP_DB: f32 = 1.0;
/// Below this a crosspoint's gain steps down to silence, in decibels.
pub const FLOOR_DB: f32 = -60.0;

/// A source: one row.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The input.
    pub input: InputId,
    /// Its name.
    pub name: SharedString,
}

/// A track: one column.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    /// The track.
    pub track: AudioTrackId,
    /// Its name.
    pub name: SharedString,
    /// Its colour.
    pub color: Hsla,
}

/// One crosspoint: whether the source feeds the track directly, at what
/// gain, and the buses through which it reaches the track anyway.
#[derive(Debug, Clone, PartialEq)]
pub struct Crosspoint {
    /// A direct connection joins the source to the track.
    pub on: bool,
    /// The direct connection's linear gain (1.0 when off).
    pub gain: f32,
    /// The direct connection is muted.
    pub muted: bool,
    /// Names of the buses through which the source reaches the track,
    /// joined with commas; empty when none.
    pub via: SharedString,
}

impl Crosspoint {
    const OFF: Self = Self {
        on: false,
        gain: 1.0,
        muted: false,
        via: SharedString::new_static(""),
    };
}

/// The sources × tracks grid of a routing document.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Grid {
    /// Rows, in document order.
    pub rows: Vec<Row>,
    /// Columns, in document order.
    pub columns: Vec<Column>,
    cells: Vec<Crosspoint>,
    /// The monitoring buses that feed what leaves the program.
    pub leaks: Vec<Leak>,
}

/// A routing colour as the views draw it.
fn swatch(color: Rgb) -> Hsla {
    gpui::rgb(u32::from(color.r) << 16 | u32::from(color.g) << 8 | u32::from(color.b)).into()
}

impl Grid {
    /// The grid of `document`.
    #[must_use]
    pub fn from_document(document: &RoutingDocument) -> Self {
        let matrix = document.matrix();
        let rows = document
            .inputs
            .iter()
            .map(|input| Row {
                input: input.id,
                name: input.name.clone().into(),
            })
            .collect();
        let columns: Vec<Column> = document
            .tracks
            .iter()
            .map(|track| Column {
                track: track.id,
                name: track.name.clone().into(),
                color: swatch(track.color),
            })
            .collect();
        let mut cells = Vec::with_capacity(document.inputs.len() * columns.len());
        for input in &document.inputs {
            for column in &columns {
                let Some(cell) = matrix.cell(input.id, column.track) else {
                    cells.push(Crosspoint::OFF);
                    continue;
                };
                let direct = cell.direct.and_then(|id| document.connection(id));
                // One per point of the source may join them (ADR-0352):
                // the crosspoint is silent once they all are.
                let audible = document
                    .connections
                    .iter()
                    .any(|c| !c.muted && direct.is_some_and(|d| (d.from, d.to) == (c.from, c.to)));
                let via: Vec<&str> = cell
                    .via
                    .iter()
                    .filter_map(|bus| document.buses.iter().find(|b| b.id == *bus))
                    .map(|bus| bus.name.as_str())
                    .collect();
                cells.push(Crosspoint {
                    on: direct.is_some(),
                    gain: direct.map_or(1.0, |c| c.gain),
                    muted: direct.is_some() && !audible,
                    via: via.join(", ").into(),
                });
            }
        }
        Self {
            rows,
            columns,
            cells,
            leaks: leaks(document),
        }
    }

    /// Whether there is no crosspoint at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() || self.columns.is_empty()
    }

    /// The crosspoint at `at`.
    #[must_use]
    pub fn cell(&self, at: Cell) -> Option<&Crosspoint> {
        self.index(at).and_then(|index| self.cells.get(index))
    }

    /// The crosspoint at `at`, to change what it shows.
    pub fn cell_mut(&mut self, at: Cell) -> Option<&mut Crosspoint> {
        self.index(at).and_then(|index| self.cells.get_mut(index))
    }

    fn index(&self, at: Cell) -> Option<usize> {
        (at.row < self.rows.len() && at.column < self.columns.len())
            .then(|| at.row * self.columns.len() + at.column)
    }

    /// The cell of `input` and `track`, if both are shown.
    #[must_use]
    pub fn find(&self, input: InputId, track: AudioTrackId) -> Option<Cell> {
        let row = self.rows.iter().position(|r| r.input == input)?;
        let column = self.columns.iter().position(|c| c.track == track)?;
        Some(Cell { row, column })
    }

    /// `at`, moved back inside the grid after it shrank; `None` when the
    /// grid is empty.
    #[must_use]
    pub fn clamp(&self, at: Cell) -> Option<Cell> {
        if self.is_empty() {
            return None;
        }
        Some(Cell {
            row: at.row.min(self.rows.len() - 1),
            column: at.column.min(self.columns.len() - 1),
        })
    }
}

/// A position in the grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cell {
    /// The row: a source.
    pub row: usize,
    /// The column: a track.
    pub column: usize,
}

/// Where the cursor goes from `at` on `key` in a grid of `rows` ×
/// `columns`, `page` rows being shown at once; `None` when the key does
/// not move it. With `secondary` (Ctrl), Home and End go to the first
/// and last crosspoint of the grid rather than of the row.
#[must_use]
pub fn move_cursor(
    at: Cell,
    key: &str,
    secondary: bool,
    rows: usize,
    columns: usize,
    page: usize,
) -> Option<Cell> {
    if rows == 0 || columns == 0 {
        return None;
    }
    let last_row = rows - 1;
    let last_column = columns - 1;
    let page = page.max(1);
    let to = match key {
        "left" => Cell {
            column: at.column.saturating_sub(1),
            ..at
        },
        "right" => Cell {
            column: (at.column + 1).min(last_column),
            ..at
        },
        "up" => Cell {
            row: at.row.saturating_sub(1),
            ..at
        },
        "down" => Cell {
            row: (at.row + 1).min(last_row),
            ..at
        },
        "pageup" => Cell {
            row: at.row.saturating_sub(page),
            ..at
        },
        "pagedown" => Cell {
            row: (at.row + page).min(last_row),
            ..at
        },
        "home" if secondary => Cell::default(),
        "home" => Cell { column: 0, ..at },
        "end" if secondary => Cell {
            row: last_row,
            column: last_column,
        },
        "end" => Cell {
            column: last_column,
            ..at
        },
        _ => return None,
    };
    Some(to)
}

/// The gain change a key asks for on a crosspoint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GainKey {
    /// Up or down by this many decibels.
    Step(f32),
    /// Back to unity.
    Unity,
}

/// The gain change of `key` (its name) or `typed` (the character it
/// types), if any: + and = up, - down, 0 to unity.
#[must_use]
pub fn gain_key(key: &str, typed: Option<&str>) -> Option<GainKey> {
    match (key, typed) {
        ("+" | "=", _) | (_, Some("+")) => Some(GainKey::Step(GAIN_STEP_DB)),
        ("-", _) | (_, Some("-")) => Some(GainKey::Step(-GAIN_STEP_DB)),
        ("0", _) => Some(GainKey::Unity),
        _ => None,
    }
}

/// `gain` in decibels; `None` for silence.
#[must_use]
pub fn gain_to_db(gain: f32) -> Option<f32> {
    (gain > 0.0).then(|| 20.0 * gain.log10())
}

/// `db` as a linear gain.
#[must_use]
pub fn db_to_gain(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

/// `gain` moved by `step` decibels, to the nearest whole step: silence
/// below [`FLOOR_DB`], at most [`MAX_GAIN`]. A step up from silence
/// starts at the floor.
#[must_use]
pub fn step_gain(gain: f32, step: f32) -> f32 {
    let Some(db) = gain_to_db(gain) else {
        return if step > 0.0 {
            db_to_gain(FLOOR_DB)
        } else {
            0.0
        };
    };
    let steps = (db / step.abs()).round() + step.signum();
    let next = steps * step.abs();
    if next < FLOOR_DB {
        return 0.0;
    }
    if next.abs() < f32::EPSILON {
        return 1.0;
    }
    db_to_gain(next).min(MAX_GAIN)
}

/// `gain` as the grid writes it: "0.0 dB", "-6.0 dB", "-inf dB".
#[must_use]
pub fn gain_text(gain: f32) -> String {
    gain_text_in(gain, current())
}

/// [`gain_text`] in `language`.
pub(super) fn gain_text_in(gain: f32, language: Language) -> String {
    language.number(match gain_to_db(gain) {
        Some(db) if db.abs() < 0.05 => "0.0 dB".to_owned(),
        Some(db) => format!("{db:+.1} dB"),
        None => "-inf dB".to_owned(),
    })
}

/// The short gain a crosspoint shows when it is not at unity: "-6",
/// "+3.5", "-inf"; `None` at unity.
#[must_use]
pub fn cell_gain_text(gain: f32) -> Option<SharedString> {
    let db = gain_to_db(gain);
    match db {
        Some(db) if db.abs() < 0.05 => None,
        Some(db) if (db - db.round()).abs() < 0.05 => Some(format!("{:+}", db.round()).into()),
        Some(db) => Some(measured(format!("{db:+.1}")).into()),
        None => Some("-inf".into()),
    }
}

/// Where row or column `index` starts when each is `size` long. The
/// routing allows at most 64 sources and 32 tracks, far below the counts
/// an `f32` cannot hold exactly.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn start(index: usize, size: f32) -> f32 {
    index as f32 * size
}

/// `length / size` rounded by `round`, at least 0: a row or column
/// index.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // rounded and non-negative; `as` saturates
fn steps(length: f32, size: f32, round: fn(f32) -> f32) -> usize {
    round(length / size).max(0.0) as usize
}

/// Size of the grid's crosspoints, without headers.
#[must_use]
pub fn content_size(rows: usize, columns: usize) -> (f32, f32) {
    (start(columns, CELL_WIDTH), start(rows, CELL_HEIGHT))
}

/// Height of the grid's body for `rows`: all of them, up to
/// [`MAX_BODY_HEIGHT`].
#[must_use]
pub fn body_height(rows: usize) -> f32 {
    start(rows, CELL_HEIGHT).min(MAX_BODY_HEIGHT)
}

/// `offset` kept within what a body of `view` can scroll over `content`.
#[must_use]
pub fn clamp_offset(offset: f32, content: f32, view: f32) -> f32 {
    offset.clamp(0.0, (content - view).max(0.0))
}

/// The scroll offset that shows a cell from `start` to `start + size`
/// whole in a view of `view` scrolled by `offset`, moving as little as
/// possible.
#[must_use]
pub fn reveal(offset: f32, start: f32, size: f32, view: f32) -> f32 {
    if start < offset {
        start
    } else if start + size > offset + view {
        (start + size - view).max(0.0)
    } else {
        offset
    }
}

/// The rows or columns of `size` that a view of `view` scrolled by
/// `offset` shows, at least partly, out of `count`.
#[must_use]
pub fn visible(offset: f32, view: f32, size: f32, count: usize) -> Range<usize> {
    if count == 0 || view <= 0.0 {
        return 0..0;
    }
    let first = steps(offset, size, f32::floor).min(count);
    let end = steps(offset + view, size, f32::ceil).min(count);
    first..end.max(first)
}

/// Rows a body of `view` shows whole: the step of Page Up and Page Down.
#[must_use]
pub fn page_rows(view: f32) -> usize {
    steps(view, CELL_HEIGHT, f32::floor).max(1)
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::{default_document, InputKind, RoutingCommand};

    use super::*;

    #[test]
    fn the_default_grid_has_one_source_six_tracks_and_master_on_track_one() {
        let document = default_document();
        let grid = Grid::from_document(&document);
        assert_eq!(grid.rows.len(), 1);
        assert_eq!(grid.columns.len(), 6);
        let first = grid.cell(Cell::default()).unwrap();
        assert!(!first.on);
        assert_eq!(first.via.as_ref(), "Master");
        for column in 1..6 {
            let cell = grid.cell(Cell { row: 0, column }).unwrap();
            assert!(!cell.on);
            assert!(cell.via.is_empty());
        }
        assert!(grid.cell(Cell { row: 1, column: 0 }).is_none());
        assert!(grid.cell(Cell { row: 0, column: 6 }).is_none());
    }

    #[test]
    fn a_direct_connection_shows_its_gain_and_mute() {
        let mut document = default_document();
        let input = document.inputs[0].id;
        let track = document.tracks[2].id;
        let on = document.matrix_cell_command(input, track, true).unwrap();
        on.apply(&mut document).unwrap();
        let mut connection = document.connections.last().unwrap().clone();
        connection.gain = 0.5;
        connection.muted = true;
        RoutingCommand::UpdateConnection(Box::new(connection))
            .apply(&mut document)
            .unwrap();
        let grid = Grid::from_document(&document);
        let at = grid.find(input, track).unwrap();
        assert_eq!(at, Cell { row: 0, column: 2 });
        let cell = grid.cell(at).unwrap();
        assert!(cell.on && cell.muted);
        assert!((cell.gain - 0.5).abs() < f32::EPSILON);
    }

    #[test]
    fn the_cursor_stays_in_the_grid() {
        let at = Cell { row: 2, column: 3 };
        let go = |key, secondary| move_cursor(at, key, secondary, 32, 16, 10);
        assert_eq!(go("left", false), Some(Cell { row: 2, column: 2 }));
        assert_eq!(go("right", false), Some(Cell { row: 2, column: 4 }));
        assert_eq!(go("up", false), Some(Cell { row: 1, column: 3 }));
        assert_eq!(go("down", false), Some(Cell { row: 3, column: 3 }));
        assert_eq!(go("pageup", false), Some(Cell { row: 0, column: 3 }));
        assert_eq!(go("pagedown", false), Some(Cell { row: 12, column: 3 }));
        assert_eq!(go("home", false), Some(Cell { row: 2, column: 0 }));
        assert_eq!(go("end", false), Some(Cell { row: 2, column: 15 }));
        assert_eq!(go("home", true), Some(Cell::default()));
        assert_eq!(
            go("end", true),
            Some(Cell {
                row: 31,
                column: 15
            })
        );
        assert_eq!(go("a", false), None);
        let corner = Cell { row: 0, column: 0 };
        assert_eq!(move_cursor(corner, "left", false, 3, 3, 1), Some(corner));
        assert_eq!(move_cursor(corner, "up", false, 3, 3, 1), Some(corner));
        let last = Cell { row: 2, column: 2 };
        assert_eq!(move_cursor(last, "right", false, 3, 3, 1), Some(last));
        assert_eq!(move_cursor(last, "pagedown", false, 3, 3, 9), Some(last));
        assert_eq!(move_cursor(corner, "down", false, 0, 3, 1), None);
    }

    #[test]
    fn gain_keys_step_whole_decibels_between_silence_and_the_ceiling() {
        let db = |gain: f32| gain_to_db(gain).unwrap();
        assert!((db(step_gain(1.0, -1.0)) + 1.0).abs() < 1e-3);
        assert!((db(step_gain(1.0, 1.0)) - 1.0).abs() < 1e-3);
        // From between two steps to the next whole one.
        assert!((db(step_gain(db_to_gain(-6.4), 1.0)) + 5.0).abs() < 1e-3);
        assert_eq!(
            step_gain(db_to_gain(-1.0), 1.0).to_bits(),
            1.0_f32.to_bits()
        );
        // Silence below the floor; up from silence starts at the floor.
        assert_eq!(
            step_gain(db_to_gain(FLOOR_DB), -1.0).to_bits(),
            0.0_f32.to_bits()
        );
        assert_eq!(step_gain(0.0, -1.0).to_bits(), 0.0_f32.to_bits());
        assert!((db(step_gain(0.0, 1.0)) - FLOOR_DB).abs() < 1e-3);
        // Never above the routing's ceiling.
        assert!(step_gain(MAX_GAIN, 1.0) <= MAX_GAIN);
        assert_eq!(gain_key("=", None), Some(GainKey::Step(1.0)));
        assert_eq!(gain_key("=", Some("+")), Some(GainKey::Step(1.0)));
        assert_eq!(gain_key("-", Some("-")), Some(GainKey::Step(-1.0)));
        assert_eq!(gain_key("0", Some("0")), Some(GainKey::Unity));
        assert_eq!(gain_key("a", Some("a")), None);
    }

    #[test]
    fn gains_read_in_decibels() {
        assert_eq!(gain_text(1.0), "0.0 dB");
        assert_eq!(gain_text(db_to_gain(-6.0)), "-6.0 dB");
        assert_eq!(gain_text(db_to_gain(3.0)), "+3.0 dB");
        assert_eq!(gain_text(0.0), "-inf dB");
        assert_eq!(cell_gain_text(1.0), None);
        assert_eq!(cell_gain_text(db_to_gain(-6.0)).unwrap().as_ref(), "-6");
        assert_eq!(cell_gain_text(db_to_gain(2.5)).unwrap().as_ref(), "+2.5");
        assert_eq!(cell_gain_text(0.0).unwrap().as_ref(), "-inf");
    }

    #[test]
    fn a_scrolled_view_shows_only_what_it_covers() {
        // 32 rows in a body ten rows high.
        let (_, height) = content_size(32, 16);
        let view = body_height(32);
        assert!((view - MAX_BODY_HEIGHT).abs() < f32::EPSILON);
        assert_eq!(visible(0.0, view, CELL_HEIGHT, 32), 0..10);
        assert_eq!(visible(16.0, view, CELL_HEIGHT, 32), 0..11);
        let bottom = clamp_offset(f32::MAX, height, view);
        assert!((bottom - (height - view)).abs() < f32::EPSILON);
        assert_eq!(visible(bottom, view, CELL_HEIGHT, 32), 22..32);
        assert!(clamp_offset(-5.0, height, view).abs() < f32::EPSILON);
        assert_eq!(visible(0.0, 0.0, CELL_HEIGHT, 32), 0..0);
        assert_eq!(page_rows(view), 10);
        // A short grid does not scroll.
        assert!(clamp_offset(40.0, 3.0 * CELL_HEIGHT, body_height(3)).abs() < f32::EPSILON);
    }

    #[test]
    fn revealing_a_cell_moves_the_view_as_little_as_possible() {
        let view = MAX_BODY_HEIGHT;
        // Already shown: no move.
        assert!((reveal(0.0, 64.0, CELL_HEIGHT, view) - 0.0).abs() < f32::EPSILON);
        // Below: its bottom edge meets the view's.
        let row = 12.0 * CELL_HEIGHT;
        assert!((reveal(0.0, row, CELL_HEIGHT, view) - (row + CELL_HEIGHT - view)).abs() < 1e-3);
        // Above: its top edge meets the view's.
        assert!((reveal(200.0, 32.0, CELL_HEIGHT, view) - 32.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_grid_that_shrinks_keeps_the_cursor_inside() {
        let mut document = default_document();
        let add = document.add_input_command("Game", InputKind::DefaultLoopback);
        add.apply(&mut document).unwrap();
        let grid = Grid::from_document(&document);
        assert_eq!(
            grid.clamp(Cell { row: 5, column: 9 }),
            Some(Cell { row: 1, column: 5 })
        );
        assert_eq!(Grid::default().clamp(Cell::default()), None);
    }
}
