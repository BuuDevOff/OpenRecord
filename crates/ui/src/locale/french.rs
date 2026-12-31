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
    super::french_motion::TABLE,
    super::french_notices::TABLE,
    super::french_output::TABLE,
    super::french_plugins::TABLE,
    super::french_plugin_actions::TABLE,
    super::french_startup::TABLE,
    super::french_upkeep::TABLE,
    super::french_adaptive::TABLE,
    super::french_processing::TABLE,
    super::french_rail::TABLE,
    super::french_keys::TABLE,
    super::french_hotkeys::TABLE,
    super::french_causes::TABLE,
    super::french_destinations::TABLE,
    super::french_platforms::TABLE,
    super::french_backup::TABLE,
    super::french_other_programs::TABLE,
    super::french_import_report::TABLE,
    super::french_setting_controls::TABLE,
    super::french_card_effects::TABLE,
    super::french_controls::TABLE,
    super::french_effects::TABLE,
    super::french_inspect::TABLE,
    super::french_service::TABLE,
    super::french_software_encoding::TABLE,
    super::french_refusals::TABLE,
    super::french_transports::TABLE,
    super::french_panels::TABLE,
    super::french_inputs::TABLE,
    super::french_upload::TABLE,
    super::french_setup::TABLE,
    super::french_welcome::TABLE,
    super::french_source_recordings::TABLE,
    super::french_automation::TABLE,
    super::french_layers::TABLE,
];

/// The keys spelled as in English of the areas with their own lists, beside
/// the catalog's own (ADR-0207).
#[cfg(test)]
pub(super) const MORE_SAME_AS_ENGLISH: &[&[Key]] = &[
    super::french_indicators::SAME_AS_ENGLISH,
    super::french_import_report::SAME_AS_ENGLISH,
    super::french_panels::SAME_AS_ENGLISH,
    super::french_library::SAME_AS_ENGLISH,
    super::french_scenes::SAME_AS_ENGLISH,
    super::french_inspector::SAME_AS_ENGLISH,
    super::french_transform::SAME_AS_ENGLISH,
    super::french_chat::SAME_AS_ENGLISH,
    super::french_shell::SAME_AS_ENGLISH,
    super::french_stats::SAME_AS_ENGLISH,
    super::french_widgets::SAME_AS_ENGLISH,
    super::french_source_recordings::SAME_AS_ENGLISH,
    super::french_motion::SAME_AS_ENGLISH,
    super::french_notices::SAME_AS_ENGLISH,
    super::french_output::SAME_AS_ENGLISH,
    super::french_rail::SAME_AS_ENGLISH,
    super::french_keys::SAME_AS_ENGLISH,
    super::french_hotkeys::SAME_AS_ENGLISH,
    super::french_destinations::SAME_AS_ENGLISH,
    super::french_backup::SAME_AS_ENGLISH,
    super::french_other_programs::SAME_AS_ENGLISH,
    super::french_controls::SAME_AS_ENGLISH,
    super::french_effects::SAME_AS_ENGLISH,
    super::french_inspect::SAME_AS_ENGLISH,
    super::french_delay::SAME_AS_ENGLISH,
    super::french_studio::SAME_AS_ENGLISH,
    super::french_automation::SAME_AS_ENGLISH,
    super::french_plugin_actions::SAME_AS_ENGLISH,
];

/// The keys whose French text is the English one: names and words French
/// spells the same way. The catalog's tests check that every other key
/// differs from its English text.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::PrivacyLevelStandard,
    Key::PrivacyLevelDiagnostic,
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
        Key::LanguageNotSaved,
        "Impossible d’enregistrer la langue\u{a0}: {reason}.",
    ),
    // Paramètres > Enregistrement.
    (Key::RecordingTitle, "Enregistrement"),
    (
        Key::RecordingNoteMemory,
        "Où vont les enregistrements. Votre choix est oublié à la fermeture d’Open Record.",
    ),
    (
        Key::RecordingFactCapture,
        "Sous Windows, l’enregistrement capture la scène à l’antenne\u{a0}; sans \
         scène, il capture l’écran principal.",
    ),
    (
        Key::RecordingFactScene,
        "L’enregistrement capture la scène à l’antenne\u{a0}; sans scène, l’écran \
         principal.",
    ),
    (
        Key::RecordingFactDisplay,
        "Sur cet ordinateur, l’enregistrement utilise l’encodeur logiciel\u{a0}: il \
         capture l’écran principal, quel que soit le contenu de la scène.",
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
        Key::FolderProblemProtected,
        "Windows protège ce dossier. Autorisez Open Record dans Sécurité Windows, Dispositif d’accès contrôlé aux dossiers, ou choisissez un autre dossier.",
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
        "MP4 classique et MOV sont finalisés à l’arrêt de l’enregistrement. Les autres formats résistent à un plantage tels quels.",
    ),
    (
        Key::OutputWebmHelp,
        "WebM demande une image AV1 ou VP9 et un son Opus.",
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
        "Une durée par raccourci. Changez les touches dans Raccourcis.",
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
        "Le son gardé dans chaque clip. Choisissez les sources d’une piste dans le mixeur.",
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
        "Les clips montrent le jeu ou l’application en plein écran. Pendant un enregistrement ou un live, ils montrent votre scène.",
    ),
    (
        Key::ClipNotice,
        "Afficher un message par-dessus le jeu",
    ),
    (
        Key::ClipNoticeHelp,
        "Masqué pendant un enregistrement ou un live. Un jeu en plein écran exclusif peut le couvrir.",
    ),
    (
        Key::ClipSound,
        "Jouer un son",
    ),
    (
        Key::ClipSoundHelp,
        "Muet pendant un enregistrement ou un live. Un clip enregistré juste après peut le contenir.",
    ),
    (
        Key::ClipGames,
        "Jeux",
    ),
    (
        Key::ClipWithGames,
        "Garder des clips prêts tant qu’un jeu est ouvert",
    ),
    (
        Key::ClipWithGamesHelp,
        "Les clips démarrent quand un jeu remplit l’écran et s’arrêtent quand il se ferme. Les couper dans Production vaut jusqu’à la fermeture de ce jeu.",
    ),
    (
        Key::ClipGameFolders,
        "Un dossier par jeu",
    ),
    (
        Key::ClipGameFoldersHelp,
        "Les clips prennent le nom de leur jeu. Ce choix les range aussi dans un dossier à ce nom.",
    ),
    (
        Key::ClipPrograms,
        "Programmes vus en plein écran",
    ),
    (
        Key::ClipProgramsHelp,
        "Corrigez un nom, ou coupez ce qui n’est pas un jeu. La liste reste sur cet ordinateur.",
    ),
    (
        Key::ClipProgramsNone,
        "Aucun pour l’instant. Ils apparaissent ici quand les clips sont activés.",
    ),
    (
        Key::ClipProgramName,
        "Nom de {program}",
    ),
    (
        Key::ClipProgramGame,
        "{program} est un jeu",
    ),
    (
        Key::ClipProgramForget,
        "Oublier",
    ),
    (
        Key::ClipProgramForgetName,
        "Oublier {program}",
    ),
    (
        Key::ClipProgramsNotKept,
        "La liste n’a pas pu être enregistrée.",
    ),
    (
        Key::ClipLimit,
        "Limiter l’espace pris par les clips",
    ),
    (
        Key::ClipOnDisk,
        "Garder les longs clips sur le disque",
    ),
    (
        Key::ClipOnDiskHelp,
        "Les derniers instants attendent dans un fichier du dossier du délai instantané au lieu de la mémoire\u{a0}: une durée de plusieurs minutes est gardée en entier. Le disque est écrit tant que les clips sont actifs. Le fichier est supprimé quand Open Record se ferme.",
    ),
    (
        Key::ClipOnDiskNow,
        "Le fichier occupe {size}\u{a0}Go pour l’instant.",
    ),
    (
        Key::ClipLimitHelp,
        "Après un avertissement, les clips les plus anciens vont dans la Corbeille, où ils occupent le disque tant que vous ne la videz pas. Les favoris restent et ne comptent pas.",
    ),
    (
        Key::ClipLimitField,
        "Espace pour les clips, en Go",
    ),
    (
        Key::ClipLimitFieldHelp,
        "Les clips enregistrés avant cette version ne comptent pas.",
    ),
    (
        Key::ClipLimitRange,
        "Saisissez un nombre entier de 1 à 100\u{a0}000.",
    ),
    (
        Key::ClipCanvases,
        "Canevas des clips",
    ),
    (
        Key::ClipCanvasesHelp,
        "Avec les deux, un clip fait deux fichiers, et les clips prennent deux fois plus de mémoire et un second encodeur. Le canevas mobile montre sa scène, jamais le jeu en plein écran.",
    ),
    (
        Key::ClipInBackground,
        "Continuer les clips une fois la fenêtre fermée",
    ),
    (
        Key::ClipInBackgroundHelp,
        "Tant que des clips sont prêts à être enregistrés, fermer la fenêtre la masque, sauf pendant un enregistrement ou un direct. L’icône près de l’horloge la rouvre ou quitte.",
    ),
    (
        Key::ClipWithSystem,
        "Démarrer avec Windows",
    ),
    (
        Key::ClipWithSystemHelp,
        "La fenêtre reste masquée si les clips continuent sans elle.",
    ),
    (
        Key::ClipWithSystemRefused,
        "Désactivé dans Windows. Réactivez-le dans Paramètres > Applications > Démarrage.",
    ),
    (
        Key::ClipWithSystemFailed,
        "Windows n’a pas permis ce changement.",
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
        "Garde les derniers instants en mémoire sans enregistrer. {shortcut} les enregistre.",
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
        "Commence un nouveau fichier à l’une des limites. Laissez les deux vides pour un seul fichier.",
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
