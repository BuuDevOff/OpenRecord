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

/// Files of `crates/ui/src` that are not covered, with the reason: their
/// text is never drawn, or is the English a port carries and the log
/// keeps, which the catalog translates where it is shown (ADR-0294). A
/// file listed here must still hold text that looks like words. No view is
/// left in English, and none may be added to this list for that.
const NOT_COVERED: &[(&str, &str)] = &[
    (
        "app.rs",
        "the window's title, the app's name, and a message the shell words again as it shows it",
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
        "the English of what a build lacks, which the ports carry and the log keeps; a page \
         shows it through the service area of the catalog",
    ),
    (
        "test_keys.rs",
        "the headless tests' keystrokes and their panic text, never drawn",
    ),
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
        "the names of keys in English, written out so that drawing formats nothing, and the \
         ARIA names of the web standard; locale/key_names.rs names them in the other \
         languages",
    ),
    (
        "views/production/demo.rs",
        "sample names of the demo layout, kept as written",
    ),
    (
        "native/background_fakes.rs",
        "test doubles of the notification area, never drawn",
    ),
    (
        "views/production/media_fakes.rs",
        "test doubles of the media ports, never drawn",
    ),
    (
        "views/production/scenes/demo.rs",
        "sample names of the demo scenes, kept as written",
    ),
    (
        "views/settings/debug_start.rs",
        "the messages of the start hooks of a debug build, read by developers",
    ),
    (
        "views/settings/destinations/demo.rs",
        "sample names of the demo destinations, kept as written",
    ),
    (
        "views/settings/destinations/tests_background.rs",
        "test doubles of the destinations, never drawn",
    ),
    (
        "views/settings/test_catalog.rs",
        "a test catalog of destinations, never drawn",
    ),
];

/// No file is left out for being still in English.
#[test]
fn nothing_is_left_in_english() {
    for (file, reason) in NOT_COVERED {
        assert!(!reason.contains("still English"), "{file}: {reason}");
    }
}

/// Literals that look like words but are not shown as text, with the
/// file they are in and the reason.
const ALLOWED: &[(&str, &str, &str)] = &[
    (
        "views/production/mixer/patchbay/lit.rs",
        " \\u{2192} ",
        "an arrow between names",
    ),
    (
        "views/settings/destinations/edited_on_air.rs",
        "go live: a channel's title",
        "a line of the log, read by developers",
    ),
    (
        "views/update.rs",
        "an update check or an update failed",
        "a line of the log, read by developers",
    ),
    (
        "native/notifications.rs",
        "background event told outside",
        "a log line, never shown",
    ),
    (
        "components/select.rs",
        "Choice",
        "a type's name in its Debug output, never shown",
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
        "views/projector.rs",
        "a projector window could not be opened",
        "a log line, never shown",
    ),
    (
        "views/production/mixer/effects.rs",
        "{:+.1} dB",
        "a level: a number and the unit's symbol, which the language writes its own way",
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
        "views/welcome.rs",
        "OPENRECORD_UI_START",
        "the name of a debug build's environment variable, never shown",
    ),
    (
        "views/welcome.rs",
        "the welcome will show again",
        "a line of the log, read by developers",
    ),
    (
        "exposure.rs",
        "Exposed",
        "a type's name in its Debug output, never shown",
    ),
    (
        "native/background.rs",
        "Open Record",
        "the name of the app, the same in every language",
    ),
    (
        "views/title_bar.rs",
        "Open Record",
        "the name of the app, the same in every language",
    ),
    (
        "views/title_bar.rs",
        "CARGO_PKG_VERSION",
        "the name of a build variable, read for the badge, never shown",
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
        "views/settings/encoder_why.rs",
        "NVIDIA",
        "the name of a graphics card's maker, the same in every language",
    ),
    (
        "views/settings/encoder_why.rs",
        "AMD",
        "the name of a graphics card's maker, the same in every language",
    ),
    (
        "views/settings/encoder_why.rs",
        "Intel",
        "the name of a graphics card's maker, the same in every language",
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
        "a duration in unit symbols, the same wherever they are in Latin letters",
    ),
    (
        "views/production/scenes/slideshow_settings.rs",
        "3 s",
        "a duration in unit symbols, the same wherever they are in Latin letters",
    ),
    (
        "views/production/scenes/slideshow_settings.rs",
        "5 s",
        "a duration in unit symbols, the same wherever they are in Latin letters",
    ),
    (
        "views/production/scenes/slideshow_settings.rs",
        "10 s",
        "a duration in unit symbols, the same wherever they are in Latin letters",
    ),
    (
        "views/production/scenes/slideshow_settings.rs",
        "30 s",
        "a duration in unit symbols, the same wherever they are in Latin letters",
    ),
    (
        "views/production/scenes/slideshow_settings.rs",
        "1 min",
        "a duration in unit symbols, the same wherever they are in Latin letters",
    ),
    (
        "views/production/scenes/slideshow_settings.rs",
        "2 с",
        "a duration in the unit symbols of Russian",
    ),
    (
        "views/production/scenes/slideshow_settings.rs",
        "3 с",
        "a duration in the unit symbols of Russian",
    ),
    (
        "views/production/scenes/slideshow_settings.rs",
        "5 с",
        "a duration in the unit symbols of Russian",
    ),
    (
        "views/production/scenes/slideshow_settings.rs",
        "10 с",
        "a duration in the unit symbols of Russian",
    ),
    (
        "views/production/scenes/slideshow_settings.rs",
        "30 с",
        "a duration in the unit symbols of Russian",
    ),
    (
        "views/production/scenes/slideshow_settings.rs",
        "1 мин",
        "a duration in the unit symbols of Russian",
    ),
    (
        "views/production/panels/mod.rs",
        "a panel's window could not be opened",
        "a log message, never shown",
    ),
    (
        "views/production/panels/store.rs",
        "the panels' windows were not saved",
        "a log message, never shown",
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
        "views/on_air_switch.rs",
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
        "Output",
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
        "views/production/library/model.rs",
        "Opus",
        "the name of a codec, compared with what a file holds",
    ),
    (
        "views/production/mixer/patchbay/menu.rs",
        "D",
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
    (
        "views/production/channels.rs",
        "RTMP",
        "the name of a protocol, the same in every language",
    ),
    (
        "views/production/channels.rs",
        "RTMPS",
        "the name of a protocol, the same in every language",
    ),
    (
        "views/production/channels.rs",
        "SRT",
        "the name of a protocol, the same in every language",
    ),
    (
        "views/production/channels.rs",
        "WHIP",
        "the name of a protocol, the same in every language",
    ),
    (
        "views/production/drawers.rs",
        "Open Record",
        "the name of the app, the same in every language",
    ),
    (
        "views/production/drawers.rs",
        "CPU",
        "an acronym French writes the same",
    ),
    (
        "views/production/hotkeys/background.rs",
        "Windows",
        "the name of the key, as Windows names it in every language",
    ),
    (
        "views/production/mixer/effects.rs",
        "0.0 dB",
        "a level, a time or a frequency: a number and the unit's symbol",
    ),
    (
        "views/production/mixer/effects.rs",
        "+{:.1} dB",
        "a level, a time or a frequency: a number and the unit's symbol",
    ),
    (
        "views/production/mixer/effects.rs",
        "{:.1} dB",
        "a level, a time or a frequency: a number and the unit's symbol",
    ),
    (
        "views/production/mixer/effects.rs",
        "{value:.1} ms",
        "a level, a time or a frequency: a number and the unit's symbol",
    ),
    (
        "views/production/mixer/effects.rs",
        "{value:.0} ms",
        "a level, a time or a frequency: a number and the unit's symbol",
    ),
    (
        "views/production/mixer/effects.rs",
        "{:.2} s",
        "a level, a time or a frequency: a number and the unit's symbol",
    ),
    (
        "views/production/mixer/effects.rs",
        "{value:.0} Hz",
        "a level, a time or a frequency: a number and the unit's symbol",
    ),
    (
        "views/production/mixer/effects.rs",
        "{:.2} kHz",
        "a level, a time or a frequency: a number and the unit's symbol",
    ),
    (
        "views/production/mixer/effects.rs",
        "{:.1} kHz",
        "a level, a time or a frequency: a number and the unit's symbol",
    ),
    (
        "views/production/mixer/effects.rs",
        "Voice",
        "the English name of the domain, which the catalog translates",
    ),
    (
        "views/production/mixer/effects.rs",
        "Voice in a noisy room",
        "the English name of the domain, which the catalog translates",
    ),
    (
        "views/production/mixer/effects.rs",
        "Even levels",
        "the English name of the domain, which the catalog translates",
    ),
    (
        "views/production/mixer/effects.rs",
        "No clipping",
        "the English name of the domain, which the catalog translates",
    ),
    (
        "views/production/scenes/keys.rs",
        "SceneRail && !TextInput && !SceneMenu && !SceneConfirm",
        "a key context predicate, never shown",
    ),
    (
        "views/production/scenes/keys.rs",
        "Control",
        "the name of a key, which `aria-keyshortcuts` writes in English in every language",
    ),
    (
        "views/production/scenes/keys.rs",
        "Meta",
        "the name of a key, which `aria-keyshortcuts` writes in English in every language",
    ),
    (
        "views/production/scenes/keys.rs",
        "Shift",
        "the name of a key, which `aria-keyshortcuts` writes in English in every language",
    ),
    (
        "views/production/scenes/keys.rs",
        "Alt",
        "the name of a key, which `aria-keyshortcuts` writes in English in every language",
    ),
    (
        "views/production/scenes/keys.rs",
        "Escape",
        "the name of a key, which `aria-keyshortcuts` writes in English in every language",
    ),
    (
        "views/production/scenes/keys.rs",
        "Enter",
        "the name of a key, which `aria-keyshortcuts` writes in English in every language",
    ),
    (
        "views/production/scenes/keys.rs",
        "Backspace",
        "the name of a key, which `aria-keyshortcuts` writes in English in every language",
    ),
    (
        "views/production/scenes/keys.rs",
        "Delete",
        "the name of a key, which `aria-keyshortcuts` writes in English in every language",
    ),
    (
        "views/production/scenes/scene_list.rs",
        "adapter failure: ",
        "the prefix taken off a port's error before it is shown",
    ),
    (
        "views/production/scenes/display_picker/mod.rs",
        "None",
        "a state's name in its Debug output, never shown",
    ),
    (
        "views/production/scenes/display_picker/mod.rs",
        "Loading",
        "a state's name in its Debug output, never shown",
    ),
    (
        "views/production/scenes/display_picker/mod.rs",
        "Shown",
        "a state's name in its Debug output, never shown",
    ),
    (
        "views/production/scenes/display_picker/mod.rs",
        "Failed",
        "a state's name in its Debug output, never shown",
    ),
    (
        "views/production/workspace/mod.rs",
        "the workspace layout was not saved",
        "a log message, never shown",
    ),
    (
        "views/production/stage/mod.rs",
        "drag shown",
        "a log message, never shown",
    ),
    (
        "views/settings/destinations/catalog.rs",
        "Unknown platform",
        "the stand-in's name, which `name_of` says in the language of the moment",
    ),
    (
        "views/settings/destinations/form.rs",
        "RTMP",
        "the name of a protocol, the same in every language",
    ),
    (
        "views/settings/destinations/form.rs",
        "RTMPS",
        "the name of a protocol, the same in every language",
    ),
    (
        "views/settings/destinations/form.rs",
        "SRT",
        "the name of a protocol, the same in every language",
    ),
    (
        "views/settings/destinations/form.rs",
        "WHIP",
        "the name of a protocol, the same in every language",
    ),
    (
        "views/settings/destinations/form.rs",
        "Valid",
        "a type's name in its Debug output, never shown",
    ),
    (
        "views/settings/destinations/mod.rs",
        "Listing",
        "a type's name in its Debug output, never shown",
    ),
    (
        "views/settings/destinations/picker.rs",
        "RTMP, RTMPS, SRT, WHIP",
        "the names of protocols, the same in every language",
    ),
    (
        "views/settings/destinations/words.rs",
        "Per account",
        "the English name of the domain, which the catalog translates",
    ),
    (
        "views/settings/destinations/words.rs",
        "Global",
        "the English name of the domain, which the catalog translates",
    ),
    (
        "views/settings/destinations/words.rs",
        "Per stream",
        "the English name of the domain, which the catalog translates",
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
/// the catalog, a test file or one of a `tests` folder, or a file
/// [`NOT_COVERED`] names.
fn is_covered(name: &str) -> bool {
    !name.starts_with(CATALOG)
        && !name.ends_with("_tests.rs")
        && !name.ends_with("/tests.rs")
        && !name.contains("/tests/")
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

/// A field made with words of the moment keeps them: a view gives it the
/// new ones as the language changes, or makes it with `TextInput::named` or
/// `TextInput::following`, which do so themselves.
#[test]
fn every_field_of_a_view_follows_a_change_of_language() {
    let mut kept = Vec::new();
    for name in covered_files() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join(&name);
        let source = std::fs::read_to_string(&path).expect("a readable source");
        let drawn = tests_start(&source).map_or(source.as_str(), |at| &source[..at]);
        let fixed = ["TextInput::plain(", "TextInput::secret("]
            .iter()
            .any(|made| drawn.contains(made));
        if fixed && !drawn.contains("set_labels(") {
            kept.push(name);
        }
    }
    assert!(
        kept.is_empty(),
        "fields that keep the language they were opened in: {kept:?}"
    );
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
    assert!(!files.iter().any(|file| file.contains("/tests/")));
    assert!(!files.iter().any(|file| file.starts_with(CATALOG)));
    assert!(
        is_covered("views/a_view_added_later.rs"),
        "a new file is covered without being listed"
    );
    assert!(is_covered("views/settings/backup.rs"));
    assert!(!is_covered("services.rs"));
}
