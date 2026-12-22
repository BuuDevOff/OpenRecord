//! What each source of the active scene is doing, for the source tree and
//! the inspector (ADR-0197).
//!
//! A source is open and drawn, waiting for its first picture, lost (its
//! window closed, its display or device gone) with a Reconnect action,
//! open but hidden by the system (protected content drawn black, a window
//! left out of capture, ADR-0132), waiting for its camera or capture card
//! to come back (ADR-0164), or not drawn for a reason of its settings. The
//! statuses carry no window title, device name or file path: the views
//! name the source themselves.

use std::collections::HashMap;

use openrecord_domain::ids::SourceId;
use openrecord_domain::source::VideoModeChoice;

/// What one source is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceStatus {
    /// Open, and its picture is drawn.
    Open,
    /// Being opened, or open and waiting for its first picture.
    Waiting,
    /// Open, but the system draws its window black for capture: the
    /// window protects its content (ADR-0132). Not a fault, and nothing
    /// Open Record can or may change.
    Protected,
    /// Open, but its window asks the system to leave it out of capture:
    /// nothing of it shows (ADR-0132).
    Excluded,
    /// A camera or capture card whose device is unplugged or whose
    /// session failed: it is opened again by itself as soon as the device
    /// is back (ADR-0164).
    AwaitingDevice,
    /// A camera or capture card, drawn in another format than its source
    /// asks for: Open Record already has the device open in that format
    /// for another source, and a device runs in one format at a time
    /// (ADR-0296).
    OtherFormat {
        /// The format the device runs in.
        running: VideoModeChoice,
    },
    /// Gone, or could not be opened: a window closed, a display or a
    /// device lost, a device that stopped being retried. Reconnect tries
    /// to open it again.
    Lost {
        /// Why, in one sentence for the user, without user content.
        reason: String,
    },
    /// Not drawn because of its settings (nothing chosen yet) or because
    /// this build does not draw it. Reconnect cannot help.
    NotDrawn {
        /// Why, in one sentence for the user, without user content.
        reason: String,
    },
}

impl SourceStatus {
    /// Whether Reconnect is the action this status calls for.
    #[must_use]
    pub fn can_reconnect(&self) -> bool {
        matches!(self, Self::Lost { .. })
    }

    /// Whether the status is worth showing next to the source's name: any
    /// status but [`SourceStatus::Open`].
    #[must_use]
    pub fn is_notable(&self) -> bool {
        !matches!(self, Self::Open)
    }
}

/// How the system shows a window to capture (ADR-0132). Read, never
/// changed: Open Record does not touch another window's protection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CaptureProtection {
    /// Captured as it is shown, or not known.
    #[default]
    Visible,
    /// The system draws the window black for capture.
    DrawnBlack,
    /// The system leaves the window out of capture.
    Excluded,
}

/// Reads how the system shows a capture source's window to capture.
pub trait ContentProtectionProbe: Send + Sync {
    /// The protection of the window a window source's capture key names
    /// now. [`CaptureProtection::Visible`] when the key names no open
    /// window, when it cannot be read, and for every other kind of source.
    /// Cheap: called about once a second per window source shown.
    fn window_protection(&self, key: &str) -> CaptureProtection;
}

/// A probe that knows nothing: every window is
/// [`CaptureProtection::Visible`].
#[derive(Debug, Clone, Copy, Default)]
pub struct NoContentProtectionProbe;

impl ContentProtectionProbe for NoContentProtectionProbe {
    fn window_protection(&self, _key: &str) -> CaptureProtection {
        CaptureProtection::Visible
    }
}

/// The statuses of the sources, as the views read them.
pub trait SourceStatusPort: Send + Sync {
    /// The status of every source the active scene shows, by source. A
    /// source that is not shown (hidden, in another scene) or not opened
    /// (the preview is stopped) has none. Cheap enough to call about once
    /// a second.
    fn statuses(&self) -> HashMap<SourceId, SourceStatus>;

    /// Whether [`SourceStatusPort::reconnect`] can do anything in this
    /// build.
    fn can_reconnect(&self) -> bool;

    /// Ask the captures of `source` to be opened again. Returns `false`
    /// when this build cannot reconnect. Returns at once: the captures
    /// reopen on their own threads.
    fn reconnect(&self, source: SourceId) -> bool;
}

/// No statuses, and no reconnection.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoSourceStatus;

impl SourceStatusPort for NoSourceStatus {
    fn statuses(&self) -> HashMap<SourceId, SourceStatus> {
        HashMap::new()
    }

    fn can_reconnect(&self) -> bool {
        false
    }

    fn reconnect(&self, _source: SourceId) -> bool {
        false
    }
}
