//! The French table of the effects of plugins (ADR-0467).

use super::Key;

/// The keys of the effects with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::EffectReady, "S’exécute sur la carte graphique."),
    (Key::EffectPreparing, "L’effet se prépare. D’ici là, la source s’affiche sans lui."),
    (Key::EffectFailed, "L’effet ne s’exécute pas\u{a0}: la source s’affiche sans lui. {error}"),
    (Key::EffectNoFile, "Aucun fichier de shader n’est choisi\u{a0}: la source s’affiche sans cet effet."),
    (Key::EffectFileUnreadable, "Le fichier de shader est introuvable, n’est pas du texte ou dépasse 64 Ko\u{a0}: la source s’affiche sans cet effet."),
    (Key::EffectTooSlow, "L’effet occupait la carte graphique trop longtemps\u{a0}: il a été désactivé sur cette source. Changez ses réglages ou réessayez."),
    (Key::EffectNotHere, "Les effets des extensions ne sont pas disponibles sur ce système. La source s’affiche sans celui-ci."),
    (Key::EffectTryAgain, "Réessayer"),
    (Key::EffectPreset, "Préréglage"),
    (Key::EffectOwnValues, "Personnalisé"),
    (Key::EffectReset, "Réinitialiser les réglages"),
    (Key::EffectNotDrawn, "Une vue n’a pas pu dessiner l’effet\u{a0}: elle affiche la source sans lui."),
    (Key::EffectWhyMissing, "Son extension n’est pas installée."),
    (Key::EffectWhyOff, "Son extension est désactivée. Activez-la dans Paramètres > Extensions."),
    (Key::EffectWhyPreparing, "Il se prépare."),
    (Key::EffectWhyNoFile, "Aucun fichier de shader n’est choisi."),
    (Key::EffectWhyFile, "Le fichier de shader est introuvable, n’est pas du texte ou dépasse 64 Ko."),
    (Key::EffectWhySlow, "Il occupait la carte graphique trop longtemps et a été désactivé."),
    (Key::EffectWhyNotHere, "Les effets des extensions ne sont pas disponibles sur ce système."),
    (Key::EffectWhyNotDrawn, "Il n’a pas pu être dessiné, ou son image n’a pas pu être lue."),
];
