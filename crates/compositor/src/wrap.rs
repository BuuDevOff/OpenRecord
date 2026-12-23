//! Breaks what the chat and alert widgets draw into rows no wider than the
//! widget.
//!
//! `usvg` lays a text out on one line, so the words are measured first, in
//! an SVG of their own that is never drawn, and put in rows here. A word
//! wider than a row, such as a link, is broken between two characters. A
//! text that needs more rows than allowed ends with an ellipsis.
//!
//! A widget with an animation is drawn for each frame of it, with the same
//! words: the places of the last breaks are kept ([`KEPT`]), under a hash
//! of what was measured and never with the text, which is a viewer's.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use resvg::usvg::{fontdb, Node, Options, Tree};

use crate::text::{escape, END_ISOLATE, RIGHT_TO_LEFT_ISOLATE};

/// How many texts' rows are kept: more than a widget draws at once.
const KEPT: usize = 256;

/// A piece of a text with its own style.
#[derive(Hash)]
pub(crate) struct Run {
    /// The text, without the characters XML cannot carry.
    pub(crate) text: String,
    /// Its SVG attributes; not from a viewer.
    pub(crate) style: String,
}

/// The part of a run that is on a row: the run's index and bytes.
type Part = (usize, Range<usize>);

/// The rows of a text.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Rows {
    rows: Vec<Vec<Part>>,
    /// Whether text was left out after the last row.
    cut: bool,
}

/// A stretch of a run up to the end of a word.
struct Piece {
    run: usize,
    bytes: Range<usize>,
    /// Whether white space ends it: a row may break after it.
    ends: bool,
    /// Its width without that space.
    width: f32,
}

impl Rows {
    /// `runs` in at most `most` rows of `width` pixels, drawn with the SVG
    /// attributes `font`.
    pub(crate) fn of(
        runs: &[Run],
        font: &str,
        width: f32,
        most: usize,
        fonts: &Arc<fontdb::Database>,
    ) -> Arc<Self> {
        static LAST: Mutex<VecDeque<(u64, Arc<Rows>)>> = Mutex::new(VecDeque::new());
        let mut hasher = DefaultHasher::new();
        (runs, font, width.to_bits(), most).hash(&mut hasher);
        let key = hasher.finish();
        let kept = || LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, rows)) = kept().iter().find(|(known, _)| *known == key) {
            return Arc::clone(rows);
        }
        let rows = Arc::new(measured(runs, font, width, most.max(1), fonts));
        let mut last = kept();
        if last.len() == KEPT {
            last.pop_front();
        }
        last.push_back((key, Arc::clone(&rows)));
        rows
    }

    /// How many rows there are.
    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    /// The SVG spans of row `index` of `runs`. The runs from
    /// `right_to_left` on, if any, read from right to left.
    pub(crate) fn spans(&self, runs: &[Run], index: usize, right_to_left: Option<usize>) -> String {
        let mut svg = String::new();
        let mut isolated = false;
        for (run, bytes) in self.rows.get(index).into_iter().flatten() {
            let Some(run_text) = runs.get(*run) else {
                continue;
            };
            if !isolated && right_to_left.is_some_and(|from| *run >= from) {
                isolated = true;
                let _ = write!(svg, "<tspan>{RIGHT_TO_LEFT_ISOLATE}</tspan>");
            }
            let text = run_text.text.get(bytes.clone()).unwrap_or_default();
            let _ = write!(svg, "<tspan{}>{}</tspan>", run_text.style, escape(text));
        }
        if self.cut && index + 1 == self.rows.len() {
            svg.push_str("<tspan>\u{2026}</tspan>");
        }
        if isolated {
            let _ = write!(svg, "<tspan>{END_ISOLATE}</tspan>");
        }
        svg
    }
}

/// `runs` measured and put in rows.
fn measured(
    runs: &[Run],
    font: &str,
    width: f32,
    most: usize,
    fonts: &Arc<fontdb::Database>,
) -> Rows {
    let mut pieces = pieces(runs);
    // The words, then what a space and an ellipsis take.
    let mut words: Vec<(&str, &str)> = pieces
        .iter()
        .map(|piece| {
            let run = &runs[piece.run];
            (run.text[piece.bytes.clone()].trim_end(), run.style.as_str())
        })
        .collect();
    words.extend([("n n", ""), ("nn", ""), ("\u{2026}", "")]);
    let widths = widths(&words, font, fonts);
    let count = pieces.len();
    let space = (widths[count] - widths[count + 1]).max(0.0);
    let ellipsis = widths[count + 2];
    for (piece, width) in pieces.iter_mut().zip(&widths) {
        piece.width = *width;
    }
    fill(runs, &pieces, width, most, space, ellipsis)
}

/// `runs` cut after each white space.
fn pieces(runs: &[Run]) -> Vec<Piece> {
    let mut pieces = Vec::new();
    for (run, text) in runs.iter().map(|run| run.text.as_str()).enumerate() {
        let mut start = 0;
        for part in text.split_inclusive(char::is_whitespace) {
            let bytes = start..start + part.len();
            start = bytes.end;
            pieces.push(Piece {
                run,
                bytes,
                ends: part.ends_with(char::is_whitespace),
                width: 0.0,
            });
        }
    }
    pieces
}

/// How far each of `words`, with its style, goes on a line; zero for all
/// when they cannot be measured, which leaves them on one row.
fn widths(words: &[(&str, &str)], font: &str, fonts: &Arc<fontdb::Database>) -> Vec<f32> {
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"1\">\
         <g {font} xml:space=\"preserve\">"
    );
    for (index, (word, style)) in words.iter().enumerate() {
        let _ = write!(
            svg,
            "<text id=\"w{index}\"><tspan{style}>{}</tspan></text>",
            escape(word)
        );
    }
    svg.push_str("</g></svg>");
    let options = Options {
        fontdb: Arc::clone(fonts),
        ..Options::default()
    };
    let tree = Tree::from_str(&svg, &options).ok();
    (0..words.len())
        .map(
            |index| match tree.as_ref()?.node_by_id(&format!("w{index}")) {
                Some(Node::Text(text)) => Some(text.bounding_box().width()),
                _ => None,
            },
        )
        .map(Option::unwrap_or_default)
        .collect()
}

/// The rows being filled.
struct Filling {
    rows: Vec<Vec<Part>>,
    /// Where the last row ends.
    x: f32,
}

impl Filling {
    fn new_row(&mut self) {
        self.rows.push(Vec::new());
        self.x = 0.0;
    }

    fn push(&mut self, run: usize, bytes: Range<usize>, width: f32) {
        self.x += width;
        let Some(row) = self.rows.last_mut() else {
            return;
        };
        match row.last_mut() {
            Some((last, before)) if *last == run && before.end == bytes.start => {
                before.end = bytes.end;
            }
            _ => row.push((run, bytes)),
        }
    }
}

/// Put `pieces` in at most `most` rows of `width`.
fn fill(
    runs: &[Run],
    pieces: &[Piece],
    width: f32,
    most: usize,
    space: f32,
    ellipsis: f32,
) -> Rows {
    let mut filling = Filling {
        rows: vec![Vec::new()],
        x: 0.0,
    };
    let mut at = 0;
    while at < pieces.len() {
        // A word may go on in the next run, as an emote's comma does.
        let end = pieces[at..]
            .iter()
            .position(|piece| piece.ends)
            .map_or(pieces.len(), |last| at + last + 1);
        let word = &pieces[at..end];
        at = end;
        let long: f32 = word.iter().map(|piece| piece.width).sum();
        if long <= width {
            if filling.x > 0.0 && filling.x + long > width {
                filling.new_row();
            }
            for piece in word {
                filling.push(piece.run, piece.bytes.clone(), piece.width);
            }
        } else {
            for piece in word {
                broken(runs, piece, width, &mut filling);
            }
        }
        filling.x += space;
        if filling.rows.len() > most {
            break;
        }
    }
    let cut = filling.rows.len() > most;
    let mut rows = filling.rows;
    rows.truncate(most);
    if cut {
        // Room for the ellipsis: about its width in characters is left out.
        if let Some((run, bytes)) = rows.last_mut().and_then(|row| row.last_mut()) {
            shorten(&runs[*run].text, bytes, pieces, *run, ellipsis);
        }
    }
    Rows { rows, cut }
}

/// Put `piece`, wider than a row with the rest of its word, in as many rows
/// as it takes, each character counted as wide as the others.
fn broken(runs: &[Run], piece: &Piece, width: f32, filling: &mut Filling) {
    let text = &runs[piece.run].text[piece.bytes.clone()];
    let each = average(text, piece.width);
    let mut before = ' ';
    for (at, c) in text.char_indices() {
        if filling.x > 0.0 && filling.x + each > width && !joins(before, c) {
            filling.new_row();
        }
        let start = piece.bytes.start + at;
        filling.push(piece.run, start..start + c.len_utf8(), each);
        before = c;
    }
}

/// The width of one character of `text`, `width` wide.
fn average(text: &str, width: f32) -> f32 {
    let count = u16::try_from(text.trim_end().chars().count()).unwrap_or(u16::MAX);
    width / f32::from(count.max(1))
}

/// Whether `c` draws as one with `before`.
fn joins(before: char, c: char) -> bool {
    before == '\u{200D}'
        || matches!(c, '\u{200D}' | '\u{FE00}'..='\u{FE0F}' | '\u{0300}'..='\u{036F}' | '\u{1F3FB}'..='\u{1F3FF}')
}

/// Take from the end of `bytes`, a part of `text`, what `width` covers.
fn shorten(text: &str, bytes: &mut Range<usize>, pieces: &[Piece], run: usize, width: f32) {
    let last = pieces
        .iter()
        .rfind(|piece| piece.run == run && piece.bytes.start < bytes.end);
    let Some(last) = last else { return };
    let each = average(&text[last.bytes.clone()], last.width).max(1.0);
    let mut left = width;
    let part = text[bytes.clone()].trim_end();
    let mut end = part.len();
    for (at, _) in part.char_indices().rev() {
        if left <= 0.0 {
            break;
        }
        end = at;
        left -= each;
    }
    bytes.end = bytes.start + end;
}

#[cfg(test)]
#[path = "wrap_tests.rs"]
mod tests;
