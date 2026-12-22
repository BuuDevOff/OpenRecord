//! Secret scanning (`docs/security/fuzzing.md`, `TASK.md` section 13):
//! fail when a file the repository tracks holds what looks like a
//! private key, a stream key or an access token.
//!
//! Each rule matches one documented format exactly (a PEM private key
//! header, a Twitch or YouTube stream key, a GitHub, Twitch, Slack,
//! Google, AWS or Stripe credential, a JSON Web Token), with the
//! characters around it checked, so a GUID or a hash does not match. No
//! entropy guess is made: a false alarm would stop every commit. A
//! finding names the file, the line and the rule, never the text.
//!
//! [`ALLOWED`] lists the files that may hold a match, with the reason; an
//! entry that no longer matches anything fails too, so the list cannot
//! go stale.

use std::fmt;
use std::fs;
use std::path::Path;
use std::process::Command;

/// Files larger than this are not read: the repository holds no text
/// file this large, and binary files are skipped anyway.
const MAX_FILE_BYTES: u64 = 8 << 20;

/// A file that may hold a match of a rule, and why.
struct Allowed {
    path: &'static str,
    rule: Rule,
    reason: &'static str,
}

/// No tracked file needs an exception today. A test fixture that must
/// hold a credential-shaped value adds its path, rule and reason here.
const ALLOWED: &[Allowed] = &[];

/// What a match looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    PrivateKey,
    GithubToken,
    TwitchStreamKey,
    TwitchOauthToken,
    YoutubeStreamKey,
    AwsAccessKey,
    SlackToken,
    GoogleApiKey,
    StripeLiveKey,
    JsonWebToken,
}

impl Rule {
    const ALL: [Self; 10] = [
        Self::PrivateKey,
        Self::GithubToken,
        Self::TwitchStreamKey,
        Self::TwitchOauthToken,
        Self::YoutubeStreamKey,
        Self::AwsAccessKey,
        Self::SlackToken,
        Self::GoogleApiKey,
        Self::StripeLiveKey,
        Self::JsonWebToken,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::PrivateKey => "private key",
            Self::GithubToken => "GitHub token",
            Self::TwitchStreamKey => "Twitch stream key",
            Self::TwitchOauthToken => "Twitch OAuth token",
            Self::YoutubeStreamKey => "YouTube stream key",
            Self::AwsAccessKey => "AWS access key",
            Self::SlackToken => "Slack token",
            Self::GoogleApiKey => "Google API key",
            Self::StripeLiveKey => "Stripe live key",
            Self::JsonWebToken => "JSON Web Token",
        }
    }

    /// Whether a match of the rule starts at `at` in `line`.
    fn matches_at(self, line: &[u8], at: usize) -> bool {
        let rest = &line[at..];
        match self {
            Self::PrivateKey => {
                // A PEM header: five dashes and `BEGIN`, the key's kind,
                // then `PRIVATE KEY` and five dashes. Written in pieces
                // here, so this file does not hold one.
                rest.starts_with(concat!("-----", "BEGIN ").as_bytes())
                    && contains(rest, concat!("PRIVATE ", "KEY-----").as_bytes())
            }
            Self::GithubToken => {
                ["ghp_", "gho_", "ghu_", "ghs_", "ghr_"]
                    .iter()
                    .any(|prefix| token(line, at, prefix.as_bytes(), 36, is_alnum))
                    || token(line, at, b"github_pat_", 60, |byte| {
                        is_alnum(byte) || byte == b'_'
                    })
            }
            Self::TwitchStreamKey => {
                rest.starts_with(b"live_") && bounded_before(line, at) && {
                    let rest = &rest[5..];
                    let digits = run(rest, |byte| byte.is_ascii_digit());
                    digits >= 6
                        && rest.get(digits) == Some(&b'_')
                        && run(&rest[digits + 1..], is_alnum) >= 20
                }
            }
            Self::TwitchOauthToken => {
                rest.starts_with(b"oauth:")
                    && run(&rest[6..], |byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit()
                    }) == 30
            }
            Self::YoutubeStreamKey => youtube_key(line, at),
            Self::AwsAccessKey => {
                rest.starts_with(b"AKIA")
                    && bounded_before(line, at)
                    && run(&rest[4..], |byte| {
                        byte.is_ascii_uppercase() || byte.is_ascii_digit()
                    }) == 16
            }
            Self::SlackToken => {
                ["xoxb-", "xoxa-", "xoxp-", "xoxr-", "xoxs-"]
                    .iter()
                    .any(|prefix| {
                        token(line, at, prefix.as_bytes(), 20, |byte| {
                            is_alnum(byte) || byte == b'-'
                        })
                    })
            }
            Self::GoogleApiKey => {
                rest.starts_with(b"AIza")
                    && bounded_before(line, at)
                    && run(&rest[4..], is_base64url) == 35
            }
            Self::StripeLiveKey => ["sk_live_", "rk_live_"]
                .iter()
                .any(|prefix| token(line, at, prefix.as_bytes(), 24, is_alnum)),
            Self::JsonWebToken => {
                rest.starts_with(b"eyJ") && bounded_before(line, at) && {
                    let header = run(rest, is_base64url);
                    let rest = &rest[header..];
                    header >= 10 && rest.starts_with(b".eyJ") && {
                        let payload = run(&rest[1..], is_base64url);
                        let rest = &rest[1 + payload..];
                        payload >= 10
                            && rest.first() == Some(&b'.')
                            && run(&rest[1..], is_base64url) >= 16
                    }
                }
            }
        }
    }

    /// The rules a match may start with `byte`.
    fn starting_with(byte: u8) -> &'static [Self] {
        match byte {
            b'-' => &[Self::PrivateKey],
            b'g' => &[Self::GithubToken, Self::YoutubeStreamKey],
            b'l' => &[Self::TwitchStreamKey, Self::YoutubeStreamKey],
            b'o' => &[Self::TwitchOauthToken, Self::YoutubeStreamKey],
            b'A' => &[Self::AwsAccessKey, Self::GoogleApiKey],
            b'x' => &[Self::SlackToken, Self::YoutubeStreamKey],
            b's' | b'r' => &[Self::StripeLiveKey, Self::YoutubeStreamKey],
            b'e' => &[Self::JsonWebToken, Self::YoutubeStreamKey],
            b'a'..=b'z' | b'0'..=b'9' => &[Self::YoutubeStreamKey],
            _ => &[],
        }
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

fn is_alnum(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
}

fn is_base64url(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
}

/// How many bytes at the start of `bytes` satisfy `accept`.
fn run(bytes: &[u8], accept: impl Fn(u8) -> bool) -> usize {
    bytes.iter().take_while(|&&byte| accept(byte)).count()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// Whether the byte before `at` cannot be part of a longer word.
fn bounded_before(line: &[u8], at: usize) -> bool {
    at == 0 || !(is_alnum(line[at - 1]) || line[at - 1] == b'_' || line[at - 1] == b'-')
}

/// `prefix` at `at`, after a word boundary, followed by at least `min`
/// bytes `accept` takes.
fn token(line: &[u8], at: usize, prefix: &[u8], min: usize, accept: impl Fn(u8) -> bool) -> bool {
    line[at..].starts_with(prefix)
        && bounded_before(line, at)
        && run(&line[at + prefix.len()..], accept) >= min
}

/// Five groups of four lowercase letters or digits joined by `-`
/// (`abcd-efgh-ijkl-mnop-qrst`) at `at`, not inside a longer run of
/// them: a GUID has groups of 8 and 12, which the bounds exclude.
fn youtube_key(line: &[u8], at: usize) -> bool {
    const LEN: usize = 24;
    let Some(candidate) = line.get(at..at + LEN) else {
        return false;
    };
    let key = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    candidate[4] == b'-'
        && candidate.iter().enumerate().all(|(index, &byte)| {
            if index % 5 == 4 {
                byte == b'-'
            } else {
                key(byte)
            }
        })
        && bounded_before(line, at)
        && !line
            .get(at + LEN)
            .is_some_and(|&byte| is_alnum(byte) || byte == b'-' || byte == b'_')
        // A key mixes letters and digits; a run of hexadecimal zeros or
        // a version-like string does not look like one.
        && candidate.iter().any(u8::is_ascii_lowercase)
        && candidate.iter().any(u8::is_ascii_digit)
}

/// The rules `text` matches, with their 1-based line numbers, each rule
/// once per line.
pub fn scan_text(text: &[u8]) -> Vec<(usize, Rule)> {
    let mut found = Vec::new();
    for (index, line) in text.split(|&byte| byte == b'\n').enumerate() {
        let mut matched: Vec<Rule> = Vec::new();
        for (at, &byte) in line.iter().enumerate() {
            for &rule in Rule::starting_with(byte) {
                if !matched.contains(&rule) && rule.matches_at(line, at) {
                    matched.push(rule);
                }
            }
        }
        matched.sort_by_key(|rule| Rule::ALL.iter().position(|other| other == rule));
        found.extend(matched.into_iter().map(|rule| (index + 1, rule)));
    }
    found
}

/// One match in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub path: String,
    pub line: usize,
    pub rule: Rule,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: looks like a {}", self.path, self.line, self.rule)
    }
}

/// What a scan found.
#[derive(Debug, Default)]
pub struct Report {
    pub scanned: usize,
    /// Matches no entry of the allow list covers.
    pub findings: Vec<Finding>,
    /// Allow list entries that matched nothing.
    pub stale: Vec<String>,
}

/// Scans the files `paths` (relative to `root`, with `/` separators)
/// against the rules and the allow list `allowed` of `(path, rule)`.
fn scan_files(root: &Path, paths: &[String], allowed: &[(&str, Rule)]) -> Report {
    let mut report = Report::default();
    let mut used = vec![false; allowed.len()];
    for path in paths {
        let full = root.join(path);
        let Ok(metadata) = fs::metadata(&full) else {
            // Tracked but deleted in the working tree.
            continue;
        };
        if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = fs::read(&full) else {
            continue;
        };
        // Binary files (Git's own test: a NUL in the first 8000 bytes).
        if bytes.iter().take(8000).any(|&byte| byte == 0) {
            continue;
        }
        report.scanned += 1;
        for (line, rule) in scan_text(&bytes) {
            match allowed.iter().position(|(allowed_path, allowed_rule)| {
                *allowed_path == path && *allowed_rule == rule
            }) {
                Some(index) => used[index] = true,
                None => report.findings.push(Finding {
                    path: path.clone(),
                    line,
                    rule,
                }),
            }
        }
    }
    report.stale = allowed
        .iter()
        .zip(used)
        .filter(|(_, used)| !used)
        .map(|((path, rule), _)| format!("{path} ({rule})"))
        .collect();
    report
}

/// The files Git tracks under `root`.
fn tracked_files(root: &Path) -> Result<Vec<String>, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-z"])
        .output()
        .map_err(|error| format!("cannot run git: {error}"))?;
    if !output.status.success() {
        return Err("git ls-files failed".to_owned());
    }
    Ok(output
        .stdout
        .split(|&byte| byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect())
}

/// Scans every file Git tracks under `root` with [`ALLOWED`].
pub fn scan_repository(root: &Path) -> Result<Report, String> {
    let paths = tracked_files(root)?;
    let allowed: Vec<(&str, Rule)> = ALLOWED
        .iter()
        .map(|entry| (entry.path, entry.rule))
        .collect();
    debug_assert!(ALLOWED.iter().all(|entry| !entry.reason.is_empty()));
    Ok(scan_files(root, &paths, &allowed))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Test values are built from pieces, so this file holds none whole.
    fn joined(parts: &[&str]) -> String {
        parts.concat()
    }

    fn rules(text: &str) -> Vec<Rule> {
        scan_text(text.as_bytes())
            .into_iter()
            .map(|(_, rule)| rule)
            .collect()
    }

    #[test]
    fn each_format_is_found() {
        let alnum36 = "aB3dE5gH7jK9mN1pQ3sT5vW7yZ9bC1dE3fG5";
        let cases = [
            (
                joined(&["-----", "BEGIN RSA ", "PRIVATE ", "KEY-----"]),
                Rule::PrivateKey,
            ),
            (
                joined(&["-----", "BEGIN ", "PRIVATE ", "KEY-----"]),
                Rule::PrivateKey,
            ),
            (
                joined(&["token = \"gh", "p_", alnum36, "\""]),
                Rule::GithubToken,
            ),
            (
                joined(&["live_", "123456789_", "aB3dE5gH7jK9mN1pQ3sT5vW7"]),
                Rule::TwitchStreamKey,
            ),
            (
                joined(&["oauth", ":", "abcdefghij0123456789klmnopqrst"]),
                Rule::TwitchOauthToken,
            ),
            (
                joined(&["key: ", "a1b2-c3d4", "-e5f6-g7h8-i9j0"]),
                Rule::YoutubeStreamKey,
            ),
            (
                joined(&["AKI", "A", "ABCDEFGHIJ234567"]),
                Rule::AwsAccessKey,
            ),
            (
                joined(&["xox", "b-", "1234567890-abcdefghijkl"]),
                Rule::SlackToken,
            ),
            (
                joined(&["AI", "za", "SyA1234567890abcdefghijklmnopqrstuv"]),
                Rule::GoogleApiKey,
            ),
            (
                joined(&["sk_", "live_", "abcdefghijklmnopqrstuvwx"]),
                Rule::StripeLiveKey,
            ),
            (
                joined(&[
                    "ey",
                    "JhbGciOiJIUzI1NiJ9",
                    ".ey",
                    "JzdWIiOiIxMjM0NTY3ODkwIn0",
                    ".dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
                ]),
                Rule::JsonWebToken,
            ),
        ];
        for (text, rule) in cases {
            assert_eq!(rules(&text), vec![rule], "{rule}");
        }
    }

    #[test]
    fn look_alikes_are_not_found() {
        let not_secrets = [
            // GUIDs and the hexadecimal groups inside them.
            "{e0c3a4f2-2a4e-0b7d-4c1e-9a52-3d8e1f2a3b4c}",
            "00000003-0000-0010-8000-00aa00389b71",
            "0000-0000-0000-0000-0000",
            // Prefixes without a value, or with too short a one.
            "a stream key starts with live_ and a number",
            "live_12345_short",
            "oauth:abc",
            "AKIA is the prefix of AWS access keys",
            "The PEM header names PRIVATE KEY",
            "sk_live_ keys are refused",
            // Inside a longer word.
            "xlive_123456789_aB3dE5gH7jK9mN1pQ3sT5vW7",
        ];
        for text in not_secrets {
            assert_eq!(rules(text), Vec::<Rule>::new(), "{text}");
        }
    }

    #[test]
    fn a_finding_names_the_line_and_never_the_text() {
        let key = joined(&["live_", "123456789_", "aB3dE5gH7jK9mN1pQ3sT5vW7"]);
        let text = format!("first line\nsecond {key}\n");
        assert_eq!(scan_text(text.as_bytes()), vec![(2, Rule::TwitchStreamKey)]);
        let finding = Finding {
            path: "a/b.txt".into(),
            line: 2,
            rule: Rule::TwitchStreamKey,
        };
        let shown = finding.to_string();
        assert_eq!(shown, "a/b.txt:2: looks like a Twitch stream key");
        assert!(!shown.contains("123456789"));
    }

    #[test]
    fn a_planted_key_fails_and_the_allow_list_covers_it_or_goes_stale() {
        let dir = std::env::temp_dir().join(format!("openrecord-secrets-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("fixtures")).unwrap();
        let key = joined(&["gh", "p_", "aB3dE5gH7jK9mN1pQ3sT5vW7yZ9bC1dE3fG5"]);
        fs::write(dir.join("fixtures/token.txt"), format!("token {key}\n")).unwrap();
        fs::write(dir.join("clean.txt"), "nothing here\n").unwrap();
        fs::write(dir.join("binary.bin"), [0_u8, 1, 2]).unwrap();
        let paths = vec![
            "fixtures/token.txt".to_owned(),
            "clean.txt".to_owned(),
            "binary.bin".to_owned(),
        ];

        let report = scan_files(&dir, &paths, &[]);
        assert_eq!(report.scanned, 2);
        assert_eq!(
            report.findings,
            vec![Finding {
                path: "fixtures/token.txt".into(),
                line: 1,
                rule: Rule::GithubToken,
            }]
        );

        let allowed = [("fixtures/token.txt", Rule::GithubToken)];
        let report = scan_files(&dir, &paths, &allowed);
        assert_eq!(report.findings, Vec::new());
        assert_eq!(report.stale, Vec::<String>::new());

        let stale = [("clean.txt", Rule::GithubToken)];
        let report = scan_files(&dir, &paths, &stale);
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.stale, vec!["clean.txt (GitHub token)".to_owned()]);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// The repository itself: no tracked file looks like a secret, and
    /// every allow list entry is still needed. Runs with `cargo test`,
    /// so CI fails on a committed secret.
    #[test]
    fn no_tracked_file_holds_a_secret() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let report = scan_repository(&root).expect("git lists the tracked files");
        assert!(
            report.scanned > 100,
            "only {} files scanned",
            report.scanned
        );
        let findings: Vec<String> = report.findings.iter().map(ToString::to_string).collect();
        assert_eq!(findings, Vec::<String>::new(), "possible secrets");
        assert_eq!(
            report.stale,
            Vec::<String>::new(),
            "stale allow list entries"
        );
    }
}
