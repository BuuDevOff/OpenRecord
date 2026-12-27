//! The measures of the Library tab's grid (ADR-0354): how many cards stand
//! side by side, how large they are, and which one a key goes to.
//! Pure, in design pixels ([`crate::tokens::design`]).

use crate::tokens::{line_height, spacing};

/// The narrowest a card is drawn while another fits beside it.
const NARROWEST: f32 = 224.0;
/// Gap between two cards.
pub(super) const GAP: f32 = spacing::M;
/// Room between the edge of a card and what it holds.
pub(super) const INSET: f32 = 6.0;
/// Height of what is under the picture: the name and a line about it.
const WORDS: f32 = line_height::BODY + line_height::CAPTION + spacing::S;
/// Rows Page Up and Page Down move by.
const PAGE: usize = 3;

/// How the cards stand in a grid of some width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Cells {
    /// Cards side by side.
    pub columns: usize,
    /// Width of a card.
    pub width: f32,
}

impl Cells {
    /// As many cards as fit in `room`, sharing all of it.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss
    )] // A few cards on a screen.
    pub fn in_width(room: f32) -> Self {
        let columns = ((room + GAP) / (NARROWEST + GAP)).floor().max(1.0);
        Self {
            columns: columns as usize,
            width: ((room - GAP * (columns - 1.0)) / columns).floor().max(1.0),
        }
    }

    /// Width and height of the picture on a card: 16:9.
    pub fn picture(self) -> (f32, f32) {
        let width = (self.width - 2.0 * (INSET + 1.0)).max(1.0);
        (width, (width * 9.0 / 16.0).round())
    }

    /// Height of a card.
    pub fn height(self) -> f32 {
        self.picture().1 + WORDS + 2.0 * (INSET + 1.0)
    }

    /// Rows `count` cards take.
    pub fn rows(self, count: usize) -> usize {
        count.div_ceil(self.columns)
    }

    /// The card `key` goes to from the one at `at` among `count`: the first
    /// one for any of these keys while none is chosen, but the last for End.
    pub fn for_key(self, at: Option<usize>, count: usize, key: &str) -> Option<usize> {
        let last = count.checked_sub(1)?;
        let columns = self.columns;
        let from = at.map_or(0, |at| at.min(last));
        let (row, last_row) = (from / columns, last / columns);
        let in_row = |row: usize| (row * columns + from % columns).min(last);
        let to = match key {
            "left" => from.saturating_sub(1),
            "right" => (from + 1).min(last),
            // Nothing under the last row: stay, and not go to its end.
            "down" if row < last_row => in_row(row + 1),
            "up" if row > 0 => in_row(row - 1),
            "down" | "up" => from,
            "pagedown" => in_row((row + PAGE).min(last_row)),
            "pageup" => in_row(row.saturating_sub(PAGE)),
            "home" => 0,
            "end" => return Some(last),
            _ => return None,
        };
        Some(if at.is_none() { 0 } else { to })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cards_share_the_width_and_never_get_too_narrow() {
        for width in 1_u16..4_000 {
            let room = f32::from(width);
            let cells = Cells::in_width(room);
            #[allow(clippy::cast_precision_loss)] // A few cards.
            let columns = cells.columns as f32;
            let taken = columns * cells.width + (columns - 1.0) * GAP;
            assert!(taken <= room.max(1.0), "{width}: {cells:?}");
            assert!(room - taken < columns, "{width}: {cells:?}");
            assert!(
                cells.columns == 1 || cells.width >= NARROWEST,
                "{width}: {cells:?}"
            );
        }
        assert_eq!(Cells::in_width(0.0).columns, 1);
        assert_eq!(Cells::in_width(1_400.0).columns, 5);
        assert_eq!(Cells::in_width(500.0).columns, 2);
    }

    #[test]
    fn the_rows_hold_every_card() {
        let cells = Cells::in_width(720.0);
        assert_eq!(cells.columns, 3);
        for (count, rows) in [(0, 0), (1, 1), (3, 1), (4, 2), (7, 3)] {
            assert_eq!(cells.rows(count), rows);
        }
    }

    /// ```text
    /// 0 1 2
    /// 3 4 5
    /// 6 7
    /// ```
    #[test]
    fn a_key_goes_to_the_card_it_points_at() {
        let cells = Cells::in_width(720.0);
        let to = |at, key| cells.for_key(Some(at), 8, key);
        assert_eq!(to(1, "right"), Some(2));
        assert_eq!(to(2, "right"), Some(3), "on to the next row");
        assert_eq!(to(7, "right"), Some(7));
        assert_eq!(to(3, "left"), Some(2));
        assert_eq!(to(0, "left"), Some(0));
        assert_eq!(to(1, "down"), Some(4));
        assert_eq!(to(5, "down"), Some(7), "the last row is shorter");
        assert_eq!(to(6, "down"), Some(6));
        assert_eq!(to(7, "up"), Some(4));
        assert_eq!(to(2, "up"), Some(2));
        assert_eq!(to(1, "pagedown"), Some(7));
        assert_eq!(to(7, "pageup"), Some(1));
        assert_eq!(to(4, "home"), Some(0));
        assert_eq!(to(4, "end"), Some(7));
        assert_eq!(to(4, "x"), None);
        assert_eq!(cells.for_key(None, 8, "down"), Some(0));
        assert_eq!(cells.for_key(None, 8, "end"), Some(7));
        assert_eq!(cells.for_key(None, 8, "x"), None);
        assert_eq!(cells.for_key(None, 0, "down"), None);
    }
}
