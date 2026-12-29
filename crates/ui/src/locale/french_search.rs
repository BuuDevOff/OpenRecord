//! The French table of the Settings search (ADR-0208). The labels of the
//! pages not translated yet are listed among the keywords in French, so a
//! French query finds them.

use super::Key;

/// The keys of the Settings search with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SearchField, "Rechercher dans les réglages"),
    (Key::SearchResults, "Résultats de la recherche"),
    (
        Key::SearchNone,
        "Rien dans les réglages ne correspond à «\u{a0}{query}\u{a0}». Essayez un autre mot.",
    ),
    (
        Key::SearchKeys,
        "Haut et Bas choisissent un résultat, Entrée l’ouvre et Échap efface la recherche.",
    ),
    // Keywords.
    (Key::SearchWordsTheme, "Thème, sombre, clair, couleurs"),
    (
        Key::SearchWordsGlass,
        "Verre, transparence, translucide, givré",
    ),
    (
        Key::SearchWordsDisplay,
        "Affichage, écran, taille, zoom, animation",
    ),
    (
        Key::SearchWordsOpacity,
        "Opacité de la fenêtre, transparence, translucide",
    ),
    (Key::SearchWordsBlur, "Flou d’arrière-plan, givré, derrière"),
    (
        Key::SearchWordsMaterial,
        "Matière du flou, acrylique, Mica, fond d’écran",
    ),
    (
        Key::SearchWordsLight,
        "Lumière ambiante, couleur, reflets, bords",
    ),
    (
        Key::SearchWordsGlow,
        "Halo, lueur, éclat, commandes actives",
    ),
    (
        Key::SearchWordsOpaque,
        "Mode opaque, solide, sans verre, transparence",
    ),
    (
        Key::SearchWordsOpaqueCanvases,
        "Canevas opaques, aperçu, solide, fond",
    ),
    (
        Key::SearchWordsPointer,
        "Lumière du pointeur, souris, curseur, reflet",
    ),
    (
        Key::SearchWordsScale,
        "Échelle de l’interface, taille, zoom, texte",
    ),
    (
        Key::SearchWordsMotion,
        "Mouvement, animation, réduire les animations",
    ),
    (
        Key::SearchWordsPreviewQuality,
        "Qualité de l’aperçu, résolution, performances, pixels",
    ),
    (
        Key::SearchWordsLayout,
        "Disposition, panneaux, mélangeur, préréglages",
    ),
    (
        Key::SearchWordsSelection,
        "Canevas et pistes, pistes enregistrées",
    ),
    (
        Key::SearchWordsClips,
        "Replay, derniers instants, jeu, durée, son, démarrage",
    ),
    (
        Key::SearchWordsEncoder,
        "Encodeur, codec, débit, qualité, H.264, HEVC, AV1, carte graphique",
    ),
    (
        Key::SearchWordsDevices,
        "Appareils, micro, entrée, tampon, latence",
    ),
    (
        Key::SearchWordsSources,
        "Ajouter un micro, application, jeu, décalage, synchro",
    ),
    (
        Key::SearchWordsSystem,
        "Système, ordinateur, carte graphique, pilotes",
    ),
    (
        Key::SearchWordsOther,
        "OBS Studio, Streamlabs, Medal, importer, profil, collection de scènes, clips",
    ),
    (
        Key::SearchWordsNotifications,
        "Notifications système, alertes, Windows, arrière-plan",
    ),
    (
        Key::SearchWordsBackground,
        "Raccourcis globaux, arrière-plan, jeu, touches",
    ),
];
