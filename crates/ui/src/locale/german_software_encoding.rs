//! The German texts of `english_software_encoding.rs`.

use super::Key;

/// The keys of encoding on the processor with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::SoftwareLargeMemory,
        "Dieser Computer encodiert auf dem Prozessor. Aufnahme und Stream dieser Leinwände \
         können bis zu {needed}\u{a0}GB Arbeitsspeicher brauchen, davon sind jetzt \
         {free}\u{a0}GB frei. Schließen Sie vor dem Start andere Programme, schalten Sie \
         eine Leinwand aus oder verkleinern Sie sie.",
    ),
    (
        Key::SoftwareLargeMemorySmall,
        "Dieser Computer encodiert auf dem Prozessor. Aufnahme und Stream dieser Leinwände \
         können bis zu {needed}\u{a0}GB Arbeitsspeicher brauchen, davon sind jetzt \
         {free}\u{a0}GB frei. Schließen Sie vor dem Start andere Programme oder schalten \
         Sie eine Leinwand aus.",
    ),
    (
        Key::SoftwareBehind,
        "Dieser Computer encodiert nicht schnell genug: {percent}\u{a0}% der Bilder fallen \
         weg.",
    ),
    (
        Key::SoftwareBehindFasterPreset,
        "Der Ton ist vollständig, und eine Aufnahme lässt sich normal abspielen. Wählen \
         Sie für den nächsten Start ein schnelleres Preset unter Einstellungen > Ausgabe \
         oder eine kleinere Leinwand oder niedrigere Bildrate unter Einstellungen > Video.",
    ),
    (
        Key::SoftwareBehindSmallerPicture,
        "Der Ton ist vollständig, und eine Aufnahme lässt sich normal abspielen. Wählen \
         Sie für den nächsten Start eine kleinere Leinwand oder niedrigere Bildrate unter \
         Einstellungen > Video.",
    ),
    (
        Key::SoftwareBehindLessWork,
        "Der Ton ist vollständig, und eine Aufnahme lässt sich normal abspielen. Wählen \
         Sie für den nächsten Start unter Einstellungen > Video eine niedrigere Bildrate, \
         schalten Sie eine Leinwand aus oder schließen Sie andere Programme. Warum kein \
         schnellerer Encoder genutzt wird, steht unter Einstellungen > Ausgabe.",
    ),
];
