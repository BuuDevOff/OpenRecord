//! Redaction of the text a crash log keeps (ADR-0219).
//!
//! A crash log must hold no stream key, token, password, user file path,
//! window title or device name. Those cannot all be recognised: a window
//! title written into a panic message as plain words looks like any other
//! words. [`Redactor`] therefore removes, by structure rather than by
//! meaning:
//!
//! - **Values it was given**: the user's home directory, user name and
//!   computer name read from the environment ([`Redactor::from_environment`])
//!   and any value the caller adds, wherever they appear as whole words.
//! - **Quoted strings**: the contents of every `"…"`, which is how Rust's
//!   `Debug` writes a string, a path, an error message, a title or a
//!   device name held in a struct.
//! - **URLs**: everything after the host (path, query, fragment) and any
//!   `user:password@`, so an RTMP URL keeps its server but loses the key.
//! - **Paths**: a word that starts like an absolute path (`C:\`, `C:/`,
//!   `\\server`, `/home/…`, `~/`), and the whole word around a given
//!   value next to a `/` or `\` (the user's folder inside any path).
//! - **Named secrets**: the value after `key=`, `token:`, `password=`,
//!   `Bearer` and the like.
//! - **Long opaque words**: 20 characters or more of letters, digits, `_`
//!   and `-` with at least one letter and one digit, the shape of a key or
//!   a token.
//!
//! What it does not catch: an unquoted title, name or relative path
//! written into a message as plain words, unless it is one of the given
//! values; the part of an absolute path after a space, when the path
//! holds no given value. Relative source paths such as
//! `crates/ui/src/app.rs:10:5` are kept on purpose: they say where the
//! crash happened.

use std::ffi::OsString;
use std::path::Path;

/// What replaces a removed value.
pub const REDACTED: &str = "<redacted>";

/// What replaces a removed path.
pub const PATH: &str = "<path>";

/// Shortest given value that is removed. Shorter ones (a two-letter user
/// name) would remove parts of ordinary words.
pub const MIN_VALUE_CHARS: usize = 3;

/// Shortest opaque word taken for a key or a token.
const MIN_OPAQUE_CHARS: usize = 20;

/// Names whose value is a secret, compared without case after `-` and `_`
/// are dropped (`stream_key`, `Stream-Key` and `streamkey` all match).
const SECRET_NAMES: &[&str] = &[
    "key",
    "streamkey",
    "apikey",
    "token",
    "accesstoken",
    "refreshtoken",
    "idtoken",
    "secret",
    "clientsecret",
    "password",
    "passwd",
    "pwd",
    "passphrase",
    "auth",
    "authorization",
    "cookie",
    "signature",
    "sig",
    "credential",
    "credentials",
];

/// Endings of a name whose value is a secret (`stream_key`,
/// `client_secret`, `refresh_token`).
const SECRET_SUFFIXES: &[&str] = &["key", "token", "secret", "password", "passphrase"];

/// Environment variables that hold the user's home directory.
const HOME_VARIABLES: &[&str] = &["USERPROFILE", "HOME"];

/// Environment variables whose values name the user or the computer.
const IDENTITY_VARIABLES: &[&str] = &["USERNAME", "USER", "LOGNAME", "COMPUTERNAME", "HOSTNAME"];

/// Removes secrets, paths and personal values from text (see the module
/// documentation for the rules).
#[derive(Debug, Clone, Default)]
pub struct Redactor {
    /// Values removed wherever they appear as whole words, longest first.
    values: Vec<String>,
}

impl Redactor {
    /// A redactor with no given values: the structural rules only.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A redactor given the user's home directory, its folder name, the
    /// user name and the computer name, read from the environment now.
    #[must_use]
    pub fn from_environment() -> Self {
        let read = |names: &[&str]| -> Vec<OsString> {
            names.iter().filter_map(std::env::var_os).collect()
        };
        Self::from_identity(read(HOME_VARIABLES), read(IDENTITY_VARIABLES))
    }

    /// [`Self::from_environment`] with the values passed in, so that tests
    /// do not read the process environment: each home directory is given
    /// with its last component (the user's folder name), each other value
    /// as it is.
    #[must_use]
    pub fn from_identity(
        homes: impl IntoIterator<Item = OsString>,
        values: impl IntoIterator<Item = OsString>,
    ) -> Self {
        let mut redactor = Self::new();
        for home in homes {
            let home = home.to_string_lossy().into_owned();
            if let Some(folder) = Path::new(&home).file_name() {
                redactor = redactor.with_value(&folder.to_string_lossy());
            }
            redactor = redactor.with_value(&home);
        }
        for value in values {
            redactor = redactor.with_value(&value.to_string_lossy());
        }
        redactor
    }

    /// This redactor, also removing `value` wherever it appears as a whole
    /// word (ASCII letters compared without case). A value shorter than
    /// [`MIN_VALUE_CHARS`] is ignored. A path is also added with its
    /// separators swapped, as panic messages show both.
    #[must_use]
    pub fn with_value(mut self, value: &str) -> Self {
        let value = value.trim();
        if value.chars().count() < MIN_VALUE_CHARS {
            return self;
        }
        for variant in [value.to_owned(), value.replace('\\', "/")] {
            if !self
                .values
                .iter()
                .any(|known| known.eq_ignore_ascii_case(&variant))
            {
                self.values.push(variant);
            }
        }
        // Longest first, so that a home directory goes before the user
        // name inside it.
        self.values
            .sort_by_key(|known| std::cmp::Reverse(known.len()));
        self
    }

    /// `text` with every value, quoted string, URL tail, path, named
    /// secret and opaque word replaced.
    #[must_use]
    pub fn redact(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for value in &self.values {
            text = replace_whole_word(&text, value, REDACTED);
        }
        redact_structure(&text, Quotes::Removed)
    }

    /// One formatted log line redacted by the same rules, except that a
    /// quoted string keeps what they do not take out of it: a subscriber
    /// quotes every text field, most of them names the code chose. Colour
    /// codes stay, and a value right after a coloured `name=` is read
    /// with its name.
    #[must_use]
    pub fn redact_log_line(&self, line: &str) -> String {
        let mut out = String::with_capacity(line.len());
        // The end of the last word, across colour codes.
        let mut pending = String::new();
        for (text, code) in colour_segments(line) {
            let mut joined = pending + text;
            let mut redacted = joined.clone();
            for value in &self.values {
                redacted = replace_whole_word(&redacted, value, REDACTED);
            }
            let redacted = redact_structure(&redacted, Quotes::Read);
            let already = joined.len() - text.len();
            out.push_str(
                redacted
                    .strip_prefix(&joined[..already])
                    .unwrap_or(&redacted),
            );
            out.push_str(code);
            let word = joined.rfind(ends_word).map_or(0, |at| {
                at + joined[at..].chars().next().map_or(1, char::len_utf8)
            });
            pending = joined.split_off(word);
        }
        out
    }
}

/// `line` cut after each colour code (`ESC [ … m`): the text before one,
/// and the code.
fn colour_segments(line: &str) -> Vec<(&str, &str)> {
    let mut segments = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find("\x1b[") {
        let digits = rest[start + 2..]
            .find(|c: char| !(c.is_ascii_digit() || c == ';'))
            .map_or(rest.len(), |at| start + 2 + at);
        let end = digits + usize::from(rest[digits..].starts_with('m'));
        segments.push((&rest[..start], &rest[start..end]));
        rest = &rest[end..];
    }
    segments.push((rest, ""));
    segments
}

/// What happens to the inside of a quoted string.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Quotes {
    /// It goes whole: a crash message quotes titles, names and paths.
    Removed,
    /// The rules are applied inside it.
    Read,
}

/// Whether `c` can be part of a word for whole-word matching.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `text` with each whole-word occurrence of `value` (ASCII case ignored)
/// replaced by `with`.
fn replace_whole_word(text: &str, value: &str, with: &str) -> String {
    let lower_text = text.to_ascii_lowercase();
    let lower_value = value.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut from = 0;
    while let Some(found) = lower_text[from..].find(&lower_value) {
        let start = from + found;
        let end = start + lower_value.len();
        let before_ok = text[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !is_word_char(c) || !value.starts_with(is_word_char));
        let after_ok = text[end..]
            .chars()
            .next()
            .is_none_or(|c| !is_word_char(c) || !value.ends_with(is_word_char));
        if before_ok && after_ok {
            // A value next to a separator is part of a path (a home
            // directory, a user's folder): the whole word goes.
            let in_path =
                text[..start].ends_with(['/', '\\']) || text[end..].starts_with(['/', '\\']);
            let (start, end, replacement) = if in_path {
                let word_start = text[..start].rfind(ends_word).map_or(0, |at| {
                    at + text[at..].chars().next().map_or(1, char::len_utf8)
                });
                let word_end = text[end..]
                    .find(ends_word)
                    .map_or(text.len(), |at| end + at);
                (word_start.max(copied), word_end, PATH)
            } else {
                (start, end, with)
            };
            out.push_str(&text[copied..start]);
            out.push_str(replacement);
            copied = end;
            from = end;
        } else {
            from = start + text[start..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// Characters that end a word for the structural rules.
fn ends_word(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '"' | '\'' | '`' | '<' | '>' | '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';'
        )
}

/// Applies the structural rules, scanning `text` once.
fn redact_structure(text: &str, quotes: Quotes) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    // Whether the last word was a secret's name and its `=`.
    let mut secret = false;
    while let Some(c) = rest.chars().next() {
        if c == '"' {
            let consumed = quoted_len(rest);
            if consumed <= 2 {
                out.push_str(&rest[..consumed]);
            } else if quotes == Quotes::Read && !secret {
                let closed = usize::from(rest[1..consumed].ends_with('"'));
                out.push('"');
                out.push_str(&redact_structure(&rest[1..consumed - closed], quotes));
                out.push_str(&rest[consumed - closed..consumed]);
            } else {
                out.push('"');
                out.push_str(REDACTED);
                out.push('"');
            }
            rest = &rest[consumed..];
            continue;
        }
        if ends_word(c) {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let word_len = rest.find(ends_word).unwrap_or(rest.len());
        let word = &rest[..word_len];
        let (replacement, used) = redact_word(word, &rest[word_len..]);
        secret = word.strip_suffix('=').is_some_and(is_secret_name);
        out.push_str(&replacement);
        rest = &rest[word_len + used..];
    }
    out
}

/// The length in bytes of the quoted string at the start of `text`,
/// quotes included; an unclosed quote runs to the end of the line.
fn quoted_len(text: &str) -> usize {
    let mut escaped = false;
    for (index, c) in text.char_indices().skip(1) {
        match c {
            '\\' if !escaped => escaped = true,
            '"' if !escaped => return index + 1,
            '\n' => return index,
            _ => escaped = false,
        }
    }
    text.len()
}

/// The replacement of one word, and how many bytes of `after` it also
/// consumed (the value after `Bearer`, `key: ` and the like).
fn redact_word(word: &str, after: &str) -> (String, usize) {
    if let Some(url) = redact_url(word) {
        return (url, 0);
    }
    if is_path(word) {
        return (PATH.to_owned(), 0);
    }
    if let Some(named) = redact_named_secret(word) {
        return (named, 0);
    }
    if let Some(consumed) = secret_after(word, after) {
        return (
            word.to_owned() + &after[..consumed.0] + REDACTED,
            consumed.1,
        );
    }
    if is_opaque(word) {
        return (REDACTED.to_owned(), 0);
    }
    (word.to_owned(), 0)
}

/// `scheme://host/<redacted>` for a URL with anything after its host, with
/// any `user:password@` dropped; `None` when `word` is not a URL.
fn redact_url(word: &str) -> Option<String> {
    let (scheme, rest) = word.split_once("://")?;
    // The scheme may be preceded by text such as `url=`.
    let scheme_start = scheme
        .char_indices()
        .rfind(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')))
        .map_or(0, |(index, c)| index + c.len_utf8());
    let (prefix, scheme) = scheme.split_at(scheme_start);
    if scheme.is_empty() || !scheme.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let mut url = format!("{prefix}{scheme}://{host}");
    if authority_end < rest.len() || host.len() < authority.len() {
        url.push('/');
        url.push_str(REDACTED);
    }
    Some(url)
}

/// Whether `word` looks like an absolute path: `C:\`, `C:/`, `\\server`,
/// `\dir`, `/dir/…` or `~/`. A relative path (`crates\ui\src\app.rs`, as
/// Windows builds name source files) is not one.
fn is_path(word: &str) -> bool {
    // An `=` or `:` may join a name to the path (`path=/home/x`).
    let candidate = word
        .rsplit_once(['=', ':'])
        .filter(|(_, path)| path.starts_with('/'))
        .map_or(word, |(_, path)| path);
    let bytes = candidate.as_bytes();
    let drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    let unix = candidate.starts_with('/')
        && candidate[1..].contains('/')
        && candidate[1..].starts_with(|c: char| c.is_alphanumeric() || c == '.' || c == '_');
    let windows_root = word.starts_with('\\');
    drive || unix || windows_root || word.starts_with("~/")
}

/// The name of a `name=value` or `name:value` word without separators and
/// case, for matching against [`SECRET_NAMES`].
fn normalized_name(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, '-' | '_' | '.'))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether `name` is a secret name, or ends in one of the secret suffixes
/// (`stream_key`, `x-api-key`, `access_token`).
fn is_secret_name(name: &str) -> bool {
    let normalized = normalized_name(name.trim_start_matches(['&', '?']));
    SECRET_NAMES.contains(&normalized.as_str())
        || SECRET_SUFFIXES
            .iter()
            .any(|suffix| normalized.ends_with(suffix))
}

/// `name=<redacted>` for a `name=value` word whose name is a secret name,
/// each `&`-joined pair checked on its own.
fn redact_named_secret(word: &str) -> Option<String> {
    if !word.contains('=') {
        return None;
    }
    let mut changed = false;
    let pairs: Vec<String> = word
        .split('&')
        .map(|pair| match pair.split_once('=') {
            Some((name, value)) if !value.is_empty() && is_secret_name(name) => {
                changed = true;
                format!("{name}={REDACTED}")
            }
            _ => pair.to_owned(),
        })
        .collect();
    changed.then(|| pairs.join("&"))
}

/// For a word that names a secret and is followed by its value
/// (`Bearer abc`, `key: abc`, `password = abc`): the bytes of `after` to
/// keep before the value, and the bytes of `after` the value takes.
fn secret_after(word: &str, after: &str) -> Option<(usize, usize)> {
    let name = word.trim_end_matches([':', '=']);
    let joined = word.len() > name.len();
    if !(is_scheme(name) || is_secret_name(name)) {
        return None;
    }
    let spaces = after.len() - after.trim_start_matches([' ', '\t']).len();
    let mut keep = spaces;
    let mut value = &after[spaces..];
    if !joined && !is_scheme(name) {
        // `key = abc` or `key : abc`: the separator stands alone.
        let separator = value.chars().next().filter(|c| matches!(c, '=' | ':'))?;
        let after_separator = &value[separator.len_utf8()..];
        let more = after_separator.len() - after_separator.trim_start_matches([' ', '\t']).len();
        keep += separator.len_utf8() + more;
        value = &after_separator[more..];
    }
    let mut value_len = word_len(value);
    let scheme = &value[..value_len];
    if !is_scheme(name) && is_scheme(scheme) {
        // `Authorization: Bearer abc`: the scheme stays, its value goes.
        let after_scheme = &value[value_len..];
        let more = after_scheme.len() - after_scheme.trim_start_matches([' ', '\t']).len();
        keep += value_len + more;
        value = &after_scheme[more..];
        value_len = word_len(value);
    }
    (value_len > 0).then_some((keep, keep + value_len))
}

/// Whether `word` is an HTTP authorization scheme that a secret follows.
fn is_scheme(word: &str) -> bool {
    word.eq_ignore_ascii_case("bearer") || word.eq_ignore_ascii_case("basic")
}

/// The length of the value at the start of `text`, up to the end of the
/// word or the next `&`.
fn word_len(text: &str) -> usize {
    text.find(|c: char| ends_word(c) || c == '&')
        .unwrap_or(text.len())
}

/// Whether `word` has the shape of a key or a token.
fn is_opaque(word: &str) -> bool {
    word.chars().count() >= MIN_OPAQUE_CHARS
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        && word.chars().any(|c| c.is_ascii_alphabetic())
        && word.chars().any(|c| c.is_ascii_digit())
}

#[cfg(test)]
mod tests;
