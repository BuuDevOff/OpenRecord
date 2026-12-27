//! What tells a player, with the game in front, that a clip was saved or
//! could not be (`TASK.md` 18.1b, ADR-0364).

/// What happened, in the user's language. Never a path, a file name or a
/// window title: it shows over whatever is on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipNews {
    /// Whether the clip was saved.
    pub saved: bool,
    /// One short sentence.
    pub title: String,
    /// Why it was not saved, or nothing.
    pub detail: String,
}

/// Tells the news over the game.
pub trait ClipFeedback: Send + Sync {
    /// Tell `news` as the user chose, and answer whether it was shown on
    /// the screen, so that nothing else says it again. Reads the choices
    /// and only queues the rest: call it from a background executor.
    fn tell(&self, news: &ClipNews) -> bool;
}

/// Shows a notice and plays a sound outside the window.
pub trait ClipSignals: Send + Sync {
    /// Queue `news` over the display of the window in front, for a few
    /// seconds, without taking the focus or a click. A later one replaces
    /// it. `false` when it cannot be shown.
    fn show(&self, news: &ClipNews) -> bool;

    /// Play the short sound of a clip that was `saved`, or was not, on the
    /// default output.
    fn play(&self, saved: bool);
}
