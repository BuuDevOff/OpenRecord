//! The French table of the Instant Delay page of Settings (ADR-0225).
//! Same rules as `french.rs`.

use super::Key;

/// The keys French spells as English does.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[Key::DelayMarkMenu];

/// The keys of the Instant Delay page with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CategoryInstantDelay, "Délai instantané"),
    (
        Key::CategoryInstantDelaySummary,
        "Le délai de diffusion, vos préréglages et la confirmation avant une baisse.",
    ),
    (
        Key::SearchWordsInstantDelay,
        "Délai de diffusion, retard, différé, sniping, latence, protection",
    ),
    (
        Key::DelayNotRunning,
        "Ces réglages sont gardés pour le délai instantané\u{a0}; cette version ne retarde pas encore la diffusion.",
    ),
    (
        Key::DelayAppliesAtGoLive,
        "Les délais enregistrés ici s’appliquent dès le prochain passage en direct. Pendant la diffusion, changez le délai avec son bouton, à côté de «\u{a0}Lancer le direct\u{a0}».",
    ),
    (Key::DelayReading, "Lecture du délai enregistré…"),
    // The delay.
    (Key::DelaySection, "Délai"),
    (Key::DelayUnitTitle, "Afficher les délais en"),
    (Key::DelayUnitSeconds, "Secondes"),
    (Key::DelayUnitMinutes, "Minutes et secondes"),
    (Key::DelaySecondsLabel, "Délai en secondes"),
    (Key::DelaySecondsHelp, "Secondes entières, de 0 à 1200."),
    (Key::DelayMinutesLabel, "Délai en MM:SS"),
    (
        Key::DelayMinutesHelp,
        "Minutes et secondes, de 00:00 à 20:00.",
    ),
    (Key::DelaySecondsValue, "{seconds}\u{a0}s"),
    (Key::DelaySliderName, "Délai, à la seconde"),
    (Key::DelayLess, "Une seconde de moins"),
    (Key::DelayMore, "Une seconde de plus"),
    (Key::DelayRevert, "Rétablir"),
    (Key::DelaySaved, "Enregistré."),
    (
        Key::DelayNotSaved,
        "Impossible d’enregistrer les réglages du délai\u{a0}: {reason}.",
    ),
    (Key::DelayErrorEmpty, "Saisissez un délai."),
    (Key::DelayErrorNegative, "Un délai ne peut pas être négatif."),
    (
        Key::DelayErrorFraction,
        "Un délai est un nombre entier de secondes.",
    ),
    (
        Key::DelayErrorAboveMaximum,
        "Un délai est d’au plus 1200 secondes (20:00).",
    ),
    (
        Key::DelayErrorSecondsField,
        "Les secondes de MM:SS vont de 00 à 59.",
    ),
    (
        Key::DelayErrorInvalid,
        "Saisissez des secondes entières ou MM:SS.",
    ),
    // A large drop.
    (
        Key::DelayDropQuestion,
        "Baisser le délai de {from} à {to}\u{a0}? La diffusion sera retenue moins longtemps.",
    ),
    (Key::DelayDropKeep, "Garder {from}"),
    (Key::DelayDropConfirm, "Baisser à {to}"),
    (Key::DelayDropSection, "Baisse du délai"),
    (Key::DelayDropAsk, "Demander avant une forte baisse"),
    (
        Key::DelayDropAskHelp,
        "Une baisse d’au moins 10 secondes qui divise le délai par deux, ou qui retire 5 minutes ou plus.",
    ),
    // The presets.
    (Key::DelayPresetsSection, "Vos préréglages"),
    (
        Key::DelayPresetsNone,
        "Aucun préréglage pour l’instant. Nommez le délai ci-dessus pour le garder.",
    ),
    (Key::DelayPresetNameLabel, "Nom du préréglage"),
    (
        Key::DelayPresetNameHelp,
        "Garde le délai ci-dessus sous ce nom, 32 caractères au plus.",
    ),
    (Key::DelayPresetAdd, "Ajouter le préréglage"),
    (Key::DelayPresetUse, "Utiliser"),
    (Key::DelayPresetUseName, "Utiliser {name}, {delay}"),
    (Key::DelayPresetRename, "Renommer"),
    (Key::DelayPresetRenameName, "Renommer {name}"),
    (Key::DelayPresetRenameLabel, "Nouveau nom"),
    (Key::DelayPresetRenameCancel, "Annuler"),
    (Key::DelayPresetDelete, "Supprimer"),
    (Key::DelayPresetDeleteName, "Supprimer {name}"),
    (Key::DelayPresetNameEmpty, "Nommez le préréglage."),
    (
        Key::DelayPresetNameTooLong,
        "Un nom de préréglage a 32 caractères au plus.",
    ),
    (
        Key::DelayPresetNameControl,
        "Un nom de préréglage tient sur une seule ligne.",
    ),
    (
        Key::DelayPresetNameTaken,
        "Un autre préréglage porte ce nom.",
    ),
    (
        Key::DelayPresetFull,
        "Vous avez 16 préréglages, le maximum. Supprimez-en un pour en ajouter un autre.",
    ),
    (Key::DelayPresetMissing, "Ce préréglage n’existe plus."),
    (Key::DelayPresetKeysSet, "Définir le raccourci"),
    (
        Key::DelayPresetKeysSetName,
        "Définir le raccourci de {name}",
    ),
    (Key::DelayPresetKeysChange, "Modifier le raccourci"),
    (
        Key::DelayPresetKeysChangeName,
        "Modifier le raccourci de {name}, actuellement {keys}",
    ),
    (Key::DelayPresetKeysCancel, "Annuler"),
    (
        Key::DelayPresetKeysCancelName,
        "Arrêter l’enregistrement des touches de {name}",
    ),
    (Key::DelayPresetKeysRemove, "Retirer le raccourci"),
    (
        Key::DelayPresetKeysRemoveName,
        "Retirer le raccourci de {name}",
    ),
    (Key::DelayPresetKeysPress, "Appuyez sur les touches"),
    (
        Key::DelayPresetKeysPressName,
        "Appuyez sur les touches qui appliquent {name} dans l’onglet Production. Échap annule.",
    ),
    (
        Key::DelayPresetKeysHeld,
        "{keys} sert déjà à un autre raccourci de l’onglet Production\u{a0}: voyez la page Raccourcis.",
    ),
    (
        Key::DelayPresetKeysHeldBy,
        "{keys} applique déjà votre préréglage {name}.",
    ),
    (
        Key::DelayPresetKeysRefused,
        "{keys} ne peut pas être un raccourci\u{a0}: tenez une touche de modification avec une lettre ou un chiffre, ou prenez une touche de fonction.",
    ),
    (
        Key::DelayPresetKeysIdle,
        "Ce raccourci ne fait rien\u{a0}: un autre a pris ses touches. Choisissez d’autres touches.",
    ),
    (
        Key::DelayPresetKeysInvalid,
        "Ces touches ne peuvent pas être gardées comme raccourci.",
    ),
    (
        Key::DelayPresetKeysTaken,
        "Un autre préréglage a ce raccourci.",
    ),
    // Le dossier du fichier du délai (ADR-0242).
    (Key::DelayFolderSection, "Dossier du fichier du délai"),
    (Key::DelayFolderHelp, "Pendant un délai, le flux attend dans un fichier de ce dossier. Le fichier est supprimé quand le délai s’arrête."),
    (Key::DelayFolderReading, "Lecture du dossier…"),
    (Key::DelayFolderOriginDefault, "Par défaut\u{a0}: le dossier de cache d’Open Record."),
    (Key::DelayFolderNone, "Ce système n’indique aucun dossier de cache. Choisissez-en un."),
    (Key::DelayFolderFree, "{free}\u{a0}Go libres sur {total}\u{a0}Go sur ce disque."),
    (Key::DelayFolderFreeUnknown, "L’espace libre de ce disque n’a pas pu être lu."),
    (Key::DelayFolderChoose, "Choisir un dossier"),
    (Key::DelayFolderUseDefault, "Dossier par défaut"),
    (Key::DelayFolderUnavailable, "Le choix d’un dossier pour le délai n’est pas disponible dans cette version."),
    // Comment le contenu retardé est gardé (ADR-0302).
    (Key::DelayStorageSection, "Stockage"),
    (Key::DelayProfileTitle, "Profil"),
    (Key::DelayProfileCompetitive, "Compétition"),
    (Key::DelayProfileBalanced, "Équilibré"),
    (Key::DelayProfileCompetitiveHelp, "Le moins de travail pendant que vous jouez\u{a0}: la diffusion retardée attend sur le disque, avec quelques Mo de mémoire."),
    (Key::DelayProfileBalancedHelp, "Vous choisissez où attend la diffusion retardée."),
    (Key::DelayStorageTitle, "Garder la diffusion retardée"),
    (Key::DelayStorageDisk, "Sur le disque"),
    (Key::DelayStorageHybrid, "Sur le disque et en mémoire"),
    (Key::DelayStorageMemory, "En mémoire seulement"),
    (Key::DelayStorageDiskHelp, "Tout délai, avec quelques Mo de mémoire."),
    (Key::DelayStorageHybridHelp, "La partie la plus récente est lue en mémoire plutôt que sur le disque\u{a0}; tout est quand même écrit sur le disque."),
    (Key::DelayStorageMemoryHelp, "Pour les délais courts\u{a0}: rien n’est écrit sur le disque."),
    (Key::DelayMemoryLimitLabel, "Limite de mémoire en Mo"),
    (Key::DelayMemoryLimitHelp, "Mo entiers, de {least} à {most}."),
    (Key::DelayMemoryLimitRefused, "La limite de mémoire est un nombre entier de {least} à {most}."),
    (Key::DelayDiskLimitLabel, "Limite de disque en Go"),
    (Key::DelayDiskLimitHelp, "Go entiers, jusqu’à {disk}. 0 ne laisse que l’espace libre comme limite."),
    (Key::DelayDiskLimitRefused, "La limite de disque est un nombre entier de 0 à {disk}."),
    (Key::DelayEstimateDisk, "{delay} jusqu’à {rate}\u{a0}Mbit/s prend au plus {disk}\u{a0}Go sur le disque et {memory}\u{a0}Mo de mémoire."),
    (Key::DelayEstimateMemory, "{delay} jusqu’à {rate}\u{a0}Mbit/s prend au plus {memory}\u{a0}Mo de mémoire. Rien n’est écrit sur le disque."),
    (Key::DelayEstimateWrites, "Il écrit jusqu’à {second}\u{a0}Mo par seconde, {hour}\u{a0}Go par heure de diffusion."),
    (Key::DelayEstimateOver, "Ce délai ne tient pas dans ces limites\u{a0}: le passage en direct refuse de démarrer avec lui."),
    (Key::DelayPolicyNotRead, "Impossible de lire les réglages de stockage\u{a0}: {reason}."),
    (Key::DelayPolicyNotSaved, "Impossible d’enregistrer les réglages de stockage\u{a0}: {reason}."),
    // Ce qui est joué à côté du contenu retardé (ADR-0301).
    (Key::DelayEffectsSection, "Pendant que le délai se construit et quand il diminue"),
    (Key::DelayEffectsCompetitive, "Le profil compétitif rejoue les derniers moments vus par vos spectateurs et ne fait aucun autre travail. Choisissez Équilibré ci-dessus pour une image, une vidéo ou une scène, et Cinématique pour le ralenti."),
    (Key::DelayEffectsBalanced, "Le profil Cinématique ajoute le ralenti, le signe REPLAY et un rattrapage plus rapide, qui décodent et réencodent la diffusion."),
    (Key::DelayProfileCinematic, "Cinématique"),
    (Key::DelayProfileCinematicHelp, "Comme Équilibré, et les reprises et rattrapages peuvent être décodés et réencodés pendant que vous jouez\u{a0}: une deuxième session d’encodage et du temps processeur."),
    (Key::DelayFiller, "Pendant qu’un délai se construit, montrer"),
    (Key::DelayFillerReplay, "Derniers moments"),
    (Key::DelayFillerMedia, "Image ou vidéo"),
    (Key::DelayFillerScene, "Scène"),
    (Key::DelayFillerReplayHelp, "Des moments déjà vus par vos spectateurs, que la mémoire de replay garde quand elle est activée. Sans eux, une image simple avec un signe pause est montrée."),
    (Key::DelayFillerMediaHelp, "Les 30 premières secondes du fichier, en boucle, préparées au début de la diffusion. Il part tout de suite, sans délai\u{a0}: ne choisissez rien de privé."),
    (Key::DelayFillerSceneHelp, "10 secondes de la scène, en boucle, sans son, préparées au début de la diffusion. Elle part sans délai, donc ses captures, fenêtres et caméras sont laissées de côté."),
    (Key::DelayFillerChooseFile, "Choisir un fichier…"),
    (Key::DelayFillerPrompt, "Choisir"),
    (Key::DelayFillerNoScene, "Vous n’avez pas encore de scène."),
    (Key::DelayFillerSceneGone, "La scène choisie n’est pas dans la collection de scènes ouverte\u{a0}: les derniers moments sont montrés à la place."),
    (Key::DelayReplays, "Rejouer un moment au plus"),
    (Key::DelayReplaysNever, "Jamais"),
    (Key::DelayReplaysHelp, "Nombre de fois où le même moment peut revenir dans une diffusion. Les moments marqués Ne jamais rejouer ne reviennent pas."),
    (Key::DelayReplayBroadcastOnly, "Seulement ce que vos spectateurs ont vu"),
    (Key::DelayReplayBroadcastOnlyHelp, "Désactivé, une reprise peut montrer ce qu’un saut a passé, une fois assez ancien pour le délai."),
    (Key::DelayReplaySign, "Signe REPLAY sur les reprises"),
    (Key::DelayReplaySignHelp, "Écrit dans le coin supérieur gauche de l’image. Demande une diffusion H.264."),
    (Key::DelaySlowMotion, "Jouer les reprises à"),
    (Key::DelaySlowMotionHelp, "Au ralenti avec le son à sa hauteur d’origine. Demande une diffusion H.264\u{a0}; sinon, les reprises sont jouées à leur vitesse."),
    (Key::DelayOwnSpeed, "Leur vitesse"),
    (Key::DelayCatchUp, "Réduire un délai peu à peu"),
    (Key::DelayCatchUpHelp, "Les images supprimées ne coûtent rien et sont moins fluides. Une lecture plus rapide montre chaque moment, avec le son à sa hauteur d’origine."),
    (Key::DelayCatchUpDrops, "En supprimant des images"),
    (Key::DelaySkipMarked, "Passer ce que vous avez marqué"),
    (Key::DelaySkipMarkedHelp, "Quand un délai diminue peu à peu, les menus, files d’attente et écrans de chargement marqués dans le menu du délai sont passés en premier."),
    (Key::DelayMarksSection, "Marquer ce que vous jouez maintenant"),
    (Key::DelayMarkMenu, "Menu"),
    (Key::DelayMarkMatchmaking, "Recherche de partie"),
    (Key::DelayMarkLoading, "Chargement"),
    (Key::DelayMarkBrb, "Absence"),
    (Key::DelayMarkNeverReplay, "Ne jamais rejouer"),
    // Le délai de chaque chaîne et la protection compétitive (ADR-0282).
    (Key::DelayPlanSection, "Chaînes"),
    (
        Key::DelayPlanHelp,
        "La protection compétitive garde les chaînes de toutes les plateformes au moins au minimum de retard, y compris celles que vous hébergez. Seul un serveur personnalisé n’est pas couvert. L’interrupteur de chaque chaîne change ce choix.",
    ),
    (Key::DelayPlanModeTitle, "Délai des chaînes"),
    (Key::DelayPlanModeAll, "Un délai pour toutes"),
    (Key::DelayPlanModeEach, "Un délai par chaîne"),
    (
        Key::DelayPlanMinimumLabel,
        "Minimum de la protection compétitive en secondes",
    ),
    (
        Key::DelayPlanMinimumHelp,
        "Secondes entières, de 0 à 1200. 0 la désactive.",
    ),
    (
        Key::DelayPlanPublic,
        "Publique\u{a0}: la protection compétitive s’applique.",
    ),
    (
        Key::DelayPlanExempt,
        "Serveur personnalisé\u{a0}: peut rester à 0.",
    ),
    (
        Key::DelayPlanCovered,
        "Couverte par votre choix\u{a0}: la protection compétitive s’applique.",
    ),
    (
        Key::DelayPlanLeftOut,
        "Non couverte, par votre choix\u{a0}: peut rester à 0.",
    ),
    (
        Key::DelayPlanCover,
        "Couvrir {name} par la protection compétitive",
    ),
    (Key::DelayPlanCoverShort, "Protection compétitive"),
    (Key::DelayPlanChannelLabel, "Délai de {name} en secondes"),
    (Key::DelayPlanAllowBelow, "Autoriser {name} sous le minimum"),
    (Key::DelayPlanAllowBelowShort, "Autoriser sous le minimum"),
    (
        Key::DelayPlanBelowMinimum,
        "Attention\u{a0}: {name} diffuse à {seconds}\u{a0}s, sous le minimum de la protection compétitive de {minimum}\u{a0}s.",
    ),
    (
        Key::DelayPlanRaised,
        "{name} diffuse à {minimum}\u{a0}s\u{a0}: la protection compétitive l’a relevée au minimum.",
    ),
    (
        Key::DelayPlanNoChannels,
        "Aucune chaîne pour l’instant. Ajoutez-en une dans Paramètres, Destinations, pour lui donner son propre délai.",
    ),
    (
        Key::DelayPlanNotRead,
        "Impossible de lire le délai de chaque chaîne\u{a0}: {reason}.",
    ),
    (
        Key::DelayPlanNotSaved,
        "Impossible d’enregistrer le délai de chaque chaîne\u{a0}: {reason}.",
    ),
    (
        Key::DelayPlanTooMany,
        "Les délais de 64\u{a0}chaînes au plus sont conservés.",
    ),
    (
        Key::DelayPlanQuestion,
        "Enregistrer ce changement\u{a0}? {name} serait diffusé à {seconds}\u{a0}s, une forte baisse de la protection.",
    ),
];
