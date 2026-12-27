//! The French table of the graphics card and the threads (ADR-0345): their
//! section in Settings > Advanced.

use super::Key;

/// The keys of the section with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ProcessingSection, "Carte graphique et threads"),
    (Key::ProcessingUnavailable, "Le choix de la carte graphique et des threads n’est pas disponible dans cette version."),
    (Key::ProcessingReading, "Lecture des cartes graphiques."),
    (Key::ProcessingNotRead, "Impossible de lire ces réglages\u{a0}: {reason}"),
    (Key::ProcessingNotSaved, "Non enregistré\u{a0}: {reason}"),
    (Key::ProcessingApplies, "Utilisé au prochain enregistrement ou direct."),
    (Key::ProcessingAutomatic, "Automatique"),
    (Key::ProcessingCard, "Carte graphique pour l’enregistrement et le direct"),
    (Key::ProcessingCardHelp, "Compose et encode la scène. L’encodeur logiciel de Microsoft prend le relais si la carte n’en a aucun qui s’ouvre."),
    (Key::ProcessingCardNumbered, "{name} (n°\u{a0}{number})"),
    (Key::ProcessingCardGone, "La carte choisie, absente"),
    (Key::ProcessingCardGoneHelp, "La carte graphique choisie n’est pas dans cet ordinateur actuellement. Le choix automatique sert jusqu’à son retour."),
    (Key::ProcessingOneCard, "Cet ordinateur a une seule carte graphique\u{a0}: {name}. Il n’y a rien à choisir."),
    (Key::ProcessingNoCard, "Windows n’indique aucune carte graphique\u{a0}: la scène est composée par le processeur."),
    (Key::ProcessingCardsNotListed, "Impossible de lister les cartes graphiques\u{a0}: {reason}"),
    (Key::ProcessingThreads, "Threads de l’encodeur logiciel"),
    (Key::ProcessingThreadsHelp, "Seulement quand le processeur encode. Moins de threads en laissent plus à votre jeu, mais peuvent faire perdre des images."),
];
