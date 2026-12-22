//! The English table of the panels in windows of their own (ADR-0315).

use super::Key;

/// The keys of the panels' windows with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::PanelWindowScenes, "Scenes and sources"),
    (Key::PanelWindowTitle, "{panel} - Open Record"),
    (Key::PanelWindowOpen, "Open in its own window"),
    (Key::PanelWindowOpenName, "{panel}: open in its own window"),
    (Key::PanelWindowReturn, "Return to the main window"),
    (
        Key::PanelWindowChannelsAway,
        "The channels are in their own window. Close it to bring them back here.",
    ),
    (
        Key::PanelWindowChatWaits,
        "The chats are not joined yet: Open Record contacts no server when it starts.",
    ),
    (Key::PanelWindowChatJoin, "Join the chats"),
    (
        Key::PanelWindowNotOpened,
        "The window for {panel} could not be opened. The panel stays in the main window.",
    ),
    (
        Key::PanelWindowNotSaved,
        "Where the panels' windows are could not be saved: {reason}. The next change tries again.",
    ),
];
