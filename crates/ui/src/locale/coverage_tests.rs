//! The views moved onto the catalog say nothing that bypasses it
//! (ADR-0118, ADR-0158): a check over the text of their sources.
//!
//! Every string literal of a covered file, outside its tests and its
//! comments, is read. A literal that looks like words a person reads (a
//! capital letter first, or a space between letters) fails the test,
//! unless the allowlist below names it with the reason it is not
//! user-facing. Identifiers such as `settings-rail` or `{}` patterns
//! pass. A covered folder is walked, so a file added to it later is
//! checked too.

use std::path::{Path, PathBuf};

/// Folders and files of `crates/ui/src` whose views are on the catalog.
/// A folder covers every `.rs` file under it.
const COVERED: &[&str] = &[
    "views/production/live.rs",
    "views/production/stream_health.rs",
    "views/production/stream_status.rs",
    "views/settings/accounts.rs",
    "views/settings/audio_settings.rs",
    "views/settings/category.rs",
    "views/settings/info_pages.rs",
    "views/settings/language.rs",
    "views/settings/page.rs",
    "views/settings/rail.rs",
    "views/settings/search.rs",
    "views/settings/search_bar.rs",
    "views/settings/service_notice.rs",
    "views/settings/recording.rs",
    "views/settings/recording",
    "views/settings/recording_names.rs",
    "views/settings/recording_space.rs",
    "views/settings/status_pages.rs",
    "views/settings/updates.rs",
    "views/settings/video.rs",
    "views/settings/video",
    "views/settings/virtual_camera.rs",
    "views/update.rs",
    "views/routing_matrix",
    "views/routing_modes",
    "views/production/mixer/dock.rs",
    "views/production/mixer/draw.rs",
    "views/production/mixer/fader.rs",
    "views/production/mixer/label.rs",
    "views/production/mixer/meter.rs",
    "views/production/mixer/mod.rs",
    "views/production/mixer/monitor.rs",
    "views/production/mixer/pan.rs",
    "views/production/mixer/panel.rs",
    "views/production/mixer/routes.rs",
    "views/production/mixer/rows.rs",
    "views/production/mixer/rows",
    "views/production/mixer/trim.rs",
    "views/production/mixer/patchbay",
];

/// Files under a covered folder that are not covered, with the reason.
const NOT_COVERED: &[(&str, &str)] = &[];

/// Literals that look like words but are not shown as text, with the
/// file they are in and the reason.
const ALLOWED: &[(&str, &str, &str)] = &[
    (
        "views/production/live.rs",
        "go live: the start or stop did not complete",
        "a log message, never shown",
    ),
    (
        "views/production/live.rs",
        "go live: retry",
        "a log message, never shown",
    ),
    (
        "views/settings/video.rs",
        "FPS",
        "a suffix a typed frame rate may end with, read and never shown",
    ),
    (
        "views/routing_matrix/draw.rs",
        "F2",
        "the name of a key, the same in every language",
    ),
    (
        "views/routing_matrix/draw.rs",
        "\\u{2212}1 dB",
        "a level in decibels: a number and the unit's symbol",
    ),
    (
        "views/routing_matrix/draw.rs",
        "+1 dB",
        "a level in decibels: a number and the unit's symbol",
    ),
    (
        "views/routing_matrix/draw.rs",
        "0 dB",
        "a level in decibels: a number and the unit's symbol",
    ),
    (
        "views/routing_matrix/grid.rs",
        "0.0 dB",
        "a level in decibels: a number and the unit's symbol",
    ),
    (
        "views/routing_matrix/grid.rs",
        "{db:+.1} dB",
        "a level in decibels: a number and the unit's symbol",
    ),
    (
        "views/routing_matrix/grid.rs",
        "-inf dB",
        "a level in decibels: a number and the unit's symbol",
    ),
    (
        "views/production/mixer/draw.rs",
        "Mixer",
        "a key context, never shown",
    ),
    (
        "views/production/mixer/draw.rs",
        "Mixer && !TextInput",
        "a key context predicate, never shown",
    ),
    (
        "views/production/mixer/draw.rs",
        "FX",
        "the effects button's mark, as mixing desks print it in every language",
    ),
    (
        "views/production/mixer/draw.rs",
        "M",
        "the mute button's mark, as mixing desks print it in every language",
    ),
    (
        "views/production/mixer/draw.rs",
        "S",
        "the solo button's mark, as mixing desks print it in every language",
    ),
    (
        "views/production/mixer/fader.rs",
        "-inf dB",
        "a level in decibels: a number and the unit's symbol",
    ),
    (
        "views/production/mixer/fader.rs",
        "0.0 dB",
        "a level in decibels: a number and the unit's symbol",
    ),
    (
        "views/production/mixer/fader.rs",
        "{:+.1} dB",
        "a level in decibels: a number and the unit's symbol",
    ),
    (
        "views/production/mixer/label.rs",
        "F2",
        "the name of a key, the same in every language",
    ),
    (
        "views/production/mixer/rows.rs",
        "Master",
        "the kind of a strip, read by tests and never drawn",
    ),
    (
        "views/production/mixer/rows.rs",
        "Submix",
        "the kind of a strip, read by tests and never drawn",
    ),
    (
        "views/production/mixer/rows.rs",
        "Group",
        "the kind of a strip, read by tests and never drawn",
    ),
    (
        "views/production/mixer/rows.rs",
        "Aux",
        "the kind of a strip, read by tests and never drawn",
    ),
    (
        "views/production/mixer/rows.rs",
        "Monitor",
        "the kind of a strip, read by tests and never drawn",
    ),
    (
        "views/production/mixer/rows.rs",
        "Input",
        "the kind of a strip, read by tests and never drawn",
    ),
    (
        "views/production/mixer/rows.rs",
        "Track",
        "the kind of a strip, read by tests and never drawn",
    ),
    (
        "views/production/mixer/rows/sends.rs",
        "M",
        "the mute button's mark, as mixing desks print it in every language",
    ),
    (
        "views/production/mixer/patchbay/menu.rs",
        "Cmd+",
        "a modifier's name in a shortcut, as every shortcut of the app shows it",
    ),
    (
        "views/production/mixer/patchbay/menu.rs",
        "Ctrl+",
        "a modifier's name in a shortcut, as every shortcut of the app shows it",
    ),
    (
        "views/production/mixer/patchbay/menu.rs",
        "Shift+",
        "a modifier's name in a shortcut, as every shortcut of the app shows it",
    ),
    (
        "views/production/mixer/patchbay/menu.rs",
        "Meta+",
        "a modifier's name in a shortcut, as every shortcut of the app shows it",
    ),
    (
        "views/production/mixer/patchbay/menu.rs",
        "Control+",
        "a modifier's name in a shortcut, as every shortcut of the app shows it",
    ),
    (
        "views/production/mixer/patchbay/menu.rs",
        "F2",
        "the name of a key in a shortcut, as every shortcut of the app shows it",
    ),
    (
        "views/production/mixer/patchbay/menu.rs",
        "M",
        "the name of a key in a shortcut, as every shortcut of the app shows it",
    ),
    (
        "views/production/mixer/patchbay/menu.rs",
        "G",
        "the name of a key in a shortcut, as every shortcut of the app shows it",
    ),
    (
        "views/production/mixer/patchbay/menu.rs",
        "C",
        "the name of a key in a shortcut, as every shortcut of the app shows it",
    ),
    (
        "views/production/mixer/patchbay/menu.rs",
        "Delete",
        "the name of a key in a shortcut, as every shortcut of the app shows it",
    ),
    (
        "views/production/mixer/patchbay/menu.rs",
        "P",
        "the name of a key in a shortcut, as every shortcut of the app shows it",
    ),
    (
        "views/production/mixer/patchbay/menu.rs",
        "A",
        "the name of a key in a shortcut, as every shortcut of the app shows it",
    ),
    (
        "views/production/mixer/patchbay/menu.rs",
        "V",
        "the name of a key in a shortcut, as every shortcut of the app shows it",
    ),
    (
        "views/production/mixer/patchbay/menu.rs",
        "F",
        "the name of a key in a shortcut, as every shortcut of the app shows it",
    ),
    (
        "views/production/mixer/patchbay/meters.rs",
        "a few channels",
        "a test's expect message, never shown",
    ),
    (
        "views/production/mixer/patchbay/mod.rs",
        "Group",
        "the name a new group is stored with in the routing, as the routing's default names are",
    ),
    (
        "views/production/mixer/patchbay/mod.rs",
        "Patchbay",
        "a key context, never shown",
    ),
    (
        "views/production/mixer/patchbay/paint.rs",
        "{db:+.1} dB",
        "a level in decibels: a number and the unit's symbol",
    ),
];

/// A string literal of a source: its line and its text, escapes kept as
/// written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Literal {
    pub(super) line: usize,
    pub(super) text: String,
}

/// Where the first inline test module of `source` starts: a
/// `#[cfg(test)]` followed, past other attributes, by `mod name {`. A
/// `#[cfg(test)]` on an import, a function or a module in its own file
/// (`mod name;`) does not end the scan: what follows is still drawn.
fn tests_start(source: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(found) = source[from..].find("#[cfg(test)]") {
        let at = from + found;
        let mut rest = source[at + "#[cfg(test)]".len()..].trim_start();
        while rest.starts_with("#[") {
            let Some(close) = rest.find(']') else { break };
            rest = rest[close + 1..].trim_start();
        }
        let inline = rest.strip_prefix("mod ").is_some_and(|module| {
            module
                .find(['{', ';'])
                .is_some_and(|end| module.as_bytes()[end] == b'{')
        });
        if inline {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

/// The string literals of `source` outside comments, up to its test
/// module: the tests assert on the text and are not drawn. Handles
/// escapes, `\` line continuations, raw strings and character literals
/// (so `'"'` opens no string).
pub(super) fn literals(source: &str) -> Vec<Literal> {
    let source = tests_start(source).map_or(source, |at| &source[..at]);
    let mut lexer = Lexer {
        chars: source.chars().collect(),
        at: 0,
        line: 1,
    };
    let mut found = Vec::new();
    while let Some(c) = lexer.peek(0) {
        match c {
            '\n' => {
                lexer.line += 1;
                lexer.at += 1;
            }
            '/' if lexer.peek(1) == Some('/') => lexer.line_comment(),
            '/' if lexer.peek(1) == Some('*') => lexer.block_comment(),
            '\'' => lexer.char_or_lifetime(),
            'r' if lexer.raw_string_starts() => found.push(lexer.raw_string()),
            '"' => found.push(lexer.string()),
            _ => lexer.at += 1,
        }
    }
    found
}

/// A cursor over the characters of a source.
struct Lexer {
    chars: Vec<char>,
    at: usize,
    line: usize,
}

impl Lexer {
    /// The character `ahead` places after the cursor.
    fn peek(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at + ahead).copied()
    }

    /// Past a `//` comment, up to its line break.
    fn line_comment(&mut self) {
        while self.peek(0).is_some_and(|c| c != '\n') {
            self.at += 1;
        }
    }

    /// Past a `/* */` comment, nested ones included.
    fn block_comment(&mut self) {
        let mut depth = 0;
        while let Some(c) = self.peek(0) {
            if c == '/' && self.peek(1) == Some('*') {
                depth += 1;
                self.at += 2;
            } else if c == '*' && self.peek(1) == Some('/') {
                depth -= 1;
                self.at += 2;
                if depth == 0 {
                    return;
                }
            } else {
                if c == '\n' {
                    self.line += 1;
                }
                self.at += 1;
            }
        }
    }

    /// Past a character literal, or the quote of a lifetime or a label.
    fn char_or_lifetime(&mut self) {
        if self.peek(1) == Some('\\') {
            self.at += 2;
            while self.peek(0).is_some_and(|c| c != '\'') {
                self.at += 1;
            }
            self.at += 1;
        } else if self.peek(2) == Some('\'') {
            self.at += 3;
        } else {
            self.at += 1;
        }
    }

    /// Whether the `r` at the cursor opens a raw string, rather than
    /// ending a name.
    fn raw_string_starts(&self) -> bool {
        let after_name = self
            .at
            .checked_sub(1)
            .and_then(|before| self.chars.get(before))
            .is_some_and(|before| before.is_alphanumeric() || *before == '_');
        let mut ahead = 1;
        while self.peek(ahead) == Some('#') {
            ahead += 1;
        }
        !after_name && self.peek(ahead) == Some('"')
    }

    /// The raw string at the cursor, which opens one.
    fn raw_string(&mut self) -> Literal {
        let line = self.line;
        self.at += 1;
        let mut hashes = 0;
        while self.peek(0) == Some('#') {
            hashes += 1;
            self.at += 1;
        }
        self.at += 1;
        let mut text = String::new();
        while let Some(c) = self.peek(0) {
            if c == '"' && (1..=hashes).all(|k| self.peek(k) == Some('#')) {
                self.at += 1 + hashes;
                break;
            }
            if c == '\n' {
                self.line += 1;
            }
            text.push(c);
            self.at += 1;
        }
        Literal { line, text }
    }

    /// The string at the cursor, which opens one: escapes kept as
    /// written, a `\` continuation and the indentation after it left out.
    fn string(&mut self) -> Literal {
        let line = self.line;
        let mut text = String::new();
        self.at += 1;
        while let Some(c) = self.peek(0) {
            match c {
                '"' => break,
                '\\' if self.peek(1) == Some('\n') => {
                    self.at += 1;
                    while let Some(space) = self.peek(0).filter(|c| c.is_whitespace()) {
                        if space == '\n' {
                            self.line += 1;
                        }
                        self.at += 1;
                    }
                }
                '\\' => {
                    text.push('\\');
                    text.extend(self.peek(1));
                    self.at += 2;
                }
                c => {
                    if c == '\n' {
                        self.line += 1;
                    }
                    text.push(c);
                    self.at += 1;
                }
            }
        }
        self.at += 1;
        Literal { line, text }
    }
}

/// Whether `text` reads as words a person is shown: it starts with a
/// capital letter, or, once its `{…}` slots are left out, holds a letter
/// and a space (`"{kbps} kbps"`). A type name such as `UpdatesPage` (a
/// `Debug` output) is not words: one identifier with a capital after a
/// small letter. A single small word (`"frame"`) cannot be told from an
/// identifier and passes.
pub(super) fn looks_like_words(text: &str) -> bool {
    let type_name = text.chars().all(|c| c.is_ascii_alphanumeric())
        && text
            .as_bytes()
            .windows(2)
            .any(|pair| pair[0].is_ascii_lowercase() && pair[1].is_ascii_uppercase());
    if type_name {
        return false;
    }
    if text.starts_with(char::is_uppercase) {
        return true;
    }
    let mut bare = String::new();
    let mut depth = 0_usize;
    for c in text.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            c if depth == 0 => bare.push(c),
            _ => {}
        }
    }
    bare.chars().any(char::is_alphabetic) && bare.chars().any(char::is_whitespace)
}

/// The `.rs` files of `crates/ui/src/<covered>`, sorted, as paths
/// relative to `crates/ui/src` with forward slashes.
fn covered_files() -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    for covered in COVERED {
        let path = root.join(covered);
        assert!(path.exists(), "{covered} is listed but not there");
        if path.is_dir() {
            walk(&path, &mut files);
        } else {
            files.push(path);
        }
    }
    let mut names: Vec<String> = files
        .iter()
        .map(|path| {
            path.strip_prefix(&root)
                .expect("under src")
                .to_string_lossy()
                .replace('\\', "/")
        })
        .filter(|name| !name.ends_with("_tests.rs") && !name.ends_with("/tests.rs"))
        .filter(|name| NOT_COVERED.iter().all(|(file, _)| file != name))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Every `.rs` file under `dir`.
pub(super) fn walk(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("a readable folder") {
        let path = entry.expect("a folder entry").path();
        if path.is_dir() {
            walk(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
}

/// The literals of the covered file `name` that look like words.
fn wordy(name: &str) -> Vec<Literal> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(name);
    let source = std::fs::read_to_string(&path).expect("a readable source");
    literals(&source)
        .into_iter()
        .filter(|literal| looks_like_words(&literal.text))
        .collect()
}

#[test]
fn no_visible_string_of_a_covered_view_bypasses_the_catalog() {
    let mut bypasses = Vec::new();
    let mut used = vec![false; ALLOWED.len()];
    for name in covered_files() {
        for literal in wordy(&name) {
            match ALLOWED
                .iter()
                .position(|(file, text, _)| *file == name && *text == literal.text)
            {
                Some(index) => used[index] = true,
                None => bypasses.push(format!("{name}:{}: {:?}", literal.line, literal.text)),
            }
        }
    }
    assert!(
        bypasses.is_empty(),
        "text that bypasses the catalog (move it to a Key, or allow it with a reason):\n{}",
        bypasses.join("\n")
    );
    for ((file, text, _), used) in ALLOWED.iter().zip(used) {
        assert!(used, "{file}: {text:?} is allowed but no longer there");
    }
    for (file, reason) in NOT_COVERED {
        assert!(!reason.is_empty(), "{file}");
    }
}

#[test]
fn the_scan_finds_a_planted_string_and_skips_what_is_not_text() {
    let source = r##"
        // "Commented out"
        /* "Also commented" /* "nested" */ */
        let id = "settings-rail";
        let quote = '"';
        let label = 'outer: loop { break 'outer; };
        let shown = "Shown to the user";
        let wrapped = "first line \
                       Second part";
        let raw = r#"Raw "quoted" text"#;
        let escaped = "say \"hi\" there";
        let pattern = format!("{}.", value);
        f.debug_struct("UpdatesPage");
        let rate = format!("{kbps} kbps");
        let id = format!("audio-bitrate-{key}");
        let joined = format!("{} · {}", a, b);
        #[cfg(test)]
        use std::fmt::Write;
        #[cfg(test)]
        #[path = "x_tests.rs"]
        mod tests;
        let after = "Still drawn";
        #[cfg(test)]
        #[path = "x_tests.rs"]
        mod tests { const T: &str = "Only in a test"; }
    "##;
    let found = literals(source);
    let texts: Vec<&str> = found.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "settings-rail",
            "Shown to the user",
            "first line Second part",
            "Raw \"quoted\" text",
            "say \\\"hi\\\" there",
            "{}.",
            "UpdatesPage",
            "{kbps} kbps",
            "audio-bitrate-{key}",
            "{} · {}",
            "x_tests.rs",
            "Still drawn",
        ]
    );
    assert_eq!(found[1].line, 7);
    assert_eq!(found[3].line, 10);
    let words: Vec<&str> = texts
        .into_iter()
        .filter(|text| looks_like_words(text))
        .collect();
    assert_eq!(
        words,
        [
            "Shown to the user",
            "first line Second part",
            "Raw \"quoted\" text",
            "say \\\"hi\\\" there",
            "{kbps} kbps",
            "Still drawn",
        ]
    );
}

#[test]
fn every_covered_file_is_read() {
    let files = covered_files();
    assert!(files.contains(&"views/settings/accounts.rs".to_owned()));
    assert!(files.contains(&"views/settings/recording/output.rs".to_owned()));
    assert!(!files.iter().any(|file| file.ends_with("_tests.rs")));
}
