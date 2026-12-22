//! The views say nothing that bypasses the catalog (ADR-0118, ADR-0158,
//! ADR-0207): a check over the text of their sources.
//!
//! Every `.rs` file of `crates/ui/src` is read, outside the catalog's own
//! folder, the test files and the files [`NOT_COVERED`] names: a file
//! added later is covered from its first line. Every string literal of a
//! covered file, outside its tests and its comments, is read. A literal
//! that looks like words a person reads (a capital letter first, or a
//! space between letters) fails the test, unless the allowlist below
//! names it with the reason it is not user-facing. Identifiers such as
//! `settings-rail` or `{}` patterns pass.

use std::path::{Path, PathBuf};

/// The folder of the catalog itself, whose tables are the text.
const CATALOG: &str = "locale/";

/// Files of `crates/ui/src` not covered yet, with the reason: the views
/// still in English, and the files whose text is never drawn. A file
/// listed here must still hold text that looks like words, so a file
/// moved onto the catalog leaves the list, and the list only shrinks.
const NOT_COVERED: &[(&str, &str)] = &[
    (
        "app.rs",
        "still English: the window title and a startup notice",
    ),
    (
        "components/headless.rs",
        "the headless test harness's messages, never drawn",
    ),
    (
        "probe.rs",
        "a render probe's labels and its panic text, never drawn",
    ),
    (
        "services.rs",
        "still English: the reasons a service is not in this build",
    ),
    (
        "test_keys.rs",
        "the headless tests' keystrokes and their panic text, never drawn",
    ),
    ("theme.rs", "still English: the theme and backdrop names"),
    (
        "tokens/contrast.rs",
        "the contrast audit's report, read in tests, never drawn",
    ),
    (
        "views/a11y_audit.rs",
        "the accessibility audit's role names and findings, read in tests, never drawn",
    ),
    (
        "views/production/actions.rs",
        "still English: a part of Production",
    ),
    (
        "views/production/camera_setup.rs",
        "still English: a part of Production",
    ),
    (
        "views/production/capture.rs",
        "still English: a part of Production",
    ),
    (
        "views/production/channels.rs",
        "still English: a part of Production",
    ),
    (
        "views/production/controls.rs",
        "still English: a part of Production",
    ),
    (
        "views/production/demo.rs",
        "sample names of the demo layout, kept as written",
    ),
    (
        "views/production/drawers.rs",
        "still English: a part of Production",
    ),
    (
        "views/production/hotkeys.rs",
        "still English: a part of Production",
    ),
    (
        "views/production/hotkeys/background.rs",
        "still English: a part of Production",
    ),
    (
        "views/production/hotkeys/custom.rs",
        "still English: a part of Production",
    ),
    (
        "views/production/inspector/draw.rs",
        "still English: the source inspector",
    ),
    (
        "views/production/inspector/mod.rs",
        "still English: the source inspector",
    ),
    (
        "views/production/inspector/model.rs",
        "the chroma swatch names, drawn by inspector/draw.rs, still English",
    ),
    (
        "views/production/inspector/status.rs",
        "still English: the source inspector",
    ),
    (
        "views/production/media_fakes.rs",
        "test doubles of the media ports, never drawn",
    ),
    (
        "views/production/mixer/draw_effects.rs",
        "still English: the mixer's effect editors (audio lane)",
    ),
    (
        "views/production/mixer/editor.rs",
        "still English: the mixer's effect editors (audio lane)",
    ),
    (
        "views/production/mixer/effects.rs",
        "still English: the mixer's effect editors (audio lane)",
    ),
    (
        "views/production/mixer/preset_files.rs",
        "still English: the mixer's preset files (audio lane)",
    ),
    (
        "views/production/mod.rs",
        "still English: a part of Production",
    ),
    (
        "views/production/readout.rs",
        "still English: a part of Production",
    ),
    (
        "views/production/scenes/demo.rs",
        "sample names of the demo scenes, kept as written",
    ),
    (
        "views/production/scenes/display_picker/draw.rs",
        "still English: the scenes rail and the source settings",
    ),
    (
        "views/production/scenes/display_picker/mod.rs",
        "still English: the scenes rail and the source settings",
    ),
    (
        "views/production/scenes/display_picker/model.rs",
        "still English: the scenes rail and the source settings",
    ),
    (
        "views/production/scenes/keys.rs",
        "still English: the scenes rail and the source settings",
    ),
    (
        "views/production/scenes/menus.rs",
        "still English: the scenes rail and the source settings",
    ),
    (
        "views/production/scenes/mod.rs",
        "still English: the scenes rail and the source settings",
    ),
    (
        "views/production/scenes/scene_list.rs",
        "still English: the scenes rail and the source settings",
    ),
    (
        "views/production/scenes/source_settings.rs",
        "still English: the scenes rail and the source settings",
    ),
    (
        "views/production/scenes/source_status.rs",
        "still English: the scenes rail and the source settings",
    ),
    (
        "views/production/scenes/source_tree.rs",
        "still English: the scenes rail and the source settings",
    ),
    (
        "views/production/scenes/video_file_settings.rs",
        "still English: the scenes rail and the source settings",
    ),
    (
        "views/production/stage/mod.rs",
        "still English: a part of Production",
    ),
    (
        "views/production/studio.rs",
        "still English: a part of Production",
    ),
    (
        "views/production/studio/program_view.rs",
        "still English: a part of Production",
    ),
    (
        "views/production/transport.rs",
        "still English: a part of Production",
    ),
    (
        "views/production/workspace/buttons.rs",
        "still English: the workspace menu and its states",
    ),
    (
        "views/production/workspace/menu.rs",
        "still English: the workspace menu and its states",
    ),
    (
        "views/production/workspace/mod.rs",
        "still English: the workspace menu and its states",
    ),
    (
        "views/production/workspace/state.rs",
        "still English: the workspace menu and its states",
    ),
    ("views/projector.rs", "still English"),
    ("views/projector/windows.rs", "still English"),
    (
        "views/settings/backup.rs",
        "still English: a Settings page or its parts",
    ),
    (
        "views/settings/debug_start.rs",
        "still English: a Settings page or its parts",
    ),
    (
        "views/settings/destinations/catalog.rs",
        "still English: a Settings page or its parts",
    ),
    (
        "views/settings/destinations/demo.rs",
        "sample names of the demo destinations, kept as written",
    ),
    (
        "views/settings/destinations/form.rs",
        "still English: a Settings page or its parts",
    ),
    (
        "views/settings/destinations/form_view.rs",
        "still English: a Settings page or its parts",
    ),
    (
        "views/settings/destinations/list.rs",
        "still English: a Settings page or its parts",
    ),
    (
        "views/settings/destinations/mod.rs",
        "still English: a Settings page or its parts",
    ),
    (
        "views/settings/destinations/picker.rs",
        "still English: a Settings page or its parts",
    ),
    (
        "views/settings/destinations/stream_metadata.rs",
        "still English: a Settings page or its parts",
    ),
    (
        "views/settings/destinations/stream_profile.rs",
        "still English: a Settings page or its parts",
    ),
    (
        "views/settings/destinations/tests_background.rs",
        "test doubles of the destinations, never drawn",
    ),
    (
        "views/settings/hotkeys.rs",
        "still English: a Settings page or its parts",
    ),
    (
        "views/settings/hotkeys/editor.rs",
        "still English: a Settings page or its parts",
    ),
    (
        "views/settings/test_catalog.rs",
        "a test catalog of destinations, never drawn",
    ),
];

/// What Settings > General names as still in English (`LanguageScope`),
/// in English and in French, with the files each stands for.
const STILL_ENGLISH: &[(&str, &str, &str)] = &[
    (
        "views/settings/destinations/",
        "Destinations",
        "Destinations",
    ),
    ("views/settings/hotkeys", "Hotkeys", "Raccourcis"),
    ("views/settings/backup.rs", "settings backup", "sauvegarde"),
    ("views/projector", "projector windows", "projection"),
    (
        "views/production/scenes/",
        "scenes and sources",
        "les scènes et les sources",
    ),
    (
        "views/production/inspector/",
        "source inspector",
        "inspecteur de source",
    ),
    ("views/production/studio", "studio mode", "mode studio"),
    ("views/production/channels.rs", "channels", "chaînes"),
    (
        "views/production/workspace/",
        "workspace menu",
        "menu de l’espace de travail",
    ),
    (
        "views/production/mixer/",
        "mixer's effects",
        "effets de la table de mixage",
    ),
];

/// The sentence on the General page follows [`NOT_COVERED`]: an area is
/// named while one of its files is still English, and no longer.
#[test]
fn the_general_page_names_what_is_still_in_english() {
    use super::{text, Key, Language};

    let english = text(Key::LanguageScope, Language::English);
    let french = text(Key::LanguageScope, Language::French);
    for (area, in_english, in_french) in STILL_ENGLISH {
        let left = NOT_COVERED
            .iter()
            .any(|(file, reason)| file.starts_with(area) && reason.starts_with("still English"));
        assert_eq!(english.contains(in_english), left, "{area}: {english}");
        assert_eq!(french.contains(in_french), left, "{area}: {french}");
    }
    // A page of Settings is always named by itself, not by "some
    // controls". The debug build's captures name no page.
    for (file, reason) in NOT_COVERED {
        if file.starts_with("views/settings/")
            && reason.starts_with("still English")
            && *file != "views/settings/debug_start.rs"
        {
            assert!(
                STILL_ENGLISH
                    .iter()
                    .any(|(area, ..)| file.starts_with(area)),
                "{file} is still English: name its page in LanguageScope"
            );
        }
    }
}

/// Literals that look like words but are not shown as text, with the
/// file they are in and the reason.
const ALLOWED: &[(&str, &str, &str)] = &[
    (
        "native/notifications.rs",
        "Cmd+Shift+N",
        "a shortcut, as every shortcut of the app shows it",
    ),
    (
        "native/notifications.rs",
        "Ctrl+Shift+N",
        "a shortcut, as every shortcut of the app shows it",
    ),
    (
        "native/notifications.rs",
        "background event told outside",
        "a log line, never shown",
    ),
    (
        "components/text_input.rs",
        "secrets are not loaded back",
        "a debug assertion's message, never shown",
    ),
    (
        "components/text_input/buffer.rs",
        "Display",
        "a type's name in its Debug output, never shown",
    ),
    (
        "views/settings/audio_devices.rs",
        "{:.1} ms",
        "a duration in milliseconds: a number and the unit's symbol",
    ),
    (
        "views/shell.rs",
        "Shell",
        "a type's name in its Debug output, never shown",
    ),
    (
        "views/shell.rs",
        "OPENRECORD_UI_START",
        "the name of a debug build's environment variable, never shown",
    ),
    (
        "exposure.rs",
        "Exposed",
        "a type's name in its Debug output, never shown",
    ),
    (
        "views/title_bar.rs",
        "Open Record",
        "the name of the app, the same in every language",
    ),
    (
        "views/title_bar.rs",
        "Segoe Fluent Icons",
        "the name of a system font, never shown",
    ),
    (
        "views/title_bar.rs",
        "Segoe MDL2 Assets",
        "the name of a system font, never shown",
    ),
    (
        "views/settings/system_report.rs",
        "Direct3D 11",
        "the name of a Windows interface, the same in every language",
    ),
    (
        "views/settings/system_report.rs",
        "Windows.Graphics.Capture",
        "the name of a Windows interface, the same in every language",
    ),
    (
        "views/settings/system_report.rs",
        "Desktop Duplication",
        "the name of a Windows interface, the same in every language",
    ),
    (
        "views/settings/system_report.rs",
        "NVIDIA NVENC",
        "the name of NVIDIA's encoder, the same in every language",
    ),
    (
        "views/production/indicators/mod.rs",
        "CPU",
        "an acronym French writes the same, the caption of a busy engine",
    ),
    (
        "views/production/indicators/mod.rs",
        "GPU",
        "an acronym French writes the same, the caption of a busy engine",
    ),
    (
        "views/production/indicators/mod.rs",
        "VRAM",
        "an acronym French writes the same, the caption of a memory reading",
    ),
    (
        "views/production/indicators/mod.rs",
        "RAM",
        "an acronym French writes the same, the caption of a memory reading",
    ),
    (
        "views/production/library/model.rs",
        "MP4",
        "a format name, the same in every language",
    ),
    (
        "views/production/library/model.rs",
        "Matroska",
        "a format name, the same in every language",
    ),
    (
        "views/production/scenes/slideshow_settings.rs",
        "2 s",
        "a duration in unit symbols, written the same in English and French",
    ),
    (
        "views/production/scenes/slideshow_settings.rs",
        "3 s",
        "a duration in unit symbols, written the same in English and French",
    ),
    (
        "views/production/scenes/slideshow_settings.rs",
        "5 s",
        "a duration in unit symbols, written the same in English and French",
    ),
    (
        "views/production/scenes/slideshow_settings.rs",
        "10 s",
        "a duration in unit symbols, written the same in English and French",
    ),
    (
        "views/production/scenes/slideshow_settings.rs",
        "30 s",
        "a duration in unit symbols, written the same in English and French",
    ),
    (
        "views/production/scenes/slideshow_settings.rs",
        "1 min",
        "a duration in unit symbols, written the same in English and French",
    ),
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
        "views/production/live.rs",
        "go live: a channel's switch",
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

/// Every `.rs` file of `crates/ui/src`, sorted, as paths relative to
/// `crates/ui/src` with forward slashes.
fn source_files() -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    walk(&root, &mut files);
    let mut names: Vec<String> = files
        .iter()
        .map(|path| {
            path.strip_prefix(&root)
                .expect("under src")
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    names.sort();
    names
}

/// Whether the file `name` of `crates/ui/src` is checked: anything but
/// the catalog, a test file, or a file [`NOT_COVERED`] names.
fn is_covered(name: &str) -> bool {
    !name.starts_with(CATALOG)
        && !name.ends_with("_tests.rs")
        && !name.ends_with("/tests.rs")
        && name != "tests.rs"
        && NOT_COVERED.iter().all(|(file, _)| *file != name)
}

/// The covered `.rs` files of `crates/ui/src`, sorted.
fn covered_files() -> Vec<String> {
    source_files()
        .into_iter()
        .filter(|name| is_covered(name))
        .collect()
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
}

#[test]
fn every_file_left_out_still_holds_text_and_says_why() {
    let files = source_files();
    for (file, reason) in NOT_COVERED {
        assert!(!reason.is_empty(), "{file}: say why it is left out");
        assert!(
            files.iter().any(|name| name == file),
            "{file} is left out but not there"
        );
        assert!(
            !wordy(file).is_empty(),
            "{file} holds no text any more: remove it from NOT_COVERED"
        );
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
fn every_file_is_covered_by_default() {
    let files = covered_files();
    for covered in [
        "views/settings/accounts.rs",
        "views/settings/recording/output.rs",
        "views/recovery/model.rs",
        "views/production/library/model.rs",
        "views/production/indicators/mod.rs",
        "views/production/scenes/collections.rs",
    ] {
        assert!(files.contains(&covered.to_owned()), "{covered}");
    }
    assert!(!files.iter().any(|file| file.ends_with("_tests.rs")));
    assert!(!files.iter().any(|file| file.starts_with(CATALOG)));
    assert!(
        is_covered("views/a_view_added_later.rs"),
        "a new file is covered without being listed"
    );
    assert!(!is_covered("views/settings/backup.rs"));
}
