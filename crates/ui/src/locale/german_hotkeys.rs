//! The German texts of `english_hotkeys.rs`.

use super::Key;

/// The keys of the Hotkeys page and the shortcuts it lists with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::HotkeysProduction, "Produktion"),
    (Key::HotkeysProductionScope, "Überall im Tab „Produktion“"),
    (Key::HotkeysScenes, "Szenen und Quellen"),
    (
        Key::HotkeysScenesScope,
        "Wenn das Szenen-Panel den Fokus hat",
    ),
    (Key::HotkeysPreview, "Vorschau"),
    (
        Key::HotkeysPreviewScope,
        "Nach einem Klick auf die Leinwand der Vorschau",
    ),
    (Key::HotkeysChat, "Chat öffnen oder schließen"),
    (
        Key::HotkeysPerformance,
        "Leistungs-Panel öffnen oder schließen",
    ),
    (Key::HotkeysMixer, "Audiomixer zu- oder aufklappen"),
    (
        Key::HotkeysClose,
        "Offenes Panel schließen oder die reine Vorschau verlassen",
    ),
    (
        Key::HotkeysPreviewOnly,
        "Nur die Vorschau oder den ganzen Tab anzeigen",
    ),
    (Key::HotkeysRecord, "Aufnahme starten oder beenden"),
    (Key::HotkeysStudioMode, "Studiomodus ein- oder ausschalten"),
    (
        Key::HotkeysTransition,
        "Im Studiomodus die Vorschau ins Programm schicken",
    ),
    (
        Key::HotkeysSwap,
        "Im Studiomodus Vorschau und Programm tauschen",
    ),
    (
        Key::HotkeysCanvas,
        "Leinwände wählen, auf die ein Übergang wirkt: beide, PC oder Mobil",
    ),
    (Key::HotkeysSaveClip, "Clip der letzten Momente speichern"),
    (
        Key::HotkeysSaveClip1,
        "Clip der ersten kürzeren Länge speichern",
    ),
    (
        Key::HotkeysSaveClip2,
        "Clip der zweiten kürzeren Länge speichern",
    ),
    (
        Key::HotkeysSaveClip3,
        "Clip der dritten kürzeren Länge speichern",
    ),
    (
        Key::HotkeysLibrary,
        "Mediathek der Aufnahmen öffnen oder schließen",
    ),
    (
        Key::HotkeysDelayOn,
        "Zuletzt genutztes Sofort-Delay einschalten",
    ),
    (Key::HotkeysDelayOff, "Sofort-Delay ausschalten"),
    (
        Key::HotkeysDelayIncrease,
        "Delay auf das nächste eingebaute Preset erhöhen",
    ),
    (
        Key::HotkeysDelayDecrease,
        "Delay auf das nächste eingebaute Preset senken",
    ),
    (
        Key::HotkeysDelayPreset,
        "Nächstes Ihrer Delay-Presets anwenden",
    ),
    (
        Key::HotkeysDelayEmergency,
        "Notfallschutz: ab jetzt alles Aufgenommene zurückhalten",
    ),
    (Key::HotkeysDelayReturn, "Vom Sofort-Delay zurück zu live"),
    (Key::HotkeysScene1, "Szene 1 der Liste zeigen"),
    (Key::HotkeysScene2, "Szene 2 der Liste zeigen"),
    (Key::HotkeysScene3, "Szene 3 der Liste zeigen"),
    (Key::HotkeysScene4, "Szene 4 der Liste zeigen"),
    (Key::HotkeysScene5, "Szene 5 der Liste zeigen"),
    (Key::HotkeysScene6, "Szene 6 der Liste zeigen"),
    (Key::HotkeysScene7, "Szene 7 der Liste zeigen"),
    (Key::HotkeysScene8, "Szene 8 der Liste zeigen"),
    (Key::HotkeysScene9, "Szene 9 der Liste zeigen"),
    (Key::HotkeysUndo, "Letzte Szenenänderung rückgängig machen"),
    (Key::HotkeysRedo, "Zuletzt rückgängig Gemachtes wiederholen"),
    (
        Key::HotkeysRename,
        "Fokussierte Szene oder Quelle umbenennen",
    ),
    (
        Key::HotkeysRemove,
        "Fokussierte Szene oder gewählte Quellen nach Rückfrage entfernen",
    ),
    (
        Key::HotkeysDuplicate,
        "Fokussierte Szene oder Quelle duplizieren",
    ),
    (Key::HotkeysRowMenu, "Menü der fokussierten Zeile öffnen"),
    (
        Key::HotkeysMoveUp,
        "Fokussierte Szene oder Quelle eine Zeile nach oben",
    ),
    (
        Key::HotkeysMoveDown,
        "Fokussierte Szene oder Quelle eine Zeile nach unten",
    ),
    (
        Key::HotkeysCancel,
        "Menü, Namensfeld oder Rückfrage zum Entfernen schließen",
    ),
    (
        Key::HotkeysVisibility,
        "Fokussierte Quelle anzeigen oder ausblenden",
    ),
    (
        Key::HotkeysLock,
        "Fokussierte Quelle sperren oder entsperren",
    ),
    (
        Key::HotkeysFit,
        "Fokussierte Quelle in die Leinwand einpassen",
    ),
    (
        Key::HotkeysResetTransform,
        "Position, Größe, Drehung und Zuschnitt der fokussierten Quelle zurücksetzen",
    ),
    (
        Key::HotkeysStopDrag,
        "Ziehen abbrechen und rückgängig machen",
    ),
    (
        Key::HotkeysItemMenu,
        "Menü des gewählten Elements oder der Leinwand öffnen",
    ),
    (
        Key::HotkeysItemVisibility,
        "Gewähltes Element anzeigen oder ausblenden",
    ),
    (
        Key::HotkeysItemLock,
        "Gewähltes Element sperren oder entsperren",
    ),
    (
        Key::HotkeysItemFit,
        "Gewähltes Element in die Leinwand einpassen",
    ),
    (
        Key::HotkeysItemReset,
        "Position, Größe, Drehung und Zuschnitt des gewählten Elements zurücksetzen",
    ),
    (
        Key::HotkeysItemRemove,
        "Gewählte Elemente von ihrer Leinwand entfernen",
    ),
    (
        Key::HotkeysEditTransform,
        "Transformations-Editor öffnen oder schließen, überall im Tab",
    ),
    (
        Key::HotkeysInspect,
        "Quellen-Inspektor für die gewählte Quelle öffnen, überall im Tab",
    ),
    (
        Key::HotkeysNudgeLeft,
        "Gewähltes Element einen Pixel nach links",
    ),
    (
        Key::HotkeysNudgeRight,
        "Gewähltes Element einen Pixel nach rechts",
    ),
    (
        Key::HotkeysNudgeUp,
        "Gewähltes Element einen Pixel nach oben",
    ),
    (
        Key::HotkeysNudgeDown,
        "Gewähltes Element einen Pixel nach unten",
    ),
    (
        Key::HotkeysNudgeLeftFar,
        "Gewähltes Element zehn Pixel nach links",
    ),
    (
        Key::HotkeysNudgeRightFar,
        "Gewähltes Element zehn Pixel nach rechts",
    ),
    (
        Key::HotkeysNudgeUpFar,
        "Gewähltes Element zehn Pixel nach oben",
    ),
    (
        Key::HotkeysNudgeDownFar,
        "Gewähltes Element zehn Pixel nach unten",
    ),
    (Key::HotkeysNoKeys, "keine Tasten"),
    (Key::HotkeysSavedNone, "„{action}“ hat wieder keine Tasten."),
    (
        Key::HotkeysFixedScenes,
        "Diese Taste lässt sich nicht ändern.",
    ),
    (
        Key::HotkeysFixedPreview,
        "Esc lässt sich nicht ändern; die übrigen Tasten unten ändern Sie in der Liste der \
         Szenen und Quellen.",
    ),
    (
        Key::HotkeysMovesInLists,
        "{keys} bewegt sich durch die Listen. Mit Strg oder Alt kombinieren.",
    ),
    (
        Key::HotkeysMovesInListsMac,
        "{keys} bewegt sich durch die Listen. Mit Cmd, Strg oder Wahl kombinieren.",
    ),
    (
        Key::HotkeysMixerKeys,
        "Audiomixer, Patchbay und Routing-Matrix behalten ihre eigenen Tasten.",
    ),
    (
        Key::HotkeysHeldByMixer,
        "{keys} bleibt beim Audiomixer, der Patchbay und der Routing-Matrix. Wählen Sie \
         andere Tasten.",
    ),
    (
        Key::HotkeysUnreadable,
        "{keys} lässt sich nicht als Tastenkürzel behalten. Versuchen Sie andere Tasten.",
    ),
    (
        Key::HotkeysControlKey,
        "{keys} bleibt den Bedienelementen: Tab, Eingabe, Leertaste, Esc, die Pfeile und \
         die Bearbeitungstasten stehen für Tastenkürzel nicht zur Verfügung.",
    ),
    (
        Key::HotkeysNeedsModifier,
        "{keys} würde das Tippen stören. Halten Sie Strg oder Alt dazu oder nutzen Sie \
         eine Funktionstaste.",
    ),
    (
        Key::HotkeysNeedsModifierMac,
        "{keys} würde das Tippen stören. Halten Sie Cmd oder Strg dazu oder nutzen Sie \
         eine Funktionstaste.",
    ),
    (
        Key::HotkeysSystemKey,
        "{keys} gehört dem System. Nutzen Sie stattdessen Strg oder Alt.",
    ),
    (
        Key::HotkeysTextEditing,
        "{keys} markiert, kopiert, schneidet aus oder fügt ein. Versuchen Sie andere \
         Tasten.",
    ),
    (
        Key::HotkeysTaken,
        "{keys} gehört zu „{action}“. Wählen Sie andere Tasten oder ändern Sie zuerst \
         dieses Tastenkürzel.",
    ),
    (
        Key::HotkeysTakenByPreset,
        "{keys} wendet Ihr Delay-Preset „{name}“ an. Wählen Sie andere Tasten oder ändern \
         Sie es zuerst auf der Seite „Sofort-Delay“.",
    ),
    (Key::HotkeysRegistering, "Wird beim System angemeldet…"),
    (
        Key::HotkeysUnfit,
        "{keys} kann im Hintergrund nicht wirken und gilt daher nur, wenn Open Record im \
         Vordergrund ist. Buchstaben, Ziffern oder F1 bis F24 zusammen mit Strg oder Alt \
         können es.",
    ),
    (
        Key::HotkeysWindowsKey,
        "{keys} enthält die Taste {key}, die das System für sich behält, und gilt daher \
         nur, wenn Open Record im Vordergrund ist.",
    ),
    (
        Key::HotkeysF12,
        "Windows behält F12 für seinen Debugger, daher gilt das Tastenkürzel nur, wenn \
         Open Record im Vordergrund ist. Wählen Sie andere Tasten.",
    ),
    (
        Key::HotkeysHeldByOther,
        "Ein anderes Programm nutzt {keys}, daher bekommt Open Record diese Tasten nicht, \
         weder vorn noch im Hintergrund, solange es läuft. Wählen Sie andere Tasten oder \
         schließen Sie dieses Programm.",
    ),
    (
        Key::HotkeysRefused,
        "Das System hat {keys} abgelehnt, daher gilt es nur, wenn Open Record im \
         Vordergrund ist.",
    ),
    (
        Key::HotkeysUnavailable,
        "Globale Tastenkürzel gibt es hier nicht. Es gilt nur, wenn Open Record im \
         Vordergrund ist.",
    ),
    (
        Key::HotkeysNeedsPermission,
        "Globale Tastenkürzel brauchen eine Berechtigung. Es gilt nur, wenn Open Record im \
         Vordergrund ist.",
    ),
    (
        Key::HotkeysBusy,
        "Globale Tastenkürzel sind schon angemeldet. Es gilt nur, wenn Open Record im \
         Vordergrund ist.",
    ),
    (
        Key::HotkeysNotRegistered,
        "Globale Tastenkürzel ließen sich nicht anmelden. Es gilt nur, wenn Open Record im \
         Vordergrund ist.",
    ),
    (
        Key::HotkeysSwitchNotSaved,
        "Der Schalter konnte nicht gespeichert werden: {error}. Es hat sich nichts \
         geändert.",
    ),
    (Key::HotkeysOr, "oder"),
    (Key::HotkeysSpoken, "{keys}: {action}"),
    (Key::HotkeysInBackground, "Im Hintergrund"),
    (
        Key::HotkeysPageHint,
        "{scope}. Klicken Sie auf „Ändern“ und drücken Sie dann die neuen Tasten.",
    ),
    (Key::HotkeysResetAll, "Alle zurücksetzen"),
    (
        Key::HotkeysResetAllName,
        "Allen Tastenkürzeln des Tabs „Produktion“ wieder ihre Standardtasten geben",
    ),
    (Key::HotkeysCancelRecording, "Abbrechen"),
    (Key::HotkeysChange, "Ändern"),
    (
        Key::HotkeysStopRecording,
        "Tasteneingabe für „{action}“ abbrechen",
    ),
    (
        Key::HotkeysChangeName,
        "Tastenkürzel von „{action}“ ändern, zurzeit {keys}",
    ),
    (Key::HotkeysReset, "Zurücksetzen"),
    (
        Key::HotkeysResetName,
        "„{action}“ wieder die Standardtasten {keys} geben",
    ),
    (
        Key::HotkeysBackgroundName,
        "„{action}“ wirkt, wenn Open Record im Hintergrund ist",
    ),
    (
        Key::HotkeysPressName,
        "Drücken Sie die neuen Tasten für „{action}“. Esc bricht ab.",
    ),
    (Key::HotkeysPress, "Neue Tasten drücken"),
    (Key::HotkeysSaved, "„{action}“ hat jetzt {keys}."),
    (Key::HotkeysSavedDefault, "„{action}“ hat wieder {keys}."),
    (
        Key::HotkeysAllDefault,
        "Alle Tastenkürzel haben wieder ihre Standardtasten.",
    ),
    (
        Key::HotkeysNotSaved,
        "Die Tastenkürzel konnten nicht gespeichert werden: {error}. Es hat sich nichts \
         geändert.",
    ),
];
