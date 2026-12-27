//! The French table of the window's frame and the smaller views around
//! it: the title bar, the Marketplace tab, the System section of
//! Settings > Advanced, the Appearance page, the Canvases and tracks
//! section of Settings > Recording, the Devices panel of Settings >
//! Audio, the shared menu and the text field (ADR-0207). The window
//! buttons are named as Windows names them in French; the names of
//! Windows interfaces (Desktop Duplication) and of the Mica material are
//! kept as Microsoft writes them. The monitor is the "retour", as on the
//! mixer.

use super::Key;

/// The keys of the frame spelled as in English.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::TitleBarAlpha,
    Key::MarketplaceTitle,
    Key::MarketplaceSources,
    Key::MarketplaceWidgets,
    Key::MarketplaceDestinations,
    Key::AppearanceMica,
    Key::SelectionPc,
    Key::SelectionMobile,
    Key::ShellTabProduction,
    Key::ShellTabMarketplace,
    Key::ShellTabs,
];

/// The keys of the frame with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // La barre de titre.
    (Key::TitleBarAlpha, "alpha"),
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
    (Key::MarketplacePlanned, "Les catégories dans lesquelles un registre rangera les extensions\u{a0}:"),
    (Key::MarketplaceNoRegistry, "Aucun registre d’extensions n’est configuré"),
    (Key::MarketplaceNoRegistryBody, "Un registre est une liste d’extensions en ligne. Open Record n’en a pas encore et aucun n’est configuré sur cet ordinateur\u{a0}: il n’y a rien à parcourir, à chercher ou à mettre à jour ici."),
    (Key::MarketplaceCannotBrowse, "Cette version ne sait pas parcourir un registre"),
    (Key::MarketplaceCannotBrowseBody, "Votre fichier plugin-trust.json nomme un registre, mais cette version ne se connecte à aucun. Rien ne lui a été envoyé."),
    (Key::MarketplaceFromFile, "Vous pouvez installer une extension que vous avez sous forme de fichiers, signée par un éditeur de confiance, depuis Paramètres > Extensions."),
    (Key::MarketplaceRights, "Une extension s’exécute comme un programme, avec vos droits, ou dans un bac à sable, avec les seules autorisations qu’elle demande. Open Record dit lequel, vérifie ses fichiers et la signature de son éditeur, et vous demande avant de l’exécuter."),
    (Key::MarketplaceOpenPlugins, "Ouvrir Paramètres > Extensions"),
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
    (
        Key::SystemEncoderWindows,
        "Encodeur H.264 de Windows, sur la carte graphique si possible",
    ),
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
    // Paramètres > Apparence.
    (Key::AppearanceNoteSaved, "Les changements s’appliquent aussitôt et sont enregistrés."),
    (Key::AppearanceNoteMemory, "Les changements s’appliquent aussitôt et sont annulés à la fermeture d’Open Record."),
    (Key::AppearanceThemeTitle, "Thème"),
    (Key::AppearanceDarkGlass, "Verre sombre"),
    (Key::AppearanceLightGlass, "Verre clair"),
    (Key::AppearanceGlassTitle, "Verre"),
    (Key::AppearanceHighContrast, "Le contraste élevé est activé dans les paramètres de cet ordinateur\u{a0}: Open Record dessine des couleurs opaques à contraste élevé, sans lumières, et les réglages du verre ci-dessous sont sans effet. Ils s’appliquent de nouveau une fois le contraste élevé désactivé."),
    (Key::AppearanceNoTransparency, "Les effets de transparence sont désactivés dans les paramètres de cet ordinateur\u{a0}: Open Record dessine des surfaces opaques, et l’opacité et le flou ci-dessous sont sans effet. Ils s’appliquent de nouveau une fois les effets activés."),
    (Key::AppearanceOpacity, "Opacité de la fenêtre"),
    (Key::AppearanceOpacityCaption, "La part du bureau visible au travers."),
    (Key::AppearanceBlur, "Flou de l’arrière-plan"),
    (Key::AppearanceBlurCaption, "Floute ce qui est derrière la fenêtre."),
    (Key::AppearanceLight, "Lumière ambiante"),
    (Key::AppearanceLightCaption, "Lumière colorée et reflets sur les bords."),
    (Key::AppearanceGlow, "Lueur"),
    (Key::AppearanceGlowCaption, "Halo autour des contrôles actifs."),
    (Key::AppearanceMaterialTitle, "Matière du flou"),
    (Key::AppearanceMaterialCaption, "Acrylique floute les fenêtres\u{a0}; Mica teinte d’après le fond d’écran."),
    (Key::AppearanceAcrylic, "Acrylique"),
    (Key::AppearanceMica, "Mica"),
    (Key::AppearanceOpaque, "Mode opaque"),
    (Key::AppearanceOpaqueCaption, "Des surfaces pleines au lieu du verre."),
    (Key::AppearanceOpaqueCanvases, "Canevas opaques"),
    (Key::AppearanceOpaqueCanvasesCaption, "Les aperçus ne montrent jamais le bureau."),
    (Key::AppearancePointerLight, "Lumière du pointeur"),
    (Key::AppearancePointerLightCaption, "Le verre capte la lumière du pointeur."),
    (Key::AppearanceDisplayTitle, "Affichage"),
    (Key::AppearanceScaleTitle, "Échelle de l’interface"),
    (Key::AppearanceScaleCaption, "Agrandit le texte et les contrôles autant que la fenêtre le permet."),
    (Key::AppearanceMotionTitle, "Animations"),
    (Key::AppearanceMotionCaption, "Système suit le réglage des animations de cet ordinateur."),
    (Key::AppearanceMotionCaptionUnread, "Le réglage des animations de cet ordinateur n’est pas lu ici."),
    (Key::AppearanceMotionSystem, "Système"),
    (Key::AppearanceMotionFull, "Complètes"),
    (Key::AppearanceMotionReduced, "Réduites"),
    (Key::AppearancePreviewQualityTitle, "Qualité de l’aperçu"),
    (Key::AppearancePreviewQualityCaption, "Plus basse, elle dessine moins de pixels d’aperçu."),
    (Key::PreviewQualityFull, "Complète"),
    (Key::PreviewQualityBalanced, "Équilibrée"),
    (Key::PreviewQualityLow, "Basse"),
    (Key::AppearanceLayoutTitle, "Disposition"),
    (Key::AppearanceLayoutCaption, "Dispose l’onglet Production aussitôt."),
    (Key::AppearanceLayoutDefault, "Par défaut"),
    (Key::AppearanceLayoutPreview, "Priorité à l’aperçu"),
    (Key::AppearanceLayoutMixer, "Grand mixeur"),
    (Key::DisplayReadFailed, "Impossible de lire les réglages d’affichage, les valeurs par défaut sont utilisées\u{a0}: {error}."),
    (Key::DisplaySaveFailed, "Impossible d’enregistrer les réglages d’affichage\u{a0}: {error}."),
    // Paramètres > Enregistrement : canevas et pistes ; le menu partagé.
    (Key::MenuUnavailable, "Indisponible\u{a0}: {reason}"),
    (Key::SelectionTitle, "Canevas et pistes"),
    (Key::SelectionHelp, "Choisissez ce qu’Enregistrer enregistre. Les deux enregistre deux fichiers d’un seul départ, un par canevas\u{a0}; le nom du canevas termine le nom de chaque fichier, sauf si le modèle contient {canvas}."),
    (Key::SelectionReading, "Lecture de ce que les enregistrements enregistrent…"),
    (Key::SelectionCanvas, "Canevas"),
    (Key::SelectionPc, "PC"),
    (Key::SelectionMobile, "Mobile"),
    (Key::SelectionBoth, "Les deux"),
    (Key::SelectionEveryTrack, "Toutes les pistes"),
    (Key::SelectionEveryTrackHelp, "Chaque piste que le routage audio enregistre va dans les fichiers, y compris les pistes ajoutées plus tard."),
    (Key::SelectionNoTrack, "Aucune piste n’est choisie\u{a0}: les fichiers n’ont pas de son."),
    (Key::SelectionNoRouting, "Le routage audio ne s’est pas chargé\u{a0}: toutes les pistes sont enregistrées."),
    (Key::SelectionPcOnly, "Sur cet ordinateur, l’enregistrement utilise l’encodeur logiciel, qui n’enregistre que le canevas PC\u{a0}: avec Les deux, seul PC est enregistré, et avec Mobile, l’enregistrement ne démarre pas."),
    (Key::SelectionSaved, "Enregistré. Le prochain enregistrement en tient compte."),
    (Key::SelectionNotSaved, "Impossible d’enregistrer ce que les enregistrements enregistrent\u{a0}: {reason}."),
    // Le champ de texte partagé.
    (Key::TextInputShow, "Afficher"),
    (Key::TextInputHide, "Masquer"),
    (Key::TextInputShowNamed, "Afficher {name}"),
    (Key::TextInputHideNamed, "Masquer {name}"),
    // Paramètres > Audio : le panneau Périphériques.
    (Key::AudioDevicesTitle, "Périphériques"),
    (Key::AudioDevicesCaption, "Le périphérique de chaque entrée, le tampon qu’il prend et le temps que met son son pour atteindre le retour."),
    (Key::AudioDevicesReading, "Lecture des périphériques audio…"),
    (Key::AudioDevicesRefusedTitle, "Tenu hors du retour"),
    (Key::AudioDevicesStateOpening, "Ouverture"),
    (Key::AudioDevicesStatePresent, "Connecté"),
    (Key::AudioDevicesStateReconnecting, "Reconnexion"),
    (Key::AudioDevicesStateGone, "Déconnecté"),
    (Key::AudioDevicesMeansOpening, "Le périphérique est en cours d’ouverture."),
    (Key::AudioDevicesMeansPresent, "Le périphérique est là et son son arrive."),
    (Key::AudioDevicesMeansReconnecting, "Le périphérique est toujours là mais son son s’est arrêté\u{a0}; il est rouvert."),
    (Key::AudioDevicesMeansGone, "Ce qu’elle joue n’est pas là\u{a0}: un périphérique débranché ou désactivé, une application ou un son du réseau arrêté, ou une extension désactivée. Elle est entendue de nouveau dès son retour."),
    (Key::AudioDevicesInputState, "{name}\u{a0}: {state}"),
    (Key::AudioDevicesBufferDefault, "Tampon\u{a0}: {size}, la valeur par défaut du périphérique."),
    (Key::AudioDevicesBuffer, "Tampon\u{a0}: {size}."),
    (Key::AudioDevicesBufferShared, "Il fonctionne à {size}\u{a0}: une autre entrée d’Open Record a déjà ouvert ce périphérique à {other}."),
    (Key::AudioDevicesBufferRefused, "Aucune taille de tampon ne peut être choisie\u{a0}: {reason}."),
    (Key::AudioDevicesNotMonitored, "Pas dans le retour."),
    (Key::AudioDevicesInputNotOpen, "pas encore ouverte"),
    (Key::AudioDevicesProcessingWithEffects, "{processing} dont {effects} d’effets"),
    (Key::AudioDevicesLatency, "{total} jusqu’au retour\u{a0}: entrée {input}, traitement {processing}, sortie {output}."),
    (Key::AudioDevicesLatencyAtLeast, "Au moins {total} jusqu’au retour\u{a0}: entrée {input}, traitement {processing}\u{a0}; le périphérique du retour ne donne pas son tampon."),
    (Key::AudioDevicesInputLate, "Son tampon est plus long que la latence du moteur audio, elle est donc entendue comme du silence."),
    (Key::AudioDevicesFeedbackLoopback, "elle enregistre le périphérique où joue le retour, qui s’entendrait donc lui-même sans fin"),
    (Key::AudioDevicesFeedbackSameDevice, "son micro est sur le périphérique où joue le retour, il y aurait donc un larsen"),
    (Key::AudioDevicesAnotherInput, "une autre entrée"),
    (Key::AudioDevicesKeptOff, "{name} n’est pas dans le retour\u{a0}: {reason}."),
    (Key::AudioDevicesSharesOne, "{names} partage un mixage avec elle, le retour ne l’entend donc pas non plus par ce mixage."),
    (Key::AudioDevicesSharesMany, "{names} partagent un mixage avec elle, le retour ne les entend donc pas non plus par ce mixage."),
    (Key::AudioDevicesMonitorOff, "Rien n’est dans le retour\u{a0}: aucun bus de retour ne joue sur un périphérique."),
    (Key::AudioDevicesMonitorBuffer, "Le retour joue avec un tampon de {size}."),
    (Key::AudioDevicesMonitorNoBuffer, "Le périphérique du retour ne donne pas la taille de son tampon."),
    (Key::AudioDevicesMonitorUnusable, "Le périphérique du retour ne peut pas être utilisé\u{a0}: {reason}."),
    (Key::AudioDevicesReadFailed, "Les périphériques audio ne peuvent pas être lus\u{a0}: {error}."),
    (Key::AudioDevicesBufferNotChanged, "La taille du tampon n’a pas été changée\u{a0}: {error}."),
    // Les onglets de la fenêtre.
    (Key::ShellTabProduction, "Production"),
    (Key::ShellTabLibrary, "Bibliothèque"),
    (Key::ShellTabSettings, "Paramètres"),
    (Key::ShellTabMarketplace, "Marketplace"),
    (Key::ShellTabs, "Sections"),
    (Key::ShellAppearanceNotSaved, "Impossible d’enregistrer les réglages d’apparence\u{a0}: {error}."),
    (Key::WorkspaceNotSaved, "Impossible d’enregistrer la disposition de l’onglet Production, gardée jusqu’à la fermeture d’Open Record\u{a0}: {reason}."),
];
