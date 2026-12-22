//! Window keys that survive a restart (ADR-0140).
//!
//! A capture backend names a window by something that only holds while
//! the window lives (on Windows its handle and process id). That live
//! part is followed by the window's stable identity, the process image
//! name and the window class:
//!
//! ```text
//! <live part>?image=<image name>&class=<class name>
//! ```
//!
//! After the window or the application restarts, the live part no longer
//! matches anything, and [`find_window`] looks for the same window by its
//! identity, using the title saved with the source as a hint. Titles are
//! user content (ADR-0026): they are compared here and never logged, and
//! they are not part of the key.
//!
//! # Matching rule
//!
//! 1. A window whose key is the saved key, live part included, is the one.
//! 2. Otherwise only windows of the same image name and the same class
//!    (both compared without regard to case, as Windows does) can match,
//!    and only when the saved key carries an identity: a key without one
//!    matches by rule 1 only.
//! 3. Among those, a window whose title equals the hint (letter case and
//!    runs of white space ignored) wins.
//! 4. Otherwise the window whose title is most like the hint wins, when
//!    the likeness (the Sørensen-Dice coefficient of the titles' letter
//!    pairs) is at least [`MIN_TITLE_LIKENESS`].
//! 5. Otherwise, when exactly one window has the image name and class, it
//!    wins: a single-window application often changes its title (the
//!    document, the page or the track it shows).
//! 6. Otherwise nothing matches: several windows could be the one, and
//!    none looks like it, so the user picks again.
//!
//! Ties go to the window listed first, which is the front-most one when
//! the candidates come in Z order.

use std::fmt::Write as _;

use crate::ports::capture::{VideoCaptureSourceDescriptor, VideoSourceKind};

/// The least title likeness (0 to 1) that rule 4 accepts.
pub const MIN_TITLE_LIKENESS: f32 = 0.5;

/// Characters of an image or class name kept in a key. Longer names are
/// cut to this many characters, the same way on every side, so that a key
/// stays within the scene collection's key limit (512 bytes) whatever the
/// names hold.
pub const MAX_IDENTITY_CHARS: usize = 48;

/// Separates a key's live part from the identity.
const IDENTITY_START: char = '?';
const IMAGE_FIELD: &str = "image=";
const CLASS_FIELD: &str = "class=";

/// What identifies a window across restarts: the file name of the
/// process image (`notepad.exe`) and the window class (`Notepad`). Either
/// may be empty when it could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WindowIdentity {
    /// File name of the owning process's image, without its folder.
    pub image: String,
    /// Window class name.
    pub class: String,
}

impl WindowIdentity {
    /// An identity from an image file name and a class name, each cut to
    /// [`MAX_IDENTITY_CHARS`] characters.
    #[must_use]
    pub fn new(image: &str, class: &str) -> Self {
        Self {
            image: image.chars().take(MAX_IDENTITY_CHARS).collect(),
            class: class.chars().take(MAX_IDENTITY_CHARS).collect(),
        }
    }

    /// Whether `other` names the same application window class.
    fn same_as(&self, other: &Self) -> bool {
        same_ignoring_case(&self.image, &other.image)
            && same_ignoring_case(&self.class, &other.class)
    }
}

/// The key of a window: `live` followed by `identity`. `live` must not
/// contain `?`.
#[must_use]
pub fn window_key(live: &str, identity: &WindowIdentity) -> String {
    let identity = WindowIdentity::new(&identity.image, &identity.class);
    format!(
        "{live}{IDENTITY_START}{IMAGE_FIELD}{}&{CLASS_FIELD}{}",
        escape(&identity.image),
        escape(&identity.class)
    )
}

/// The live part of `key`: all of it when it carries no identity.
#[must_use]
pub fn live_part(key: &str) -> &str {
    key.split_once(IDENTITY_START).map_or(key, |(live, _)| live)
}

/// The identity `key` carries, if any.
#[must_use]
pub fn identity_of(key: &str) -> Option<WindowIdentity> {
    let (_, fields) = key.split_once(IDENTITY_START)?;
    let (image, class) = fields.split_once('&')?;
    Some(WindowIdentity {
        image: unescape(image.strip_prefix(IMAGE_FIELD)?)?,
        class: unescape(class.strip_prefix(CLASS_FIELD)?)?,
    })
}

/// Which of `candidates` (each a key and a title, in the backend's order,
/// front-most first) is the window `saved_key` named, by the rule of this
/// module; `title_hint` is the title saved with the key.
pub fn find_window<'a>(
    saved_key: &str,
    title_hint: &str,
    candidates: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Option<usize> {
    let candidates: Vec<(&str, &str)> = candidates.into_iter().collect();
    if let Some(index) = candidates.iter().position(|(key, _)| *key == saved_key) {
        return Some(index);
    }
    let saved = identity_of(saved_key)?;
    let same: Vec<(usize, &str)> = candidates
        .iter()
        .enumerate()
        .filter(|(_, (key, _))| identity_of(key).is_some_and(|identity| identity.same_as(&saved)))
        .map(|(index, (_, title))| (index, *title))
        .collect();
    let hint = normalized(title_hint);
    if let Some((index, _)) = same.iter().find(|(_, title)| normalized(title) == hint) {
        return Some(*index);
    }
    let mut best: Option<(usize, f32)> = None;
    for (index, title) in &same {
        let likeness = title_likeness(&hint, &normalized(title));
        if likeness >= MIN_TITLE_LIKENESS && best.is_none_or(|(_, top)| likeness > top) {
            best = Some((*index, likeness));
        }
    }
    if let Some((index, _)) = best {
        return Some(index);
    }
    match same.as_slice() {
        [(index, _)] => Some(*index),
        _ => None,
    }
}

/// The window source among `sources` that `key` names, found by
/// [`find_window`] with `title_hint` (the title saved with the key) among
/// the sources of kind [`VideoSourceKind::Window`], or the source that
/// follows the full-screen game ([`VideoSourceKind::Game`]) when `key` is
/// its own.
#[must_use]
pub fn find_window_source<'a>(
    sources: &'a [VideoCaptureSourceDescriptor],
    key: &str,
    title_hint: &str,
) -> Option<&'a VideoCaptureSourceDescriptor> {
    let game = |source: &&VideoCaptureSourceDescriptor| {
        source.kind == VideoSourceKind::Game && source.id.as_str() == key
    };
    if let Some(game) = sources.iter().find(game) {
        return Some(game);
    }
    let windows: Vec<&VideoCaptureSourceDescriptor> = sources
        .iter()
        .filter(|source| source.kind == VideoSourceKind::Window)
        .collect();
    let index = find_window(
        key,
        title_hint,
        windows
            .iter()
            .map(|source| (source.id.as_str(), source.display_name.as_str())),
    )?;
    windows.get(index).copied()
}

/// How alike two normalized titles are, from 0 (no letter pair in common)
/// to 1 (the same): the Sørensen-Dice coefficient of their letter pairs.
/// Titles shorter than two letters are alike only when equal.
#[must_use]
pub fn title_likeness(a: &str, b: &str) -> f32 {
    if a == b {
        return 1.0;
    }
    let mut left = pairs(a);
    let mut right = pairs(b);
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    left.sort_unstable();
    right.sort_unstable();
    let (mut i, mut j, mut common) = (0, 0, 0_usize);
    while i < left.len() && j < right.len() {
        match left[i].cmp(&right[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                common += 1;
                i += 1;
                j += 1;
            }
        }
    }
    #[allow(clippy::cast_precision_loss)] // Titles hold at most a few hundred letters.
    let likeness = (2 * common) as f32 / (left.len() + right.len()) as f32;
    likeness
}

/// The title in lower case with every run of white space made one space.
fn normalized(title: &str) -> String {
    title
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

fn pairs(text: &str) -> Vec<(char, char)> {
    let chars: Vec<char> = text.chars().collect();
    chars.windows(2).map(|pair| (pair[0], pair[1])).collect()
}

fn same_ignoring_case(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}

/// `%XX` for the characters that delimit a key's fields and for ASCII
/// control characters; everything else as it is.
fn escape(field: &str) -> String {
    let mut escaped = String::with_capacity(field.len());
    for character in field.chars() {
        if matches!(character, '%' | '?' | '&' | '=' | ':') || character.is_ascii_control() {
            let _ = write!(escaped, "%{:02X}", u32::from(character));
        } else {
            escaped.push(character);
        }
    }
    escaped
}

fn unescape(field: &str) -> Option<String> {
    let mut text = String::with_capacity(field.len());
    let mut rest = field;
    while let Some(at) = rest.find('%') {
        text.push_str(&rest[..at]);
        let hex = rest.get(at + 1..at + 3)?;
        let value = u8::from_str_radix(hex, 16).ok()?;
        if !value.is_ascii() {
            return None;
        }
        text.push(char::from(value));
        rest = &rest[at + 3..];
    }
    text.push_str(rest);
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::capture::CaptureSourceId;

    fn key(live: &str, image: &str, class: &str) -> String {
        window_key(live, &WindowIdentity::new(image, class))
    }

    #[test]
    fn a_key_keeps_its_live_part_and_identity() {
        let saved = key("windows.window:102a4:4242", "notepad.exe", "Notepad");
        assert_eq!(
            saved,
            "windows.window:102a4:4242?image=notepad.exe&class=Notepad"
        );
        assert_eq!(live_part(&saved), "windows.window:102a4:4242");
        assert_eq!(
            identity_of(&saved),
            Some(WindowIdentity::new("notepad.exe", "Notepad"))
        );
    }

    #[test]
    fn delimiters_in_names_are_escaped_and_read_back() {
        let identity = WindowIdentity::new("a%b?c.exe", "Afx:400000:8&x=1\u{1}é");
        let saved = window_key("w:1:2", &identity);
        assert_eq!(
            saved,
            "w:1:2?image=a%25b%3Fc.exe&class=Afx%3A400000%3A8%26x%3D1%01é"
        );
        assert_eq!(live_part(&saved), "w:1:2");
        assert_eq!(identity_of(&saved), Some(identity));
    }

    #[test]
    fn keys_without_an_identity_or_with_a_broken_one_have_none() {
        assert_eq!(
            live_part("windows.window:102a4:4242"),
            "windows.window:102a4:4242"
        );
        for broken in [
            "windows.window:102a4:4242",
            "w?image=a.exe",
            "w?class=A&image=a.exe",
            "w?image=a%2.exe&class=A",
            "w?image=a%zz.exe&class=A",
            "w?image=a%C3.exe&class=A",
        ] {
            assert_eq!(identity_of(broken), None, "{broken}");
        }
    }

    #[test]
    fn long_names_are_cut_so_keys_fit_the_collection_limit() {
        // The longest live part Windows uses: a 64-bit handle and a process
        // id, both at their largest.
        let live = format!("windows.window:{:x}:{}", isize::MAX, u32::MAX);
        let long = "\u{1F600}".repeat(300);
        let saved = key(&live, &long, &long);
        assert!(saved.len() <= 512, "{} bytes", saved.len());
        let delimiters = "%?&=:".repeat(60);
        let saved = key(&live, &delimiters, &delimiters);
        assert!(saved.len() <= 512, "{} bytes", saved.len());
        // Cut the same way on both sides, the names still match.
        let identity = identity_of(&key(&live, &long, "C")).unwrap();
        assert_eq!(identity.image.chars().count(), MAX_IDENTITY_CHARS);
        assert!(identity.same_as(&WindowIdentity::new(&long, "C")));
    }

    #[test]
    fn the_saved_key_itself_wins_first() {
        let saved = key("w:1:10", "app.exe", "Main");
        let other = key("w:2:10", "app.exe", "Main");
        let candidates = [(other.as_str(), "Report"), (saved.as_str(), "Draft")];
        assert_eq!(find_window(&saved, "Report", candidates), Some(1));
    }

    #[test]
    fn after_a_restart_the_window_with_the_same_title_is_found() {
        let saved = key("w:1a:10", "notepad.exe", "Notepad");
        let paint = key("w:2b:20", "mspaint.exe", "MSPaintApp");
        let other_notes = key("w:3c:30", "notepad.exe", "Notepad");
        let same_notes = key("w:4d:31", "notepad.exe", "Notepad");
        let candidates = [
            (paint.as_str(), "notes.txt - Notepad"),
            (other_notes.as_str(), "todo.txt - Notepad"),
            (same_notes.as_str(), "Notes.txt  -  Notepad"),
        ];
        assert_eq!(
            find_window(&saved, "notes.txt - Notepad", candidates),
            Some(2)
        );
    }

    #[test]
    fn a_changed_title_is_matched_by_likeness() {
        let saved = key("w:1:10", "chrome.exe", "Chrome_WidgetWin_1");
        let docs = key("w:2:20", "chrome.exe", "Chrome_WidgetWin_1");
        let mail = key("w:3:20", "chrome.exe", "Chrome_WidgetWin_1");
        let candidates = [
            (
                docs.as_str(),
                "Quarterly plan - Google Docs - Google Chrome",
            ),
            (mail.as_str(), "Inbox (5) - Mail - Google Chrome"),
        ];
        assert_eq!(
            find_window(&saved, "Inbox (3) - Mail - Google Chrome", candidates),
            Some(1)
        );
        // An unsaved-changes marker does not stop a match either.
        let editor = key("w:4:30", "code.exe", "Chrome_WidgetWin_1");
        let saved_editor = key("w:5:31", "Code.exe", "chrome_widgetwin_1");
        let other_editor = key("w:6:30", "code.exe", "Chrome_WidgetWin_1");
        let candidates = [
            (other_editor.as_str(), "lib.rs - other - Visual Studio Code"),
            (
                editor.as_str(),
                "● main.rs - open-record - Visual Studio Code",
            ),
        ];
        assert_eq!(
            find_window(
                &saved_editor,
                "main.rs - open-record - Visual Studio Code",
                candidates
            ),
            Some(1)
        );
    }

    #[test]
    fn the_only_window_of_its_kind_is_found_whatever_its_title() {
        let saved = key("w:1:10", "spotify.exe", "Chrome_WidgetWin_0");
        let player = key("w:2:20", "spotify.exe", "Chrome_WidgetWin_0");
        let browser = key("w:3:30", "chrome.exe", "Chrome_WidgetWin_0");
        let candidates = [
            (browser.as_str(), "Spotify Premium"),
            (player.as_str(), "Artist - Song"),
        ];
        assert_eq!(find_window(&saved, "Spotify Premium", candidates), Some(1));
    }

    #[test]
    fn several_unlike_windows_of_one_kind_match_none() {
        let saved = key("w:1:10", "explorer.exe", "CabinetWClass");
        let a = key("w:2:20", "explorer.exe", "CabinetWClass");
        let b = key("w:3:20", "explorer.exe", "CabinetWClass");
        let candidates = [(a.as_str(), "Downloads"), (b.as_str(), "Pictures")];
        assert_eq!(find_window(&saved, "Projects", candidates), None);
    }

    #[test]
    fn another_image_or_class_never_matches() {
        let saved = key("w:1:10", "app.exe", "Main");
        let other_image = key("w:2:20", "app2.exe", "Main");
        let other_class = key("w:3:20", "app.exe", "Popup");
        let no_identity = "w:4:20".to_owned();
        let candidates = [
            (other_image.as_str(), "Report"),
            (other_class.as_str(), "Report"),
            (no_identity.as_str(), "Report"),
        ];
        assert_eq!(find_window(&saved, "Report", candidates), None);
    }

    #[test]
    fn a_key_without_identity_matches_only_itself() {
        let window = key("w:2:20", "app.exe", "Main");
        assert_eq!(
            find_window("w:1:10", "Report", [(window.as_str(), "Report")]),
            None
        );
        assert_eq!(
            find_window("w:1:10", "Report", [("w:1:10", "Other")]),
            Some(0)
        );
    }

    #[test]
    fn ties_go_to_the_front_most_window() {
        let saved = key("w:1:10", "app.exe", "Main");
        let front = key("w:2:20", "app.exe", "Main");
        let back = key("w:3:20", "app.exe", "Main");
        let candidates = [(front.as_str(), "Report"), (back.as_str(), "Report")];
        assert_eq!(find_window(&saved, "report", candidates), Some(0));
        let candidates = [(front.as_str(), "Report A"), (back.as_str(), "Report B")];
        assert_eq!(find_window(&saved, "Report C", candidates), Some(0));
    }

    #[test]
    fn title_likeness_is_the_dice_coefficient_of_letter_pairs() {
        assert!((title_likeness("night", "night") - 1.0).abs() < f32::EPSILON);
        // "night" and "nacht" share only "ht" among 4 + 4 pairs.
        assert!((title_likeness("night", "nacht") - 0.25).abs() < 1e-6);
        assert!(title_likeness("abc", "xyz").abs() < f32::EPSILON);
        assert!(title_likeness("a", "b").abs() < f32::EPSILON);
        assert!(title_likeness("*untitled - notepad", "untitled - notepad") > 0.9);
    }

    fn descriptor(id: &str, kind: VideoSourceKind, title: &str) -> VideoCaptureSourceDescriptor {
        VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new(id),
            kind,
            display_name: title.into(),
            native_resolution: None,
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        }
    }

    #[test]
    fn sources_are_matched_among_windows_only() {
        let saved = key("w:1:10", "app.exe", "Main");
        let live = key("w:2:20", "app.exe", "Main");
        let sources = [
            descriptor(
                &key("d:1", "app.exe", "Main"),
                VideoSourceKind::Display,
                "Report",
            ),
            descriptor(&live, VideoSourceKind::Window, "Report (2)"),
        ];
        let found = find_window_source(&sources, &saved, "Report").expect("a match");
        assert_eq!(found.id.as_str(), live);
        assert!(find_window_source(&sources[..1], &saved, "Report").is_none());
    }
}
