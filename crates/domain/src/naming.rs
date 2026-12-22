//! Recording file names from a template (`TASK.md` 8.1f).
//!
//! A [`FileNameTemplate`] is text with tokens in braces:
//!
//! | Token       | Becomes                                   |
//! |-------------|-------------------------------------------|
//! | `{date}`    | the local start date, `2026-12-13`        |
//! | `{time}`    | the local start time, `14-05-09`          |
//! | `{canvas}`  | the recorded canvas's name, or nothing    |
//! | `{scene}`   | the scene on air at the start, or nothing |
//! | `{counter}` | the first free number: `001`, `002` …     |
//!
//! `{{` and `}}` write a brace. The default,
//! [`FileNameTemplate::DEFAULT`], gives the names recordings always had:
//! `Open Record 2026-12-13 14-05-09`, then ` (2)`, ` (3)` … when a name
//! is taken.
//!
//! The template is checked when it is parsed (no character a file name
//! cannot hold, no unknown token), and every rendered name is made safe
//! for Windows, macOS and Linux whatever a canvas or scene is called:
//! characters a file name cannot hold become `_`, runs of spaces become
//! one, leading and trailing spaces and dots go, device names Windows
//! reserves (`CON`, `NUL`, `COM1` …) get a `_`, a name that would read as
//! a repaired copy (`<stem>.recovered`, ADR-0025) loses that dot, and the
//! name is cut to [`MAX_STEM_BYTES`] so that the extension, a ` (n)`, the
//! journal's `.orjournal` and a repair's `.recovered-99` still fit in the
//! 255 bytes or UTF-16 units every common file system allows. A name that
//! ends up empty falls back to the default.
//!
//! The rendering never decides whether a name is free: the recorder tries
//! [`FileNameTemplate::file_name`] with attempt 1, 2 … and the launcher
//! refuses a name that exists, so nothing is ever overwritten.
//!
//! A recording split into several files (ADR-0176) keeps its first file's
//! name; every later file is named by [`part_file_name`] from that name
//! and a part number: `Open Record 2026-12-13 14-05-09 part 002.mp4`.

use std::fmt::{self, Write as _};

use thiserror::Error;

/// Longest template, in characters.
pub const MAX_TEMPLATE_CHARS: usize = 100;

/// Longest rendered name before the ` (n)` and the extension, in UTF-8
/// bytes. 180 + ` (9999)` + `.recovered-99` + `.mp4` + `.orjournal` stays
/// under 255.
pub const MAX_STEM_BYTES: usize = 180;

/// Longest canvas or scene name put into a file name, in characters.
pub const MAX_VALUE_CHARS: usize = 40;

/// How many names a template whose names carry the time to the second
/// may try: the same second seldom starts many recordings.
pub const TIMED_ATTEMPTS: u32 = 99;

/// How many names any other template may try, so that `Take {counter}`
/// or a fixed name can be recorded thousands of times into one folder.
pub const UNTIMED_ATTEMPTS: u32 = 9_999;

/// How many names a later part of a split recording may try when its name
/// is taken: ` (2)` up to ` (99)` after the part number.
pub const PART_ATTEMPTS: u32 = 99;

/// Characters no file name may hold on Windows; `/` is also the separator
/// of macOS and Linux.
const FORBIDDEN: [char; 9] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// Device names Windows reserves, whatever the extension.
const RESERVED: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

/// Why a template was refused, in a short sentence for the Settings page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum TemplateError {
    /// Nothing but spaces.
    #[error("Enter a file name pattern.")]
    Empty,
    /// Longer than [`MAX_TEMPLATE_CHARS`] characters.
    #[error("Use at most 100 characters.")]
    TooLong,
    /// A character no file name can hold.
    #[error("Remove / \\ : * ? \" < > |.")]
    ForbiddenCharacter,
    /// A control or bidirectional formatting character.
    #[error("Remove control characters.")]
    ControlCharacter,
    /// A `{` without its `}`, or a lone `}`.
    #[error("Close each brace, or write {{{{ or }}}}.")]
    UnmatchedBrace,
    /// A token that is not one of the five.
    #[error("Use only {{date}}, {{time}}, {{canvas}}, {{scene}} and {{counter}}.")]
    UnknownToken,
}

/// A token of a template.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Token {
    /// `{date}`: `YYYY-MM-DD`.
    Date,
    /// `{time}`: `HH-MM-SS`, 24-hour.
    Time,
    /// `{canvas}`: the recorded canvas's name.
    Canvas,
    /// `{scene}`: the scene on air when the recording starts.
    Scene,
    /// `{counter}`: the attempt number, three digits at least.
    Counter,
}

impl Token {
    /// Every token, in the order the Settings page lists them.
    pub const ALL: [Self; 5] = [
        Self::Date,
        Self::Time,
        Self::Canvas,
        Self::Scene,
        Self::Counter,
    ];

    /// The token as written in a template, braces included.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Date => "{date}",
            Self::Time => "{time}",
            Self::Canvas => "{canvas}",
            Self::Scene => "{scene}",
            Self::Counter => "{counter}",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|token| &token.as_str()[1..token.as_str().len() - 1] == name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Segment {
    Text(String),
    Token(Token),
}

/// What a recording's name is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NameFields<'a> {
    /// Year, such as 2026.
    pub year: i16,
    /// Month, 1 to 12.
    pub month: u8,
    /// Day of the month, 1 to 31.
    pub day: u8,
    /// Hour, 0 to 23.
    pub hour: u8,
    /// Minute, 0 to 59.
    pub minute: u8,
    /// Second, 0 to 59.
    pub second: u8,
    /// The recorded canvas's name; `None` renders `{canvas}` as nothing.
    pub canvas: Option<&'a str>,
    /// The scene on air; `None` renders `{scene}` as nothing.
    pub scene: Option<&'a str>,
}

/// A checked file name template. See the [module](self) documentation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileNameTemplate {
    text: String,
    segments: Vec<Segment>,
}

impl FileNameTemplate {
    /// The template recordings are named with until the user picks one.
    pub const DEFAULT: &'static str = "Open Record {date} {time}";

    /// `text` trimmed, if it is a valid template.
    pub fn parse(text: &str) -> Result<Self, TemplateError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(TemplateError::Empty);
        }
        if text.chars().count() > MAX_TEMPLATE_CHARS {
            return Err(TemplateError::TooLong);
        }
        if text
            .chars()
            .any(|ch| ch.is_control() || is_bidi_control(ch))
        {
            return Err(TemplateError::ControlCharacter);
        }
        if text.contains(FORBIDDEN) {
            return Err(TemplateError::ForbiddenCharacter);
        }
        let segments = segments(text)?;
        Ok(Self {
            text: text.to_owned(),
            segments,
        })
    }

    /// The template as typed, trimmed.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Whether this is [`Self::DEFAULT`].
    #[must_use]
    pub fn is_default(&self) -> bool {
        self.text == Self::DEFAULT
    }

    /// Whether the template holds `token`.
    #[must_use]
    pub fn has(&self, token: Token) -> bool {
        self.segments.contains(&Segment::Token(token))
    }

    /// This template, ending with ` {canvas}` when it does not hold that
    /// token (ADR-0191): when one start records several canvases, their
    /// files' names then differ by the canvas's name instead of by a
    /// number. The text may exceed [`MAX_TEMPLATE_CHARS`]; it is never
    /// saved.
    #[must_use]
    pub fn with_canvas(&self) -> Self {
        if self.has(Token::Canvas) {
            return self.clone();
        }
        let mut segments = self.segments.clone();
        segments.push(Segment::Text(" ".to_owned()));
        segments.push(Segment::Token(Token::Canvas));
        Self {
            text: format!("{} {}", self.text, Token::Canvas.as_str()),
            segments,
        }
    }

    /// How many names the recorder may try before it gives up:
    /// [`TIMED_ATTEMPTS`] when the names carry the time, else
    /// [`UNTIMED_ATTEMPTS`].
    #[must_use]
    pub fn max_attempts(&self) -> u32 {
        if self.has(Token::Time) {
            TIMED_ATTEMPTS
        } else {
            UNTIMED_ATTEMPTS
        }
    }

    /// The file name for `fields`, the `attempt`-th try (1 for the first)
    /// and `extension` (without its dot). With `{counter}`, the attempt is
    /// the counter; without it, attempts after the first add ` (attempt)`.
    #[must_use]
    pub fn file_name(&self, fields: &NameFields<'_>, attempt: u32, extension: &str) -> String {
        let attempt = attempt.max(1);
        let (stem, cut) = match self.stem(fields, attempt) {
            Some(stem) => stem,
            None => Self::default()
                .stem(fields, attempt)
                .unwrap_or_else(|| ("Open Record".to_owned(), false)),
        };
        // A cut may have taken the counter away: number the name then too.
        let numbered = attempt > 1 && (cut || !self.has(Token::Counter));
        let mut name = stem;
        if numbered {
            let _ = write!(name, " ({attempt})");
        }
        if !extension.is_empty() {
            name.push('.');
            name.push_str(extension);
        }
        name
    }

    /// The safe stem, and whether it was cut to [`MAX_STEM_BYTES`];
    /// `None` when nothing is left.
    fn stem(&self, fields: &NameFields<'_>, attempt: u32) -> Option<(String, bool)> {
        let mut raw = String::new();
        for segment in &self.segments {
            match segment {
                Segment::Text(text) => raw.push_str(text),
                Segment::Token(token) => raw.push_str(&value(*token, fields, attempt)),
            }
        }
        safe_stem(&raw)
    }
}

impl Default for FileNameTemplate {
    fn default() -> Self {
        Self::parse(Self::DEFAULT).expect("the default template is valid")
    }
}

impl fmt::Display for FileNameTemplate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// The name of part `part` (2 for the file that follows the first) of a
/// split recording whose first file is named `first_stem` (its name
/// without the extension), the `attempt`-th try (1 for the first) and
/// `extension` (without its dot).
///
/// The part number has three digits at least, as `{counter}` has, so the
/// parts sort in order: `<first_stem> part 002`, then ` (2)` … when that
/// name is taken. The first file's stem is already safe; a part number
/// at the end keeps it from reading as a repaired copy, and the stem stays
/// under 255 bytes with a repair's suffix and the journal's extension:
/// at most [`MAX_STEM_BYTES`] + ` (9999)` + ` part 9999` + ` (99)`.
#[must_use]
pub fn part_file_name(first_stem: &str, part: u32, attempt: u32, extension: &str) -> String {
    let mut name = String::with_capacity(first_stem.len() + 24);
    name.push_str(first_stem);
    let _ = write!(name, " part {part:03}");
    if attempt > 1 {
        let _ = write!(name, " ({attempt})");
    }
    if !extension.is_empty() {
        name.push('.');
        name.push_str(extension);
    }
    name
}

/// Split checked text into literal text and tokens.
fn segments(text: &str) -> Result<Vec<Segment>, TemplateError> {
    let mut segments = Vec::new();
    let mut literal = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                literal.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                literal.push('}');
            }
            '}' => return Err(TemplateError::UnmatchedBrace),
            '{' => {
                let mut name = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some('{') | None => return Err(TemplateError::UnmatchedBrace),
                        Some(ch) => name.push(ch),
                    }
                }
                let token = Token::from_name(&name).ok_or(TemplateError::UnknownToken)?;
                if !literal.is_empty() {
                    segments.push(Segment::Text(std::mem::take(&mut literal)));
                }
                segments.push(Segment::Token(token));
            }
            ch => literal.push(ch),
        }
    }
    if !literal.is_empty() {
        segments.push(Segment::Text(literal));
    }
    Ok(segments)
}

/// What `token` becomes.
fn value(token: Token, fields: &NameFields<'_>, attempt: u32) -> String {
    match token {
        Token::Date => format!("{:04}-{:02}-{:02}", fields.year, fields.month, fields.day),
        Token::Time => format!(
            "{:02}-{:02}-{:02}",
            fields.hour, fields.minute, fields.second
        ),
        Token::Canvas => named(fields.canvas),
        Token::Scene => named(fields.scene),
        Token::Counter => format!("{attempt:03}"),
    }
}

/// A canvas or scene name, at most [`MAX_VALUE_CHARS`] characters.
fn named(name: Option<&str>) -> String {
    name.map_or_else(String::new, |name| {
        name.trim().chars().take(MAX_VALUE_CHARS).collect()
    })
}

/// `raw` made safe as a file name without its extension, and whether it
/// was cut; `None` when nothing is left.
fn safe_stem(raw: &str) -> Option<(String, bool)> {
    let mut stem = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let ch = if FORBIDDEN.contains(&ch) || ch.is_control() || is_bidi_control(ch) {
            '_'
        } else if ch.is_whitespace() {
            ' '
        } else {
            ch
        };
        if ch == ' ' && stem.ends_with(' ') {
            continue;
        }
        stem.push(ch);
    }
    let mut stem = trim_ends(&stem).to_owned();
    let cut = stem.len() > MAX_STEM_BYTES;
    if cut {
        let mut end = MAX_STEM_BYTES;
        while !stem.is_char_boundary(end) {
            end -= 1;
        }
        stem.truncate(end);
        stem = trim_ends(&stem).to_owned();
    }
    if stem.is_empty() {
        return None;
    }
    unreserve(&mut stem);
    not_a_copy(&mut stem);
    Some((stem, cut))
}

/// Without leading or trailing spaces and dots: Windows drops trailing
/// ones, and a leading dot hides the file on macOS and Linux.
fn trim_ends(text: &str) -> &str {
    text.trim_matches(|ch: char| ch == ' ' || ch == '.')
}

/// Add `_` after a device name Windows reserves (`CON`, `com1` …), which
/// it reserves whatever follows its first dot.
fn unreserve(stem: &mut String) {
    let base_end = stem.find('.').unwrap_or(stem.len());
    let base = stem[..base_end].trim_end();
    if is_reserved(base) {
        let at = base.len();
        stem.insert(at, '_');
    }
}

fn is_reserved(base: &str) -> bool {
    let upper = base.to_uppercase();
    if RESERVED.contains(&upper.as_str()) {
        return true;
    }
    let mut chars = upper.chars();
    let prefix: String = chars.by_ref().take(3).collect();
    let rest: Vec<char> = chars.collect();
    (prefix == "COM" || prefix == "LPT")
        && rest.len() == 1
        && matches!(rest[0], '0'..='9' | '\u{00B9}' | '\u{00B2}' | '\u{00B3}')
}

/// A stem ending in `.recovered` or `.recovered-<n>` reads as a repair's
/// copy of another recording (ADR-0025): its dot becomes `_`.
fn not_a_copy(stem: &mut String) {
    // ASCII lowercasing keeps every byte where it is.
    let lower = stem.to_ascii_lowercase();
    let Some(at) = lower.rfind(".recovered") else {
        return;
    };
    let rest = &lower[at + ".recovered".len()..];
    let copy = rest.is_empty()
        || rest
            .strip_prefix('-')
            .is_some_and(|digits| !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()));
    if copy {
        stem.replace_range(at..=at, "_");
    }
}

/// Characters that reorder the text around them.
fn is_bidi_control(ch: char) -> bool {
    matches!(
        ch,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_canvases_name_their_files_by_canvas() {
        let fields = |canvas| NameFields {
            year: 2026,
            month: 12,
            day: 13,
            hour: 14,
            minute: 5,
            second: 9,
            canvas: Some(canvas),
            scene: Some("Intro"),
        };
        let default = FileNameTemplate::default().with_canvas();
        assert_eq!(default.as_str(), "Open Record {date} {time} {canvas}");
        assert_eq!(
            default.file_name(&fields("PC"), 1, "mp4"),
            "Open Record 2026-12-13 14-05-09 PC.mp4"
        );
        assert_eq!(
            default.file_name(&fields("Mobile"), 1, "mp4"),
            "Open Record 2026-12-13 14-05-09 Mobile.mp4"
        );
        // A pattern that names the canvas already is kept as it is.
        let named = FileNameTemplate::parse("{canvas} - {scene} {counter}").unwrap();
        assert_eq!(named.with_canvas(), named);
        assert_eq!(
            named.file_name(&fields("Mobile"), 2, "mkv"),
            "Mobile - Intro 002.mkv"
        );
    }

    const FIELDS: NameFields<'static> = NameFields {
        year: 2026,
        month: 12,
        day: 13,
        hour: 14,
        minute: 5,
        second: 9,
        canvas: None,
        scene: None,
    };

    fn template(text: &str) -> FileNameTemplate {
        FileNameTemplate::parse(text).expect("valid template")
    }

    fn name(text: &str, fields: &NameFields<'_>, attempt: u32) -> String {
        template(text).file_name(fields, attempt, "mp4")
    }

    #[test]
    fn the_default_gives_the_names_recordings_always_had() {
        let default = FileNameTemplate::default();
        assert!(default.is_default());
        assert_eq!(default.as_str(), "Open Record {date} {time}");
        assert_eq!(
            default.file_name(&FIELDS, 1, "mp4"),
            "Open Record 2026-12-13 14-05-09.mp4"
        );
        assert_eq!(
            default.file_name(&FIELDS, 2, "mp4"),
            "Open Record 2026-12-13 14-05-09 (2).mp4"
        );
        assert_eq!(
            default.file_name(&FIELDS, 99, "mp4"),
            "Open Record 2026-12-13 14-05-09 (99).mp4"
        );
        assert_eq!(default.max_attempts(), TIMED_ATTEMPTS);
    }

    #[test]
    fn every_token_is_filled_in() {
        let fields = NameFields {
            canvas: Some("Landscape"),
            scene: Some("Intro"),
            ..FIELDS
        };
        assert_eq!(
            name("{canvas} - {scene} {date}_{time} #{counter}", &fields, 7),
            "Landscape - Intro 2026-12-13_14-05-09 #007.mp4"
        );
        assert_eq!(
            name("{{literal}} {date}", &fields, 1),
            "{literal} 2026-12-13.mp4"
        );
    }

    #[test]
    fn the_counter_numbers_the_name_instead_of_a_suffix() {
        let take = template("Take {counter}");
        assert_eq!(take.file_name(&FIELDS, 1, "mp4"), "Take 001.mp4");
        assert_eq!(take.file_name(&FIELDS, 2, "mp4"), "Take 002.mp4");
        assert_eq!(take.file_name(&FIELDS, 1234, "mp4"), "Take 1234.mp4");
        assert_eq!(take.max_attempts(), UNTIMED_ATTEMPTS);
        // Without the time or a counter, the suffix keeps names apart.
        assert_eq!(name("Gameplay", &FIELDS, 3), "Gameplay (3).mp4");
        assert_eq!(template("Gameplay").max_attempts(), UNTIMED_ATTEMPTS);
    }

    #[test]
    fn missing_canvas_and_scene_leave_no_double_spaces() {
        assert_eq!(
            name("{scene} {canvas} {date}", &FIELDS, 1),
            "2026-12-13.mp4"
        );
        assert_eq!(
            name("Open Record {scene} {time}", &FIELDS, 1),
            "Open Record 14-05-09.mp4"
        );
    }

    #[test]
    fn a_name_with_nothing_left_falls_back_to_the_default() {
        assert_eq!(
            name("{scene}", &FIELDS, 1),
            "Open Record 2026-12-13 14-05-09.mp4"
        );
        assert_eq!(
            name("{canvas}", &FIELDS, 2),
            "Open Record 2026-12-13 14-05-09 (2).mp4"
        );
        let dots = NameFields {
            scene: Some(" ... "),
            ..FIELDS
        };
        assert_eq!(
            name("{scene}", &dots, 1),
            "Open Record 2026-12-13 14-05-09.mp4"
        );
    }

    #[test]
    fn templates_that_cannot_name_a_file_are_refused() {
        let refused = [
            ("", TemplateError::Empty),
            ("   ", TemplateError::Empty),
            ("a/b", TemplateError::ForbiddenCharacter),
            ("a\\b", TemplateError::ForbiddenCharacter),
            ("12:00", TemplateError::ForbiddenCharacter),
            ("what?", TemplateError::ForbiddenCharacter),
            ("a*", TemplateError::ForbiddenCharacter),
            ("<a>", TemplateError::ForbiddenCharacter),
            ("\"a\"", TemplateError::ForbiddenCharacter),
            ("a|b", TemplateError::ForbiddenCharacter),
            ("a\tb", TemplateError::ControlCharacter),
            ("a\u{202E}b", TemplateError::ControlCharacter),
            ("{date", TemplateError::UnmatchedBrace),
            ("date}", TemplateError::UnmatchedBrace),
            ("{da{te}", TemplateError::UnmatchedBrace),
            ("{Date}", TemplateError::UnknownToken),
            ("{}", TemplateError::UnknownToken),
            ("{user}", TemplateError::UnknownToken),
        ];
        for (text, error) in refused {
            assert_eq!(FileNameTemplate::parse(text), Err(error), "{text:?}");
        }
        let long = "a".repeat(MAX_TEMPLATE_CHARS + 1);
        assert_eq!(FileNameTemplate::parse(&long), Err(TemplateError::TooLong));
        let longest = "é".repeat(MAX_TEMPLATE_CHARS);
        assert!(FileNameTemplate::parse(&longest).is_ok());
        assert_eq!(template("  {date}  ").as_str(), "{date}");
    }

    #[test]
    fn refusals_are_short_sentences() {
        for error in [
            TemplateError::Empty,
            TemplateError::TooLong,
            TemplateError::ForbiddenCharacter,
            TemplateError::ControlCharacter,
            TemplateError::UnmatchedBrace,
            TemplateError::UnknownToken,
        ] {
            let text = error.to_string();
            assert!(text.ends_with('.'), "{text}");
            assert!(text.chars().count() <= 64, "{text}");
        }
        assert_eq!(
            TemplateError::UnknownToken.to_string(),
            "Use only {date}, {time}, {canvas}, {scene} and {counter}."
        );
        assert_eq!(
            TemplateError::UnmatchedBrace.to_string(),
            "Close each brace, or write {{ or }}."
        );
    }

    #[test]
    fn canvas_and_scene_names_cannot_make_a_path_or_a_bad_name() {
        for scene in [
            "../x",
            "a\\b",
            "C:",
            "a/b/c",
            "x\u{0}y",
            "\u{202E}gpj.exe",
            "a?*|<>\"",
        ] {
            let fields = NameFields {
                scene: Some(scene),
                ..FIELDS
            };
            let file = name("{scene} {counter}", &fields, 1);
            assert!(!file.contains(FORBIDDEN), "{file:?}");
            assert!(!file.chars().any(char::is_control), "{file:?}");
            assert!(!file.chars().any(is_bidi_control), "{file:?}");
            assert!(!file.starts_with('.'), "{file:?}");
        }
        let fields = NameFields {
            scene: Some("../x"),
            ..FIELDS
        };
        assert_eq!(name("{scene}", &fields, 1), "_x.mp4");
        let tabbed = NameFields {
            scene: Some("a\t\tb"),
            ..FIELDS
        };
        assert_eq!(name("{scene}", &tabbed, 1), "a__b.mp4");
    }

    #[test]
    fn trailing_dots_and_spaces_go() {
        let fields = NameFields {
            scene: Some("Intro. . "),
            ..FIELDS
        };
        assert_eq!(name("{scene}", &fields, 1), "Intro.mp4");
        assert_eq!(name("Take {scene}.", &FIELDS, 1), "Take.mp4");
        assert_eq!(name("..hidden", &FIELDS, 1), "hidden.mp4");
    }

    #[test]
    fn device_names_windows_reserves_are_changed() {
        for (text, expected) in [
            ("CON", "CON_.mp4"),
            ("nul", "nul_.mp4"),
            ("Aux", "Aux_.mp4"),
            ("prn.take", "prn_.take.mp4"),
            ("COM1", "COM1_.mp4"),
            ("lpt9", "lpt9_.mp4"),
            ("COM\u{00B9}", "COM\u{00B9}_.mp4"),
            ("CONSOLE", "CONSOLE.mp4"),
            ("COM10", "COM10.mp4"),
            ("Con game", "Con game.mp4"),
        ] {
            assert_eq!(name(text, &FIELDS, 1), expected, "{text:?}");
        }
        let fields = NameFields {
            scene: Some("CON"),
            ..FIELDS
        };
        assert_eq!(name("{scene}", &fields, 2), "CON_ (2).mp4");
    }

    #[test]
    fn a_name_never_reads_as_a_repaired_copy() {
        for (text, expected) in [
            ("clip.recovered", "clip_recovered.mp4"),
            ("clip.RECOVERED-2", "clip_RECOVERED-2.mp4"),
            ("clip.recovered-x", "clip.recovered-x.mp4"),
            ("clip.recovered.take", "clip.recovered.take.mp4"),
            // Letters whose lowercase is longer do not move the suffix.
            ("\u{130}\u{130}.recovered", "\u{130}\u{130}_recovered.mp4"),
            ("\u{130}.Recovered-12", "\u{130}_Recovered-12.mp4"),
        ] {
            assert_eq!(name(text, &FIELDS, 1), expected, "{text:?}");
        }
    }

    #[test]
    fn long_names_are_cut_on_a_character_and_still_numbered() {
        let canvas = "c".repeat(100);
        let scene = "é".repeat(100);
        let fields = NameFields {
            canvas: Some(&canvas),
            scene: Some(&scene),
            ..FIELDS
        };
        // Values are cut first.
        let file = name("{canvas}", &fields, 1);
        assert_eq!(file, format!("{}.mp4", "c".repeat(MAX_VALUE_CHARS)));
        // Then the whole stem, on a character boundary.
        let long = "{scene}{scene}{scene}{counter}";
        let first = name(long, &fields, 1);
        let second = name(long, &fields, 2);
        let stem = first.strip_suffix(".mp4").unwrap();
        assert!(stem.len() <= MAX_STEM_BYTES);
        assert!(stem.ends_with('é'));
        // The counter was cut away, so the suffix numbers the name.
        assert_eq!(second, format!("{stem} (2).mp4"));
        // Worst case: what the journal and a repair add still fits.
        let worst = format!("{stem} ({UNTIMED_ATTEMPTS}).recovered-99.mp4.orjournal");
        assert!(worst.len() <= 255, "{}", worst.len());
        assert!(worst.encode_utf16().count() <= 255);
    }

    #[test]
    fn every_name_of_every_attempt_differs() {
        for text in [
            FileNameTemplate::DEFAULT,
            "Take {counter}",
            "Gameplay",
            "{scene}",
        ] {
            let template = template(text);
            let names: std::collections::HashSet<String> = (1..=200)
                .map(|attempt| template.file_name(&FIELDS, attempt, "mp4"))
                .collect();
            assert_eq!(names.len(), 200, "{text:?}");
        }
    }

    #[test]
    fn an_attempt_of_zero_is_the_first() {
        assert_eq!(
            FileNameTemplate::default().file_name(&FIELDS, 0, "mp4"),
            "Open Record 2026-12-13 14-05-09.mp4"
        );
        assert_eq!(name("Take {counter}", &FIELDS, 0), "Take 001.mp4");
    }

    #[test]
    fn a_later_part_is_named_after_the_first_file_with_its_number() {
        let first = "Open Record 2026-12-13 14-05-09";
        assert_eq!(
            part_file_name(first, 2, 1, "mp4"),
            "Open Record 2026-12-13 14-05-09 part 002.mp4"
        );
        assert_eq!(
            part_file_name(first, 2, 2, "mkv"),
            "Open Record 2026-12-13 14-05-09 part 002 (2).mkv"
        );
        assert_eq!(
            part_file_name("Take 004", 1_234, 0, ""),
            "Take 004 part 1234"
        );
        // Parts sort in order, as long as they keep three digits.
        let mut names: Vec<String> = (2..=120)
            .map(|part| part_file_name(first, part, 1, "mp4"))
            .collect();
        let sorted = {
            let mut sorted = names.clone();
            sorted.sort();
            sorted
        };
        assert_eq!(names, sorted);
        names.dedup();
        assert_eq!(names.len(), 119);
    }

    #[test]
    fn a_part_name_fits_in_a_file_name_with_every_suffix() {
        // The longest first stem a recording can have: a full stem and a
        // ` (9999)` after it.
        let long = format!("{} (9999)", "é".repeat(MAX_STEM_BYTES / 2));
        let name = part_file_name(&long, 9_999, PART_ATTEMPTS, "webm");
        let journal = format!("{name}.recovered-99.orjournal");
        assert!(journal.len() <= 255, "{} bytes", journal.len());
        assert!(journal.encode_utf16().count() <= 255);
        // A first stem that would read as a repaired copy once a part
        // number follows it does not: the number ends the name.
        let part = part_file_name("clip.recovered", 2, 1, "mp4");
        assert!(part.ends_with(" part 002.mp4"), "{part}");
    }

    #[test]
    fn tokens_are_reported() {
        let template = template("{scene} {counter}");
        assert!(template.has(Token::Scene));
        assert!(template.has(Token::Counter));
        assert!(!template.has(Token::Date));
        let listed: Vec<&str> = Token::ALL.iter().map(|token| token.as_str()).collect();
        assert_eq!(
            listed,
            ["{date}", "{time}", "{canvas}", "{scene}", "{counter}"]
        );
    }
}
