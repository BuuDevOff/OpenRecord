//! The German texts of `english_card_effects.rs`.

use super::Key;

/// The keys of the effects with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::EffectReady, "Läuft auf der Grafikkarte."),
    (
        Key::EffectPreparing,
        "Der Effekt wird vorbereitet. Bis dahin wird die Quelle ohne ihn gezeigt.",
    ),
    (
        Key::EffectFailed,
        "Der Effekt läuft nicht, daher wird die Quelle ohne ihn gezeigt: {error}",
    ),
    (
        Key::EffectNoFile,
        "Es ist keine Shader-Datei gewählt, daher wird die Quelle ohne diesen Effekt \
         gezeigt.",
    ),
    (
        Key::EffectFileUnreadable,
        "Die Shader-Datei fehlt, ist kein Text oder größer als 64\u{a0}KB, daher wird die \
         Quelle ohne diesen Effekt gezeigt.",
    ),
    (
        Key::EffectTooSlow,
        "Der Effekt hat die Grafikkarte zu lange beansprucht und wurde für diese Quelle \
         ausgeschaltet. Ändern Sie seine Einstellungen oder versuchen Sie es erneut.",
    ),
    (
        Key::EffectNotHere,
        "Effekte von Plugins gibt es auf diesem System nicht. Die Quelle wird ohne diesen \
         gezeigt.",
    ),
    (Key::EffectTryAgain, "Wiederholen"),
    (Key::EffectPreset, "Preset"),
    (Key::EffectOwnValues, "Eigene Werte"),
    (Key::EffectReset, "Werte zurücksetzen"),
    (
        Key::EffectNotDrawn,
        "Eine Ansicht konnte den Effekt nicht zeichnen und zeigt die Quelle daher ohne \
         ihn.",
    ),
    (Key::EffectWhyMissing, "Sein Plugin ist nicht installiert."),
    (
        Key::EffectWhyOff,
        "Sein Plugin ist aus. Schalten Sie es unter Einstellungen > Plugins ein.",
    ),
    (Key::EffectWhyPreparing, "Er wird vorbereitet."),
    (Key::EffectWhyNoFile, "Es ist keine Shader-Datei gewählt."),
    (
        Key::EffectWhyFile,
        "Die Shader-Datei fehlt, ist kein Text oder größer als 64\u{a0}KB.",
    ),
    (
        Key::EffectWhySlow,
        "Er hat die Grafikkarte zu lange beansprucht und wurde ausgeschaltet.",
    ),
    (
        Key::EffectWhyNotHere,
        "Effekte von Plugins gibt es auf diesem System nicht.",
    ),
    (
        Key::EffectWhyNotDrawn,
        "Er ließ sich nicht zeichnen, oder sein Bild war nicht lesbar.",
    ),
];
