//! The English table of the audio views: the routing matrix and the
//! messages the routing views share.

use super::Key;

/// The keys of the audio views that are clauses joined into a sentence
/// by the code that says them, so they start with a small letter in every
/// language (ADR-0158).
#[cfg(test)]
pub(super) const FRAGMENTS: &[Key] = &[
    Key::MatrixConnected,
    Key::MatrixConnectedMuted,
    Key::MatrixNotConnected,
    Key::MatrixThrough,
    Key::SimpleVia,
];

/// The keys of the audio views with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // What the routing views say about a change.
    (
        Key::RoutingPendingOne,
        "The routing has 1 problem to fix; the engine keeps the last valid routing.",
    ),
    (
        Key::RoutingPendingMany,
        "The routing has {count} problems to fix; the engine keeps the last valid routing.",
    ),
    (
        Key::RoutingNotApplied,
        "The routing change was not applied: {error}",
    ),
    // The routing matrix.
    (
        Key::MatrixHint,
        "Arrow keys move, Space connects or disconnects, + and - change the gain, 0 resets \
         it, F2 renames the track, Ctrl+Z undoes.",
    ),
    (
        Key::MatrixUnavailable,
        "The routing matrix is not available",
    ),
    (Key::MatrixReading, "Reading the audio routing"),
    (
        Key::MatrixReadingDetail,
        "The matrix shows once it is read.",
    ),
    (Key::MatrixEmpty, "Nothing to route yet"),
    (
        Key::MatrixEmptyDetail,
        "Add an audio source and a track to connect them here.",
    ),
    (
        Key::MatrixName,
        "Routing matrix: audio sources by output tracks",
    ),
    (Key::MatrixCorner, "Sources \u{2192} Tracks"),
    (Key::MatrixCellName, "{source} to {track}"),
    (Key::MatrixSaid, "{source} to {track}: {state}"),
    (Key::MatrixGainReset, "Reset the crosspoint's gain to 0 dB"),
    (Key::MatrixGainRaise, "Raise the crosspoint's gain by 1 dB"),
    (Key::MatrixGainLower, "Lower the crosspoint's gain by 1 dB"),
    (Key::MatrixConnected, "connected at {gain}"),
    (Key::MatrixConnectedMuted, "connected at {gain}, muted"),
    (Key::MatrixNotConnected, "not connected"),
    (
        Key::MatrixThrough,
        "not connected; reaches it through {bus}",
    ),
    (
        Key::MatrixBadName,
        "Name the track with 1 to 64 characters and no control character.",
    ),
    (Key::MatrixTrackName, "Track name"),
    (Key::MatrixRenameField, "Name of {name}"),
    (Key::MatrixRenameTitle, "Rename {name}"),
    (Key::MatrixNotRenamed, "The track was not renamed: {error}"),
    (
        Key::MatrixHistoryFailed,
        "The routing could not undo or redo: {error}",
    ),
    // The Simple and Advanced modes on the Audio page.
    (Key::RoutingModeName, "Routing mode"),
    (Key::RoutingModeSimple, "Simple"),
    (Key::RoutingModeAdvanced, "Advanced"),
    (
        Key::RoutingModeSimpleCaption,
        "Each source with its volume, its mute and the tracks it reaches. A greyed box is a \
         track the source reaches through a bus; Advanced mode changes it. Changes apply at \
         once.",
    ),
    (
        Key::RoutingModeAdvancedCaption,
        "Which sources feed which tracks directly, and at what gain. A ring marks a source \
         that reaches a track through a bus. Changes apply at once.",
    ),
    (
        Key::RoutingModeNotSaved,
        "The mode is used until Open Record closes: it could not be saved.",
    ),
    (Key::SimpleMicrophones, "Microphones"),
    (Key::SimpleDesktopAudio, "Desktop audio"),
    (Key::SimpleApplications, "Applications"),
    (
        Key::SimpleSourceGone,
        "The source is no longer in the routing.",
    ),
    (Key::SimpleUnavailable, "The routing is not available"),
    (
        Key::SimpleReadingDetail,
        "The sources show once it is read.",
    ),
    (
        Key::SimpleEmpty,
        "No microphone, desktop audio or application",
    ),
    (
        Key::SimpleEmptyDetail,
        "Add a source in the mixer, or use Advanced mode.",
    ),
    (
        Key::SimpleHiddenOne,
        "{count} other source of the routing is shown in Advanced mode.",
    ),
    (
        Key::SimpleHiddenMany,
        "{count} other sources of the routing are shown in Advanced mode.",
    ),
    (Key::SimpleVolumeName, "Volume of {name}"),
    (Key::SimpleMuteName, "Mute {name}"),
    (Key::SimpleMuted, "Muted"),
    (Key::SimpleMute, "Mute"),
    (
        Key::SimpleThroughName,
        "{source} to {track}, through {bus}: change it in Advanced mode",
    ),
    (Key::SimpleVia, "via {bus}"),
];
