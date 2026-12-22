//! What Record and Go Live do on this computer, as far as Settings says
//! it (ADR-0292).
//!
//! Which picture they take and whether they share an encoder depends on
//! the video path the composition root chose, so the pages of Settings
//! ask it instead of stating it: a sentence that follows these facts
//! cannot outlive the wiring it describes.

/// What Record and Go Live do on the video path in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProgramFacts {
    /// They compose the scene on air on the canvases of Settings > Video,
    /// read at each start (ADR-0130, ADR-0276), once it holds a source.
    /// `false`: they capture the primary display, whatever the scenes and
    /// the canvases are.
    pub draws_canvases: bool,
    /// The software encoder takes the canvases made smaller, in their own
    /// shape: at most the pixels of 640×360 and 30 frames per second
    /// (ADR-0321). `false`: each is encoded at its own size and rate.
    pub encodes_small: bool,
    /// A canvas recorded and streamed at once is captured and encoded
    /// once (ADR-0090). `false`: Record and Go Live each capture and
    /// encode on their own.
    pub shares_encoder: bool,
}
