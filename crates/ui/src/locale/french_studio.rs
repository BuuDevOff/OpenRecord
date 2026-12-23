//! The French table of studio mode's transition settings, Mobile Program
//! view and preview switches (ADR-0291). Same rules as `french.rs`.

use super::Key;

/// The keys of the transition settings whose French text is the English
/// one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[Key::StudioKindStinger];

/// The keys of the transition settings with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The transition settings.
    (Key::StudioSettingsOne, "Transition\u{a0}: {transition}"),
    (Key::StudioSettingsEach, "Transition\u{a0}: une par canevas"),
    (Key::StudioSettings, "Réglages de la transition"),
    (Key::StudioSettingsFor, "Canevas que ces réglages concernent"),
    (Key::StudioSettingsLine, "{canvas}\u{a0}: {transition}"),
    (Key::StudioKind, "Type de transition"),
    (Key::StudioKindCut, "Coupe"),
    (Key::StudioKindFade, "Fondu"),
    (Key::StudioKindWipe, "Volet"),
    (Key::StudioKindStinger, "Stinger"),
    (Key::StudioTimed, "{kind}, {ms}\u{a0}ms"),
    (Key::StudioWiped, "{kind}, {ms}\u{a0}ms · {direction}"),
    (Key::StudioDirection, "Sens du volet"),
    (Key::StudioWipeLeft, "Vers la gauche"),
    (Key::StudioWipeRight, "Vers la droite"),
    (Key::StudioWipeUp, "Vers le haut"),
    (Key::StudioWipeDown, "Vers le bas"),
    (Key::StudioDuration, "Durée en millisecondes"),
    (Key::StudioRange, "De {min} à {max}."),
    (Key::StudioNotInRange, "Saisissez un nombre entier de {min} à {max}."),
    // The stinger.
    (Key::StudioStingerChoose, "Choisir un dossier…"),
    (Key::StudioStingerNone, "Choisissez le dossier du stinger\u{a0}: des images avec transparence, une par image de la vidéo, jouées dans l’ordre de leurs noms. D’ici là, la transition reste celle d’avant."),
    (Key::StudioStingerFolder, "Dossier\u{a0}: {folder}"),
    (Key::StudioStingerReading, "Lecture des images…"),
    (Key::StudioStingerRate, "Images par seconde"),
    (Key::StudioStingerCut, "Point de coupe en millisecondes"),
    (Key::StudioStingerCutHelp, "Quand la nouvelle scène remplace l’ancienne, jusqu’à {max}."),
    (Key::StudioStingerRefused, "Le stinger n’a pas été utilisé\u{a0}: {reason}"),
    (Key::StudioStingerLength, "Les images doivent durer de {min} à {max} millisecondes à ce rythme. La transition reste celle d’avant."),
    (Key::StudioStingerNotReady, "Le stinger est joué comme une coupe\u{a0}: {reason}"),
    // What the stingers say through the services.
    (Key::ServiceTheStingerFramesCannotBePlayed, "Les images du stinger ne peuvent pas être jouées à ce rythme avec ce point de coupe."),
    (Key::ServiceStingerFrameOfFailed, "Image {number} sur {total} du stinger\u{a0}: {error}"),
    (Key::ServiceAStingerLastsBetween, "un stinger dure de {min} à {max}\u{a0}millisecondes"),
    (Key::ServiceAStingerCutPointIsWithin, "le point de coupe d’un stinger est dans sa durée"),
    // The previews.
    (Key::StudioMobileProgram, "Mobile · Programme"),
    (Key::StudioProgramMobile, "Programme, canevas Mobile"),
    (Key::StudioPreviewSwitch, "Aperçu du canevas {canvas}"),
    (Key::StudioPreviewOff, "Aperçu désactivé"),
];
