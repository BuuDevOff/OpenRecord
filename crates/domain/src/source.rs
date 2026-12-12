//! Source types that scenes compose.
//!
//! A [`Source`] is a composable layer in a scene. Sources are abstract in the
//! domain: the actual backend (display capture, window capture, camera,
//! media file, etc.) is implemented as a platform adapter.

use crate::ids::SourceId;

/// Kinds of sources supported by Open Record.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SourceKind {
    /// A whole display.
    Display,
    /// A specific window.
    Window,
    /// A specific game process.
    Game,
    /// A camera (built-in or USB).
    Camera,
    /// An external capture card.
    CaptureCard,
    /// A still image.
    Image,
    /// A video file.
    Video,
    /// An audio file.
    AudioFile,
    /// A rendered text layer.
    Text,
    /// A solid-color fill.
    Color,
    /// An optional, sandboxed browser-driven media layer.
    Browser,
    /// The on-stream chat widget.
    Chat,
    /// An alert widget.
    Alert,
    /// A media playlist source.
    MediaPlaylist,
    /// A network source (NDI or similar).
    Network,
    /// A source contributed by a plugin.
    Plugin,
}

/// A domain-level source descriptor.
#[derive(Debug, Clone)]
pub struct Source {
    /// Identifier.
    pub id: SourceId,
    /// User-visible name.
    pub name: String,
    /// What kind of source this is.
    pub kind: SourceKind,
    /// Whether the source is currently visible.
    pub visible: bool,
    /// Whether the source is locked against edits.
    pub locked: bool,
}
