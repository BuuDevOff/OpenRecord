//! The rows of a text, with the system's fonts: which words are where,
//! never glyph shapes.

use super::*;
use crate::text::system_fonts;

const FONT: &str = "font-family=\"Arial, 'DejaVu Sans', sans-serif\" font-size=\"20\"";

fn run(text: &str) -> Run {
    Run {
        text: text.to_owned(),
        style: String::new(),
    }
}

/// The text of each row, and whether some was left out. `None` where the
/// system has no font; Windows always has.
fn wrapped(runs: &[Run], width: f32, most: usize) -> Option<(Vec<String>, bool)> {
    let fonts = system_fonts();
    if cfg!(windows) {
        assert!(!fonts.is_empty(), "Windows has system fonts");
    }
    if fonts.is_empty() {
        return None;
    }
    let rows = Rows::of(runs, FONT, width, most, &fonts);
    let text = |row: &Vec<Part>| {
        row.iter()
            .map(|(run, bytes)| &runs[*run].text[bytes.clone()])
            .collect()
    };
    Some((rows.rows.iter().map(text).collect(), rows.cut))
}

#[test]
fn words_go_to_the_next_row_whole() {
    let text = "one two three four five six seven eight nine ten";
    let Some((rows, cut)) = wrapped(&[run(text)], 120.0, 20) else {
        return;
    };
    assert!(rows.len() >= 4, "{rows:?}");
    assert!(!cut);
    assert_eq!(rows.concat(), text);
    for row in &rows[..rows.len() - 1] {
        assert!(row.ends_with(' '), "{rows:?}");
    }
    // Wide enough, one row.
    let (rows, cut) = wrapped(&[run(text)], 2000.0, 20).unwrap();
    assert_eq!((rows, cut), (vec![text.to_owned()], false));
}

#[test]
fn a_word_goes_on_in_the_next_run() {
    let runs = [
        run("nova"),
        run(": "),
        run("hello "),
        run("Kappa"),
        run("!!"),
    ];
    // Wider than each word and narrower than two of them, in Arial and in
    // the larger DejaVu Sans.
    let Some((rows, _)) = wrapped(&runs, 88.0, 20) else {
        return;
    };
    assert_eq!(rows, ["nova: ", "hello ", "Kappa!!"].map(str::to_owned));
}

#[test]
fn a_word_wider_than_a_row_is_broken_and_nothing_is_lost() {
    let text = "a.example/".repeat(20);
    let Some((rows, cut)) = wrapped(&[run(&text)], 200.0, 50) else {
        return;
    };
    assert!(rows.len() >= 5 && !cut, "{rows:?}");
    assert_eq!(rows.concat(), text);
    // Hebrew and emoji too, each cut between two characters.
    let text = "\u{05E9}\u{1F44D}\u{1F3FD}".repeat(60);
    let (rows, _) = wrapped(&[run(&text)], 200.0, 50).unwrap();
    assert_eq!(rows.concat(), text);
    for row in &rows {
        assert!(!row.starts_with('\u{1F3FD}'), "a tone keeps its hand");
    }
}

#[test]
fn what_does_not_fit_ends_with_an_ellipsis() {
    let runs = [run(&"word ".repeat(100))];
    let Some((rows, cut)) = wrapped(&runs, 200.0, 3) else {
        return;
    };
    assert_eq!((rows.len(), cut), (3, true));
    assert!(rows[2].chars().count() < rows[1].chars().count());
    let fonts = system_fonts();
    let kept = Rows::of(&runs, FONT, 200.0, 3, &fonts);
    assert!(Arc::ptr_eq(&kept, &Rows::of(&runs, FONT, 200.0, 3, &fonts)));
    assert!(kept.spans(&runs, 2, None).contains('\u{2026}'));
    assert!(!kept.spans(&runs, 1, None).contains('\u{2026}'));
    assert_eq!(kept.spans(&runs, 9, None), "");
}
