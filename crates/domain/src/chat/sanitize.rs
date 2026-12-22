//! Making untrusted chat text safe to draw (ADR-0214).
//!
//! The history keeps what a provider sent, untouched (ADR-0087). Whoever
//! draws a message (the chat panel, the on-stream widget) draws
//! [`display_text`] of each string instead, which:
//!
//! - **Control characters.** Drops C0 and C1 controls and DEL; a tab, line
//!   feed, carriage return, line separator or paragraph separator becomes
//!   one space, so a message is always one line and cannot push others
//!   off screen. Runs of such spaces become one.
//! - **Bidirectional controls.** Drops the embeddings, overrides and
//!   isolates (U+202A to U+202E, U+2066 to U+2069), which can make text
//!   read in another order than it was written ("txt.exe" shown as
//!   "exe.txt") and can spill into the text drawn after it. Right-to-left
//!   letters are kept and still shown right to left; the implicit marks
//!   (U+200E, U+200F, U+061C) are kept, as they only affect neutral
//!   characters next to them.
//! - **Invisible formatting.** Drops the byte order mark (U+FEFF) and the
//!   interlinear annotation characters (U+FFF9 to U+FFFB). The zero-width
//!   joiner and non-joiner are kept: emoji sequences and several scripts
//!   need them.
//! - **Stacked marks.** Keeps at most [`MAX_COMBINING_MARKS`] combining
//!   marks after a character ("zalgo" text draws far above and below its
//!   line), from the combining blocks U+0300 to U+036F, U+1AB0 to U+1AFF,
//!   U+1DC0 to U+1DFF, U+20D0 to U+20FF and U+FE20 to U+FE2F.
//! - **Length.** Cuts the result to a number of characters and ends a cut
//!   text with `…`.
//! - **Markup.** Leaves it as text: `<b>`, `**bold**` or `[a](b)` are
//!   drawn as those characters, because no drawing surface of Open Record
//!   interprets markup. Escaping it would show the escapes instead.
//!
//! The functions are pure and keep no state.

/// Most combining marks kept after one character.
pub const MAX_COMBINING_MARKS: usize = 2;

/// The character a cut text ends with.
pub const ELLIPSIS: char = '\u{2026}';

/// What a character becomes when drawn.
enum Kind {
    /// Drawn as it is.
    Keep,
    /// Drawn as one space.
    Space,
    /// Not drawn.
    Drop,
    /// A combining mark: drawn while the run after one character is short.
    Mark,
}

fn kind(c: char) -> Kind {
    match c {
        '\t' | '\n' | '\r' | '\u{2028}' | '\u{2029}' => Kind::Space,
        '\u{0}'..='\u{1f}'
        | '\u{7f}'..='\u{9f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2066}'..='\u{2069}'
        | '\u{feff}'
        | '\u{fff9}'..='\u{fffb}' => Kind::Drop,
        '\u{300}'..='\u{36f}'
        | '\u{1ab0}'..='\u{1aff}'
        | '\u{1dc0}'..='\u{1dff}'
        | '\u{20d0}'..='\u{20ff}'
        | '\u{fe20}'..='\u{fe2f}' => Kind::Mark,
        _ => Kind::Keep,
    }
}

/// `text` made safe to draw on one line, at most `max_chars` characters
/// long (the ellipsis included), see the module documentation. A line
/// break right after a space adds no second space; nothing is trimmed.
#[must_use]
pub fn display_text(text: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(text.len().min(max_chars.saturating_mul(4)));
    let mut chars = 0usize;
    let mut marks = 0usize;
    let mut last_was_space = false;
    let mut cut = false;
    for c in text.chars() {
        let drawn = match kind(c) {
            Kind::Keep => {
                marks = 0;
                c
            }
            Kind::Space => {
                marks = 0;
                if last_was_space {
                    continue;
                }
                ' '
            }
            Kind::Drop => continue,
            Kind::Mark => {
                marks += 1;
                if marks > MAX_COMBINING_MARKS {
                    continue;
                }
                c
            }
        };
        if chars == max_chars {
            cut = true;
            break;
        }
        last_was_space = drawn == ' ';
        out.push(drawn);
        chars += 1;
    }
    if cut && max_chars > 0 {
        // Make room for the ellipsis by dropping the last character.
        out.pop();
        out.push(ELLIPSIS);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: usize = 10_000;

    #[test]
    fn ordinary_text_is_unchanged() {
        for text in [
            "hello there",
            "à l'école, déjà",
            "مرحبا بالعالم",
            "שלום עולם",
            "日本語のテキスト",
            "family \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
            "caf\u{e9} cafe\u{301}",
            "two  spaces",
        ] {
            assert_eq!(display_text(text, WIDE), text);
        }
    }

    #[test]
    fn markup_and_format_strings_stay_literal() {
        for text in [
            "<script>alert(1)</script>",
            "<b>bold</b> **bold** [a](https://example.invalid)",
            "{} {0} %s %n &amp; &lt;",
        ] {
            assert_eq!(display_text(text, WIDE), text);
        }
    }

    #[test]
    fn controls_are_dropped_and_line_breaks_become_one_space() {
        assert_eq!(display_text("a\u{0}b\u{7}c\u{7f}d\u{85}e", WIDE), "abcde");
        assert_eq!(display_text("\u{1b}[31mred\u{1b}[0m", WIDE), "[31mred[0m");
        assert_eq!(display_text("line\r\nbreak", WIDE), "line break");
        assert_eq!(display_text("a\n\n\n\nb", WIDE), "a b");
        assert_eq!(display_text("a\u{2028}b\u{2029}c\td", WIDE), "a b c d");
        assert_eq!(display_text("\u{1}ACTION waves\u{1}", WIDE), "ACTION waves");
    }

    #[test]
    fn bidi_overrides_and_isolates_are_dropped() {
        assert_eq!(display_text("\u{202e}txt.exe", WIDE), "txt.exe");
        assert_eq!(
            display_text("a\u{202a}b\u{202b}c\u{202c}d\u{202d}e", WIDE),
            "abcde"
        );
        assert_eq!(
            display_text("\u{2066}x\u{2067}y\u{2068}z\u{2069}", WIDE),
            "xyz"
        );
        // Implicit marks stay.
        assert_eq!(
            display_text("a\u{200e}b\u{200f}c", WIDE),
            "a\u{200e}b\u{200f}c"
        );
    }

    #[test]
    fn invisible_formatting_is_dropped_but_joiners_stay() {
        assert_eq!(display_text("\u{feff}a\u{fff9}b\u{fffb}", WIDE), "ab");
        assert_eq!(
            display_text("a\u{200d}b\u{200c}c", WIDE),
            "a\u{200d}b\u{200c}c"
        );
    }

    #[test]
    fn stacked_marks_are_limited() {
        let zalgo = format!("e{}", "\u{301}\u{336}\u{337}\u{338}".repeat(20));
        let shown = display_text(&zalgo, WIDE);
        assert_eq!(shown, "e\u{301}\u{336}");
        assert_eq!(display_text("e\u{301}x\u{301}", WIDE), "e\u{301}x\u{301}");
        assert_eq!(display_text("\u{20e3}\u{fe20}", WIDE), "\u{20e3}\u{fe20}");
    }

    #[test]
    fn long_text_is_cut_on_a_character_with_an_ellipsis() {
        assert_eq!(display_text("abcdef", 4), "abc\u{2026}");
        assert_eq!(display_text("abcd", 4), "abcd");
        assert_eq!(
            display_text("\u{1f600}\u{1f600}\u{1f600}", 2),
            "\u{1f600}\u{2026}"
        );
        assert_eq!(display_text("abc", 0), "");
        let long = "x".repeat(100_000);
        assert_eq!(display_text(&long, 50).chars().count(), 50);
    }

    #[test]
    fn dropped_characters_do_not_count_towards_the_cap() {
        let text = format!("{}abc", "\u{202e}".repeat(1000));
        assert_eq!(display_text(&text, 3), "abc");
    }

    #[test]
    fn the_result_never_holds_a_dropped_character() {
        // Every character of the first planes, alone and in a run.
        let all: String = (0u32..0x3_0000).filter_map(char::from_u32).collect();
        let shown = display_text(&all, usize::MAX);
        for c in shown.chars() {
            assert!(
                !matches!(kind(c), Kind::Drop) && c != '\t' && c != '\n' && c != '\r',
                "U+{:04X} kept",
                u32::from(c)
            );
        }
    }
}
