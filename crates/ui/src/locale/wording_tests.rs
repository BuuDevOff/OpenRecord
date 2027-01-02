//! No message the interface shows is vague: an error says what happened,
//! never "Error", "Failed" or "Something went wrong" alone, and nothing
//! apologizes.
//!
//! Two sets are read. Every string of the catalog, in every language, by
//! its key; and every string literal of `crates/ui/src` that looks like
//! words (the rule of `coverage_tests`), outside the catalog's own
//! tables, tests, comments and `Debug` implementations. A string that
//! names a failure ("error", "failed", "invalid", "went wrong", and the
//! French "erreur", "échec", "invalide", or their like in the other
//! languages) must also carry its cause: a
//! `{reason}`, `{error}` or `{problem}` slot filled from the port, or
//! words after a colon. The allowlists below name the few that stand
//! without one, each with the reason.

use std::path::Path;

use super::coverage_tests::{literals, looks_like_words, walk};
use super::{text, Key, Language};

/// Words that name a failure without saying what it was. Compared with
/// the words of a string in lower case.
const VAGUE_WORDS: &[&str] = &[
    "error",
    "errors",
    "fail",
    "failed",
    "fails",
    "failure",
    "invalid",
    "erreur",
    "erreurs",
    "échec",
    "échoue",
    "échoué",
    "échouée",
    "invalide",
    "invalides",
    // Portuguese. "Falha" is left out: it is also the word for a crash, as
    // in "relatórios de falhas".
    "erro",
    "erros",
    "falhou",
    "falharam",
    "inválido",
    "inválida",
    "inválidos",
    "inválidas",
    // Spanish, whose other words are the English or the Portuguese ones.
    "errores",
    "fallo",
    "fallos",
    "falló",
    "fallaron",
    // German.
    "fehler",
    "fehlgeschlagen",
    "gescheitert",
    "ungültig",
    "ungültige",
    "ungültiger",
    "ungültiges",
    // Russian. Its plural "сбоев" and "сбоях" are left out: they name the
    // crash reports.
    "ошибка",
    "ошибки",
    "ошибок",
    "сбой",
    "сбои",
    "неверный",
    "неверно",
];

/// Phrases that name a failure without saying what it was.
const VAGUE_PHRASES: &[&str] = &[
    "went wrong",
    "s’est mal passé",
    "s'est mal passé",
    "deu errado",
    "salió mal",
    "schiefgegangen",
    "schiefgelaufen",
    "что-то пошло не так",
];

/// Words that apologize instead of saying what to do. Never allowed.
const APOLOGIES: &[&str] = &[
    "sorry",
    "oops",
    "unfortunately",
    "désolé",
    "malheureusement",
    "desculpe",
    "infelizmente",
    "lamentablemente",
    "desafortunadamente",
    "perdón",
    "leider",
    "entschuldigung",
    "bedauerlicherweise",
    "извините",
    "простите",
    "сожалению",
    "упс",
];

/// Slots that the caller fills with the cause.
const CAUSE_SLOTS: &[&str] = &["error", "reason", "problem", "cause", "why"];

/// Catalog keys that name a failure without its cause, by identifier,
/// with the reason. They hold in every language.
const CATALOG_ALLOWED: &[(&str, &str)] = &[
    (
        "welcome.ask.reports",
        "the question about reports: what one holds; nothing failed",
    ),
    (
        "settings.privacy.telemetry",
        "the title of the setting for crash and error reports; nothing failed",
    ),
    (
        "settings.privacy.telemetry_consent",
        "the switch for crash and error reports; nothing failed",
    ),
    (
        "production.panels.retry_all",
        "the name of an action; each channel it retries shows its cause on its row",
    ),
    (
        "production.channel.failed",
        "a status word on a channel's row, like Offline; the row's description and the line \
         beside Go Live give the cause",
    ),
    (
        "production.stream.failed_on_many",
        "the summary when channels failed for different causes; each channel's row gives its own",
    ),
    (
        "production.stream.why.tls",
        "a cause clause; the English is the streaming port's own StreamFailure::message, a \
         frozen port item",
    ),
    (
        "settings.system.severity.error",
        "the severity word read before a notice, which says what happened and what to do",
    ),
    (
        "production.stream.why.internal",
        "a cause clause; the English is the streaming port's own StreamFailure::message, a \
         frozen port item",
    ),
    (
        "shell.safe_mode.title",
        "the French name of safe mode, as Windows names it, not a failure",
    ),
    (
        "shell.safe_mode.failed_starts",
        "the French name of safe mode, as Windows names it, not a failure",
    ),
    (
        "shell.safe_mode.leave_asked",
        "the French name of safe mode, as Windows names it, not a failure",
    ),
    (
        "shell.safe_mode.leave_again",
        "the French name of safe mode, as Windows names it, not a failure",
    ),
    (
        "shell.safe_mode.already_open_body",
        "the French name of safe mode, as Windows names it, not a failure",
    ),
];

/// Literals of `crates/ui/src` that name a failure without its cause:
/// file, text as written, reason.
const SOURCE_ALLOWED: &[(&str, &str, &str)] = &[
    (
        "views/update.rs",
        "an update check or an update failed",
        "a log line, never shown; the cause is one of its fields",
    ),
    (
        "views/production/scenes/scene_list.rs",
        "adapter failure: ",
        "the prefix taken off a port's error before it is shown; never shown itself",
    ),
    (
        "views/settings/destinations/demo.rs",
        "OPENRECORD_UI_DEMO=invalid needs an open add form.",
        "a debug start hook's message naming its own value, invalid; only in debug builds",
    ),
];

/// `text` with its `{…}` slots and `\u{…}` escapes left out, and the
/// names of the slots.
fn without_slots(text: &str) -> (String, Vec<String>) {
    let text = text
        .replace("\\u{a0}", "\u{a0}")
        .replace("\\u{202f}", "\u{202f}");
    let mut bare = String::new();
    let mut slots = Vec::new();
    let mut slot: Option<String> = None;
    for c in text.chars() {
        match (c, slot.as_mut()) {
            ('{', None) => slot = Some(String::new()),
            ('}', Some(_)) => {
                let name = slot.take().unwrap_or_default();
                let name = name.split(':').next().unwrap_or_default().trim().to_owned();
                slots.push(name);
                bare.push(' ');
            }
            (c, Some(name)) => name.push(c),
            (c, None) => bare.push(c),
        }
    }
    (bare, slots)
}

/// The words of `text`, in lower case.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Why `text` reads as vague, or `None` when it does not.
fn vague(text: &str) -> Option<&'static str> {
    let (bare, slots) = without_slots(text);
    let lower = bare.to_lowercase();
    let words = words(&bare);
    if words.iter().any(|word| APOLOGIES.contains(&word.as_str())) {
        return Some("it apologizes instead of saying what to do");
    }
    let names_failure = words
        .iter()
        .any(|word| VAGUE_WORDS.contains(&word.as_str()))
        || VAGUE_PHRASES.iter().any(|phrase| lower.contains(phrase));
    if !names_failure {
        return None;
    }
    let cause_slot = slots
        .iter()
        .any(|slot| CAUSE_SLOTS.contains(&slot.as_str()));
    let cause_after_colon = bare
        .split_once(':')
        .is_some_and(|(_, after)| after.chars().any(char::is_alphabetic));
    if cause_slot || cause_after_colon {
        None
    } else {
        Some("it names a failure without its cause")
    }
}

/// `source` with every `impl … Debug for … { … }` block blanked out, line
/// breaks kept: a `Debug` output is read by developers, not shown.
fn without_debug_impls(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut kept = chars.clone();
    let mut from = 0;
    while let Some(found) = find(&chars, from, "Debug for ") {
        let line_start = chars[..found]
            .iter()
            .rposition(|c| *c == '\n')
            .map_or(0, |at| at + 1);
        let line: String = chars[line_start..found].iter().collect();
        from = found + 1;
        if !line.trim_start().starts_with("impl") {
            continue;
        }
        let Some(open) = (found..chars.len()).find(|at| chars[*at] == '{') else {
            break;
        };
        let close = matching_brace(&chars, open);
        for c in &mut kept[line_start..=close.min(chars.len() - 1)] {
            if *c != '\n' {
                *c = ' ';
            }
        }
        from = close;
    }
    kept.into_iter().collect()
}

/// Where `needle` starts in `chars` at or after `from`.
fn find(chars: &[char], from: usize, needle: &str) -> Option<usize> {
    let needle: Vec<char> = needle.chars().collect();
    (from..chars.len().saturating_sub(needle.len() - 1))
        .find(|at| chars[*at..*at + needle.len()] == needle[..])
}

/// The `}` that closes the `{` at `open`, past strings, character
/// literals and comments; the last character if none does.
fn matching_brace(chars: &[char], open: usize) -> usize {
    let mut depth = 0_usize;
    let mut at = open;
    while at < chars.len() {
        match chars[at] {
            '"' => {
                at += 1;
                while at < chars.len() && chars[at] != '"' {
                    if chars[at] == '\\' {
                        at += 1;
                    }
                    at += 1;
                }
            }
            '\'' if chars.get(at + 1) == Some(&'\\') => {
                at += 2;
                while at < chars.len() && chars[at] != '\'' {
                    at += 1;
                }
            }
            '\'' if chars.get(at + 2) == Some(&'\'') => at += 2,
            '/' if chars.get(at + 1) == Some(&'/') => {
                while at < chars.len() && chars[at] != '\n' {
                    at += 1;
                }
            }
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return at;
                }
            }
            _ => {}
        }
        at += 1;
    }
    chars.len().saturating_sub(1)
}

/// Every `.rs` file of `crates/ui/src` whose literals can be shown: not a
/// test file (`*_tests.rs`, `tests.rs`, `tests_*.rs`, or `test_*.rs` for
/// sample data), not the locale folder (its tables are read by key).
fn shown_sources() -> Vec<String> {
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
        .filter(|name| !name.starts_with("locale/"))
        .filter(|name| {
            let file = name.rsplit('/').next().unwrap_or(name);
            !(file.ends_with("_tests.rs")
                || file == "tests.rs"
                || file.starts_with("tests_")
                || file.starts_with("test_"))
        })
        .filter(|name| !name.contains("/tests/"))
        .collect();
    names.sort();
    names
}

#[test]
fn no_catalog_string_names_a_failure_without_its_cause() {
    let mut vague_texts = Vec::new();
    let mut used = vec![false; CATALOG_ALLOWED.len()];
    let mut read = 0;
    for key in Key::ALL {
        // What a service said is the cause itself, which a page puts after
        // its own sentence.
        if key.id().starts_with("service.") || key.id().starts_with("reason.") {
            continue;
        }
        for language in Language::ALL {
            let shown = text(*key, language);
            read += 1;
            let Some(why) = vague(shown) else { continue };
            match CATALOG_ALLOWED.iter().position(|(id, _)| *id == key.id()) {
                Some(index) => used[index] = true,
                None => vague_texts.push(format!(
                    "{} ({}): {shown:?}: {why}",
                    key.id(),
                    language.code()
                )),
            }
        }
    }
    assert!(read >= 2 * 400, "only {read} catalog strings were read");
    assert!(
        vague_texts.is_empty(),
        "catalog strings that do not say what happened (give the cause, or allow the key \
         with a reason):\n{}",
        vague_texts.join("\n")
    );
    for ((id, reason), used) in CATALOG_ALLOWED.iter().zip(used) {
        assert!(used, "{id} is allowed but no longer vague");
        assert!(!reason.is_empty(), "{id}");
    }
}

#[test]
fn no_shown_literal_names_a_failure_without_its_cause() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut vague_texts = Vec::new();
    let mut used = vec![false; SOURCE_ALLOWED.len()];
    let mut read = 0;
    for name in shown_sources() {
        let source = std::fs::read_to_string(root.join(&name)).expect("a readable source");
        for literal in literals(&without_debug_impls(&source)) {
            if !looks_like_words(&literal.text) {
                continue;
            }
            read += 1;
            let Some(why) = vague(&literal.text) else {
                continue;
            };
            match SOURCE_ALLOWED
                .iter()
                .position(|(file, text, _)| *file == name && *text == literal.text)
            {
                Some(index) => used[index] = true,
                None => vague_texts.push(format!(
                    "{name}:{}: {:?}: {why}",
                    literal.line, literal.text
                )),
            }
        }
    }
    assert!(read >= 250, "only {read} literals were read");
    assert!(
        vague_texts.is_empty(),
        "strings that do not say what happened (give the cause, or allow them with a \
         reason):\n{}",
        vague_texts.join("\n")
    );
    for ((file, text, reason), used) in SOURCE_ALLOWED.iter().zip(used) {
        assert!(used, "{file}: {text:?} is allowed but no longer there");
        assert!(!reason.is_empty(), "{file}: {text:?}");
    }
}

#[test]
fn the_rule_tells_a_vague_message_from_one_with_its_cause() {
    for flagged in [
        "Error",
        "Failed",
        "Internal error",
        "Protocol error",
        "Something went wrong.",
        "Invalid server URL",
        "Saving failed. Paste the key again.",
        "Sorry, the file is gone.",
        "Erreur interne",
        "Échec",
        "Une recherche qui échoue n’affiche rien.",
    ] {
        assert!(vague(flagged).is_some(), "{flagged:?} passed");
    }
    for plain in [
        "Failed: {reason}",
        "Échec\\u{a0}: {reason}.",
        "Could not save the shortcuts: {error}. Nothing changed.",
        "The check failed: the server did not answer.",
        "The folder is read-only.",
        "No recordings in this folder yet. Press Record and the file appears here.",
    ] {
        assert_eq!(vague(plain), None, "{plain:?} was flagged");
    }
    // Identifiers and test addresses are not words, so never read.
    for id in ["mixer-error", "rtmps://live.example.invalid/app"] {
        assert!(!looks_like_words(id), "{id}");
    }
}

#[test]
fn debug_implementations_are_left_out_and_lines_kept() {
    let source = "impl fmt::Debug for Still {\n    fn fmt(&self) { f.write_str(\"Failed\") }\n}\nconst SHOWN: &str = \"Shown\";\n";
    let kept = without_debug_impls(source);
    assert_eq!(kept.lines().count(), source.lines().count());
    let found = literals(&kept);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, "Shown");
    assert_eq!(found[0].line, 4);
}
