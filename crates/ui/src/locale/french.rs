//! The French table of the catalog. French typography: a no-break space
//! (`\u{a0}`) before `:`, `;`, `?` and `!`, typographic apostrophes, and
//! "Go" for gigabytes. The names of controls that are not translated yet
//! (Record, in the transport bar) are not quoted here: the sentences say
//! what happens instead.

use super::Key;

/// The tables of the language, one per area.
pub(super) const TABLES: &[&[(Key, &str)]] = &[
    TABLE,
    super::french_settings::TABLE,
    super::french_shell::TABLE,
    super::french_production::TABLE,
    super::french_audio::TABLE,
    super::french_search::TABLE,
    super::french_projectors::TABLE,
    super::french_recovery::TABLE,
    super::french_library::TABLE,
    super::french_marketplace::TABLE,
    super::french_indicators::TABLE,
    super::french_scenes::TABLE,
    super::french_inspector::TABLE,
    super::french_transform::TABLE,
    super::french_browser::TABLE,
    super::french_chat::TABLE,
    super::french_delay::TABLE,
    super::french_delay_control::TABLE,
    super::french_stats::TABLE,
    super::french_studio::TABLE,
    super::french_widgets::TABLE,
    super::french_notices::TABLE,
    super::french_output::TABLE,
    super::french_plugins::TABLE,
    super::french_startup::TABLE,
    super::french_adaptive::TABLE,
    super::french_processing::TABLE,
    super::french_rail::TABLE,
    super::french_keys::TABLE,
    super::french_hotkeys::TABLE,
    super::french_causes::TABLE,
    super::french_destinations::TABLE,
    super::french_platforms::TABLE,
    super::french_backup::TABLE,
    super::french_controls::TABLE,
    super::french_effects::TABLE,
    super::french_inspect::TABLE,
    super::french_service::TABLE,
    super::french_software_encoding::TABLE,
    super::french_refusals::TABLE,
    super::french_transports::TABLE,
    super::french_panels::TABLE,
    super::french_upload::TABLE,
];

/// The keys spelled as in English of the areas with their own lists, beside
/// the catalog's own (ADR-0207).
#[cfg(test)]
pub(super) const MORE_SAME_AS_ENGLISH: &[&[Key]] = &[
    super::french_indicators::SAME_AS_ENGLISH,
    super::french_panels::SAME_AS_ENGLISH,
    super::french_library::SAME_AS_ENGLISH,
    super::french_scenes::SAME_AS_ENGLISH,
    super::french_inspector::SAME_AS_ENGLISH,
    super::french_transform::SAME_AS_ENGLISH,
    super::french_chat::SAME_AS_ENGLISH,
    super::french_shell::SAME_AS_ENGLISH,
    super::french_stats::SAME_AS_ENGLISH,
    super::french_widgets::SAME_AS_ENGLISH,
    super::french_notices::SAME_AS_ENGLISH,
    super::french_output::SAME_AS_ENGLISH,
    super::french_rail::SAME_AS_ENGLISH,
    super::french_keys::SAME_AS_ENGLISH,
    super::french_hotkeys::SAME_AS_ENGLISH,
    super::french_destinations::SAME_AS_ENGLISH,
    super::french_backup::SAME_AS_ENGLISH,
    super::french_controls::SAME_AS_ENGLISH,
    super::french_effects::SAME_AS_ENGLISH,
    super::french_inspect::SAME_AS_ENGLISH,
    super::french_delay::SAME_AS_ENGLISH,
    super::french_studio::SAME_AS_ENGLISH,
];

/// The keys whose French text is the English one: names and words French
/// spells the same way. The catalog's tests check that every other key
/// differs from its English text.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::CategoryDestinations,
    Key::NamesExampleCanvas,
    Key::CategoryAudio,
    Key::PageVersion,
    Key::AccountsKind,
    Key::AudioMono,
    Key::AudioKbps,
    Key::ChannelDetail,
    Key::RecordPauseLabel,
    Key::VideoRec709,
    Key::VideoRec601,
];

/// The keys of the first areas with their French text: the Language section
/// and the Recording page.
const TABLE: &[(Key, &str)] = &[
    (Key::CommonSave, "Enregistrer"),
    (Key::CommonUseDefault, "Par défaut"),
    (Key::PageInThisBuild, "Dans cette version"),
    (Key::PageComingLater, "À venir"),
    // Paramètres > Général > Langue.
    (Key::LanguageSection, "Langue"),
    (Key::LanguageTitle, "Langue de l’interface"),
    (Key::LanguageSystem, "Système"),
    (
        Key::LanguageFollowsSystem,
        "Système suit la langue d’affichage de cet ordinateur\u{a0}: {language}.",
    ),
    (
        Key::LanguageSystemUnsupported,
        "La langue d’affichage de cet ordinateur n’est pas encore proposée\u{a0}; Système \
         utilise donc l’anglais.",
    ),
    (
        Key::LanguageSystemUnread,
        "Open Record n’a pas pu lire la langue d’affichage de cet ordinateur\u{a0}; Système \
         utilise donc l’anglais.",
    ),
    (
        Key::LanguageScope,
        "Tout ce qui est à l’écran est traduit. Les noms que vous donnez, le journal et ce \
         que le système ajoute à un message restent tels qu’ils ont été écrits.",
    ),
    (
        Key::LanguageSaved,
        "Votre choix est enregistré et repris au prochain démarrage.",
    ),
    (
        Key::LanguageNotSaved,
        "Impossible d’enregistrer la langue\u{a0}: {reason}.",
    ),
    // Paramètres > Enregistrement.
    (Key::RecordingTitle, "Enregistrement"),
    (
        Key::RecordingNoteSaved,
        "Où vont les enregistrements. Votre choix est conservé.",
    ),
    (
        Key::RecordingNoteMemory,
        "Où vont les enregistrements. Votre choix est oublié à la fermeture d’Open Record.",
    ),
    (
        Key::RecordingFactCapture,
        "Sous Windows, l’enregistrement capture la scène à l’antenne dès qu’elle \
         contient une source\u{a0}; sinon, il capture l’écran principal.",
    ),
    (
        Key::RecordingFactScene,
        "L’enregistrement capture la scène à l’antenne dès qu’elle contient une \
         source\u{a0}; avant cela, l’écran principal.",
    ),
    (
        Key::RecordingFactDisplay,
        "Sur cet ordinateur, l’enregistrement utilise l’encodeur logiciel\u{a0}: il \
         capture l’écran principal, quel que soit le contenu de la scène.",
    ),
    (
        Key::RecordingFactNames,
        "Les enregistrements sont nommés selon le modèle de Noms de fichiers, par défaut \
         d’après la date et l’heure de leur début.",
    ),
    (
        Key::RecordingFactCanvas,
        "Dans un nom de fichier, {canvas} est le canevas enregistré et {scene} la scène à \
         l’antenne au début de l’enregistrement.",
    ),
    (
        Key::RecordingFactUnreachable,
        "Si le dossier choisi est inaccessible, l’enregistrement ne démarre pas\u{a0}; rien \
         n’est écrit ailleurs.",
    ),
    (Key::FolderSection, "Dossier"),
    (Key::FolderLabel, "Dossier des enregistrements"),
    (Key::FolderReading, "Lecture du réglage du dossier…"),
    (Key::FolderNone, "Aucun dossier"),
    (
        Key::FolderDialogFailed,
        "Impossible de choisir un dossier\u{a0}: la fenêtre de choix ne s’est pas ouverte.",
    ),
    (
        Key::FolderDefaultNotMade,
        "Ce dossier sera créé à votre premier enregistrement.",
    ),
    (
        Key::FolderChosenMissing,
        "Ce dossier est introuvable. S’il est sur un autre disque, branchez-le.",
    ),
    (Key::FolderChoose, "Choisir…"),
    (
        Key::FolderChooseDescription,
        "Choisir le dossier des enregistrements.",
    ),
    (
        Key::FolderResetDescription,
        "Enregistrer de nouveau dans Open Record, dans votre dossier Vidéos.",
    ),
    (Key::FolderOpen, "Ouvrir le dossier"),
    (
        Key::FolderOpenDescription,
        "Ouvrir le dossier des enregistrements.",
    ),
    (Key::FolderPrompt, "Choisir"),
    (
        Key::FolderOriginOverride,
        "Défini pour cette session par OPENRECORD_RECORDINGS_DIR (version de débogage)\u{a0}; \
         votre choix s’applique une fois la variable retirée.",
    ),
    (Key::FolderOriginChosen, "Choisi par vous."),
    (
        Key::FolderOriginDefault,
        "Par défaut\u{a0}: Open Record dans votre dossier Vidéos.",
    ),
    (
        Key::FolderOriginNoVideos,
        "Ce système n’indique aucun dossier Vidéos. Choisissez-en un.",
    ),
    (
        Key::FolderOriginUnreadable,
        "Choisissez un dossier, ou celui par défaut, pour enregistrer de nouveau le réglage.",
    ),
    (
        Key::FolderRefused,
        "Impossible d’utiliser ce dossier. {problem}",
    ),
    (
        Key::FolderNotSavedDefault,
        "Impossible d’enregistrer le dossier par défaut\u{a0}: {reason}.",
    ),
    (
        Key::FolderNotSavedChosen,
        "Impossible d’enregistrer ce dossier\u{a0}: {reason}.",
    ),
    (
        Key::FolderUnavailable,
        "Le choix du dossier des enregistrements n’est pas disponible dans cette version.",
    ),
    (
        Key::FolderProblemNoFolder,
        "Il n’y a pas de dossier Vidéos.",
    ),
    (
        Key::FolderProblemSettingUnreadable,
        "Impossible de lire le réglage du dossier.",
    ),
    (
        Key::FolderProblemUnavailable,
        "Le dossier n’est pas disponible.",
    ),
    (
        Key::FolderProblemNotAFolder,
        "Un fichier porte le nom du dossier.",
    ),
    (
        Key::FolderProblemDenied,
        "Pas d’autorisation pour ce dossier.",
    ),
    (
        Key::FolderProblemReadOnly,
        "Le dossier est en lecture seule.",
    ),
    (Key::FolderProblemFull, "Le disque est plein."),
    (
        Key::FolderProblemNotMade,
        "Le dossier n’a pas pu être créé.",
    ),
    (
        Key::FolderProblemNotWritable,
        "Impossible d’écrire dans le dossier.",
    ),
    (Key::NamesSection, "Noms de fichiers"),
    (Key::NamesField, "Modèle de nom de fichier"),
    (
        Key::NamesHelp,
        "Utilisez {date}, {time}, {canvas}, {scene} et {counter}. Un nom déjà pris reçoit \
         un numéro\u{a0}; aucun fichier n’est écrasé.",
    ),
    (Key::NamesReading, "Lecture du modèle de nom de fichier…"),
    (
        Key::NamesSaved,
        "Enregistré. Le prochain enregistrement est nommé avec ce modèle.",
    ),
    (Key::NamesExample, "Par exemple\u{a0}: {name}"),
    (Key::NamesExampleCanvas, "PC"),
    (Key::NamesExampleScene, "Jeu"),
    (
        Key::NamesNotSaved,
        "Impossible d’enregistrer le modèle\u{a0}: {reason}.",
    ),
    (
        Key::NamesUnavailable,
        "Les modèles de nom de fichier ne peuvent pas être enregistrés dans cette version.",
    ),
    (Key::TemplateEmpty, "Saisissez un modèle de nom de fichier."),
    (Key::TemplateTooLong, "Utilisez 100 caractères au plus."),
    (
        Key::TemplateForbiddenCharacter,
        "Retirez les caractères /, \\, :, *, ?, \", <, > et |.",
    ),
    (
        Key::TemplateControlCharacter,
        "Retirez les caractères de contrôle.",
    ),
    (
        Key::TemplateUnmatchedBrace,
        "Fermez chaque accolade, ou écrivez {{ ou }}.",
    ),
    (
        Key::TemplateUnknownToken,
        "Utilisez seulement {date}, {time}, {canvas}, {scene} et {counter}.",
    ),
    (Key::SpaceSection, "Espace disque"),
    (Key::SpaceWarnLabel, "Signaler l’espace faible sous"),
    (Key::SpaceStopLabel, "Arrêter sous"),
    (
        Key::SpaceWarnHelp,
        "L’enregistrement signale un espace faible sous cet espace libre, en Go.",
    ),
    (
        Key::SpaceStopHelp,
        "L’enregistrement s’arrête, et ne démarre pas, sous cet espace libre, en Go. Il \
         peut s’arrêter plus tôt s’il écrit vite.",
    ),
    (Key::SpaceReading, "Lecture des seuils d’espace disque…"),
    (
        Key::SpaceSaved,
        "Enregistré. Le prochain enregistrement utilise ces seuils.",
    ),
    (Key::SpaceNotANumber, "Saisissez un nombre entier de Go."),
    (Key::SpaceStopTooLow, "Arrêtez à 1 Go ou plus."),
    (
        Key::SpaceWarnNotAbove,
        "Avertissez au-dessus du seuil d’arrêt, pour que l’avertissement vienne d’abord.",
    ),
    (Key::SpaceTooHigh, "Utilisez 1024 Go ou moins."),
    (
        Key::SpaceStopTooHigh,
        "Arrêtez sous 1024 Go, pour que l’avertissement puisse venir d’abord.",
    ),
    (Key::SpaceUseDefaults, "Valeurs par défaut"),
    (
        Key::SpaceNotSaved,
        "Impossible d’enregistrer les seuils\u{a0}: {reason}.",
    ),
    (Key::OutputSection, "Sortie"),
    (Key::OutputReading, "Lecture des réglages de sortie…"),
    (Key::OutputContainerLabel, "Format d’enregistrement"),
    (
        Key::OutputContainerHelp,
        "Le prochain enregistrement est écrit dans ce format. Chaque format garde ce qui \
         était écrit avant un plantage\u{a0}; MP4 classique et MOV sont finalisés à \
         l’arrêt de l’enregistrement.",
    ),
    (
        Key::OutputWebmHelp,
        "WebM prend une image AV1 ou VP9 et un son Opus. Un enregistrement avec une image \
         H.264 ou un son AAC est refusé avant de démarrer\u{a0}: choisissez AV1 ou VP9 s’il est \
         proposé, et Opus pour ses pistes dans Paramètres, Audio.",
    ),
    (Key::OutputSaved, "Enregistré."),
    (
        Key::OutputNotSaved,
        "Impossible d’enregistrer le choix\u{a0}: {reason}.",
    ),
    (Key::ReplaySection, "Mémoire de replay"),
    (Key::ReplaySecondsLabel, "Durée du replay, en secondes"),
    (
        Key::ReplaySecondsHelp,
        "Le nombre de secondes qu’une sauvegarde de replay contient, de 1 à 1200.",
    ),
    (Key::ReplayMemoryLabel, "Mémoire du replay, en Mo"),
    (
        Key::ReplayMemoryHelp,
        "La mémoire maximale que garde le replay, de 1 à 4096 Mo. 64 Mo contiennent 15 \
         secondes jusqu’à environ 30 Mbit/s.",
    ),
    (
        Key::ReplayStreamOnly,
        "Sur cet ordinateur, le replay contient ce que diffuse le direct\u{a0}: un \
         enregistrement seul ne le remplit pas.",
    ),
    (
        Key::ClipsSection,
        "Clips enregistrés",
    ),
    (
        Key::ClipLengths,
        "Clips plus courts",
    ),
    (
        Key::ClipLengthsHelp,
        "Chaque raccourci enregistre les dernières secondes du replay, jamais plus que ce qu’il contient. Changez les touches dans Raccourcis.",
    ),
    (
        Key::ClipLengthLabel,
        "{shortcut} enregistre les dernières (secondes)",
    ),
    (
        Key::ClipLengthHelp,
        "De 1 à 1200 secondes. Un clip commence sur une image clé\u{a0}: il peut durer jusqu’à deux secondes de plus.",
    ),
    (
        Key::ClipTracks,
        "Pistes audio des clips",
    ),
    (
        Key::ClipEveryTrack,
        "Toutes les pistes enregistrées",
    ),
    (
        Key::ClipTracksHelp,
        "Appliqué à l’enregistrement du clip. D’ici là, toutes les pistes enregistrées restent en mémoire. Choisissez les sources de chaque piste dans le mixeur.",
    ),
    (
        Key::ClipNoTrack,
        "Les clips n’ont pas de son\u{a0}: aucune piste n’est choisie.",
    ),
    (
        Key::ClipGame,
        "Montrer le jeu en plein écran",
    ),
    (
        Key::ClipGameHelp,
        "Quand un jeu ou une autre application remplit l’écran au premier plan, les clips le montrent à la place de votre scène. Les enregistrements et les lives montrent toujours votre scène, et les clips aussi pendant ce temps.",
    ),
    (
        Key::ClipNotice,
        "Afficher un message par-dessus le jeu",
    ),
    (
        Key::ClipNoticeHelp,
        "Pour un clip enregistré, ou qui n’a pas pu l’être. Pas pendant un enregistrement ni un live\u{a0}: il serait dans l’image. Un jeu en plein écran exclusif peut le cacher.",
    ),
    (
        Key::ClipSound,
        "Jouer un son",
    ),
    (
        Key::ClipSoundHelp,
        "Pas non plus pendant un enregistrement ni un live. Un clip enregistré peu après peut contenir le message ou le son.",
    ),
    (
        Key::ClipsLabel,
        "Garder des clips prêts",
    ),
    (
        Key::ClipsOff,
        "Pendant un enregistrement ou un direct",
    ),
    (
        Key::ClipsOn,
        "Toujours",
    ),
    (
        Key::ClipsHelp,
        "Toujours capture la scène et son audio en mémoire, sans enregistrer ni diffuser, et {shortcut} enregistre les derniers instants, même avec un jeu au premier plan. Un point sur le bouton Replay indique que c’est actif.",
    ),
    (Key::ReplayNotANumber, "Saisissez un nombre entier."),
    (
        Key::ReplaySecondsOutOfRange,
        "Utilisez de 1 à 1200 secondes.",
    ),
    (Key::ReplayMemoryOutOfRange, "Utilisez de 1 à 4096 Mo."),
    (Key::RemuxLabel, "Convertir les enregistrements terminés"),
    (
        Key::RemuxHelp,
        "MP4 classique copie chaque enregistrement terminé dans un MP4 classique à \
         côté, si le disque a la place. L’enregistrement lui-même est gardé.",
    ),
    (Key::RemuxOff, "Non"),
    (Key::RemuxClassicMp4, "MP4 classique"),
    (Key::SplitSection, "Découpage en fichiers"),
    (
        Key::SplitHelp,
        "Quand un fichier atteint une limite, l’enregistrement continue dans un nouveau \
         fichier dès l’image clé suivante, nommé d’après le premier avec un numéro de \
         partie. Laissez les deux champs vides pour enregistrer un seul fichier.",
    ),
    (Key::SplitMinutesLabel, "Nouveau fichier après, en minutes"),
    (
        Key::SplitMinutesHelp,
        "Vide pour aucune limite de durée, ou de 1 à 1440 minutes, pauses non comptées.",
    ),
    (Key::SplitSizeLabel, "Nouveau fichier après, en Mo"),
    (
        Key::SplitSizeHelp,
        "Vide pour aucune limite de taille, ou de 100 à 1048576 Mo. Un fichier la \
         dépasse un peu.",
    ),
    (Key::SplitReading, "Lecture du découpage en fichiers…"),
    (
        Key::SplitNotANumber,
        "Saisissez un nombre entier, ou laissez le champ vide.",
    ),
    (Key::SplitMinutesOutOfRange, "Utilisez de 1 à 1440 minutes."),
    (Key::SplitSizeOutOfRange, "Utilisez de 100 à 1048576 Mo."),
    (Key::SplitTurnOff, "Désactiver"),
    (Key::SplitSaved, "Enregistré."),
    (
        Key::SplitNotSaved,
        "Impossible d’enregistrer le découpage en fichiers\u{a0}: {reason}.",
    ),
];
