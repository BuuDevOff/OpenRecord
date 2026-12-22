//! The French table of the window's frame and the smaller views around
//! it: the title bar, the Marketplace tab and the System section of
//! Settings > Advanced (ADR-0207). The window buttons are named as
//! Windows names them in French; the names of Windows interfaces
//! (Desktop Duplication) are kept as Microsoft writes them.

use super::Key;

/// The keys of the frame spelled as in English.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::MarketplaceTitle,
    Key::MarketplaceSources,
    Key::MarketplaceWidgets,
    Key::MarketplaceDestinations,
];

/// The keys of the frame with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // La barre de titre.
    (Key::TitleBarPreAlpha, "pré-alpha"),
    (Key::TitleBarDeveloperMode, "mode-développeur"),
    (Key::TitleBarMinimize, "Réduire"),
    (Key::TitleBarMaximize, "Agrandir"),
    (Key::TitleBarRestore, "Restaurer"),
    (Key::TitleBarClose, "Fermer"),
    // L’onglet Marketplace.
    (Key::MarketplaceTitle, "Marketplace"),
    (Key::MarketplaceSources, "Sources"),
    (Key::MarketplaceAudioEffects, "Effets audio"),
    (Key::MarketplaceWidgets, "Widgets"),
    (Key::MarketplaceDestinations, "Destinations"),
    (Key::MarketplaceThemes, "Thèmes"),
    (Key::MarketplaceNotYet, "Pas encore disponible"),
    (
        Key::MarketplaceBody,
        "Les plugins de ces catégories seront listés ici pour les parcourir, les installer \
         et les mettre à jour. Cette version ne peut pas encore les parcourir ni les \
         installer.",
    ),
    (
        Key::MarketplaceSandbox,
        "Les plugins s’exécuteront isolés, avec les permissions qu’ils déclarent.",
    ),
    // Paramètres > Avancé : la section Système.
    (Key::SystemTitle, "Système"),
    (
        Key::SystemIntro,
        "Ce que cet ordinateur offre à Open Record. Là où quelque chose manque, Open Record \
         prend le chemin suivant indiqué ici.",
    ),
    (Key::SystemChecking, "Vérification de cet ordinateur…"),
    (
        Key::SystemNotWired,
        "Cette version ne vérifie pas l’ordinateur.",
    ),
    (Key::SystemFound, "Trouvé"),
    (Key::SystemUsed, "Utilisé"),
    (Key::SystemCheckAgain, "Vérifier à nouveau"),
    (Key::SystemCheckingButton, "Vérification…"),
    (
        Key::SystemAllPreferred,
        "Tout ce que préfère Open Record est disponible.",
    ),
    (Key::SystemNoticeLine, "{severity}\u{a0}: {notice}"),
    (Key::SystemSeverityError, "Erreur"),
    (Key::SystemSeverityWarning, "Avertissement"),
    (Key::SystemSeverityNote, "Remarque"),
    // Ce que les sondes ont trouvé.
    (Key::SystemAvailable, "Disponible"),
    (Key::SystemUnavailable, "Non disponible"),
    (Key::SystemNotChecked, "Non vérifié sur ce système"),
    (Key::SystemNotUsed, "Non utilisé sur ce système"),
    (Key::SystemNone, "Aucun"),
    (Key::SystemLabelOs, "Système d’exploitation"),
    (Key::SystemOsUnread, "Illisible"),
    (Key::SystemLabelAdapter, "Carte graphique"),
    (Key::SystemAdaptersNone, "Aucune trouvée"),
    (Key::SystemAdaptersUnlisted, "Non listées sur ce système"),
    (Key::SystemAdapterGb, "{count} Go de mémoire vidéo"),
    (Key::SystemAdapterMb, "{count} Mo de mémoire vidéo"),
    (Key::SystemAdapterSoftware, "logicielle"),
    (
        Key::SystemDirect3dHardware,
        "Périphérique matériel, niveau de fonctionnalité {level}\u{a0}; {warp}",
    ),
    (
        Key::SystemDirect3dNoHardware,
        "Aucun périphérique matériel\u{a0}; {warp}",
    ),
    (
        Key::SystemWarpAvailable,
        "rastériseur logiciel (WARP) disponible",
    ),
    (
        Key::SystemWarpUnavailable,
        "aucun rastériseur logiciel (WARP)",
    ),
    (
        Key::SystemWarpUnknown,
        "rastériseur logiciel (WARP) non vérifié",
    ),
    (Key::SystemLabelNvenc, "Encodeur NVIDIA"),
    (
        Key::SystemNvencPresent,
        "Pilote installé, API NVENC {major}.{minor}",
    ),
    (
        Key::SystemNvencTooOld,
        "Pilote trop ancien, API NVENC {major}.{minor}",
    ),
    (Key::SystemNvencAbsent, "Aucun pilote NVIDIA"),
    (Key::SystemLabelTransparency, "Transparence des fenêtres"),
    // Le chemin que prend chaque partie.
    (Key::SystemLabelCapture, "Capture d’écran"),
    (
        Key::SystemCaptureDuplication,
        "Desktop Duplication, écrans seulement",
    ),
    (Key::SystemLabelDrawing, "Dessin"),
    (
        Key::SystemRenderHardware,
        "Carte graphique, Direct3D 11 au niveau {level}",
    ),
    (
        Key::SystemRenderWarp,
        "Rastériseur logiciel (WARP), plus lent",
    ),
    (Key::SystemLabelEncoder, "Encodeur vidéo"),
    (Key::SystemEncoderSoftware, "Encodeur logiciel"),
    (Key::SystemLabelSurfaces, "Surfaces des fenêtres"),
    (
        Key::SystemSurfacesGlass,
        "Verre, comme réglé dans Apparence",
    ),
    (
        Key::SystemSurfacesOpaque,
        "Opaque est conseillé\u{a0}: le système ne peut pas afficher le verre",
    ),
    // Ce que l’utilisateur doit savoir.
    (
        Key::SystemNoticeUnsupportedWindows,
        "Cette version de Windows n’est pas prise en charge. Open Record demande Windows 10 \
         ou plus récent.",
    ),
    (
        Key::SystemNoticeUnknownOs,
        "La version du système n’a pas pu être lue.",
    ),
    (
        Key::SystemNoticeNoVirtualCamera,
        "La caméra virtuelle demande Windows 11.",
    ),
    (
        Key::SystemNoticeCaptureByDuplication,
        "Windows.Graphics.Capture n’est pas disponible\u{a0}: les écrans sont capturés avec \
         Desktop Duplication et les fenêtres ne peuvent pas être capturées.",
    ),
    (
        Key::SystemNoticeNoScreenCapture,
        "Aucun moyen de capturer un écran n’a été trouvé.",
    ),
    (
        Key::SystemNoticeSoftwareRendering,
        "Aucune carte graphique ne peut dessiner avec Direct3D 11, le rastériseur logiciel \
         dessine donc à sa place. Les aperçus et les sorties seront lents.",
    ),
    (
        Key::SystemNoticeSoftwareAdapter,
        "La carte graphique par défaut est logicielle. Installer le pilote graphique rend le \
         dessin plus rapide.",
    ),
    (
        Key::SystemNoticeNoDirect3d11,
        "Direct3D 11 n’est pas disponible, rien ne peut donc être dessiné.",
    ),
    (
        Key::SystemNoticeNvencDriverTooOld,
        "Le pilote NVIDIA est trop ancien pour l’encodeur NVIDIA. Le mettre à jour rend \
         l’encodeur disponible.",
    ),
    (
        Key::SystemNoticeSoftwareEncoding,
        "Les vidéos sont encodées par logiciel, ce qui demande plus de CPU.",
    ),
    (
        Key::SystemNoticeOpaqueWindows,
        "Le système ne peut pas afficher de fenêtres translucides. Les surfaces opaques, dans \
         Apparence, conviennent ici.",
    ),
];
