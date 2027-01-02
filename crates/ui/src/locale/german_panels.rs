//! The German texts of `english_panels.rs`.

use super::Key;

/// The keys of the panels' windows with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::PanelWindowScenes, "Szenen und Quellen"),
    (Key::PanelWindowTitle, "{panel} - Open Record"),
    (Key::PanelWindowOpen, "In eigenem Fenster öffnen"),
    (
        Key::PanelWindowOpenName,
        "{panel}: in eigenem Fenster öffnen",
    ),
    (Key::PanelWindowReturn, "Zurück ins Hauptfenster"),
    (
        Key::PanelWindowChannelsAway,
        "Die Kanäle sind in ihrem eigenen Fenster. Schließen Sie es, um sie hierher \
         zurückzuholen.",
    ),
    (
        Key::PanelWindowChatWaits,
        "Die Chats sind noch nicht verbunden: Open Record kontaktiert beim Start keinen \
         Server.",
    ),
    (Key::PanelWindowChatJoin, "Chats verbinden"),
    (
        Key::PanelWindowNotOpened,
        "Das Fenster für {panel} ließ sich nicht öffnen. Das Panel bleibt im Hauptfenster.",
    ),
    (
        Key::PanelWindowNotSaved,
        "Die Positionen der Panel-Fenster konnten nicht gespeichert werden: {reason}. Die \
         nächste Änderung versucht es erneut.",
    ),
];
