//! The French table of the Settings pages moved onto the catalog after
//! the Recording page. Same rules as `french.rs`: a no-break space before
//! `:`, `;`, `?` and `!`, typographic apostrophes. The names of pages and
//! buttons quoted in a sentence are the French ones, as the pages show
//! them.

use super::Key;

/// The keys of the other Settings pages with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // Settings: the rail and the categories.
    (Key::SettingsRail, "Catégories des paramètres"),
    (Key::CategoryGeneral, "Général"),
    (Key::CategoryGeneralSummary, "Langue, démarrage et notifications."),
    (Key::CategoryAppearance, "Apparence"),
    (
        Key::CategoryAppearanceSummary,
        "Thème, verre et canevas d’aperçu.",
    ),
    (Key::CategoryAccounts, "Comptes"),
    (
        Key::CategoryAccountsSummary,
        "Les comptes de plateformes auxquels vous vous connectez.",
    ),
    (Key::CategoryDestinations, "Destinations"),
    (
        Key::CategoryDestinationsSummary,
        "Où vous diffusez, avec les serveurs et les clés.",
    ),
    (Key::CategoryOutput, "Sortie"),
    (
        Key::CategoryOutputSummary,
        "Encodeurs, débit et images clés.",
    ),
    (
        Key::CategoryRecordingSummary,
        "Conteneurs, noms de fichiers, dossiers et découpage.",
    ),
    (Key::CategoryRecovery, "Récupération"),
    (Key::CategoryRecoverySummary, "Enregistrements inachevés et protection des enregistrements."),
    (Key::CategoryVideo, "Vidéo"),
    (Key::CategoryVideoSummary, "Canevas, résolutions et fréquences d’images."),
    (Key::CategoryAudio, "Audio"),
    (
        Key::CategoryAudioSummary,
        "Périphériques, pistes, routage et retour.",
    ),
    (Key::CategoryVirtualCamera, "Caméra virtuelle"),
    (
        Key::CategoryVirtualCameraSummary,
        "La webcam que les autres applications peuvent utiliser, et son nom.",
    ),
    (Key::CategoryHotkeys, "Raccourcis"),
    (
        Key::CategoryHotkeysSummary,
        "Raccourcis globaux et dans l’application.",
    ),
    (Key::CategoryAdvanced, "Avancé"),
    (
        Key::CategoryAdvancedSummary,
        "Cet ordinateur, sauvegarde des paramètres et ressources adaptatives.",
    ),
    (Key::CategoryPrivacy, "Confidentialité"),
    (Key::CategoryPrivacySummary, "Ce qui est envoyé, ce qui est conservé et la télémétrie."),
    (Key::CategoryUpdates, "Mises à jour"),
    (
        Key::CategoryUpdatesSummary,
        "La recherche d’une version plus récente d’Open Record.",
    ),
    // Settings > General.
    (Key::PageThisBuild, "Cette version"),
    (Key::PageVersion, "Open Record {version}"),
    (Key::GeneralAtStartup, "Au démarrage"),
    (
        Key::GeneralRecovery,
        "Open Record cherche les enregistrements interrompus et propose de les \
         réparer\u{a0}; la page Récupération indique ce qu’il a trouvé.",
    ),
    (
        Key::GeneralRecoveryOff,
        "Open Record ne cherche pas les enregistrements interrompus\u{a0}: cette \
         recherche est désactivée sur la page Récupération, qui permet de la lancer.",
    ),
    (
        Key::GeneralPrefsSaved,
        "L’apparence et les autres préférences sont lues dans votre dossier de paramètres.",
    ),
    (
        Key::GeneralPrefsMemory,
        "Les préférences ne sont pas enregistrées dans cette session\u{a0}; Open Record \
         démarre donc avec les réglages par défaut.",
    ),
    // Settings > Privacy.
    (Key::PrivacySent, "Envoyé depuis cet ordinateur"),
    (Key::PrivacyKept, "Conservé sur cet ordinateur"),
    (
        Key::PrivacyNoTelemetry,
        "Open Record n’envoie jamais ce que vous enregistrez, diffusez ou écrivez. Ce qu’il \
         envoie sur son fonctionnement est indiqué plus bas.",
    ),
    (
        Key::PrivacyUpdatesNever,
        "Cette version ne cherche jamais de mises à jour.",
    ),
    (
        Key::PrivacyUpdatesAtStartup,
        "Au démarrage, Open Record demande à GitHub la liste de ses versions, sans compte, \
         jeton ni identifiant. Les pages Général et Mises à jour le désactivent.",
    ),
    (
        Key::PrivacyUpdatesOnRequest,
        "Open Record ne cherche pas de mises à jour au démarrage\u{a0}; Rechercher \
         maintenant, sur la page Mises à jour, interroge GitHub une fois, sans compte, \
         jeton ni identifiant.",
    ),
    (
        Key::PrivacyInstaller,
        "Un programme d’installation n’est téléchargé que si vous appuyez sur Mettre à \
         jour.",
    ),
    (
        Key::PrivacyStreams,
        "Les diffusions ne partent que vers les chaînes que vous activez, ou vers votre \
         seul relais tant qu’il est activé, et seulement une fois le direct \
         lancé\u{a0}; une clé de stream n’est envoyée qu’à son propre serveur.",
    ),
    (
        Key::PrivacySources,
        "Les sources navigateur, les flux réseau et les sons du réseau se connectent \
         d’eux-mêmes à l’adresse qui leur a été donnée, y compris au démarrage \
         d’Open Record\u{a0}: une image tant que quelque chose l’affiche, un son tant qu’il \
         est dans le routage audio. Des scènes que vous importez peuvent en contenir.",
    ),
    (
        Key::PrivacyChat,
        "L’ouverture du chat établit une connexion aux serveurs de chat des chaînes que \
         vous avez activées, sans votre compte\u{a0}; les images des emotes ne sont lues \
         auprès de la plateforme qu’une fois que vous les activez.",
    ),
    (
        Key::PrivacyChatSignedIn,
        "L’ouverture du chat établit une connexion aux serveurs de chat des chaînes que \
         vous avez activées, avec le compte que vous avez connecté à une chaîne, s’il y \
         en a un\u{a0}; les images des emotes ne sont lues auprès de la plateforme \
         qu’une fois que vous les activez.",
    ),
    (
        Key::PrivacyStreamTitles,
        "Une fois le direct lancé, le titre et la catégorie enregistrés pour une \
         chaîne sont envoyés à sa plateforme, avec le compte connecté à cette chaîne.",
    ),
    (
        Key::PrivacySignIn,
        "Connecter, sur la page Comptes, ouvre la page de connexion de la plateforme \
         dans votre navigateur\u{a0}; Open Record demande ensuite son accès à cette \
         plateforme, et le renouvelle quand le chat ou un titre envoyé au lancement du \
         direct en a besoin.",
    ),
    (
        Key::PrivacyPlugins,
        "Un plugin que vous activez et qui s’exécute comme un programme a vos \
         droits\u{a0}: il peut utiliser le réseau, et Open Record ne contrôle pas ce \
         qu’il envoie. Un plugin qui s’exécute dans le bac à sable ne peut pas utiliser \
         le réseau.",
    ),
    (
        Key::PrivacyDestinationsSaved,
        "Les destinations sont enregistrées dans destinations.json, dans votre dossier \
         de paramètres, et les clés de stream dans le gestionnaire d’identifiants du \
         système.",
    ),
    (
        Key::PrivacySignInsSaved,
        "Les connexions de vos comptes sont conservées dans le gestionnaire \
         d’identifiants du système.",
    ),
    (
        Key::PrivacyUploadSaved,
        "Le débit montant et le relais sont enregistrés dans upload.json, dans votre \
         dossier de paramètres, et la clé du relais dans le gestionnaire d’identifiants \
         du système.",
    ),
    (
        Key::PrivacyDelayFile,
        "Tant que le délai instantané est actif, la diffusion retardée attend dans un \
         fichier, dans le dossier indiqué sur sa page\u{a0}; ce fichier est supprimé à \
         l’arrêt du délai.",
    ),
    (
        Key::PrivacyDestinationsMemory,
        "Les destinations et les clés de stream sont perdues à la fermeture d’Open Record.",
    ),
    (
        Key::PrivacyPrefsSaved,
        "Les préférences, comme l’apparence et le dossier des enregistrements, sont \
         enregistrées dans preferences.json, dans votre dossier de paramètres.",
    ),
    (
        Key::PrivacyPrefsMemory,
        "Les préférences sont oubliées à la fermeture d’Open Record.",
    ),
    (
        Key::PrivacyScenesSaved,
        "Les scènes sont enregistrées dans le dossier scene-collections, dans votre dossier de paramètres.",
    ),
    (
        Key::PrivacyScenesMemory,
        "Les scènes sont perdues à la fermeture d’Open Record.",
    ),
    (
        Key::PrivacyLayoutSaved,
        "La disposition de l’onglet Production est enregistrée dans workspace.json, dans \
         votre dossier de paramètres, sauf si ce fichier n’a pas pu être ouvert.",
    ),
    (
        Key::PrivacyRoutingSaved,
        "Le routage audio est enregistré dans audio-routing.json, dans votre dossier de \
         paramètres.",
    ),
    (
        Key::PrivacyRecordings,
        "Les enregistrements vont dans le dossier indiqué sur la page Enregistrement\u{a0}; \
         un journal de récupération est écrit à côté de chacun pour qu’un enregistrement \
         interrompu puisse être réparé.",
    ),
    (
        Key::PrivacyLibraryIndex,
        "La bibliothèque garde le nom, la taille et la durée des enregistrements qu’elle a \
         listés dans library.json, dans le dossier de données d’Open Record, pour s’ouvrir \
         plus vite.",
    ),
    (
        Key::PrivacyKeysHidden,
        "Les clés de stream restent masquées tant que vous n’appuyez pas sur Afficher, et \
         ne sont jamais copiées.",
    ),
    (
        Key::PrivacyNoLogFile,
        "Les journaux vont uniquement sur la sortie standard\u{a0}: Open Record n’écrit \
         aucun fichier journal.",
    ),
    (
        Key::PrivacyLater,
        "La conservation des données.",
    ),
    // Settings > Advanced.
    (
        Key::AdvancedFolderWindows,
        "Votre dossier de paramètres est %LOCALAPPDATA%\\OpenRecord\u{a0}; la variable \
         OPENRECORD_CONFIG_DIR le remplace.",
    ),
    (
        Key::AdvancedFolderMacos,
        "Votre dossier de paramètres est ~/Library/Application Support/OpenRecord\u{a0}; la \
         variable OPENRECORD_CONFIG_DIR le remplace.",
    ),
    (
        Key::AdvancedFolderXdg,
        "Votre dossier de paramètres est $XDG_CONFIG_HOME/openrecord, ou \
         ~/.config/openrecord\u{a0}; la variable OPENRECORD_CONFIG_DIR le remplace.",
    ),
    (
        Key::AdvancedLogs,
        "Les journaux vont sur la sortie standard. RUST_LOG fixe leur niveau\u{a0}: info, \
         et debug pour Open Record, quand elle n’est pas définie.",
    ),
    (
        Key::AdvancedNoConsole,
        "Une version publiée pour Windows n’a pas de console\u{a0}; ses journaux ne sont \
         donc pas affichés.",
    ),
    (
        Key::AdvancedChosen,
        "La capture et l’encodeur sont choisis pour cet ordinateur\u{a0}; la page \
         Sortie indique lesquels et contient les réglages de l’encodeur.",
    ),
    // Settings > Updates.
    (Key::UpdatesHow, "Comment arrivent les mises à jour"),
    (
        Key::UpdatesAsksGithub,
        "Open Record demande à GitHub la liste de ses versions. La requête ne porte ni \
         compte, ni jeton, ni identifiant.",
    ),
    (
        Key::UpdatesInstaller,
        "Mettre à jour télécharge le programme d’installation, compare son SHA-256 à \
         SHA256SUMS.txt de la même version, puis le lance. Open Record se ferme, et le \
         programme d’installation le rouvre.",
    ),
    (
        Key::UpdatesNotSigned,
        "Les versions ne sont pas encore signées\u{a0}: la somme de contrôle montre que le \
         fichier est celui que la version liste, pas qui l’a publié.",
    ),
    (
        Key::UpdatesTestBuilds,
        "Une version de test, comme 1.0.0-rc.1, n’est proposée qu’à qui en utilise déjà \
         une.",
    ),
    (
        Key::UpdatesNotWhileRecording,
        "Rien n’est installé pendant un enregistrement.",
    ),
    (
        Key::UpdatesDownloadPage,
        "Télécharger ouvre la page de la version\u{a0}; prenez-y la nouvelle version.",
    ),
    (
        Key::UpdatesNeverChecks,
        "Cette version ne cherche pas de mises à jour\u{a0}: c’est une version de \
         développement, ou son numéro n’est pas celui d’une publication.",
    ),
    (
        Key::UpdatesNotSaved,
        "Impossible d’enregistrer le réglage des mises à jour\u{a0}: {reason}.",
    ),
    (
        Key::UpdatesAtStartup,
        "Chercher les mises à jour au démarrage d’Open Record",
    ),
    (
        Key::UpdatesAtStartupName,
        "Chercher une version plus récente au démarrage d’Open Record",
    ),
    (
        Key::UpdatesAtStartupHelp,
        "Une fois par démarrage, en arrière-plan\u{a0}; une recherche sans réponse \
         n’affiche rien.",
    ),
    (Key::UpdatesCheckNow, "Rechercher maintenant"),
    (
        Key::UpdatesCheckNowName,
        "Chercher une version plus récente maintenant",
    ),
    (Key::UpdatesUpdate, "Mettre à jour"),
    (Key::UpdatesDownload, "Télécharger"),
    (
        Key::UpdatesUpdateName,
        "Mettre à jour vers Open Record {version}",
    ),
    (
        Key::UpdatesDownloadName,
        "Télécharger Open Record {version}",
    ),
    // Settings > Accounts.
    (Key::AccountsPlatforms, "Plateformes avec connexion"),
    (
        Key::AccountsNone,
        "Aucune plateforme ne propose encore de connexion.",
    ),
    (Key::AccountsUnavailable, "La connexion n’est pas encore disponible."),
    (
        Key::AccountsNoneSetUp,
        "Aucune plateforme n’est configurée pour la connexion\u{a0}: il faut une \
         application à vous sur la plateforme, indiquée dans oauth-providers.json, dans \
         votre dossier de paramètres.",
    ),
    (Key::AccountsConnect, "Connecter"),
    (Key::AccountsConnectName, "Connecter {platform}"),
    (Key::AccountsNotYet, "Connexion pas encore disponible"),
    (Key::AccountsUseKeyButton, "Utiliser une clé de stream"),
    (
        Key::AccountsUseKeyName,
        "Ajouter {platform} avec une clé de stream",
    ),
    (Key::AccountsSignInOnly, "Connexion uniquement"),
    (Key::AccountsKind, "{category} · {auth}"),
    (
        Key::AccountsBrowserNote,
        "Connecter ouvre la page de connexion de la plateforme dans votre navigateur. Le navigateur revient vers Open Record sur cet ordinateur uniquement, et la connexion est gardée dans le coffre d’identifiants du système.",
    ),
    (
        Key::AccountsNotSetUp,
        "La connexion n’est pas configurée pour cette plateforme",
    ),
    (
        Key::AccountsNoDestination,
        "Ajoutez une destination sur cette plateforme pour y connecter un compte.",
    ),
    (
        Key::AccountsWorking,
        "Vérification…",
    ),
    (
        Key::AccountsReadFailed,
        "Impossible de lire les destinations\u{a0}: {error}",
    ),
    (
        Key::AccountsLinked,
        "Compte connecté",
    ),
    (
        Key::AccountsLinkedScope,
        "Compte connecté, avec accès à {scope}",
    ),
    (
        Key::AccountsNotLinked,
        "Aucun compte connecté",
    ),
    (
        Key::AccountsWaiting,
        "En attente du navigateur\u{a0}: terminez la connexion là-bas.",
    ),
    (
        Key::AccountsCancelSignIn,
        "Annuler",
    ),
    (
        Key::AccountsCancelName,
        "Annuler la connexion de {channel}",
    ),
    (
        Key::AccountsConnectChannel,
        "Connecter un compte à {channel} sur {platform}",
    ),
    (
        Key::AccountsRefresh,
        "Actualiser",
    ),
    (
        Key::AccountsRefreshName,
        "Actualiser la connexion de {channel}",
    ),
    (
        Key::AccountsDisconnect,
        "Déconnecter",
    ),
    (
        Key::AccountsDisconnectName,
        "Déconnecter le compte de {channel} sur {platform}",
    ),
    (
        Key::AccountsRefreshed,
        "La plateforme accepte toujours cette connexion.",
    ),
    (
        Key::AccountsNotRenewable,
        "La plateforme n’a donné aucun moyen de renouveler cette connexion\u{a0}: le compte reste connecté jusqu’à son expiration ou la fermeture d’Open Record.",
    ),
    (
        Key::AccountsRelink,
        "La connexion a expiré ou a été révoquée\u{a0}: connectez-vous à nouveau.",
    ),
    (
        Key::AccountsRevoked,
        "Déconnecté\u{a0}: la plateforme a révoqué l’accès d’Open Record.",
    ),
    (
        Key::AccountsForgottenHere,
        "Déconnecté ici. Retirez aussi l’accès d’Open Record sur la page de {platform}.",
    ),
    (
        Key::AccountsSignInFailed,
        "La connexion n’a pas abouti\u{a0}: {error}",
    ),
    (
        Key::AccountsRefreshFailed,
        "Impossible d’actualiser la connexion\u{a0}: {error}",
    ),
    (
        Key::AccountsDisconnectFailed,
        "Impossible de déconnecter\u{a0}: {error}",
    ),
    (
        Key::AccountsReadLinkFailed,
        "Impossible de lire le compte\u{a0}: {error}",
    ),
    (
        Key::AccountsChannelAdded,
        "{channel} est prête\u{a0}: elle passera en direct avec votre prochain stream.",
    ),
    (
        Key::AccountsChannelUpdated,
        "{channel} était déjà là\u{a0}: sa clé de stream est à jour.",
    ),
    (
        Key::AccountsCannotStream,
        "{platform} n’autorise pas encore ce compte à passer en direct. Terminez la configuration du direct sur {platform}, puis reconnectez-vous.",
    ),
    (
        Key::AccountsNoChannel,
        "Ce compte n’a pas de chaîne sur {platform}. Créez-en une là-bas, puis reconnectez-vous.",
    ),
    (Key::AccountsKeyPages, "Plateformes avec une clé à copier"),
    (Key::AccountsOpenKeyPage, "Obtenir la clé"),
    (
        Key::AccountsOpenKeyPageName,
        "Obtenir la clé de stream {platform} dans le navigateur",
    ),
    (
        Key::AccountsTikTokKey,
        "TikTok ne donne pas de clé aux autres applications. Copiez le serveur et la clé depuis son LIVE Center, si votre compte a accès aux logiciels de streaming.",
    ),
    (
        Key::AccountsInstagramKey,
        "Instagram donne une nouvelle clé à chaque direct\u{a0}: sur instagram.com, choisissez Créer, puis Vidéo en direct.",
    ),
    // The platform catalog's words.
    (Key::PlatformGaming, "Jeux vidéo"),
    (Key::PlatformSocial, "Réseaux sociaux"),
    (Key::PlatformVideo, "Vidéo"),
    (Key::PlatformRegional, "Régional"),
    (Key::PlatformProfessional, "Professionnel"),
    (Key::PlatformSelfHosted, "Auto-hébergé"),
    (Key::AuthKeyOnly, "Clé de stream"),
    (Key::AuthEither, "Connexion ou clé de stream"),
    (
        Key::AuthOAuth,
        "Connexion uniquement\u{a0}: pas encore disponible",
    ),
    // Settings > Output, Recovery and the Audio page's facts.
    (
        Key::StatusNotWired,
        "Open Record a été lancé sans ses services\u{a0}; rien ne peut donc être lu.",
    ),
    (
        Key::StatusChosen,
        "Choisi pour cet ordinateur\u{a0}: {setup}",
    ),
    (
        Key::StatusRecordingRuns,
        "Un enregistrement est en cours\u{a0}; sa configuration s’affichera ici quand il \
         sera terminé.",
    ),
    (
        Key::StatusShared,
        "Le direct et l’enregistrement partagent une capture et un encodeur vidéo pour \
         chaque canevas.",
    ),
    (
        Key::StatusSeparate,
        "Le direct et l’enregistrement ont chacun leur capture et leur encodeur vidéo.",
    ),
    (Key::StatusNoInput, "Aucune entrée audio pour l’instant."),
    (Key::StatusInputs, "Entrées\u{a0}: {names}."),
    (
        Key::StatusSilent,
        "Muettes tant que leur type de capture n’existe pas\u{a0}: {names}.",
    ),
    (Key::StatusOneMix, "Une chaîne a son propre mix."),
    (Key::StatusMixes, "{count} chaînes ont leur propre mix."),
    (
        Key::StatusMixer,
        "Les faders, la coupure, le solo, le panoramique et les effets sont dans la console \
         de l’onglet Production.",
    ),
    (Key::StatusReadingRouting, "Lecture du routage audio."),
    (
        Key::StatusReadingSetup,
        "Lecture de ce avec quoi cet ordinateur peut enregistrer.",
    ),
    (
        Key::StatusNotScanned,
        "Open Record n’a pas encore cherché d’enregistrements inachevés.",
    ),
    (
        Key::StatusScanning,
        "Recherche d’enregistrements inachevés.",
    ),
    (
        Key::StatusScanFailed,
        "La dernière recherche d’enregistrements inachevés a échoué\u{a0}: {reason}.",
    ),
    (
        Key::StatusNoneFound,
        "Aucun enregistrement ne demande d’attention.",
    ),
    (
        Key::StatusOneFound,
        "Un enregistrement demande votre attention\u{a0}; l’avis en haut de la fenêtre \
         ouvre le rapport, sauf si vous l’avez masqué.",
    ),
    (
        Key::StatusManyFound,
        "Enregistrements qui demandent votre attention\u{a0}: {count}\u{a0}; l’avis en haut \
         de la fenêtre ouvre le rapport, sauf si vous l’avez masqué.",
    ),
    (
        Key::StatusRepairCopy,
        "Une réparation écrit une copie\u{a0}; l’original n’est supprimé qu’après votre \
         confirmation.",
    ),
    (
        Key::StatusReserve,
        "Pendant un enregistrement, {mib} Mio du disque sont gardés en réserve et rendus \
         avant un arrêt pour manque de place\u{a0}; les seuils sont sur la page \
         Enregistrement.",
    ),
    (
        Key::StatusRecoveryLater,
        "Un dossier à part pour les copies réparées, la durée pendant laquelle les \
         enregistrements écartés restent hors de la liste, et le choix de la réserve \
         disque.",
    ),
    (
        Key::RecoverySettingsScanSection,
        "Enregistrements inachevés",
    ),
    (Key::RecoverySettingsScanNow, "Chercher maintenant"),
    (
        Key::RecoverySettingsScanNowName,
        "Chercher maintenant les enregistrements inachevés",
    ),
    (
        Key::RecoverySettingsLookedNow,
        "Nouvelle recherche faite à l’instant.",
    ),
    (
        Key::RecoverySettingsScanRefused,
        "Impossible de chercher maintenant\u{a0}: {reason}.",
    ),
    (
        Key::RecoverySettingsAtStartup,
        "Chercher les enregistrements inachevés au démarrage",
    ),
    (
        Key::RecoverySettingsAtStartupHelp,
        "Désactivé, Open Record ne cherche que lorsque vous choisissez Chercher maintenant. \
         Un changement s’applique au prochain démarrage.",
    ),
    (
        Key::RecoverySettingsNotSaved,
        "Impossible d’enregistrer le réglage de récupération\u{a0}: {reason}.",
    ),
    (
        Key::RecoverySettingsKeptSafe,
        "Comment les enregistrements sont protégés",
    ),
    (
        Key::RecoverySettingsCopyPlace,
        "Une copie réparée est écrite à côté de son enregistrement, avec recovered ajouté à \
         son nom, comme dans clip.recovered.mp4.",
    ),
    (
        Key::RecoverySettingsNothingRemoved,
        "Rien n’est supprimé de lui-même\u{a0}: originaux, copies et enregistrements \
         écartés restent jusqu’à ce que vous les supprimiez.",
    ),
    (
        Key::RecoverySettingsDismissed,
        "Un enregistrement écarté reste sur le disque et revient dans la liste si lui ou son \
         journal change.",
    ),
    // Settings > Audio.
    (
        Key::AudioOutputsRun,
        "Ces réglages ne peuvent pas changer pendant un enregistrement ou une \
         diffusion\u{a0}: chacun garde les pistes et le mix de son début.",
    ),
    (
        Key::AudioTracksCaption,
        "Les pistes écrites dans chaque enregistrement, dans l’ordre du fichier, avec le \
         codec et le débit de chacune. MP4 et MOV prennent l’AAC, MP4 et WebM l’Opus, et \
         MKV les quatre. Le prochain enregistrement les utilise.",
    ),
    (
        Key::AudioStreamCaption,
        "Ce que portent les diffusions, sauf si une chaîne a son propre mix. La prochaine \
         diffusion l’utilise.",
    ),
    (
        Key::AudioDefaultCaption,
        "La piste qu’un lecteur choisit d’abord quand il ouvre un enregistrement.",
    ),
    (
        Key::AudioNoStreamMix,
        "Aucun mix n’est choisi pour les diffusions.",
    ),
    (Key::AudioMono, "Mono"),
    (Key::AudioStereo, "Stéréo"),
    (
        Key::AudioCannotStart,
        "{layout}. Enregistrée, mais un enregistrement ne peut pas démarrer\u{a0}: \
         {codec} ne prend pas cette disposition. Choisissez un autre codec ou une autre \
         disposition.",
    ),
    (
        Key::AudioRateRefused,
        "{layout}, enregistrée à {kbps} kbit/s, un débit que {codec} ne prend \
         pas\u{a0}: choisissez un débit avant d’enregistrer.",
    ),
    (
        Key::AudioLastTrack,
        "{layout}, enregistrée. Les enregistrements portent au moins une piste.",
    ),
    (Key::AudioRecorded, "{layout}, enregistrée."),
    (Key::AudioNotRecorded, "{layout}, non enregistrée."),
    (
        Key::AudioPending,
        "Pas encore appliqué\u{a0}: le routage audio a une autre modification qui n’est pas \
         valide ({issue}). Corrigez-la dans la console de l’onglet Production.",
    ),
    (
        Key::AudioPendingBare,
        "Pas encore appliqué\u{a0}: le routage audio n’est pas valide.",
    ),
    (
        Key::AudioEditFailed,
        "Impossible de modifier le routage audio\u{a0}: {reason}.",
    ),
    (Key::AudioRecordedTracks, "Pistes enregistrées"),
    (Key::AudioDefaultTrack, "Piste par défaut"),
    (Key::AudioKbps, "{kbps} kbit/s"),
    (Key::AudioUseKbps, "Utiliser {kbps} kbit/s"),
    (Key::AudioUseKbpsName, "Utiliser {kbps} kbit/s pour {track}"),
    (Key::AudioRecordName, "Enregistrer {track}"),
    (Key::AudioBitrateName, "Débit de {track}"),
    (Key::AudioCodecName, "Codec de {track}"),
    (
        Key::RecordingOpusNote,
        "Enregistrées en Opus\u{a0}: {tracks}. L’Opus reste proche de la source à un débit plus \
         bas que l’AAC. MP4, MKV et WebM le prennent, pas MOV, et certains logiciels de \
         montage et lecteurs ne le lisent pas dans un MP4.",
    ),
    (Key::AudioLayoutName, "Canaux de {track}"),
    (Key::AudioStreamMix, "Mix de diffusion"),
    (Key::AudioStreamsCarry, "Les diffusions portent {mix}."),
    (Key::AudioStreamName, "Diffuser {mix}"),
    (Key::AudioRoutingTitle, "Routage"),
    (
        Key::AudioMonitorFeedsTrack,
        "Le bus de retour {bus} l’alimente\u{a0}: le solo et le fader de retour changeraient \
         ce qu’elle enregistre.",
    ),
    (
        Key::AudioMonitorFeedsStream,
        "Le bus de retour {bus} alimente le mix de diffusion\u{a0}: le solo et le fader de \
         retour changeraient ce que portent les diffusions.",
    ),
    (
        Key::AudioMonitorFeedsVod,
        "Le bus de retour {bus} alimente la piste VOD\u{a0}: le solo et le fader de retour \
         changeraient ce qu’elle porte.",
    ),
    (
        Key::AudioMonitorFeedsChannel,
        "Le bus de retour {bus} alimente le mix propre d’une chaîne\u{a0}: le solo et le \
         fader de retour changeraient ce que porte cette chaîne.",
    ),
    (
        Key::AudioMonitorFeedsNamedTrack,
        "Le bus de retour {bus} alimente {track}\u{a0}: le solo et le fader de retour \
         changeraient ce qu’elle enregistre.",
    ),
    (Key::MatrixMute, "Couper"),
    (Key::MatrixUnmute, "Rétablir"),
    (Key::MatrixMuteName, "Couper le point de croisement"),
    (Key::MatrixUnmuteName, "Rétablir le point de croisement"),
    (Key::MatrixMuteHint, "M le coupe ou le rétablit."),
    // The update notice and the Updates page's status line.
    (
        Key::UpdateAvailable,
        "Open Record {version} est disponible.",
    ),
    (
        Key::UpdateInstalling,
        "Téléchargement et vérification d’Open Record {version}. Open Record se ferme au \
         lancement du programme d’installation.",
    ),
    (
        Key::UpdateDidNotStart,
        "La mise à jour n’a pas démarré\u{a0}: {reason}",
    ),
    (
        Key::UpdateWhileRecording,
        "un enregistrement est en cours. Arrêtez-le, puis mettez à jour.",
    ),
    (
        Key::UpdateWhileLive,
        "un direct est en cours. Terminez-le, puis mettez à jour.",
    ),
    (
        Key::UpdateEndedEarly,
        "le programme d’installation s’est arrêté sans remplacer Open Record. La demande \
         d’autorisation de Windows a peut-être été refusée.",
    ),
    (
        Key::UpdateUnchecked,
        "Pas de recherche depuis le démarrage d’Open Record.",
    ),
    (Key::UpdateChecking, "Recherche d’une version plus récente."),
    (Key::UpdateUpToDate, "Open Record est à jour."),
    (
        Key::UpdateDownloading,
        "Téléchargement et vérification d’Open Record {version}.",
    ),
    (
        Key::UpdateCheckFailed,
        "La recherche a échoué\u{a0}: {reason}",
    ),
    (
        Key::UpdateInstallName,
        "Télécharger et vérifier le programme d’installation\u{a0}; Open Record se ferme \
         puis se rouvre",
    ),
    (
        Key::UpdatePageName,
        "Ouvrir la page de la version pour télécharger la mise à jour",
    ),
    (Key::UpdateNotesName, "Ouvrir les notes de version"),
    (Key::UpdateWhatsNew, "Nouveautés"),
    (
        Key::UpdateHideName,
        "Masquer jusqu’au prochain démarrage d’Open Record",
    ),
    (Key::UpdateHide, "Masquer"),
    // The question at startup.
    (
        Key::UpdateAskTitle,
        "Open Record {version} est disponible",
    ),
    (
        Key::UpdateAskInstall,
        "L’installer maintenant\u{a0}? Open Record se ferme, puis se rouvre tout seul.",
    ),
    (
        Key::UpdateAskDownload,
        "Cette copie ne peut pas se remplacer elle-même\u{a0}: Oui ouvre la page où télécharger la nouvelle version.",
    ),
    (Key::UpdateYesInstall, "Oui, installer"),
    (Key::UpdateYesDownload, "Oui, ouvrir la page"),
    (Key::UpdateNo, "Non"),
    (Key::UpdateStepDownload, "Téléchargement"),
    (Key::UpdateDownloadTitle, "Téléchargement d’Open Record {version}"),
    (Key::UpdateDownloadHelp, "Open Record se ferme ensuite, puis se rouvre tout seul."),
    (Key::UpdatePercent, "{percent}\u{a0}%"),
    (Key::UpdateFailedTitle, "La mise à jour n’a pas démarré"),
    // Settings > Virtual camera.
    (
        Key::CameraNameHelp,
        "Les autres applications affichent la caméra sous ce nom. Une caméra allumée \
         redémarre pour prendre le nouveau.",
    ),
    (Key::CameraChecking, "Vérification de la caméra…"),
    (Key::CameraInstalled, "Installée."),
    (Key::CameraInstalledOn, "Installée. La caméra est allumée."),
    (
        Key::CameraInstallHint,
        "Appuyez sur Caméra virtuelle dans Production pour l’installer.",
    ),
    (
        Key::CameraNoComponent,
        "Cette version d’Open Record n’a pas de composant caméra.",
    ),
    (
        Key::CameraRemoveQuestion,
        "Supprimer le composant caméra\u{a0}? Les applications perdront la caméra, et \
         Windows demandera l’autorisation.",
    ),
    (Key::CameraRemoved, "Le composant caméra a été supprimé."),
    (Key::CameraSaved, "Enregistré."),
    (
        Key::CameraRestarted,
        "Enregistré. La caméra a redémarré sous le nouveau nom.",
    ),
    (Key::CameraNameField, "Nom de la caméra"),
    (Key::CameraNameSection, "Nom"),
    (Key::CameraSaving, "Enregistrement…"),
    (Key::CameraComponent, "Composant"),
    (Key::CameraRemoving, "Suppression…"),
    (Key::CameraRemove, "Supprimer le composant caméra"),
    (Key::CameraKeep, "Garder"),
    (Key::CameraRemoveConfirm, "Supprimer"),
    // Settings > Video.
    (Key::VideoNotPixels, "Saisissez un nombre entier de pixels."),
    (Key::VideoTooSmall, "Utilisez 128 px ou plus."),
    (Key::VideoTooLarge, "Utilisez 8192 px ou moins."),
    (
        Key::VideoOdd,
        "Utilisez un nombre pair\u{a0}: les encodeurs vidéo l’exigent.",
    ),
    (
        Key::VideoTooManyPixels,
        "Utilisez au plus 7680 × 4320 pixels en tout.",
    ),
    (
        Key::VideoNotWide,
        "Un canevas PC est plus large que haut. Choisissez une forme pour cette taille.",
    ),
    (
        Key::VideoNotTall,
        "Un canevas Mobile est plus haut que large. Choisissez une forme pour cette taille.",
    ),
    (
        Key::VideoNotSquare,
        "Un canevas carré est aussi large que haut. Choisissez une forme pour cette taille.",
    ),
    (
        Key::VideoNotARate,
        "Saisissez une fréquence comme 30, 59.94 ou 30000/1001.",
    ),
    (
        Key::VideoRateOutOfRange,
        "Utilisez de 1 à 240 images par seconde.",
    ),
    (
        Key::VideoRateDenominator,
        "Utilisez une fraction dont le dénominateur vaut 1001 au plus.",
    ),
    (Key::VideoSizeHelp, "De 128 à 8192 px, pair."),
    (Key::VideoRateHelp, "Images par seconde, comme 30 ou 59.94."),
    (Key::VideoReading, "Lecture des canevas…"),
    (
        Key::VideoCanvasesDrawnSmall,
        "L’enregistrement et le direct dessinent ces canevas dès que la scène à \
         l’antenne contient une source\u{a0}; un changement s’applique à leur prochain \
         démarrage. L’encodeur logiciel de cet ordinateur les reçoit réduits\u{a0}: \
         640×360 pour un canevas de 1920×1080, 30 images par seconde au plus.",
    ),
    (
        Key::VideoCanvasesDrawn,
        "L’enregistrement et le direct dessinent ces canevas dès que la scène à \
         l’antenne contient une source\u{a0}; un changement s’applique à leur prochain \
         démarrage.",
    ),
    (
        Key::VideoCanvasesNotDrawn,
        "Sur cet ordinateur, l’enregistrement et le direct utilisent l’encodeur \
         logiciel\u{a0}: ils capturent l’écran principal et ne dessinent pas ces \
         canevas.",
    ),
    (
        Key::VideoUsedAtStart,
        "L’enregistrement et le direct dessinent ces canevas, lus à chaque démarrage\u{a0}; \
         sans encodeur H.264, l’encodeur logiciel AV1 les reçoit réduits.",
    ),
    (Key::VideoPcOnly, "PC seul"),
    (Key::VideoMobileOnly, "Mobile seul"),
    (Key::VideoDual, "PC et Mobile"),
    (Key::VideoCustom, "Personnalisé"),
    (Key::VideoCustomSize, "Taille personnalisée"),
    (Key::VideoSummary, "{width} × {height}, {shape}, {rate} i/s"),
    (
        Key::VideoSummaryCustom,
        "{width} × {height}, taille personnalisée, {rate} i/s",
    ),
    (Key::VideoTooMany, "Un profil a au plus {count} canevas."),
    (Key::VideoNoneEnabled, "Au moins un canevas reste allumé."),
    (Key::VideoEmpty, "Il faut au moins un canevas."),
    (Key::VideoCanvasName, "Canevas {number}"),
    (Key::VideoCanvas, "Canevas"),
    (Key::VideoSaved, "Enregistré."),
    (
        Key::VideoNotSaved,
        "Impossible d’enregistrer les canevas\u{a0}: {reason}.",
    ),
    (Key::VideoWidthName, "Largeur de {name} en pixels"),
    (Key::VideoHeightName, "Hauteur de {name} en pixels"),
    (Key::VideoRateName, "Fréquence d’images de {name}"),
    (
        Key::VideoColour,
        "Chaque canevas est dessiné en SDR. Rec. 709 est la couleur attendue par les lecteurs \
         et les plateformes\u{a0}; n’en choisissez une autre que pour un outil qui la demande.",
    ),
    (Key::VideoColourChoice, "Couleur"),
    (Key::VideoShapeChoice, "Format"),
    (Key::VideoColourName, "Couleur de {name}"),
    (Key::VideoRec709, "Rec. 709"),
    (Key::VideoRec709Full, "Rec. 709, plage complète"),
    (Key::VideoRec601, "Rec. 601"),
    (Key::VideoRec601Full, "Rec. 601, plage complète"),
    (Key::VideoCanvases, "Canevas"),
    (Key::VideoAdd, "Ajouter un canevas"),
    (Key::VideoUseDefaults, "Valeurs par défaut"),
    (
        Key::VideoCustomCaption,
        "Allumez les canevas un par un, ajoutez-en ou retirez-en.",
    ),
    (
        Key::VideoSetupCaption,
        "Les canevas qui tournent. Un canevas éteint garde ses réglages.",
    ),
    (Key::VideoApply, "Appliquer"),
    (Key::VideoWidth, "Largeur"),
    (Key::VideoHeight, "Hauteur"),
    (Key::VideoRate, "Fréquence d’images"),
    (Key::VideoOnName, "{name} allumé"),
    (Key::VideoRemove, "Retirer"),
];
