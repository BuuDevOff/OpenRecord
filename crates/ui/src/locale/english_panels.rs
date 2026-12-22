//! The English table of the panels in windows of their own (ADR-0315).

use super::Key;

/// The keys of the panels' windows with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::PanelsScenes, "Scenes and sources"),
    (Key::PanelsChannels, "Channels"),
    (Key::PanelsChat, "Chat"),
    (Key::PanelsPerformance, "Performance"),
    (Key::PanelsRecordings, "Recordings"),
    (Key::PanelsWindowTitle, "{panel} - Open Record"),
    (Key::PanelsDetach, "Open in its own window"),
    (Key::PanelsDetachName, "{panel}: open in its own window"),
    (Key::PanelsReturn, "Return to the main window"),
    (
        Key::PanelsChannelsAway,
        "The channels are in their own window. Close it to bring them back here.",
    ),
    (
        Key::PanelsChatWaits,
        "The chats are not joined yet: Open Record contacts no server when it starts.",
    ),
    (Key::PanelsChatJoin, "Join the chats"),
    (
        Key::PanelsNotOpened,
        "The window for {panel} could not be opened. The panel stays in the main window.",
    ),
    (
        Key::PanelsNotSaved,
        "Where the panels' windows are could not be saved: {reason}. The next change tries again.",
    ),
];
