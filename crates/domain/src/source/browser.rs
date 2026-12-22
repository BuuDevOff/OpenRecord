//! The settings of a browser source (ADR-0313): a web page drawn as a
//! transparent layer of the scene.
//!
//! The page is a web address, `http` or `https` only, or a file of this
//! computer the user chose. Nothing here opens a page: the settings are
//! data, and the page is drawn by a process of its own outside the
//! domain. An address can hold a private token (overlay services put one
//! in it), so it is user content: never log it.

use crate::canvas::Size;

/// Smallest side of a browser source, in pixels.
pub const MIN_BROWSER_SIDE: u32 = 16;

/// Largest side of a browser source, in pixels: every picture crosses to
/// the app whole.
pub const MAX_BROWSER_SIDE: u32 = 4096;

/// Highest frame rate a page is captured at, in frames per second.
pub const MAX_BROWSER_FPS: u32 = 60;

/// Longest web address, in bytes.
pub const MAX_ADDRESS_BYTES: usize = 2048;

/// Longest custom style sheet, in bytes.
pub const MAX_CSS_BYTES: usize = 8192;

/// Longest path of a local page, in bytes.
const MAX_FILE_BYTES: usize = crate::scene::limits::MAX_PATH_BYTES;

/// Size of a new browser source.
pub const DEFAULT_BROWSER_SIZE: Size = Size::new(1920, 1080);

/// Frame rate of a new browser source.
pub const DEFAULT_BROWSER_FPS: u32 = 30;

/// Style sheet of a new browser source: no margin around the page, and no
/// scroll bar in the picture.
pub const DEFAULT_BROWSER_CSS: &str = "body { margin: 0; overflow: hidden; }";

/// What a browser source opens.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum BrowserPage {
    /// A web address, `http://` or `https://`.
    Address(String),
    /// A file of this computer, as the user's system writes its path.
    File(String),
}

/// Only the kind of page: an address can hold a token and a path a name.
impl std::fmt::Debug for BrowserPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Address(_) => "Address(..)",
            Self::File(_) => "File(..)",
        })
    }
}

/// The settings of a browser source.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BrowserSource {
    /// The page, or `None` until the user chose one.
    pub page: Option<BrowserPage>,
    /// Size of the page and of its picture, each side
    /// [`MIN_BROWSER_SIDE`] to [`MAX_BROWSER_SIDE`].
    pub size: Size,
    /// Most pictures taken of the page per second, 1 to
    /// [`MAX_BROWSER_FPS`].
    pub fps: u32,
    /// A style sheet added after the page's own, at most
    /// [`MAX_CSS_BYTES`]; line breaks and tabs are its only control
    /// characters.
    pub css: String,
}

impl Default for BrowserSource {
    fn default() -> Self {
        Self {
            page: None,
            size: DEFAULT_BROWSER_SIZE,
            fps: DEFAULT_BROWSER_FPS,
            css: DEFAULT_BROWSER_CSS.to_owned(),
        }
    }
}

/// Why the settings of a browser source were refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserProblem {
    /// The address is not `http://` or `https://`.
    Scheme,
    /// The address names no site, or holds a space, a control character,
    /// a backslash, or a user name before the site's.
    Address,
    /// The address is longer than [`MAX_ADDRESS_BYTES`].
    AddressTooLong,
    /// The path of the local page is empty, too long, or holds a control
    /// character.
    File,
    /// A side is not between [`MIN_BROWSER_SIDE`] and
    /// [`MAX_BROWSER_SIDE`].
    Size,
    /// The frame rate is 0 or above [`MAX_BROWSER_FPS`].
    FrameRate,
    /// The style sheet is longer than [`MAX_CSS_BYTES`] or holds a control
    /// character.
    Css,
}

impl BrowserSource {
    /// What is wrong with the settings, if anything.
    #[must_use]
    pub fn problem(&self) -> Option<BrowserProblem> {
        let side = MIN_BROWSER_SIDE..=MAX_BROWSER_SIDE;
        if let Some(problem) = self.page.as_ref().and_then(BrowserPage::problem) {
            Some(problem)
        } else if !side.contains(&self.size.width) || !side.contains(&self.size.height) {
            Some(BrowserProblem::Size)
        } else if !(1..=MAX_BROWSER_FPS).contains(&self.fps) {
            Some(BrowserProblem::FrameRate)
        } else if self.css.len() > MAX_CSS_BYTES
            || self
                .css
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
        {
            Some(BrowserProblem::Css)
        } else {
            None
        }
    }
}

impl BrowserPage {
    /// What is wrong with the page, if anything.
    #[must_use]
    pub fn problem(&self) -> Option<BrowserProblem> {
        match self {
            Self::Address(address) => address_problem(address),
            Self::File(file) => (file.is_empty()
                || file.len() > MAX_FILE_BYTES
                || file.chars().any(char::is_control))
            .then_some(BrowserProblem::File),
        }
    }

    /// The page an address typed by a person names. Without a scheme it
    /// is read as `https://`, or as `http://` for this computer, where
    /// overlay tools serve their pages.
    pub fn from_typed(typed: &str) -> Result<Self, BrowserProblem> {
        let typed = typed.trim();
        let address = if has_scheme(typed) {
            typed.to_owned()
        } else {
            let scheme = if is_this_computer(host_of(typed)) {
                "http://"
            } else {
                "https://"
            };
            format!("{scheme}{typed}")
        };
        match address_problem(&address) {
            None => Ok(Self::Address(address)),
            Some(problem) => Err(problem),
        }
    }

    /// A short name to show in the lists: the site of an address, or the
    /// name of a file. Never the rest of an address, which can hold a
    /// token.
    #[must_use]
    pub fn short_name(&self) -> &str {
        match self {
            Self::Address(address) => without_scheme(address).map_or("", authority_of),
            Self::File(file) => file
                .rsplit(['/', '\\'])
                .find(|part| !part.is_empty())
                .unwrap_or(file),
        }
    }
}

/// Whether `typed` starts with a scheme, as `mailto:` or `file://`. A
/// port after a host (`localhost:8080`) is no scheme.
fn has_scheme(typed: &str) -> bool {
    let Some((before, after)) = typed.split_once(':') else {
        return false;
    };
    let named = before.starts_with(|c: char| c.is_ascii_alphabetic())
        && before
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    let port = after.starts_with(|c: char| c.is_ascii_digit());
    named && !port
}

/// `address` after its `http://` or `https://`.
fn without_scheme(address: &str) -> Option<&str> {
    ["http://", "https://"].into_iter().find_map(|scheme| {
        let start = address.get(..scheme.len())?;
        start
            .eq_ignore_ascii_case(scheme)
            .then(|| &address[scheme.len()..])
    })
}

/// The site and port at the start of `rest`, an address without its
/// scheme.
fn authority_of(rest: &str) -> &str {
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// The site alone at the start of `rest`, without its port.
fn host_of(rest: &str) -> &str {
    let authority = authority_of(rest);
    if authority.starts_with('[') {
        return authority
            .find(']')
            .map_or(authority, |end| &authority[..=end]);
    }
    authority.split(':').next().unwrap_or(authority)
}

fn is_this_computer(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host == "[::1]" || host.starts_with("127.")
}

fn address_problem(address: &str) -> Option<BrowserProblem> {
    if address.len() > MAX_ADDRESS_BYTES {
        return Some(BrowserProblem::AddressTooLong);
    }
    let Some(rest) = without_scheme(address) else {
        return Some(BrowserProblem::Scheme);
    };
    let unwritable = |c: char| c.is_control() || c.is_whitespace() || c == '\\';
    // A name before `@` can pass for the site it is not, and a password
    // there would be saved in the scene file.
    if host_of(rest).is_empty() || authority_of(rest).contains('@') || rest.contains(unwritable) {
        return Some(BrowserProblem::Address);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(text: &str) -> BrowserPage {
        BrowserPage::Address(text.to_owned())
    }

    #[test]
    fn a_new_source_is_valid_and_opens_nothing() {
        let source = BrowserSource::default();
        assert_eq!(source.page, None);
        assert_eq!(source.problem(), None);
    }

    #[test]
    fn only_web_addresses_are_opened() {
        for good in [
            "https://overlay.example/widget?token=a%20b#x",
            "http://127.0.0.1:8080/",
            "HTTPS://Example.org",
            "http://[::1]:3000/a",
        ] {
            assert_eq!(address(good).problem(), None, "{good}");
        }
        for scheme in [
            "file:///C:/Users/a/page.html",
            "javascript:alert(1)",
            "data:text/html,x",
            "ftp://example.org",
            "edge://settings",
            "example.org",
            "",
        ] {
            assert_eq!(
                address(scheme).problem(),
                Some(BrowserProblem::Scheme),
                "{scheme}"
            );
        }
        for bad in [
            "https://",
            "https:///path",
            "https://:80/",
            "https://bank.example@evil.example/",
            "https://a b.example/",
            "https://example.org/\n",
            "https://example.org\\@evil.example",
        ] {
            assert_eq!(
                address(bad).problem(),
                Some(BrowserProblem::Address),
                "{bad}"
            );
        }
        let long = format!("https://example.org/{}", "a".repeat(MAX_ADDRESS_BYTES));
        assert_eq!(
            address(&long).problem(),
            Some(BrowserProblem::AddressTooLong)
        );
    }

    #[test]
    fn an_address_typed_without_its_scheme_is_completed() {
        let typed = |text| BrowserPage::from_typed(text);
        assert_eq!(
            typed("  example.org/a "),
            Ok(address("https://example.org/a"))
        );
        assert_eq!(
            typed("localhost:8080/overlay"),
            Ok(address("http://localhost:8080/overlay"))
        );
        assert_eq!(typed("127.0.0.1"), Ok(address("http://127.0.0.1")));
        assert_eq!(
            typed("http://example.org"),
            Ok(address("http://example.org"))
        );
        for refused in ["file:///etc/passwd", "javascript:alert(1)", "about:blank"] {
            assert_eq!(typed(refused), Err(BrowserProblem::Scheme), "{refused}");
        }
        assert_eq!(typed(""), Err(BrowserProblem::Address));
        assert_eq!(typed("two words"), Err(BrowserProblem::Address));
    }

    #[test]
    fn the_settings_are_kept_in_range() {
        let with = |change: &dyn Fn(&mut BrowserSource)| {
            let mut source = BrowserSource::default();
            change(&mut source);
            source.problem()
        };
        assert_eq!(
            with(&|s| s.size = Size::new(15, 100)),
            Some(BrowserProblem::Size)
        );
        assert_eq!(
            with(&|s| s.size = Size::new(100, 4097)),
            Some(BrowserProblem::Size)
        );
        assert_eq!(with(&|s| s.fps = 0), Some(BrowserProblem::FrameRate));
        assert_eq!(with(&|s| s.fps = 61), Some(BrowserProblem::FrameRate));
        assert_eq!(with(&|s| s.css = "a {\n\tb: c;\n}".into()), None);
        assert_eq!(
            with(&|s| s.css = "a\u{0}".into()),
            Some(BrowserProblem::Css)
        );
        assert_eq!(
            with(&|s| s.css = "a".repeat(MAX_CSS_BYTES + 1)),
            Some(BrowserProblem::Css)
        );
        for file in ["", "a\nb.html"] {
            assert_eq!(
                with(&|s| s.page = Some(BrowserPage::File(file.into()))),
                Some(BrowserProblem::File)
            );
        }
    }

    #[test]
    fn the_short_name_and_the_debug_text_hold_no_token() {
        let page = address("https://overlay.example:8443/w/abc?token=secret");
        assert_eq!(page.short_name(), "overlay.example:8443");
        assert_eq!(
            BrowserPage::File("C:\\Overlays\\goal.html".into()).short_name(),
            "goal.html"
        );
        let source = BrowserSource {
            page: Some(page),
            ..BrowserSource::default()
        };
        assert!(!format!("{source:?}").contains("secret"));
    }
}
