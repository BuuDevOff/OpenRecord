//! The German texts of `english_inputs.rs`.

use super::Key;

/// Its keys with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::PluginsConsentInputEvents,
        "Ihre Tastendrücke und Klicks sehen, solange sein Overlay in einer Szene gezeigt \
         wird. Verbergen Sie sie, bevor Sie ein Passwort eingeben",
    ),
    (
        Key::HotkeysHideInputs,
        "Eingaben vor Plugins verbergen oder wieder zeigen",
    ),
    (Key::InputsShown, "Eingaben sichtbar"),
    (Key::InputsHidden, "Eingaben verborgen"),
    (Key::InputsNotSeen, "Keine Eingaben"),
    (
        Key::InputsShownTip,
        "{plugins} sieht Ihre Tastendrücke und Klicks. Verbergen Sie sie, bevor Sie ein \
         Passwort eingeben: hier klicken oder {keys}.",
    ),
    (
        Key::InputsHiddenTip,
        "Kein Plugin sieht Ihre Tastendrücke und Klicks. Um sie wieder zu zeigen, hier \
         klicken oder {keys}.",
    ),
    (
        Key::InputsProblemTip,
        "{plugins} erfährt nichts von Ihren Tastendrücken und Klicks. {reason}",
    ),
    (
        Key::InputsNotInThisBuild,
        "Diese Version gibt sie nicht an Plugins weiter.",
    ),
    (
        Key::InputsLinux,
        "Unter Linux sieht ein Programm die Tasten in anderen Programmen nur mit Rechten \
         über alle Tasten des Computers, und die verlangt Open Record nicht.",
    ),
    (
        Key::InputsMacOs,
        "Dafür braucht es unter macOS die Berechtigung „Eingabeüberwachung“, die diese \
         Version nicht anfordert.",
    ),
    (
        Key::InputsRefused,
        "Windows hat sie Open Record nicht sehen lassen oder kann nicht sagen, wo ein \
         Passwort eingegeben wird. Alle paar Sekunden folgt ein neuer Versuch.",
    ),
];
