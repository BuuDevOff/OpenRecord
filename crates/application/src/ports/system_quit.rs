//! The system asking Open Record to quit, as the Dock of macOS does
//! (ADR-0489).
//!
//! Elsewhere a request to quit comes as the close of the window, which the
//! window hears itself.

/// Hears the requests to quit that do not go through a window.
pub trait SystemQuit: Send + Sync {
    /// Ask `may_quit` at each request, on the interface's thread, where
    /// this is called too: while it answers `false`, Open Record goes on.
    /// The end of the user's session, or of the system, never asks.
    fn ask_first(&self, may_quit: Box<dyn FnMut() -> bool>);
}
