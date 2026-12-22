//! The windows fullscreen projectors open in (ADR-0166).
//!
//! The projector service decides which projectors are open
//! ([`openrecord_domain::projector`]); this port opens and closes the
//! windows that show them. It is called on the UI thread with whatever
//! context the window system needs, so it is neither `Send` nor `Sync`:
//! the service takes it by `&mut` for each call instead of owning it. The
//! tests pass a fake that records the calls, so they never open a window.
//!
//! [`ProjectorFeeds`] makes what a projector window draws (ADR-0334).

use std::sync::Arc;

use openrecord_domain::canvas::{CanvasMode, Size};
use openrecord_domain::projector::{ProjectorId, ProjectorSource, Screen};

use super::program::ProgramPreview;

/// A projector window to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectorWindow {
    /// The projector it shows. The window tells the service this
    /// identifier when it is closed from inside (the Escape key, the
    /// window system's own close).
    pub id: ProjectorId,
    /// What it shows.
    pub source: ProjectorSource,
    /// The screen it covers, edge to edge.
    pub screen: Screen,
    /// Size of the canvas it shows, so the picture keeps its aspect ratio
    /// on a screen of another shape (letterboxed on black).
    pub canvas: Size,
    /// The mode of that canvas, which says whose Program it shows.
    pub mode: CanvasMode,
}

/// Makes the pictures of projector windows.
pub trait ProjectorFeeds: Send + Sync {
    /// The pictures `window` shows, stopped: the window starts them at the
    /// size it needs, stops them as it closes and then drops them. Nothing
    /// is opened or drawn before that start.
    fn feed(&self, window: &ProjectorWindow) -> Arc<dyn ProgramPreview>;
}

/// Opens and closes projector windows.
pub trait ProjectorWindows {
    /// The connected screens, in the window system's order.
    fn screens(&self) -> Vec<Screen>;

    /// Open `window` fullscreen on its screen.
    ///
    /// # Errors
    ///
    /// Why the window could not be opened, in one sentence for the user.
    fn open(&mut self, window: &ProjectorWindow) -> Result<(), String>;

    /// Close the window of the projector `id`. Closing one that is not
    /// open does nothing.
    fn close(&mut self, id: ProjectorId);
}
