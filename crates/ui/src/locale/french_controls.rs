//! The French table of Production's panels, transport bar, studio mode and layouts (ADR-0294).

use super::Key;

/// The keys whose French text is the English one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::PanelClips,
    Key::PanelReplay,
    Key::PanelChat,
    Key::PanelPcCanvas,
    Key::PanelMobileCanvas,
    Key::PanelTransition,
];

/// The keys of Production's panels, transport bar, studio mode and layouts with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The transport bar's status line.
    (
        Key::PanelIdleNone,
        "Le replay et les captures d’écran ne sont pas encore disponibles.",
    ),
    (
        Key::PanelIdleBoth,
        "Les replays et les captures d’écran vont dans le dossier des enregistrements.",
    ),
    (
        Key::PanelIdleReplay,
        "Les replays vont dans le dossier des enregistrements.",
    ),
    (
        Key::PanelIdleScreenshot,
        "Les captures d’écran vont dans le dossier des enregistrements.",
    ),
    (
        Key::PanelReadoutHint,
        "Ressources utilisées. Cliquez pour les détails ({shortcut}).",
    ),
    (
        Key::PanelChatHint,
        "Afficher ou masquer le chat ({shortcut}).",
    ),
    (
        Key::PanelLibraryHint,
        "Afficher ou masquer les enregistrements ({shortcut}).",
    ),
    (
        Key::PanelReplayUnwired,
        "Le replay demande la mémoire de replay, qui n’existe pas encore.",
    ),
    (
        Key::PanelScreenshotUnwired,
        "La capture d’écran du programme n’existe pas encore.",
    ),
    (
        Key::PanelReplayReady,
        "Enregistrer la mémoire de replay dans le dossier des enregistrements.",
    ),
    (
        Key::PanelReplayHint,
        "Enregistrer un clip ({shortcut}). Clic droit\u{a0}: sa durée.",
    ),
    (
        Key::PanelClips,
        "Clips",
    ),
    (
        Key::PanelClipsName,
        "Garder les clips prêts",
    ),
    (
        Key::PanelClipsTurnOn,
        "Garder les derniers instants prêts pour un clip, sans enregistrer.",
    ),
    (
        Key::PanelClipsTurnOff,
        "Clips activés. Désactivez-les pour arrêter la capture.",
    ),
    (
        Key::PanelClipsNotSaved,
        "L’interrupteur des clips n’a pas pu être enregistré.",
    ),
    (
        Key::PanelClipsAreOn,
        "Activés",
    ),
    (
        Key::PanelClipsAreOff,
        "Désactivés",
    ),
    (
        Key::AreaOpen,
        "Ouvrir Open Record",
    ),
    (
        Key::AreaSaveClip,
        "Enregistrer un clip",
    ),
    (
        Key::AreaKeepClips,
        "Clips activés",
    ),
    (
        Key::AreaQuit,
        "Quitter",
    ),
    (
        Key::QuitAskTitle,
        "Fermer Open Record\u{a0}?",
    ),
    (
        Key::QuitAskBody,
        "Un enregistrement ou un direct est en cours. Fermer Open Record y met fin.",
    ),
    (
        Key::QuitAskKeep,
        "Continuer",
    ),
    (
        Key::QuitAskEnd,
        "Arrêter et fermer",
    ),
    (
        Key::PanelClipLength,
        "Durée des clips",
    ),
    (
        Key::PanelClipSeconds,
        "{n}\u{a0}s",
    ),
    (
        Key::PanelClipMinutes,
        "{n}\u{a0}min",
    ),
    (
        Key::PanelClipMemory,
        "Jusqu’à {size}\u{a0}Mo",
    ),
    (
        Key::PanelClipMore,
        "Autres réglages",
    ),
    (
        Key::PanelClipLengthKept,
        "Les clips durent maintenant jusqu’à {length}.",
    ),
    (
        Key::PanelClipLengthNotKept,
        "La durée des clips n’a pas pu être enregistrée.",
    ),
    (
        Key::PanelClipSaved,
        "Clip enregistré",
    ),
    (
        Key::PanelClipNotSaved,
        "Clip non enregistré",
    ),
    (
        Key::PanelClipsOnHint,
        "Clips activés\u{a0}: {shortcut} en enregistre un. Clic droit\u{a0}: durée.",
    ),
    (
        Key::PanelClipsOn,
        "Clips activés",
    ),
    (
        Key::PanelClipsWaiting,
        "Aucun clip n’est gardé\u{a0}: {reason}",
    ),
    (
        Key::PanelScreenshotReady,
        "Enregistrer l’image du programme dans le dossier des enregistrements.",
    ),
    (Key::PanelReplaySaving, "Enregistrement du replay…"),
    (
        Key::PanelScreenshotSaving,
        "Enregistrement de la capture d’écran…",
    ),
    (
        Key::PanelCameraStart,
        "Démarrer une webcam que d’autres applications peuvent utiliser.",
    ),
    (
        Key::PanelCameraInstalling,
        "Installation de la caméra virtuelle…",
    ),
    (Key::PanelShowInFolder, "Afficher dans le dossier"),
    (Key::PanelSettings, "Paramètres"),
    (
        Key::PanelShowRecording,
        "Ouvre le dossier de l’enregistrement avec le fichier sélectionné.",
    ),
    (
        Key::PanelShowSaved,
        "Ouvre le dossier du fichier enregistré avec le fichier sélectionné.",
    ),
    (
        Key::PanelOpenSettings,
        "Ouvre les paramètres d’enregistrement pour choisir un autre dossier.",
    ),
    (
        Key::PanelSavedMissing,
        "Le fichier enregistré a été déplacé ou supprimé.",
    ),
    (Key::PanelReplaySaved, "Replay enregistré sous {file}."),
    (
        Key::PanelScreenshotSaved,
        "Capture d’écran enregistrée sous {file}.",
    ),
    (
        Key::PanelReplayFailed,
        "Impossible d’enregistrer le replay\u{a0}: {reason}.",
    ),
    (
        Key::PanelScreenshotFailed,
        "Impossible d’enregistrer la capture d’écran\u{a0}: {reason}.",
    ),
    (Key::PanelStarting, "Démarrage…"),
    (
        Key::PanelCameraStarting,
        "Démarrage de la caméra virtuelle…",
    ),
    (Key::PanelStopping, "Arrêt…"),
    (Key::PanelCameraStopping, "Arrêt de la caméra virtuelle…"),
    (Key::PanelInstalling, "Installation…"),
    (Key::PanelCamera, "Caméra virtuelle"),
    (
        Key::PanelCameraChecking,
        "Vérification de la caméra virtuelle…",
    ),
    (Key::PanelCameraOn, "Caméra virtuelle active"),
    (Key::PanelCameraStop, "Arrêter la caméra virtuelle."),
    (
        Key::PanelReplayBody,
        "Il est dans le dossier des enregistrements.",
    ),
    (
        Key::PanelCameraNotStarted,
        "Impossible de démarrer la caméra virtuelle\u{a0}: {error}",
    ),
    (
        Key::PanelCameraNotStopped,
        "Impossible d’arrêter la caméra virtuelle\u{a0}: {error}",
    ),
    (
        Key::PanelCameraNoPicture,
        "La caméra virtuelle n’affiche pas d’image\u{a0}: {error}",
    ),
    (Key::PanelRetryAll, "Réessayer les chaînes en échec"),
    (Key::PanelReplay, "Replay"),
    (Key::PanelScreenshot, "Capture d’écran"),
    (Key::PanelLibraryName, "Bibliothèque des enregistrements"),
    (Key::PanelLibrary, "Bibliothèque"),
    (Key::PanelChat, "Chat"),
    // The virtual camera's setup dialog.
    (Key::PanelSetupTitle, "Installer la caméra virtuelle"),
    (
        Key::PanelSetupPermission,
        "Windows demandera l’autorisation une fois.",
    ),
    (
        Key::PanelSetupNoComponent,
        "Cette version n’a pas de composant caméra.",
    ),
    (
        Key::PanelSetupNameHelp,
        "Les autres applications la listent sous ce nom.",
    ),
    (Key::PanelSetupName, "Nom de la caméra"),
    (Key::PanelInstall, "Installer"),
    (Key::PanelCancel, "Annuler"),
    // The Channels panel.
    (Key::PanelRetry, "Réessayer"),
    (Key::PanelRetrying, "Reconnexion…"),
    (
        Key::PanelChannelsUnread,
        "Impossible de lire les chaînes\u{a0}: {error}",
    ),
    (
        Key::PanelSwitchNotSaved,
        "L’état de la chaîne n’a pas été enregistré\u{a0}: {error}. Il est revenu comme avant.",
    ),
    (
        Key::PanelNotRetried,
        "Réessayer n’a pas reconnecté la chaîne. {error}",
    ),
    (
        Key::DestRemovedNotFollowed,
        "La destination est retirée. {error}",
    ),
    (
        Key::DestEditedOnAir,
        "La destination est enregistrée. Le stream l’atteint encore avec son ancienne clé et son ancien serveur\u{a0}: désactivez-la, puis réactivez-la, pour utiliser les nouveaux. Son canevas et sa qualité changeront à la prochaine mise en direct.",
    ),
    (
        Key::DestJoinsNextStream,
        "La destination est enregistrée. Elle rejoindra la prochaine mise en direct\u{a0}: le stream en cours a commencé sans elle.",
    ),
    (
        Key::PanelSwitchNotFollowed,
        "L’état de la chaîne est enregistré. {error}",
    ),
    (Key::PanelChannelsOn, "{on} sur {count} allumées"),
    (Key::PanelChannels, "Chaînes"),
    (
        Key::PanelManageName,
        "Gérer les chaînes dans les paramètres",
    ),
    (Key::PanelManage, "Gérer"),
    (Key::PanelLoadingChannels, "Lecture des chaînes…"),
    (
        Key::PanelChannelsNote,
        "Les chaînes allumées passent en direct avec le stream.",
    ),
    (Key::PanelNoChannels, "Aucune chaîne pour l’instant"),
    (
        Key::PanelNoChannelsBody,
        "Chaque destination ajoutée dans les paramètres est listée ici comme chaîne.",
    ),
    (
        Key::PanelAddDestination,
        "Ajouter une destination dans les paramètres",
    ),
    (Key::PanelSaving, "Enregistrement…"),
    // The Performance and Recordings panels.
    (Key::PanelRecordings, "Enregistrements"),
    (Key::PanelCloseRecordings, "Fermer les enregistrements"),
    (Key::PanelGpu, "GPU, moteur le plus occupé"),
    (Key::PanelGpuDrawing, "GPU, dessin"),
    (Key::PanelGpuCopy, "GPU, transferts"),
    (Key::PanelGpuEncoder, "GPU, encodeur vidéo"),
    (Key::PanelGpuDecoder, "GPU, décodeur vidéo"),
    (Key::PanelMemoryReserved, "Mémoire réservée"),
    (Key::PanelVideoMemory, "Mémoire vidéo"),
    (Key::PanelSystem, "Système"),
    (Key::PanelMemoryInUse, "Mémoire utilisée"),
    (
        Key::PanelUpdated,
        "Mis à jour chaque seconde. Un tiret signifie non mesuré.",
    ),
    (Key::PanelPerformance, "Performances"),
    (Key::PanelClosePerformance, "Fermer les performances"),
    (Key::PanelUnderMib, "< 1\u{a0}Mio"),
    (Key::PanelMib, "{count}\u{a0}Mio"),
    (Key::PanelGibTenths, "{whole},{tenth}\u{a0}Gio"),
    (Key::PanelGib, "{count}\u{a0}Gio"),
    (Key::PanelMemoryOf, "{used} sur {total}"),
    (
        Key::PanelReadoutName,
        "Open Record utilise CPU {cpu}, GPU {gpu}, mémoire {memory}, mémoire vidéo {vram}. \
         Affiche les détails.",
    ),
    // The preview, studio mode and the Program view.
    (Key::PanelPreview, "Aperçu"),
    (Key::PanelNotDrawnOne, "{source}\u{a0}: {reason}"),
    (
        Key::PanelNotDrawnMany,
        "{count}\u{a0}sources ne sont pas affichées",
    ),
    (Key::PanelPcCanvas, "PC · 16:9"),
    (Key::PanelMobileCanvas, "Mobile · 9:16"),
    (Key::PanelBothCanvases, "Les deux canevas"),
    (
        Key::PanelHintPick,
        "Cliquez sur une source, sur le PC ou sur le Mobile.",
    ),
    (Key::PanelHintPickShort, "Cliquez sur une source."),
    (
        Key::PanelHintOne,
        "{name} sur {canvas}\u{a0}: glissez pour déplacer, tirez un coin pour redimensionner, ou un côté avec Alt pour rogner.",
    ),
    (
        Key::PanelHintGroup,
        "{name} sur {canvas}\u{a0}: glissez pour déplacer, tirez un coin pour redimensionner.",
    ),
    (Key::PanelHintLocked, "{name} est verrouillé sur {canvas}."),
    (
        Key::PanelHintSeveral,
        "{count} sélectionnés sur {canvas}\u{a0}: glissez pour les déplacer ensemble.",
    ),
    (Key::PanelHintSeveralShort, "{count} sélectionnés sur {canvas}"),
    (Key::PanelNoScene, "aucune"),
    (
        Key::PanelCanvasLine,
        "{canvas}\u{a0}: aperçu {preview}, programme {program}",
    ),
    (Key::PanelStudioMode, "Mode studio"),
    (
        Key::PanelStudioCanvases,
        "Canevas sur lesquels agit une transition",
    ),
    (Key::PanelSwap, "Échanger"),
    (Key::PanelTransition, "Transition"),
    (Key::PanelNotDrawn, "1\u{a0}source n’est pas affichée"),
    (Key::PanelProgram, "Programme"),
    (Key::PanelProgramPc, "Programme, canevas PC"),
    // The layout buttons and menu.
    (Key::PanelLayoutLeft, "Panneau des scènes et des sources"),
    (Key::PanelLayoutRight, "Panneau des chaînes"),
    (Key::PanelPreviewOnly, "Aperçu seul"),
    (Key::PanelLayout, "Disposition"),
    (Key::PanelLayoutsSaved, "Dispositions enregistrées"),
    (
        Key::PanelLayoutDeleteAsk,
        "Supprimer «\u{a0}{name}\u{a0}»\u{a0}?",
    ),
    (Key::PanelLayoutReset, "Réinitialiser la disposition"),
    (Key::PanelLayoutSave, "Enregistrer la disposition"),
    (Key::PanelLayoutReplaces, "Remplace la plus ancienne"),
    (Key::PanelHideScenes, "Masquer le panneau des scènes"),
    (Key::PanelShowScenes, "Afficher le panneau des scènes"),
    (Key::PanelHideChannels, "Masquer le panneau des chaînes"),
    (Key::PanelShowChannels, "Afficher le panneau des chaînes"),
    (Key::PanelDockRight, "Ancrer la table de mixage à droite"),
    (
        Key::PanelDockBottom,
        "Ancrer la table de mixage sous l’aperçu",
    ),
    (Key::PanelDelete, "Supprimer"),
    (Key::PanelDeleteName, "Supprimer {name}"),
    (Key::PanelKeep, "Garder"),
    (Key::PanelKeepName, "Garder {name}"),
    (Key::PanelRename, "Renommer"),
    (Key::PanelRenameName, "Renommer {name}"),
    (Key::PanelName, "Nom"),
    (Key::PanelLayoutName, "Nom de la disposition"),
    (
        Key::PanelResizeLeft,
        "Redimensionner le panneau des scènes et des sources",
    ),
    (
        Key::PanelResizeRight,
        "Redimensionner le panneau des chaînes",
    ),
    (Key::PanelResizeMixer, "Redimensionner la table de mixage"),
    (Key::PanelNameBlank, "Saisissez un nom."),
    (
        Key::PanelNameTooLong,
        "Utilisez au plus 64\u{a0}caractères.",
    ),
    (
        Key::PanelNameControl,
        "Retirez la tabulation ou le retour à la ligne.",
    ),
    (
        Key::PanelNameTaken,
        "Une autre disposition enregistrée porte ce nom.",
    ),
    (
        Key::PanelNameGone,
        "Cette disposition n’est plus enregistrée.",
    ),
    (Key::PanelLayoutNumber, "Disposition {number}"),
];
