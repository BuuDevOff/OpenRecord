//! Web pages drawn as sources of a scene (ADR-0313).
//!
//! A [`BrowserPageEngine`] opens a page in a process of its own and hands
//! its pictures over through a [`BrowserPageSession`]. Opening and
//! closing never wait: what the page shows, or why it shows nothing, is
//! read from [`BrowserPageSession::shown`] when the reader likes.
//!
//! An address can hold a private token: never log a request.
//!
//! Plain types only, and the domain's settings named again here, so an
//! engine needs no crate of the workspace but this one.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

pub use openrecord_domain::canvas::Size;
pub use openrecord_domain::source::browser::{BrowserPage, BrowserSource, MAX_BROWSER_SIDE};

/// A page to open, and how to draw it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PageRequest {
    /// The page.
    pub page: BrowserPage,
    /// Size of the page and of its pictures, in pixels.
    pub size: Size,
    /// Most pictures per second.
    pub fps: u32,
    /// A style sheet added after the page's own.
    pub css: String,
}

impl PageRequest {
    /// The page `source` shows; `None` when it has none yet, or settings
    /// out of range, which an engine is never given.
    #[must_use]
    pub fn of(source: &BrowserSource) -> Option<Self> {
        if source.problem().is_some() {
            return None;
        }
        Some(Self {
            page: source.page.clone()?,
            size: source.size,
            fps: source.fps,
            css: source.css.clone(),
        })
    }
}

/// Why a browser source shows nothing, in words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PageProblem {
    /// No page was chosen.
    NoPage,
    /// This build or this system has no browser engine.
    NotInThisBuild,
    /// The user turned browser sources off, or this is a safe start.
    TurnedOff,
    /// The computer has nothing that draws web pages: no WebView2 runtime
    /// on Windows, or one too old, and no browser that can on Linux.
    RuntimeMissing,
    /// The page could not be loaded.
    NotLoaded,
    /// The file of a local page is not there.
    FileMissing,
    /// The page's process ended; it is being started again.
    Stopped,
    /// The page's process ended too often; it waits for Reload.
    StoppedTooOften,
    /// The page asked for more memory than its process may take.
    TooMuchMemory,
    /// The page's process could not be started or its pictures not read.
    Failed,
}

impl PageProblem {
    /// Every problem.
    pub const ALL: [Self; 10] = [
        Self::NoPage,
        Self::NotInThisBuild,
        Self::TurnedOff,
        Self::RuntimeMissing,
        Self::NotLoaded,
        Self::FileMissing,
        Self::Stopped,
        Self::StoppedTooOften,
        Self::TooMuchMemory,
        Self::Failed,
    ];

    /// The sentence shown for the problem.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::NoPage => "Choose a web page or a local file.",
            Self::NotInThisBuild => "This build cannot draw web pages.",
            Self::TurnedOff => "Browser sources are turned off.",
            Self::RuntimeMissing if cfg!(target_os = "linux") => {
                "No browser that can draw web pages was found. Install Chromium, Google Chrome, \
                 Microsoft Edge, Brave or Vivaldi, then reload the page."
            }
            Self::RuntimeMissing => {
                "Microsoft Edge WebView2 Runtime is not installed, or is too old. Open Record \
                 does not install it."
            }
            Self::NotLoaded => "The page could not be loaded.",
            Self::FileMissing => "The page's file was not found.",
            Self::Stopped => "The page stopped; it is being opened again.",
            Self::StoppedTooOften => "The page stopped several times. Reload it to try again.",
            Self::TooMuchMemory => {
                "The page took more memory than it may and was closed. Reload it to try again."
            }
            Self::Failed => "The page could not be opened.",
        }
    }

    /// The problem whose sentence is `reason`, if any.
    #[must_use]
    pub fn of_reason(reason: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|problem| problem.reason() == reason)
    }
}

/// A picture of a page.
#[derive(Clone, PartialEq, Eq)]
pub struct PagePicture {
    /// Its size, the one asked for.
    pub size: Size,
    /// Its rows from the top, straight BGRA, nothing between them: four
    /// bytes a pixel, clear where the page is.
    pub rows: Arc<[u8]>,
}

impl fmt::Debug for PagePicture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PagePicture")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// What a page shows now.
#[derive(Debug, Clone, Default)]
pub struct PageShown {
    /// Grows with every change of the other fields.
    pub revision: u64,
    /// The latest picture.
    pub picture: Option<PagePicture>,
    /// Why there is no picture.
    pub problem: Option<PageProblem>,
}

/// An open page. Dropping it closes the page and ends its process,
/// without waiting.
pub trait BrowserPageSession: Send + Sync + fmt::Debug {
    /// What the page shows, if it changed since `revision`.
    fn shown_since(&self, revision: u64) -> Option<PageShown>;

    /// Load the page again; one that was given up is started again.
    fn reload(&self);
}

/// Opens pages, each in a process of its own.
pub trait BrowserPageEngine: Send + Sync + fmt::Debug {
    /// Open the page of `request`. Returns at once.
    fn open(&self, request: &PageRequest) -> Box<dyn BrowserPageSession>;

    /// Wait, `wait` at most, until every page whose session was dropped
    /// has ended and what it kept on the disk is removed; `false` when
    /// one has not, or is still open. Called once, as the app closes.
    fn finish(&self, wait: Duration) -> bool;
}

/// Keeps whether browser sources are on.
pub trait BrowserSwitchStore: Send + Sync + fmt::Debug {
    /// Whether browser sources may run; `true` when nothing was saved.
    fn load(&self) -> bool;

    /// Keep `on`.
    ///
    /// # Errors
    ///
    /// Why it could not be saved, without a path.
    fn save(&self, on: bool) -> Result<(), String>;
}

/// What the views do to the browser sources.
pub trait BrowserPageControl: Send + Sync + fmt::Debug {
    /// Whether browser sources may run.
    fn is_on(&self) -> bool;

    /// Turn every browser source on, or off: their processes end at once.
    ///
    /// # Errors
    ///
    /// Why the choice could not be saved; it holds until the app closes.
    fn set_on(&self, on: bool) -> Result<(), String>;

    /// Load the page of `source` again, wherever it is drawn.
    fn reload(&self, source: &BrowserSource);
}
