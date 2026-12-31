//! The French table of the sentences the services say through their ports (ADR-0294).

use super::Key;

/// The keys of the sentences the services say through their ports with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // What this build or this system lacks.
    (
        Key::ServiceImportingAndExportingScenesIsNot,
        "L’import et l’export des scènes ne sont pas disponibles dans cette version.",
    ),
    (
        Key::ServiceTheProgramViewIsNotAvailable,
        "La vue Programme n’est pas disponible dans cette version.",
    ),
    (
        Key::ServiceThePreviewIsNotAvailableIn,
        "L’aperçu n’est pas disponible dans cette version.",
    ),
    (
        Key::ServiceTheVirtualCameraIsNotAvailable,
        "La caméra virtuelle n’est pas encore disponible dans cette version.",
    ),
    (
        Key::ServiceTheDisplaysCannotBePicturedIn,
        "Cette version ne peut pas montrer d’image des écrans.",
    ),
    (
        Key::ServiceRecordingIsNotAvailableInThis,
        "L’enregistrement n’est pas disponible dans cette version.",
    ),
    (
        Key::ServiceStreamingIsNotAvailableInThis,
        "La diffusion n’est pas disponible dans cette version.",
    ),
    (
        Key::ServiceRecoveryIsNotAvailableInThis,
        "La récupération n’est pas disponible dans cette version.",
    ),
    (
        Key::ServiceAudioIsNotAvailableInThis,
        "L’audio n’est pas disponible dans cette version.",
    ),
    (
        Key::ServiceProjectorsAreNotAvailableInThis,
        "Les projecteurs ne sont pas disponibles dans cette version.",
    ),
    (
        Key::ServiceEffectPresetsCannotBeExportedOr,
        "Les préréglages d’effets ne peuvent être ni exportés ni importés dans cette version.",
    ),
    (
        Key::ServiceChoosingARecordingsFolderIsNot,
        "Le choix du dossier des enregistrements n’est pas disponible dans cette version.",
    ),
    (
        Key::ServiceSettingsAreNotSavedInThis,
        "Les paramètres ne sont pas enregistrés dans cette session\u{a0}: ils ne peuvent être \
         ni exportés, ni importés, ni réinitialisés.",
    ),
    (
        Key::ServiceNoStreamRunsSetADelay,
        "Aucune diffusion en cours\u{a0}: choisissez un délai avant de passer en direct pour la protéger dès le début.",
    ),
    (
        Key::ServiceTheDelayNeedsMoreThanItsLimitOnDisk,
        "Le délai demande {needed}\u{a0}Go sur le disque, plus que sa limite de {most}\u{a0}Go\u{a0}: choisissez un délai plus court ou relevez la limite sur la page Délai instantané des paramètres.",
    ),
    (
        Key::ServiceTheDelayNeedsMoreThanItsLimitOfMemory,
        "Le délai demande {needed}\u{a0}Mo de mémoire, plus que sa limite de {most}\u{a0}Mo\u{a0}: choisissez un délai plus court, relevez la limite ou gardez-le sur le disque sur la page Délai instantané des paramètres.",
    ),
    (
        Key::ServiceDisplayCaptureIsNotAvailableOn,
        "La capture d’écran n’est pas encore disponible sur ce système.",
    ),
    (
        Key::ServiceRecordingIsNotAvailableOnThis,
        "L’enregistrement n’est pas encore disponible sur ce système.",
    ),
    (
        Key::ServiceThisBuildRecordsThePcCanvas,
        "Cette version n’enregistre que le canevas PC.",
    ),
    (
        Key::ServiceThisBuildRecordsEveryAudioTrack,
        "Cette version enregistre toutes les pistes audio\u{a0}; choisissez Toutes les pistes \
         sur la page Enregistrement.",
    ),
    (
        Key::ServiceThisEncoderRecordsThePcCanvas,
        "Cet encodeur n’enregistre que le canevas PC.",
    ),
    (
        Key::ServiceThisEncoderRecordsMp4Only,
        "Cet encodeur n’enregistre qu’en MP4.",
    ),
    (
        Key::ServiceThisCannotBeDoneHere,
        "ce n’est pas possible ici",
    ),
    (
        Key::ServiceNotImplementedOnThisPlatform,
        "pas encore disponible sur ce système\u{a0}: {what}",
    ),
    (
        Key::ServiceStorageFailed,
        "l’enregistrement a échoué\u{a0}: {error}",
    ),
    (
        Key::ServiceCouldNotReadTheSavedAppearance,
        "L’apparence enregistrée n’a pas pu être lue, les réglages par défaut sont donc \
         utilisés\u{a0}: {error}.",
    ),
    (Key::ServiceOperationCancelled, "l’opération a été annulée"),
    // The recorder.
    (
        Key::ServiceDisplayCaptureNeedsANewerWindows,
        "La capture d’écran demande une version plus récente de Windows.",
    ),
    (
        Key::ServiceARecordingThreadFailed,
        "L’enregistrement s’est interrompu à cause d’une panne interne.",
    ),
    (
        Key::ServiceTheRecordingHasNotStartedYet,
        "L’enregistrement n’a pas encore commencé\u{a0}; réessayez dans un instant.",
    ),
    (
        Key::ServiceTheRecordingCouldNotResume,
        "L’enregistrement n’a pas pu reprendre.",
    ),
    (Key::ServiceNoDisplayToRecord, "Aucun écran à enregistrer."),
    (
        Key::ServiceTheCanvasCouldNotBeMade,
        "Le canevas n’a pas pu être créé.",
    ),
    (
        Key::ServiceTheFolderMayNotBeWritten,
        "Le dossier n’est pas accessible en écriture.",
    ),
    (Key::ServiceTheDiskIsFull, "Le disque est plein."),
    (
        Key::ServiceTheFileCouldNotBeCreated,
        "Le fichier n’a pas pu être créé.",
    ),
    (
        Key::ServiceTheDisplayCaptureFailed,
        "La capture de l’écran s’est interrompue.",
    ),
    (
        Key::ServiceTheEncoderCouldNotStart,
        "L’encodeur n’a pas pu démarrer.",
    ),
    (
        Key::ServiceOneEncoderMoreCouldNotStart,
        "L’encodeur n’a pas pu démarrer\u{a0}: fermez les autres applications qui enregistrent \
         ou diffusent, ou éteignez un canevas dont vous n’avez pas besoin, puis réessayez.",
    ),
    (
        Key::ServiceTheEncoderCouldNotOpen,
        "L’encodeur n’a pas pu s’ouvrir.",
    ),
    (
        Key::ServiceTheFileCouldNotBeWritten,
        "Le fichier n’a pas pu être écrit.",
    ),
    (
        Key::ServiceTheThreadsCouldNotStart,
        "Les tâches internes n’ont pas pu démarrer.",
    ),
    (
        Key::ServiceTheSettingsAreNotValid,
        "Les réglages ne sont pas corrects.",
    ),
    (
        Key::ServiceTheNameHasAnotherFileType,
        "Le nom porte un autre type de fichier.",
    ),
    (
        Key::ServicePrimaryDisplayAtFps,
        "Écran principal, {size} à {fps}\u{a0}images/s, {codec} ({encoder}).",
    ),
    (
        Key::ServiceTheActiveSceneAtFps,
        "La scène active, {size} à {fps}\u{a0}images/s, {codec} ({encoder}).",
    ),
    (Key::ServiceSoftware, "logiciel"),
    (
        Key::ServiceCannotHoldSound,
        "{container} n’accepte pas le son {codec}.",
    ),
    (
        Key::ServiceCannotHoldVideo,
        "{container} n’accepte pas la vidéo {codec}.",
    ),
    (
        Key::ServiceTheRecordingCouldNotStart,
        "L’enregistrement n’a pas pu démarrer.",
    ),
    (
        Key::ServicePauseIsNotAvailableWhileLive,
        "La pause n’est pas disponible pendant un direct.",
    ),
    (
        Key::ServiceTheSceneShowsNothingTheRecording,
        "La scène ne montre rien\u{a0}: l’enregistrement est noir.",
    ),
    (
        Key::ServiceNoSourceOfTheSceneIs,
        "Aucune source de la scène n’est encore dessinée\u{a0}: l’enregistrement est noir.",
    ),
    (
        Key::ServiceTheVendorsEncoderGaveWayToMicrosofts,
        "L’encodeur de la carte graphique {vendor} ne s’est pas ouvert\u{a0}: l’encodeur H.264 logiciel le remplace.",
    ),
    (
        Key::ServiceTheVendorsEncoderGaveWayToAv1,
        "L’encodeur de la carte graphique {vendor} ne s’est pas ouvert\u{a0}: l’encodeur AV1 logiciel le remplace.",
    ),
    (Key::ServiceTheChosenCardIsNotThere, "La carte graphique choisie dans les paramètres est absente\u{a0}: le choix automatique la remplace."),
    (
        Key::ServiceTheCardsEncoderGaveWayToMicrosofts,
        "L’encodeur de la carte graphique ne s’est pas ouvert\u{a0}: l’encodeur H.264 logiciel le remplace.",
    ),
    (
        Key::ServiceTheCardsEncoderGaveWayToAv1,
        "L’encodeur de la carte graphique ne s’est pas ouvert\u{a0}: l’encodeur AV1 logiciel le remplace.",
    ),
    (
        Key::ServiceMicrosoftsEncoderGaveWayToAv1,
        "L’encodeur H.264 logiciel ne s’est pas ouvert\u{a0}: l’encodeur AV1 logiciel le remplace.",
    ),
    (
        Key::ServiceRecordingOnTheStreamEncoderThe,
        "Enregistrement sur l’encodeur du stream\u{a0}: le fichier reçoit les paquets diffusés.",
    ),
    (
        Key::ServiceRecordingInVp9OnAnEncoder,
        "Enregistrement en VP9 sur son propre encodeur.",
    ),
    (
        Key::ServiceVp9HasNoWorkingEncoderOn,
        "Aucun encodeur VP9 ne fonctionne sur cet ordinateur\u{a0}: enregistrement dans le codec habituel.",
    ),
    (
        Key::ServiceNoVp9EncoderWorksHere,
        "Aucun encodeur VP9 ne marche ici.",
    ),
    (
        Key::ServiceRecordingInAv1OnAnEncoder,
        "Enregistrement en AV1 sur son propre encodeur.",
    ),
    (
        Key::ServiceAv1HasNoWorkingEncoderOn,
        "Aucun encodeur AV1 ne fonctionne sur cet ordinateur\u{a0}: enregistrement dans le codec habituel.",
    ),
    (
        Key::ServiceNoAv1EncoderWorksHere,
        "Aucun encodeur AV1 ne marche ici.",
    ),
    (
        Key::ServiceNoSceneIsOnAirOn,
        "Aucune scène n’est à l’antenne sur ce canevas\u{a0}: ajoutez d’abord une scène.",
    ),
    (
        Key::ServiceTheEncoderRefusesASetting,
        "L’encodeur refuse un réglage.",
    ),
    (
        Key::Service1SourceOfTheSceneIs,
        "1\u{a0}source de la scène n’est pas dessinée.",
    ),
    (
        Key::ServiceSourcesOfTheSceneAreNot,
        "{count}\u{a0}sources de la scène ne sont pas dessinées.",
    ),
    (
        Key::ServiceRecordingWithoutSoundNoAudioOn,
        "Enregistrement sans son\u{a0}: pas d’audio sur ce système.",
    ),
    (
        Key::ServiceRecordingWithoutSoundAudioDidNot,
        "Enregistrement sans son\u{a0}: l’audio n’a pas démarré.",
    ),
    (
        Key::ServiceRecordingWithoutSoundAudioIsStill,
        "Enregistrement sans son\u{a0}: l’audio démarre encore.",
    ),
    (
        Key::ServiceRecordingWithoutSoundAudioHasStopped,
        "Enregistrement sans son\u{a0}: l’audio s’est arrêté.",
    ),
    (
        Key::ServiceRecordingWithoutSoundTheRoutingIs,
        "Enregistrement sans son\u{a0}: le routage n’est pas correct.",
    ),
    (
        Key::ServiceRecordingWithoutSoundTheTracksFailed,
        "Enregistrement sans son\u{a0}: les pistes n’ont pas pu être mixées.",
    ),
    (
        Key::ServiceARecordingIsAlreadyStartingRunning,
        "un enregistrement démarre, tourne ou s’arrête déjà",
    ),
    (
        Key::ServiceNothingIsBeingRecorded,
        "rien n’est en cours d’enregistrement",
    ),
    (Key::ServiceTheFileAlreadyExists, "le fichier existe déjà"),
    (
        Key::ServiceThisRecordingCannotBePaused,
        "Cet enregistrement ne peut pas être mis en pause.",
    ),
    (
        Key::ServiceTheRecordingEndedWithAnError,
        "L’enregistrement s’est terminé sur une panne\u{a0}; le fichier a été gardé.",
    ),
    (
        Key::ServiceNothingWasRecordedStopped,
        "Rien n’a été enregistré\u{a0}: arrêté avant la première image.",
    ),
    (
        Key::ServiceEveryNameIsTakenTryAgain,
        "Tous les noms sont pris\u{a0}; réessayez.",
    ),
    (
        Key::ServiceTheCanvasIsNotRecorded,
        "Le canevas {name} n’est pas enregistré\u{a0}: {error}",
    ),
    (
        Key::ServiceCouldNotStartRecording,
        "Impossible de démarrer l’enregistrement\u{a0}: {error}",
    ),
    (
        Key::ServiceCouldNotStopRecording,
        "Impossible d’arrêter l’enregistrement\u{a0}: {reason}",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseItsFile,
        "L’enregistrement s’est arrêté car son fichier n’a pas pu être écrit.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseItsFileCould,
        "L’enregistrement s’est arrêté car son fichier n’a pas pu être écrit\u{a0}; ce qui \
         était enregistré a été gardé.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseItsDisk,
        "L’enregistrement s’est arrêté car son disque n’acceptait plus de données, pour que le \
         stream continue\u{a0}; ce qui était enregistré a été gardé.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseTheCapture,
        "L’enregistrement s’est arrêté car la capture ou l’encodeur est tombé en panne\u{a0}; \
         ce qui était enregistré a été gardé.",
    ),
    (
        Key::ServiceTheRecordingHasNoFrameYet,
        "l’enregistrement n’a pas encore d’image",
    ),
    (
        Key::ServiceTheRecordingIsPausedAlready,
        "l’enregistrement est déjà en pause",
    ),
    (
        Key::ServiceTheRecordingIsNotPaused,
        "l’enregistrement n’est pas en pause",
    ),
    (
        Key::ServiceTheTimeCannotBePlacedOn,
        "ce moment ne tombe sur aucune image",
    ),
    (
        Key::ServiceTheRecordingFolderIsNotKnown,
        "Le dossier de l’enregistrement n’est pas connu.",
    ),
    // Going live.
    (
        Key::ServiceTheChannelsCouldNotBeRead,
        "Les chaînes n’ont pas pu être lues.",
    ),
    (
        Key::ServiceTheStreamCouldNotStart,
        "Le stream n’a pas pu démarrer.",
    ),
    (
        Key::ServiceResumeTheRecordingBeforeGoingLive,
        "Reprenez l’enregistrement avant de passer en direct.",
    ),
    (
        Key::ServiceTheChannelCouldNotBeConnected,
        "La chaîne n’a pas pu être reconnectée.",
    ),
    (
        Key::ServiceTheRelaySettingsCouldNotBe,
        "Les réglages du relais n’ont pas pu être lus.",
    ),
    (
        Key::ServiceThatChannelIsAlreadyOn,
        "Cette chaîne est déjà allumée.",
    ),
    (
        Key::ServiceThatChannelIsNotPartOf,
        "Cette chaîne ne fait pas partie de ce stream\u{a0}; elle le rejoindra au prochain \
         direct.",
    ),
    (
        Key::ServiceTheChannelCouldNotBeStopped,
        "La chaîne n’a pas pu être arrêtée\u{a0}: terminez le stream pour l’arrêter.",
    ),
    (
        Key::ServiceTheStreamGoesThroughYourRelay,
        "Le stream passe par votre relais\u{a0}: allumez ou éteignez ses chaînes là-bas.",
    ),
    (
        Key::ServiceCouldNotGoLive,
        "Impossible de passer en direct\u{a0}: {error}",
    ),
    (
        Key::ServiceAStreamIsAlreadyStartingRunning,
        "un stream démarre, tourne ou s’arrête déjà",
    ),
    (Key::ServiceNoStreamIsRunning, "aucun stream ne tourne"),
    (
        Key::ServiceTurnOnAChannelFirst,
        "Allumez d’abord une chaîne.",
    ),
    (Key::ServiceAddASceneFirst, "Ajoutez d’abord une scène."),
    (
        Key::ServiceThatChannelHasNotFailed,
        "Cette chaîne n’est pas en échec.",
    ),
    (
        Key::ServiceThisStreamCannotStopOrStart,
        "Ce stream ne peut pas arrêter ni démarrer une seule chaîne.",
    ),
    (
        Key::ServiceTheStreamStoppedBecauseTheCapture,
        "Le stream s’est arrêté car la capture ou l’encodeur est tombé en panne.",
    ),
    (
        Key::ServiceTheCanvasCannotStream,
        "Le canevas {name} ne peut pas être diffusé\u{a0}: {reason}.",
    ),
    (
        Key::ServiceItsStreamCouldNotStart,
        "son stream n’a pas pu démarrer",
    ),
    (
        Key::ServiceTheChosenCanvasNoLongerExists,
        "le canevas choisi n’existe plus",
    ),
    (
        Key::ServiceTheChosenCanvasIsTurnedOff,
        "le canevas choisi est éteint dans Paramètres > Vidéo",
    ),
    (
        Key::ServiceThisBuildComposesOneCanvasOnly,
        "cette version ne compose qu’un canevas",
    ),
    (
        Key::ServiceTheCanvasesCouldNotBeRead,
        "les canevas n’ont pas pu être lus",
    ),
    (Key::ServiceTooManyCanvases, "trop de canevas"),
    (
        Key::ServiceThisEncoderCannotChangeItsBitrate,
        "Cet encodeur ne peut pas changer de débit pendant qu’il enregistre\u{a0}: il ne peut \
         pas diffuser en même temps.",
    ),
    (
        Key::ServiceTheEncoderCouldNotChangeIts,
        "L’encodeur n’a pas pu changer de débit.",
    ),
    (
        Key::ServiceTheProgramPipelineHasEnded,
        "Le programme s’est arrêté.",
    ),
    (
        Key::ServiceTheProgramPipelineEnded,
        "le programme s’est arrêté",
    ),
    (
        Key::ServiceARecordingIsAlreadyRunning,
        "un enregistrement tourne déjà",
    ),
    (Key::ServiceAStreamIsAlreadyRunning, "un stream tourne déjà"),
    (
        Key::ServiceARecordingCannotPauseWhileLive,
        "un enregistrement ne peut pas être mis en pause pendant un direct",
    ),
    (
        Key::ServiceTheRecordingIsPaused,
        "l’enregistrement est en pause",
    ),
    // Instant Delay.
    (
        Key::ServiceTheDelayIsFixedWhileThe,
        "Le délai est fixe pendant le stream\u{a0}: arrêtez le stream pour le changer.",
    ),
    (
        Key::ServiceTheStreamStartedWithoutADelay,
        "Le stream a démarré sans délai\u{a0}: arrêtez-le, réglez le délai, puis relancez le \
         direct.",
    ),
    (
        Key::ServiceEmergencyProtectionHoldsEveryChannelBack,
        "La protection d’urgence retient toutes les chaînes\u{a0}: revenez d’abord au direct ou \
         réglez un délai pour toutes.",
    ),
    (
        Key::ServiceYourRelayGivesAllItsChannels,
        "Votre relais donne le même délai à toutes ses chaînes\u{a0}: réglez-le pour toutes.",
    ),
    (
        Key::ServiceThisChannelIsFinishingWhatIt,
        "Cette chaîne termine ce qu’elle retient\u{a0}: son délai ne peut plus changer.",
    ),
    (
        Key::ServiceThisChannelIsNoLongerIn,
        "Cette chaîne n’est plus dans votre liste.",
    ),
    (
        Key::ServiceTooManyChannelsToGiveEach,
        "Trop de chaînes pour donner à chacune son propre délai.",
    ),
    (
        Key::ServiceTheDelaySettingCouldNotBe,
        "Le réglage du délai n’a pas pu être lu ou enregistré.",
    ),
    (
        Key::ServiceTheStorageSettingsOfTheDelay,
        "Les réglages de stockage du délai n’ont pas pu être lus.",
    ),
    (
        Key::ServiceTheStreamEndedBecauseEveryChannel,
        "Le stream s’est arrêté car toutes les chaînes étaient en échec.",
    ),
    (
        Key::ServiceThisStreamIsNotDelayed,
        "Ce stream n’a pas de délai.",
    ),
    (
        Key::ServiceTheStreamIsStartingChangeThe,
        "Le stream démarre\u{a0}: changez le délai une fois qu’il tourne.",
    ),
    (
        Key::ServiceThisStreamCannotBeDelayedWhile,
        "Ce stream ne peut pas être retardé pendant qu’il tourne\u{a0}: arrêtez-le, réglez le \
         délai, puis relancez le direct.",
    ),
    (
        Key::ServiceTheStreamIsFinishingWhatIt,
        "Le stream termine ce qu’il retient\u{a0}: le délai ne peut plus changer.",
    ),
    (
        Key::ServiceTheDelayCouldNotStart,
        "Le délai n’a pas pu démarrer.",
    ),
    (
        Key::ServiceNoFolderCanHoldTheDelay,
        "Aucun dossier ne peut contenir le délai\u{a0}: choisissez-en un sur la page Délai \
         instantané des paramètres.",
    ),
    (
        Key::ServiceTheFolderForTheDelayCould,
        "Le dossier du délai n’a pas pu être lu.",
    ),
    (
        Key::ServiceTheDelayNeedsGbOnDisk,
        "Le délai demande {needed}\u{a0}Go sur le disque et {available}\u{a0}Go sont \
         libres\u{a0}: choisissez un délai plus court ou un autre dossier sur la page Délai \
         instantané des paramètres.",
    ),
    (
        Key::ServiceTheDelayIsTooLongFor,
        "Le délai est trop long pour son fichier.",
    ),
    (
        Key::ServiceMarksAreForADelayedStream,
        "Les marques sont pour une diffusion retardée\u{a0}: passez en direct avec un délai, puis marquez ce que vous jouez.",
    ),
    // The replay and screenshots.
    (
        Key::ServiceTheReplayBufferIsOff,
        "La mémoire de replay est désactivée.",
    ),
    (
        Key::ServiceTheReplayBufferHoldsNothingYet,
        "La mémoire de replay ne contient encore rien\u{a0}: enregistrez, passez en direct ou \
         gardez des clips prêts d’abord.",
    ),
    (
        Key::ServiceTheReplayBufferKeepsTheCanvas,
        "La mémoire de replay ne garde que le canevas {name}\u{a0}: enregistrez ou diffusez \
         d’abord ce canevas.",
    ),
    (
        Key::ServiceTheReplayBufferHoldsNothingTo,
        "La mémoire de replay ne contient encore rien à enregistrer.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDisk,
        "Il n’y a pas assez d’espace disque libre pour le replay.",
    ),
    (
        Key::ServiceTooManyReplaysHaveTheSame,
        "Trop de replays portent le même nom.",
    ),
    (
        Key::ServiceTheDiskFilledUpWhileThe,
        "Le disque s’est rempli pendant l’enregistrement du replay, qui n’a pas été \
         gardé\u{a0}: libérez de l’espace et recommencez.",
    ),
    (
        Key::ServiceTheClipSettingsCouldNotBeRead,
        "Les réglages des clips n’ont pas pu être lus.",
    ),
    (
        Key::ServiceTheReplayCouldNotBeWritten,
        "Le replay n’a pas pu être écrit.",
    ),
    (
        Key::ServiceThereIsNoProgramPictureTo,
        "Il n’y a pas encore d’image du programme à enregistrer\u{a0}: elle est prise dans \
         l’aperçu du canevas PC\u{a0}; activez-le et gardez-le visible.",
    ),
    (
        Key::ServiceTheProgramPictureCannotBeSaved,
        "L’image du programme ne peut pas être enregistrée.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpace,
        "Il n’y a pas assez d’espace disque libre pour la capture d’écran.",
    ),
    (
        Key::ServiceTheFrameCannotBeSavedAs,
        "Cette image du programme ne peut pas être enregistrée en fichier.",
    ),
    (
        Key::ServiceTooManyScreenshotsHaveTheSame,
        "Trop de captures d’écran portent le même nom.",
    ),
    (
        Key::ServiceTheImageCouldNotBeWritten,
        "L’image n’a pas pu être écrite.",
    ),
    (
        Key::ServiceTheFolderOrItsDriveIs,
        "Le dossier ou son disque n’est pas disponible.",
    ),
    (
        Key::ServiceTheFolderIsNotAvailable,
        "Le dossier n’est pas disponible.",
    ),
    (
        Key::ServiceNoPermissionForTheFolder,
        "Pas d’autorisation pour ce dossier.",
    ),
    (
        Key::ServiceWindowsProtectsThisFolder,
        "Windows protège ce dossier.",
    ),
    (
        Key::ServiceFreeSpaceCouldNotBeRead,
        "L’espace libre n’a pas pu être lu.",
    ),
    // The library: conversion, stems and the trash.
    (
        Key::ServiceTheRecordingsCouldNotBeListed,
        "Les enregistrements n’ont pas pu être listés\u{a0}: {reason}.",
    ),
    (
        Key::ServiceThisRecordingIsStillBeingWritten,
        "Cet enregistrement est encore en cours d’écriture.",
    ),
    (
        Key::ServiceThisRecordingCannotBeConvertedTo,
        "Cet enregistrement ne peut pas être converti dans ce format.",
    ),
    (
        Key::ServiceThisRecordingFormatCannotBeConverted,
        "Le format de cet enregistrement ne peut pas être converti.",
    ),
    (
        Key::ServiceTheRecordingIsNotCompleteRepair,
        "L’enregistrement n’est pas complet\u{a0}; réparez-le d’abord.",
    ),
    (
        Key::ServiceTheRecordingHasAGapAnd,
        "L’enregistrement comporte un trou et ne peut pas être converti.",
    ),
    (
        Key::ServiceTheRecordingCouldNotBeRead,
        "L’enregistrement n’a pas pu être lu.",
    ),
    (
        Key::ServiceTooManyConvertedCopiesHaveThe,
        "Trop de copies converties portent le même nom.",
    ),
    (
        Key::ServiceTheConversionWasCancelled,
        "La conversion a été annulée.",
    ),
    (
        Key::ServiceTheRecordingChangedTryAgain,
        "L’enregistrement a changé\u{a0}; réessayez.",
    ),
    (
        Key::ServiceTheConvertedFileCouldNotBe,
        "Le fichier converti n’a pas pu être écrit.",
    ),
    (
        Key::ServiceEditOtherSettings,
        "Cette vidéo a été encodée avec d’autres réglages que ceux d’aujourd’hui.",
    ),
    (
        Key::ServiceEditNotHere,
        "Les images ne peuvent pas encore être réencodées sur ce système.",
    ),
    (
        Key::ServiceEditNoEncoder,
        "L’encodeur n’a pas pu réencoder les images.",
    ),
    (
        Key::ServiceEditHdr,
        "Une vidéo HDR ne peut être coupée qu’à une image clé.",
    ),
    (
        Key::ServiceEditAlreadyTall,
        "Cette vidéo est déjà verticale.",
    ),
    (
        Key::ServiceEditOtherPictures,
        "Les images de cette vidéo n’ont pas pu être lues une par une.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpaceTo,
        "Il n’y a pas assez d’espace disque libre pour convertir l’enregistrement.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStop,
        "L’espace libre est passé sous le seuil d’arrêt\u{a0}: la conversion s’est arrêtée et \
         sa copie inachevée a été supprimée\u{a0}; l’enregistrement est inchangé.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpaceToExport,
        "Il n’y a pas assez d’espace disque libre pour exporter les pistes séparées.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStopLevel,
        "L’espace libre est passé sous le seuil d’arrêt\u{a0}: l’export s’est arrêté et ses \
         fichiers inachevés ont été supprimés\u{a0}; l’enregistrement est inchangé.",
    ),
    (
        Key::ServiceOpenRecordCannotDecodeTracksYet,
        "Open Record ne sait pas encore décoder les pistes {codec}.",
    ),
    (
        Key::ServiceThisTrackCannotBeDecoded,
        "Cette piste {codec} ne peut pas être décodée\u{a0}: {what}.",
    ),
    (
        Key::ServiceThisRecordingFormatCannotBeRead,
        "Le format de cet enregistrement ne peut pas être lu pour l’export.",
    ),
    (
        Key::ServiceTheRecordingHasNoAudioTrack,
        "L’enregistrement n’a pas de piste audio.",
    ),
    (
        Key::ServiceNoAudioTrackCanBeExported,
        "Aucune piste audio ne peut être exportée\u{a0}: {reason}",
    ),
    (
        Key::ServiceTooManyStemFoldersHaveThe,
        "Trop de dossiers de pistes séparées portent le même nom.",
    ),
    (Key::ServiceTheExportWasCancelled, "L’export a été annulé."),
    (
        Key::ServiceATrackCouldNotBeDecoded,
        "Une piste n’a pas pu être décodée.",
    ),
    (
        Key::ServiceTheStemsCouldNotBeWritten,
        "Les pistes séparées n’ont pas pu être écrites.",
    ),
    (
        Key::ServiceMovingFilesToTheTrashIs,
        "Mettre des fichiers à la corbeille n’est pas encore possible sur {system}.",
    ),
    (
        Key::ServiceTheFileIsNoLongerThere,
        "Le fichier n’est plus là.",
    ),
    (Key::ServiceTheFileWasKept, "Le fichier a été gardé."),
    (
        Key::ServiceThisDriveHasNoRecycleBin,
        "Ce disque n’a pas de Corbeille\u{a0}: Open Record ne supprimera pas le fichier. \
         Supprimez-le vous-même si vous n’en voulez plus.",
    ),
    (
        Key::ServiceTheRecycleBinOfThisDrive,
        "La Corbeille de ce disque supprime les fichiers aussitôt\u{a0}: Open Record ne \
         supprimera pas le fichier. Supprimez-le vous-même si vous n’en \
         voulez plus.",
    ),
    (
        Key::ServiceTheFileIsLargerThanThe,
        "Le fichier est trop volumineux pour la Corbeille de ce disque\u{a0}: Open Record ne \
         le supprimera pas. Supprimez-le vous-même si vous n’en voulez \
         plus.",
    ),
    (
        Key::ServiceThisFileCannotGoToThe,
        "Ce fichier ne peut pas aller à la Corbeille\u{a0}: Open Record ne le supprimera pas. \
         Supprimez-le vous-même si vous n’en voulez plus.",
    ),
    (
        Key::ServiceTheSystemRemovedTheFileFor,
        "Le système a supprimé le fichier pour de bon au lieu de le mettre à la Corbeille.",
    ),
    (
        Key::ServiceTheSystemDidNotMoveThe,
        "Le système n’a pas déplacé le fichier. Il est peut-être ouvert dans un autre programme.",
    ),
    // Recovery.
    (
        Key::ServiceAnotherRecoveryStepIsStillRunning,
        "une autre étape de récupération est encore en cours",
    ),
    (
        Key::ServiceTheRecordingFileIsMissing,
        "le fichier de l’enregistrement est introuvable",
    ),
    (
        Key::ServiceTheRecordingFileCouldNotBe,
        "le fichier de l’enregistrement n’a pas pu être lu",
    ),
    (Key::ServiceTheFileIsEmpty, "le fichier est vide"),
    (
        Key::ServiceTheFileEndsBeforeItsHeader,
        "le fichier s’arrête avant la fin de son en-tête",
    ),
    (
        Key::ServiceTheFileHeaderIsDamaged,
        "l’en-tête du fichier est endommagé",
    ),
    (
        Key::ServiceTheFileIsNotAFragmented,
        "le fichier n’est pas un enregistrement fragmenté",
    ),
    (
        Key::ServiceTheFileIsAClassicMp4,
        "le fichier est un MP4 ou un MOV classique dont l’index ne s’écrit qu’à la fin, et cet \
         index n’a jamais été écrit",
    ),
    (
        Key::ServiceNoFragmentWasCompletelyWritten,
        "aucun fragment n’a été entièrement écrit",
    ),
    (
        Key::ServiceTheRecordingUsesAFormatRecovery,
        "l’enregistrement utilise un format que la récupération ne gère pas",
    ),
    (
        Key::ServiceItIsCompleteAndWasStopped,
        "il est complet et a été arrêté normalement",
    ),
    (
        Key::ServiceItIsNotAnOpenRecord,
        "ce n’est pas un enregistrement d’Open Record",
    ),
    (
        Key::ServiceItDoesNotReadAsComplete,
        "il ne se lit plus comme complet",
    ),
    (Key::ServiceNotEnoughFreeSpace, "pas assez d’espace libre"),
    (
        Key::ServiceTheCopyDoesNotMatchThe,
        "la copie «\u{a0}{copy}\u{a0}» ne correspond pas à l’enregistrement",
    ),
    (
        Key::ServiceTheCopyCouldNotBeChecked,
        "la copie «\u{a0}{copy}\u{a0}» n’a pas pu être vérifiée\u{a0}: {error}",
    ),
    (
        Key::ServiceTheCopyWasNotChecked,
        "la copie «\u{a0}{copy}\u{a0}» n’a pas été vérifiée",
    ),
    (
        Key::ServiceTheFolderCouldNotBeRead,
        "le dossier «\u{a0}{folder}\u{a0}» n’a pas pu être lu ({error})",
    ),
    (
        Key::ServiceTheFolderCouldNotBeReadNamed,
        "le dossier n’a pas pu être lu",
    ),
    (Key::ServicePermissionDenied, "accès refusé"),
    (
        Key::ServiceThisRecordingIsNoLongerListed,
        "cet enregistrement n’est plus dans la liste\u{a0}; vérifiez-la de nouveau",
    ),
    (
        Key::ServiceThisRecordingCannotBeRepaired,
        "cet enregistrement ne peut pas être réparé",
    ),
    (
        Key::ServiceThisRecordingWasAlreadyRepaired,
        "cet enregistrement a déjà été réparé",
    ),
    (
        Key::ServiceTheOriginalCanOnlyBeRemoved,
        "l’original ne peut être supprimé qu’après une réparation vérifiée",
    ),
    (
        Key::ServiceTheQuestionNoLongerMatchesThe,
        "la question ne correspond plus à la copie\u{a0}; confirmez de nouveau",
    ),
    (
        Key::ServiceItIsBeingRecorded,
        "il est en cours d’enregistrement",
    ),
    (
        Key::ServiceOnlyACompleteRecordingCanBe,
        "seul un enregistrement complet peut être gardé tel quel",
    ),
    (
        Key::ServiceThisRecordingWasAlreadyKeptAs,
        "cet enregistrement a déjà été gardé tel quel",
    ),
    (
        Key::ServiceOnlyARecordingNothingCanBe,
        "seul un enregistrement dont rien n’est récupérable peut être ignoré",
    ),
    (
        Key::ServiceNoShorterPartOfItIs,
        "aucune partie plus courte n’est confirmée comme écrite sur le disque",
    ),
    (Key::ServiceCanBeKept, "Récupérable\u{a0}: {content}."),
    (
        Key::ServiceConfirmedAsSavedToDisk,
        "Confirmé comme écrit sur le disque\u{a0}: {duration}.",
    ),
    (
        Key::ServiceRepairedCopiesMadeEarlier,
        "Copies réparées auparavant\u{a0}: {names}.",
    ),
    (
        Key::ServiceInFragments,
        "{duration} en {count}\u{a0}fragments, {size}",
    ),
    (
        Key::ServiceIn1Fragment,
        "{duration} en 1\u{a0}fragment, {size}",
    ),
    (Key::ServiceBytes, "{count}\u{a0}octets"),
    (Key::ServiceKb, "{count}\u{a0}Ko"),
    (Key::ServiceMb, "{count}\u{a0}Mo"),
    (Key::ServiceGb, "{count}\u{a0}Go"),
    (Key::ServiceTb, "{count}\u{a0}To"),
    (
        Key::ServiceLostAtLeastFramesStillBeing,
        "Perdu\u{a0}: au moins {duration}. Les images encore en cours d’encodage au moment de \
         l’arrêt ne sont jamais arrivées dans le fichier.",
    ),
    (
        Key::ServiceLostAtLeastInTheLast,
        "Perdu\u{a0}: au moins {duration}, dans les derniers {size} du fichier. Les images \
         encore en cours d’encodage au moment de l’arrêt ne sont jamais arrivées dans le \
         fichier.",
    ),
    (
        Key::ServiceLostTheLastOfTheFile,
        "Perdu\u{a0}: les derniers {size} du fichier, dont la durée est inconnue. Les images \
         encore en cours d’encodage au moment de l’arrêt ne sont jamais arrivées dans le \
         fichier.",
    ),
    (
        Key::ServiceTheLastWereWrittenButNot,
        "Les {duration} de la fin ont été écrites sans confirmation du disque\u{a0}; elles \
         peuvent être abîmées si l’ordinateur a perdu l’alimentation.",
    ),
    (
        Key::ServiceTheFileLastsButItsJournal,
        "Le fichier dure {found}, mais son journal en a noté {expected}.",
    ),
    (
        Key::ServiceAnEarlierRepairWasInterruptedAnd,
        "Une réparation précédente a été interrompue et a laissé 1\u{a0}fichier \
         inachevé\u{a0}; la prochaine réparation le supprime.",
    ),
    (
        Key::ServiceAnEarlierRepairWasInterruptedAndLeft,
        "Une réparation précédente a été interrompue et a laissé {count}\u{a0}fichiers \
         inachevés\u{a0}; la prochaine réparation les supprime.",
    ),
    (
        Key::ServiceTheFileCouldNotBeRead,
        "Le fichier n’a pas pu être lu ({cause}).",
    ),
    (
        Key::ServiceTheRecoveryJournalIsDamagedAnd,
        "Le journal de récupération est endommagé et a été ignoré\u{a0}; le fichier a été \
         vérifié seul.",
    ),
    (
        Key::ServiceTheRecoveryJournalCouldNotBe,
        "Le journal de récupération n’a pas pu être lu et a été ignoré\u{a0}; le fichier a été \
         vérifié seul.",
    ),
    (
        Key::ServicePartOfTheRecoveryJournalIs,
        "Une partie du journal de récupération est endommagée\u{a0}; seules les entrées \
         d’avant ont servi.",
    ),
    (
        Key::ServiceTheRecoveryJournalNamesADifferent,
        "Le journal de récupération désigne un autre fichier et a été ignoré\u{a0}; le fichier \
         a été vérifié seul.",
    ),
    (
        Key::ServiceTheRecoveryJournalSaysMoreWas,
        "Le journal de récupération indique plus de données que n’en contient le \
         fichier\u{a0}; le disque en a peut-être perdu.",
    ),
    (
        Key::ServiceTheRecoveryJournalDoesNotMatch,
        "Le journal de récupération ne correspond pas au fichier\u{a0}; le fichier a été \
         vérifié seul.",
    ),
    (
        Key::ServiceTheRecordingWasStoppedCleanlyBut,
        "L’enregistrement a été arrêté normalement, mais le fichier ne correspond plus à ce \
         qui a été écrit\u{a0}; il a peut-être été coupé ou modifié depuis.",
    ),
    (
        Key::ServiceThisFileChangedAFewSeconds,
        "Ce fichier a changé il y a quelques secondes et est peut-être encore en cours \
         d’enregistrement.",
    ),
    (
        Key::ServiceItWasDismissedEarlierButIt,
        "Il avait été ignoré, mais il a changé depuis ou est maintenant récupérable\u{a0}: il \
         est de nouveau dans la liste.",
    ),
    (
        Key::ServiceANoteThatItWasDismissed,
        "La note qui l’avait fait ignorer n’a pas pu être lue\u{a0}: il est de nouveau dans la \
         liste.",
    ),
    (
        Key::ServiceTheFileEndsInTheMiddle,
        "Le fichier s’arrête au milieu d’un fragment\u{a0}: les derniers {size} n’étaient pas \
         complets.",
    ),
    (
        Key::ServiceTheFragmentIndexAtTheEnd,
        "L’index des fragments à la fin du fichier est endommagé\u{a0}; ses {size} ne servent \
         pas. Chaque fragment avant lui est complet.",
    ),
    (
        Key::ServiceThisRecordingShowsTheDisplay,
        "Cet enregistrement montre l’écran, pas la scène\u{a0}: arrêtez-le et relancez.",
    ),
    (
        Key::ServiceRecoveryNotRepairable,
        "«\u{a0}{name}\u{a0}» ne peut pas être réparé ni validé\u{a0}: {reason}",
    ),
    (
        Key::ServiceRecoveryNothingConfirmed,
        "rien dans «\u{a0}{name}\u{a0}» n’est confirmé comme écrit sur le disque\u{a0}; réparez plutôt tous les fragments complets",
    ),
    (
        Key::ServiceRecoveryChangedSinceScan,
        "«\u{a0}{name}\u{a0}» a changé depuis la vérification\u{a0}; vérifiez à nouveau le dossier",
    ),
    (
        Key::ServiceRecoveryNoSpace,
        "pas assez d’espace libre\u{a0}: la copie demande {size} avec sa marge de sécurité, {free} sont libres",
    ),
    (
        Key::ServiceRecoveryFreeSpaceUnknown,
        "l’espace libre du dossier «\u{a0}{name}\u{a0}» n’a pas pu être lu ({reason})",
    ),
    (
        Key::ServiceRecoveryNoCopyName,
        "tous les noms pour une copie réparée de «\u{a0}{name}\u{a0}» sont déjà pris",
    ),
    (
        Key::ServiceRecoveryCancelled,
        "l’opération a été annulée",
    ),
    (
        Key::ServiceRecoveryNotACopy,
        "«\u{a0}{name}\u{a0}» n’est pas une copie réparée de cet enregistrement",
    ),
    (
        Key::ServiceRecoveryCopyRemoved,
        "la copie «\u{a0}{name}\u{a0}» n’était pas bonne une fois écrite et a été supprimée",
    ),
    (
        Key::ServiceRecoveryNotValidated,
        "«\u{a0}{name}\u{a0}» n’a pas été validé pendant cette session\u{a0}; validez-le d’abord",
    ),
    (
        Key::ServiceRecoveryChangedSinceCheck,
        "«\u{a0}{name}\u{a0}» a changé depuis sa validation\u{a0}; validez-le à nouveau",
    ),
    (
        Key::ServiceRecoveryMayStillRecord,
        "«\u{a0}{name}\u{a0}» a changé il y a quelques secondes et s’enregistre peut-être encore\u{a0}; rien n’a été supprimé",
    ),
    (
        Key::ServiceRecoveryNotDismissable,
        "«\u{a0}{name}\u{a0}» ne peut pas être écarté\u{a0}: {reason}",
    ),
    (
        Key::ServiceRecoveryDismissUnsupported,
        "les enregistrements ne peuvent pas être écartés ici",
    ),
    (
        Key::ServiceRecoveryFileFailed,
        "«\u{a0}{name}\u{a0}» n’a pas pu être lu, écrit ou supprimé ({reason})",
    ),
    (
        Key::ServiceRecoveryFileHeld,
        "«\u{a0}{name}\u{a0}» est ouvert dans un autre programme\u{a0}; fermez-le là, puis \
         réessayez",
    ),
    (
        Key::ServiceRecoveryFileGone,
        "«\u{a0}{name}\u{a0}» n’est plus là\u{a0}; vérifiez à nouveau le dossier",
    ),
    (
        Key::ServiceRecoveryNoRoomFor,
        "le disque n’a plus de place pour «\u{a0}{name}\u{a0}»\u{a0}; libérez de l’espace, \
         puis réessayez",
    ),
    (
        Key::ServiceRecoveryAnotherProgram,
        "Un autre programme a ouvert ce fichier.",
    ),
    (
        Key::ServiceRecoveryFolderGone,
        "le dossier d’enregistrements que vous avez choisi est introuvable\u{a0}; branchez son \
         disque, puis vérifiez à nouveau",
    ),
    (
        Key::ServiceRecoveryIsWhole,
        "il est complet mais n’a pas été arrêté proprement",
    ),
    (
        Key::ServiceRecoveryIsPart,
        "une partie peut être récupérée",
    ),
    (
        Key::ServiceRecoveryIsLost,
        "rien ne peut être récupéré\u{a0}: {reason}",
    ),
    (
        Key::ServiceRecoveryIsNewer,
        "il a été enregistré par une version plus récente d’Open Record (version {version} du journal)",
    ),
    (
        Key::ServiceRecoveryDamaged,
        "Le fragment {fragment} est endommagé ({reason})\u{a0}; lui et tout ce qui suit, {size}, ne peuvent pas servir.",
    ),
    (
        Key::ServiceRecoveryBlank,
        "Le fichier contient du vide là où le fragment suivant devrait commencer\u{a0}; les derniers {size} ne peuvent pas servir.",
    ),
    (
        Key::ServiceRecoveryTrackSkips,
        "La piste {track} saute {duration} au fragment {fragment}.",
    ),
    (
        Key::ServiceRecoveryTrackGoesBack,
        "La piste {track} recule de {duration} au fragment {fragment}.",
    ),
    (
        Key::ServiceRecoveryMoreJumps,
        "La ligne de temps saute encore {count} fois.",
    ),
    (
        Key::ServiceRecoveryBoxSize,
        "un bloc a une taille impossible",
    ),
    (
        Key::ServiceRecoveryUnexpectedBox,
        "il contient un bloc qui n’a rien à y faire",
    ),
    (
        Key::ServiceRecoveryHeaderTooLarge,
        "son en-tête est bien plus grand que ce qu’un enregistrement écrit",
    ),
    (
        Key::ServiceRecoveryOutOfSequence,
        "son numéro ne suit pas celui du fragment précédent",
    ),
    (
        Key::ServiceRecoveryUnknownTrack,
        "il nomme une piste que le fichier ne déclare pas",
    ),
    (
        Key::ServiceRecoveryMalformedHeader,
        "son en-tête est mal formé",
    ),
    (
        Key::ServiceRecoveryDataLayout,
        "ses données ne correspondent pas à son en-tête",
    ),
    (
        Key::ServiceRecoveryChecksum,
        "son contenu ne correspond pas à la somme de contrôle notée dans son journal",
    ),
    // The preview, scenes and sources.
    (
        Key::ServiceTheGraphicsDeviceWasResetThe,
        "Le périphérique graphique a été réinitialisé\u{a0}; la capture est en cours de \
         réouverture.",
    ),
    (
        Key::ServiceThePreviewCouldNotStart,
        "L’aperçu n’a pas pu démarrer.",
    ),
    (
        Key::ServiceThePreviewCouldNotBeDrawn,
        "L’aperçu n’a pas pu être dessiné.",
    ),
    (
        Key::ServiceTheSceneCouldNotBeLaid,
        "La scène n’a pas pu être mise en place.",
    ),
    (
        Key::ServiceTheTransitionCouldNotBeDrawn,
        "La transition n’a pas pu être dessinée.",
    ),
    (
        Key::ServiceTheFiltersCouldNotBeDrawn,
        "Les filtres n’ont pas pu être dessinés.",
    ),
    (
        Key::ServiceTheMaskImageCouldNotBe,
        "L’image du masque n’a pas pu être lue.",
    ),
    (
        Key::ServiceThisSourceHasNotSentA,
        "Cette source n’a pas encore envoyé d’image.",
    ),
    (
        Key::ServiceChooseACameraOrCaptureCard,
        "Choisissez une caméra ou une carte d’acquisition.",
    ),
    (
        Key::ServiceChooseAnImageFile,
        "Choisissez un fichier image.",
    ),
    (Key::ServiceChooseADisplay, "Choisissez un écran."),
    (Key::ServiceChooseAWindow, "Choisissez une fenêtre."),
    (
        Key::ServiceTextIsNotDrawnYet,
        "Le texte n’est pas encore dessiné.",
    ),
    (
        Key::ServiceTheChatWidgetIsNotDrawn,
        "Le widget de chat n’est pas encore dessiné sur le canevas.",
    ),
    (
        Key::ServiceTheAlertWidgetIsNotDrawn,
        "Le widget d’alertes n’est pas encore dessiné sur le canevas.",
    ),
    (
        Key::ServiceTheSourceStoppedBeforeItWas,
        "La source s’est arrêtée avant d’être prête.",
    ),
    (
        Key::ServiceTheCaptureDeliveredFramesThePreview,
        "La capture a fourni des images que l’aperçu ne sait pas dessiner.",
    ),
    (
        Key::ServiceTheSourceCouldNotBeOpened,
        "La source n’a pas pu être ouverte.",
    ),
    (
        Key::ServiceTheDisplaysCouldNotBeListed,
        "Les écrans n’ont pas pu être listés.",
    ),
    (
        Key::ServiceThisDisplayIsNotConnected,
        "Cet écran n’est pas connecté.",
    ),
    (
        Key::ServiceTheDisplayCouldNotBeCaptured,
        "L’écran n’a pas pu être capturé.",
    ),
    (
        Key::ServicePortalChooseAScreen,
        "Choisir un écran…",
    ),
    (
        Key::ServicePortalChooseAWindow,
        "Choisir une fenêtre…",
    ),
    (
        Key::ServiceChosenScreen,
        "Écran choisi {count}",
    ),
    (
        Key::ServiceChosenWindow,
        "Fenêtre choisie {count}",
    ),
    (
        Key::ServiceNoDesktopSession,
        "L’écran ne peut pas être capturé\u{a0}: Open Record ne tourne pas dans une session de bureau.",
    ),
    (
        Key::ServiceNoCapturePortal,
        "L’écran ne peut pas être capturé\u{a0}: ce bureau Wayland n’a pas de portail de capture. Installez xdg-desktop-portal et le portail prévu pour ce bureau.",
    ),
    (
        Key::ServiceNoPipeWire,
        "L’écran ne peut pas être capturé\u{a0}: PipeWire n’est pas installé.",
    ),
    (
        Key::ServiceNoXServer,
        "L’écran ne peut pas être capturé\u{a0}: le serveur X ne répond pas.",
    ),
    (
        Key::ServiceXDesktopColours,
        "L’écran ne peut pas être capturé\u{a0}: ce bureau X11 n’utilise pas des couleurs sur 24 bits.",
    ),
    (
        Key::ServiceMacosKeepsFromRecordingTheScreen,
        "Open Record ne peut pas encore enregistrer l’écran. Autorisez-le dans Réglages Système, Confidentialité et sécurité, puis rouvrez-le.",
    ),
    (
        Key::ServiceTheSystemDoesNotAllowDisplays,
        "Le système n’autorise pas la capture des écrans.",
    ),
    (
        Key::ServiceTheDisplayIsNoLongerAvailable,
        "L’écran n’est plus disponible.",
    ),
    (
        Key::ServiceTheWindowsCouldNotBeListed,
        "Les fenêtres n’ont pas pu être listées.",
    ),
    (
        Key::ServiceThisWindowIsNotOpen,
        "Cette fenêtre n’est pas ouverte.",
    ),
    (
        Key::ServiceTheWindowCouldNotBeCaptured,
        "La fenêtre n’a pas pu être capturée.",
    ),
    (
        Key::ServiceTheSystemDoesNotAllowWindows,
        "Le système n’autorise pas la capture des fenêtres.",
    ),
    (
        Key::ServiceThisVersionOfWindowsDoesNot,
        "Ce système n’autorise pas la capture de cette fenêtre.",
    ),
    (Key::ServiceTheWindowWasClosed, "La fenêtre a été fermée."),
    (
        Key::ServiceThisBuildCannotCapturePartOf,
        "Cette version ne peut pas capturer une partie d’un écran.",
    ),
    (
        Key::ServiceTheChosenPartDoesNotFit,
        "La partie choisie ne tient pas dans l’écran.",
    ),
    (
        Key::ServiceWaitingForTheFirstFrame,
        "En attente de la première image.",
    ),
    (
        Key::ServiceSkewedItemsAreNotDrawnYet,
        "Les éléments inclinés ne sont pas encore dessinés.",
    ),
    (
        Key::ServiceItemsCutByANestedScene,
        "Les éléments coupés par les bords d’une scène imbriquée ne sont pas encore dessinés.",
    ),
    (
        Key::ServiceThePictureOfTheDisplayCould,
        "L’image de l’écran n’a pas pu être affichée.",
    ),
    (
        Key::ServiceTheDisplaysCouldNotBePlaced,
        "Les écrans n’ont pas pu être placés.",
    ),
    (
        Key::ServiceNoPictureOfTheDisplayCould,
        "Aucune image de l’écran n’a pu être prise.",
    ),
    (
        Key::ServiceTheDisplayIsNotConnected,
        "L’écran n’est pas connecté.",
    ),
    (
        Key::ServiceScreenCaptureIsNotAllowedFor,
        "La capture d’écran n’est pas autorisée pour Open Record.",
    ),
    (
        Key::ServiceTheSlideshowFolderCouldNotBe,
        "Le dossier du diaporama n’a pas pu être ouvert.",
    ),
    (
        Key::ServiceChooseTheSlideshowFolderNotA,
        "Choisissez le dossier du diaporama, pas un fichier.",
    ),
    (
        Key::ServiceTheSlideshowFolderCouldNotBeRead,
        "Le dossier du diaporama n’a pas pu être lu.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsNoPng,
        "Le dossier du diaporama ne contient aucune image PNG, JPEG, BMP, GIF ou WebP.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsImagesAt,
        "Le dossier du diaporama contient {count}\u{a0}images\u{a0}; {most} au plus sont \
         affichées.",
    ),
    (
        Key::ServiceTheImageIsTooLargeAt,
        "L’image est trop grande\u{a0}: au plus {side}\u{a0}pixels de côté et \
         {area}\u{a0}mégapixels.",
    ),
    (
        Key::ServiceTheImageFileCouldNotBe,
        "Le fichier image n’a pas pu être ouvert.",
    ),
    (
        Key::ServiceChooseAFileNotAFolder,
        "Choisissez un fichier, pas un dossier.",
    ),
    (
        Key::ServiceTheImageFileIsLargerThan,
        "Le fichier image dépasse {size}\u{a0}Mio.",
    ),
    (
        Key::ServiceChooseAPngJpegBmpGif,
        "Choisissez une image PNG, JPEG, BMP, GIF ou WebP.",
    ),
    (Key::ServiceTheImageIsTooLarge, "L’image est trop grande."),
    (
        Key::ServiceTheImageFileCouldNotBeRead,
        "Le fichier image n’a pas pu être lu.",
    ),
    (
        Key::ServiceTheImageFileIsDamagedOr,
        "Le fichier image est endommagé ou n’est pas une image.",
    ),
    (
        Key::ServiceTheVideoFileIsMissing,
        "Le fichier vidéo est introuvable.",
    ),
    (
        Key::ServiceThisIsAFolderNotA,
        "C’est un dossier, pas un fichier vidéo.",
    ),
    (
        Key::ServiceTheVideoCouldNotBeOpened,
        "La vidéo n’a pas pu être ouverte.",
    ),
    (
        Key::ServiceMediaFoundationIsNotAvailableOn,
        "Media Foundation n’est pas disponible sur ce système.",
    ),
    (
        Key::ServiceTheVideoFileCannotBeRead,
        "Le fichier vidéo ne peut pas être lu\u{a0}: l’accès est refusé.",
    ),
    (
        Key::ServiceTheVideoFileIsInUse,
        "Le fichier vidéo est utilisé par un autre programme.",
    ),
    (
        Key::ServiceWindowsCannotReadThisKindOf,
        "Ce système ne peut pas lire ce type de fichier.",
    ),
    (
        Key::ServiceThisComputerCannotReadThisKindOf,
        "Cet ordinateur ne peut pas lire ce type de fichier.",
    ),
    (
        Key::ServiceTheVideoFileCouldNotBe,
        "Le fichier vidéo n’a pas pu être ouvert.",
    ),
    (
        Key::ServiceWindowsHasNoDecoderForThis,
        "Ce système n’a pas de décodeur pour le format de cette vidéo ({name}).",
    ),
    (
        Key::ServiceThisComputerHasNoDecoderForThis,
        "Cet ordinateur n’a pas de décodeur pour le format de cette vidéo ({name}).",
    ),
    (
        Key::ServiceWindowsHasNoDecoderForThisVideo,
        "Ce système n’a pas de décodeur pour le format de cette vidéo.",
    ),
    (
        Key::ServiceThisComputerHasNoDecoderForThisVideo,
        "Cet ordinateur n’a pas de décodeur pour le format de cette vidéo.",
    ),
    (
        Key::ServiceThisFileHasNoVideo,
        "Ce fichier ne contient pas de vidéo.",
    ),
    (
        Key::ServiceTheVideoFileCouldNotBeRead,
        "Le fichier vidéo n’a pas pu être lu.",
    ),
    (
        Key::ServiceTheVideoFileCannotBeReadFrom,
        "Le fichier vidéo ne peut pas être lu depuis cet endroit.",
    ),
    (
        Key::ServiceAPictureOfTheVideoCould,
        "Une image de la vidéo n’a pas pu être lue.",
    ),
    (
        Key::ServiceThatDisplayIsNotConnected,
        "Cet écran n’est pas connecté.",
    ),
    (
        Key::ServiceThatCanvasNoLongerExists,
        "Ce canevas n’existe plus.",
    ),
    (Key::ServiceThatCanvasIsTurnedOff, "Ce canevas est éteint."),
    (
        Key::ServiceThatSceneNoLongerExists,
        "Cette scène n’existe plus.",
    ),
    (Key::ServiceStudioModeIsOff, "le mode studio est désactivé"),
    (
        Key::ServiceInStudioModeTheProgramChanges,
        "en mode studio, le programme ne change que par une transition",
    ),
    (Key::ServiceSceneDoesNotExist, "la scène {id} n’existe pas"),
    // Cameras and capture cards.
    (
        Key::ServiceTheRequestedSizeIsEmpty,
        "La taille demandée est vide.",
    ),
    (
        Key::ServiceTheRequestedFrameRateIsNot,
        "La cadence demandée n’est pas correcte.",
    ),
    (
        Key::ServiceTheDeviceListsNoVideoModes,
        "Le périphérique ne propose aucun mode vidéo.",
    ),
    (
        Key::ServiceTheDeviceOnlyOffersFormatsOpen,
        "Le périphérique ne propose que des formats qu’Open Record ne sait pas lire.",
    ),
    (
        Key::ServiceTheDeviceDoesNotOfferThe,
        "Le périphérique ne propose pas le format {format}.",
    ),
    (
        Key::ServiceTheDeviceDoesNotOffer,
        "Le périphérique ne propose pas {size}.",
    ),
    (
        Key::ServiceTheDeviceOffersNoModeAt,
        "Le périphérique ne propose aucun mode à {rate}\u{a0}images par seconde qui \
         corresponde à la demande.",
    ),
    // The virtual camera.
    (Key::ServiceEnterAName, "Saisissez un nom."),
    (
        Key::ServiceUseAtMost64Characters,
        "Utilisez au plus 64\u{a0}caractères.",
    ),
    (
        Key::ServiceRemoveControlCharacters,
        "Retirez les caractères de contrôle.",
    ),
    (
        Key::ServiceWindowsDidNotGetPermissionSo,
        "Windows n’a pas eu l’autorisation\u{a0}: rien n’a changé.",
    ),
    (
        Key::ServiceThisBuildOfOpenRecordHas,
        "Cette version d’Open Record n’a pas de composant caméra.",
    ),
    (
        Key::ServiceAnAppIsUsingTheCamera,
        "Une application utilise la caméra. Fermez les applications qui l’utilisent, puis \
         réessayez.",
    ),
    (
        Key::ServiceCouldNotSaveTheName,
        "Impossible d’enregistrer le nom\u{a0}: {error}",
    ),
    (
        Key::ServiceVirtualCamera,
        "caméra virtuelle\u{a0}: {reason}",
    ),
    (
        Key::ServiceVirtualCameraFeed,
        "images de la caméra virtuelle\u{a0}: {reason}",
    ),
    (
        Key::ServiceTheProgramStoppedSendingPicturesTo,
        "Le programme n’envoie plus d’images à la caméra.",
    ),
    (
        Key::ServiceTheCameraAskedForAPicture,
        "La caméra a demandé une image sans taille ni cadence.",
    ),
    (
        Key::ServiceTheProgramHasNoPictureFor,
        "Le programme n’a pas d’image pour la caméra.",
    ),
    // The audio routing and its devices.
    (
        Key::ServiceCannotStoreTheAudioRouting,
        "le routage audio n’a pas pu être enregistré\u{a0}: {error}",
    ),
    (
        Key::ServiceTheAudioEngineRefusedTheRouting,
        "le moteur audio a refusé le routage\u{a0}: {error}",
    ),
    (Key::ServiceDoesNotExist, "{node} n’existe pas"),
    (
        Key::ServiceAtMostPresetsAreAllowed,
        "au plus {max}\u{a0}préréglages sont permis",
    ),
    (
        Key::ServiceInvalidPresetName,
        "nom de préréglage\u{a0}: 1 à 64\u{a0}caractères, sans caractère de contrôle",
    ),
    (
        Key::ServiceCannotReadThePreset,
        "le préréglage n’a pas pu être lu\u{a0}: {error}",
    ),
    (
        Key::ServiceThePresetIsNotAValid,
        "le préréglage n’est pas un routage correct ({count} points à corriger)",
    ),
    (
        Key::ServiceTheEffectPresetHasNoEffect,
        "le préréglage n’a aucun effet, en a trop, ou contient une valeur hors limites",
    ),
    (
        Key::ServiceAChainHoldsAtMostEffects,
        "une chaîne contient au plus {max}\u{a0}effets",
    ),
    (
        Key::ServiceThereIsNoEffectTheChain,
        "il n’y a pas d’effet {number} (la chaîne en contient {count})",
    ),
    (
        Key::ServiceAtMostNodesMayCarryEffects,
        "au plus {max}\u{a0}nœuds peuvent porter des effets",
    ),
    (
        Key::ServiceCannotBeMonitored,
        "{name} ne peut pas aller dans le retour\u{a0}: {reason}",
    ),
    (Key::ServiceThereIsNothingToPaste, "il n’y a rien à coller"),
    (
        Key::ServiceANodeCannotFeedItself,
        "un nœud ne peut pas s’alimenter lui-même",
    ),
    (
        Key::ServiceAnInputDoesNotReceiveSignal,
        "une entrée ne reçoit pas de signal",
    ),
    (
        Key::ServiceAlreadyJoinsTheseNodes,
        "{link} relie déjà ces nœuds\u{a0}; dupliquez-le pour lire la source à un autre endroit",
    ),
    (
        Key::ServiceAlreadyReadsThatPoint,
        "{link} lit déjà la source à cet endroit",
    ),
    (
        Key::ServiceEveryPointIsRead,
        "les liens entre ces nœuds lisent déjà la source à tous les endroits",
    ),
    (
        Key::ServiceThisLinkWouldMakeAFeedback,
        "ce lien créerait une boucle",
    ),
    (
        Key::ServiceARecordingTakesTracksOnly,
        "un enregistrement ne prend que des pistes\u{a0}: envoyez d’abord ce son vers une piste",
    ),
    (
        Key::ServiceAChannelTakesATrackOrABus,
        "une chaîne prend une piste ou un bus\u{a0}: envoyez d’abord ce son vers une piste",
    ),
    (
        Key::ServiceAChannelCannotCarryAMonitoring,
        "une chaîne ne peut pas porter un bus d’écoute ni une sortie vers un périphérique",
    ),
    (
        Key::ServiceAChannelCarriesTwoAudioChannels,
        "une chaîne porte deux canaux audio au plus",
    ),
    (
        Key::ServiceTheseTwoAreAlreadyWired,
        "ces deux-là sont déjà reliés",
    ),
    (
        Key::ServiceTheseTwoAreNotWired,
        "ces deux-là ne sont pas reliés",
    ),
    (
        Key::ServiceARecordingKeepsAtLeastOneTrack,
        "un enregistrement garde au moins une piste",
    ),
    (
        Key::ServiceAChannelAlwaysCarriesOneSound,
        "une chaîne porte toujours un son\u{a0}: reliez-lui une autre piste pour remplacer celui-ci",
    ),
    (
        Key::ServiceAtMostChannelsCarryTheirOwn,
        "au plus {limit} chaînes portent un son qui leur est propre",
    ),
    (
        Key::ServiceTheGainMustBeFromSilence,
        "le gain doit être compris entre le silence et +24\u{a0}dB",
    ),
    (
        Key::ServiceAlwaysHasAColour,
        "{node} a toujours une couleur",
    ),
    (
        Key::ServiceHasNoFaderToMute,
        "{node} n’a pas de fader à couper",
    ),
    (Key::ServiceNothingIsSelected, "rien n’est sélectionné"),
    (
        Key::ServiceIsNotAnAuxBus,
        "{bus} n’est pas un bus auxiliaire",
    ),
    (Key::ServiceIsNotASend, "{link} n’est pas un envoi"),
    (
        Key::ServiceAudioDevicesAreNotSupported,
        "les périphériques audio ne sont pas pris en charge\u{a0}: {what}",
    ),
    (
        Key::ServiceAudioEndpointNotFound,
        "le périphérique audio est introuvable",
    ),
    (
        Key::ServiceSeveralAudioEndpointsShareTheRemembered,
        "plusieurs périphériques audio portent le nom retenu",
    ),
    (
        Key::ServiceUnsupportedAudioFormat,
        "ce format audio n’est pas pris en charge\u{a0}: {format}",
    ),
    (
        Key::ServiceAudioDeviceLost,
        "le périphérique audio a été perdu",
    ),
    (Key::ServiceAudioEngineStopped, "le moteur audio est arrêté"),
    (
        Key::ServiceTheMonitorWouldFeedBack,
        "le retour ferait une boucle\u{a0}: {reason}",
    ),
    (
        Key::ServiceThisDeviceDoesNotReportThe,
        "ce périphérique n’indique pas les tailles de tampon qu’il accepte\u{a0}; sa taille \
         par défaut est utilisée",
    ),
    (
        Key::ServiceThisDeviceReportsBufferSizesThat,
        "ce périphérique indique des tailles de tampon inutilisables",
    ),
    (
        Key::ServiceThisInputIsNoLongerIn,
        "cette entrée n’est plus dans le routage audio",
    ),
    (
        Key::ServiceSafeModeTheSavedAudioRouting,
        "Mode sans échec\u{a0}: le routage audio enregistré n’est pas ouvert dans cette session.",
    ),
    (
        Key::ServiceTheAudioRoutingCouldNotBe,
        "Le routage audio n’a pas pu être lu ou enregistré\u{a0}: voyez le journal.",
    ),
    (
        Key::ServiceTheLowestStreamBitrateMustBe,
        "Le débit le plus bas du stream doit être compris entre 25 et 100\u{a0}%.",
    ),
    // Signing in to a platform.
    (
        Key::ServiceTheSignInConfigurationIsInvalid,
        "la configuration de la connexion n’est pas correcte\u{a0}: {what}",
    ),
    (
        Key::ServiceTheSignInListenerCouldNot,
        "l’écoute locale de la connexion n’a pas pu être ouverte",
    ),
    (
        Key::ServiceTheSignInTimedOut,
        "la connexion a pris trop de temps",
    ),
    (
        Key::ServiceTheSignInWasCancelled,
        "la connexion a été annulée",
    ),
    (
        Key::ServiceTheSignInReplyCouldNot,
        "la réponse de connexion n’a pas pu être vérifiée",
    ),
    (
        Key::ServiceTheSignInReplyCarriedNo,
        "la réponse de connexion ne contenait pas de code d’autorisation",
    ),
    (
        Key::ServiceThePlatformRefusedTheSignIn,
        "la plateforme a refusé la connexion ({code})",
    ),
    (
        Key::ServiceThePlatformRefusedTheRequest,
        "la plateforme a refusé la demande ({code})",
    ),
    (
        Key::ServiceThePlatformAnsweredWithHttpStatus,
        "la plateforme a répondu avec le statut HTTP {status}",
    ),
    (
        Key::ServiceThePlatformAnswerCouldNotBe,
        "la réponse de la plateforme n’a pas pu être lue",
    ),
    (
        Key::ServiceThePlatformCouldNotBeReached,
        "la plateforme n’a pas pu être jointe",
    ),
    (
        Key::ServiceSigningInToThisPlatformIs,
        "la connexion à cette plateforme n’est pas disponible pour l’instant ; réessayez plus tard",
    ),
    (
        Key::ServiceNoAccountIsLinkedToThis,
        "aucun compte n’est lié à cette destination",
    ),
    (
        Key::ServiceTheSignInHasExpiredOr,
        "la connexion a expiré ou a été révoquée\u{a0}; reconnectez-vous",
    ),
    (
        Key::ServiceThePlatformGaveNoWayTo,
        "la plateforme ne permet pas de renouveler cette connexion\u{a0}; elle dure jusqu’à \
         son expiration",
    ),
    (
        Key::ServiceSecureCredentialStorageFailed,
        "le coffre d’identifiants du système n’a pas répondu",
    ),
    (
        Key::ServiceNoSecretService,
        "le coffre d’identifiants du système est introuvable : ni GNOME Keyring ni KWallet ne répond dans cette session",
    ),
    (
        Key::ServiceTheSystemRandomSourceFailed,
        "la source de hasard du système n’a pas répondu",
    ),
    // Files of scenes.
    // Updates and plugins.
    (
        Key::ServiceARecordingIsRunningStopIt,
        "un enregistrement tourne. Arrêtez-le, puis mettez à jour",
    ),
    (
        Key::ServiceAStreamIsRunningEndIt,
        "un stream tourne. Arrêtez-le, puis mettez à jour",
    ),
    (
        Key::ServiceCannotListTheReleasesOnGithub,
        "la liste des versions sur GitHub n’a pas pu être lue\u{a0}: {reason}",
    ),
    (
        Key::ServiceCannotStartTheInstaller,
        "le programme d’installation n’a pas pu démarrer\u{a0}: {reason}",
    ),
    (
        Key::ServiceThePackageIsNotSignedBy,
        "Le paquet n’est pas signé par une clé de confiance.",
    ),
    (
        Key::ServiceThePackageIsDamagedOrWas,
        "Le paquet est endommagé ou a été modifié.",
    ),
    (
        Key::ServiceThePackageIsNotAValid,
        "Le paquet n’est pas un plugin Open Record correct.",
    ),
    (
        Key::ServiceThisPluginNeedsADifferentVersion,
        "Ce plugin demande une autre version d’Open Record.",
    ),
    (
        Key::ServiceThisPluginDoesNotRunOn,
        "Ce plugin ne fonctionne pas sur ce système.",
    ),
    (
        Key::ServiceThePluginNeedsPermissionsThatWere,
        "Le plugin demande des autorisations qui n’ont pas été données.",
    ),
    (
        Key::ServiceNoSuchPluginIsInstalled,
        "Ce plugin n’est pas installé.",
    ),
    (
        Key::ServicePluginsCouldNotBeReadOr,
        "Les plugins n’ont pas pu être lus ou écrits.",
    ),
    // Free space, canvases, more sources and the virtual camera.
    (
        Key::ServiceTooLittleFreeSpaceToRecord,
        "Trop peu d’espace libre pour enregistrer\u{a0}: libérez de l’espace, choisissez un \
         autre dossier ou baissez le seuil d’arrêt dans les paramètres.",
    ),
    (
        Key::ServiceDiskSpaceIsLowTheRecording,
        "L’espace disque est faible\u{a0}: l’enregistrement s’arrête avant que le disque soit \
         plein.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStopLevelSo,
        "L’espace libre est passé sous le seuil d’arrêt\u{a0}: l’enregistrement s’est \
         arrêté\u{a0}; le fichier a été gardé.",
    ),
    (
        Key::ServiceNoMobileCanvasIsOnTurn,
        "Aucun canevas Mobile n’est allumé\u{a0}: allumez-en un dans Paramètres > Vidéo, ou \
         enregistrez un autre canevas.",
    ),
    (
        Key::ServiceNoPcCanvasIsOnTurn,
        "Aucun canevas PC n’est allumé\u{a0}: allumez-en un dans Paramètres > Vidéo, ou \
         enregistrez un autre canevas.",
    ),
    (
        Key::ServiceDoesNotTakeSoundChooseMp4,
        "{container} n’accepte pas le son {codec}\u{a0}: choisissez {formats}, un autre codec \
         dans Paramètres > Audio, ou aucune piste.",
    ),
    (Key::ServiceMp4OrMkv, "MP4 ou MKV"),
    (Key::ServiceMp4MkvOrWebm, "MP4, MKV ou WebM"),
    (
        Key::ServiceThereIsNotEnoughFreeSpace,
        "Il n’y a pas assez d’espace libre pour la réserve de secours.",
    ),
    (
        Key::ServiceTheEmergencyReserveCouldNotBe,
        "La réserve de secours n’a pas pu être écrite ou supprimée.",
    ),
    (
        Key::ServiceChoosingAFolderForTheDelay,
        "Le choix d’un dossier pour le délai n’est pas disponible dans cette version.",
    ),
    (
        Key::ServiceThisPermissionCannotBeAskedFor,
        "Cette autorisation ne peut pas être demandée ici.",
    ),
    (
        Key::ServiceThePermissionRequestFailed,
        "La demande d’autorisation n’a pas abouti.",
    ),
    (
        Key::ServiceTooManyAlertsAreWaitingTo,
        "Trop d’alertes attendent d’être affichées.",
    ),
    (
        Key::ServiceThisAlertWidgetIsNotIn,
        "Ce widget d’alertes n’est pas dans les scènes.",
    ),
    (
        Key::ServiceTheCouldNotBeListed,
        "La liste n’a pas pu être lue ({what}).",
    ),
    (
        Key::ServiceTheChatWidgetCouldNotBe,
        "Le widget de chat n’a pas pu être dessiné.",
    ),
    (
        Key::ServiceThisBuildCannotCaptureCamerasOr,
        "Cette version ne peut pas capturer les caméras ni les cartes d’acquisition.",
    ),
    (
        Key::ServiceAddVideosToThePlaylist,
        "Ajoutez des vidéos à la playlist.",
    ),
    (
        Key::ServiceVideoFilesAreNotPlayedIn,
        "Les fichiers vidéo ne sont pas lus dans cette version.",
    ),
    (
        Key::ServiceThePlaylistCouldNotBeOpened,
        "La playlist n’a pas pu être ouverte.",
    ),
    (
        Key::ServiceThisVideoHasNoPicture,
        "Cette vidéo n’a pas d’image.",
    ),
    (
        Key::ServiceThisVideoIsLargerThan3840,
        "Cette vidéo dépasse 3840 × 2160.",
    ),
    (
        Key::ServiceConnectingToTheAddress,
        "Connexion à l’adresse.",
    ),
    (
        Key::ServiceTheAddressCouldNotBeOpened,
        "L’adresse n’a pas pu être ouverte.",
    ),
    (
        Key::ServiceTheStreamEnded,
        "Le flux s’est terminé.",
    ),
    (
        Key::ServiceTypeTheAddressOfTheStream,
        "Saisissez l’adresse du flux.",
    ),
    (
        Key::ServiceNetworkStreamsAreNotPlayedIn,
        "Les flux réseau ne sont pas lus dans cette version.",
    ),
    (
        Key::ServiceWindowsCannotReadWhatThis,
        "Ce système ne sait pas lire ce que cette adresse envoie.",
    ),
    (
        Key::ServiceThisComputerCannotReadWhatThisAddress,
        "Cet ordinateur ne sait pas lire ce que cette adresse envoie.",
    ),
    (
        Key::ServiceChooseTheSlideshowImages,
        "Choisissez les images du diaporama.",
    ),
    (
        Key::ServiceSlideshowFoldersAreNotReadIn,
        "Les dossiers de diaporama ne sont pas lus dans cette version.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsNoImage,
        "Le dossier du diaporama ne contient aucune image.",
    ),
    (
        Key::ServiceTheImageCouldNotBeDecoded,
        "L’image n’a pas pu être décodée.",
    ),
    (
        Key::ServiceTheImageWasNotDecodedInto,
        "L’image n’a pas pu être chargée en mémoire.",
    ),
    (
        Key::ServiceTheImageWasDecodedIntoA,
        "L’image est dans un format que les diaporamas ne savent pas afficher.",
    ),
    (
        Key::ServiceTheDecodedImageIsIncomplete,
        "L’image décodée est incomplète.",
    ),
    (Key::ServiceTheImageIsEmpty, "L’image est vide."),
    (Key::ServiceChooseAVideoFile, "Choisissez un fichier vidéo."),
    (
        Key::ServiceTheCameraOrCaptureCardIs,
        "La caméra ou la carte d’acquisition n’est pas branchée.",
    ),
    (
        Key::ServiceAnotherApplicationIsUsingTheCamera,
        "Une autre application utilise la caméra ou la carte d’acquisition.",
    ),
    (
        Key::ServiceCameraAccessIsTurnedOffIn,
        "L’accès à la caméra est désactivé dans les paramètres de confidentialité du système.",
    ),
    (
        Key::ServiceTheDeviceOffersNoFormatThe,
        "Le périphérique ne propose aucun format utilisable par la source.",
    ),
    (
        Key::ServiceTheDeviceCouldNotBeOpened,
        "Le périphérique n’a pas pu être ouvert après plusieurs essais.",
    ),
    (
        Key::ServiceTheCameraOrCaptureCardStopped,
        "La caméra ou la carte d’acquisition s’est arrêtée\u{a0}; elle est en cours de \
         réouverture.",
    ),
    (
        Key::ServiceTheCameraOrCaptureCardCould,
        "La caméra ou la carte d’acquisition n’a pas pu être ouverte.",
    ),
    (
        Key::ServiceTheStingerFolderCouldNotBe,
        "Le dossier du stinger n’a pas pu être ouvert.",
    ),
    (
        Key::ServiceChooseTheFolderOfTheStinger,
        "Choisissez le dossier des images du stinger, pas un fichier.",
    ),
    (
        Key::ServiceTheStingerFolderCouldNotBeRead,
        "Le dossier du stinger n’a pas pu être lu.",
    ),
    (
        Key::ServiceTheStingerFolderHoldsNoPng,
        "Le dossier du stinger ne contient aucune image PNG, JPEG, BMP, GIF ou WebP.",
    ),
    (
        Key::ServiceTheStingerHasFramesAtMost,
        "Le stinger a {count}\u{a0}images\u{a0}; {most} au plus sont jouées.",
    ),
    (
        Key::ServiceStingerFrameIsXPixelsAnd,
        "L’image {number} du stinger fait {width} x {height}\u{a0}pixels et la première \
         {first}\u{a0}: toutes doivent avoir la même taille.",
    ),
    (
        Key::ServiceTheStingerFramesOfPixelsWould,
        "Les {count}\u{a0}images du stinger de {size}\u{a0}pixels prendraient \
         {memory}\u{a0}Mio de mémoire\u{a0}; au plus {most}\u{a0}Mio.",
    ),
    (
        Key::ServiceChooseTheFolderOfTheStingerFrames,
        "choisissez le dossier des images du stinger",
    ),
    (
        Key::ServiceThisOperatingSystemHasNoSupported,
        "Ce système n’a pas de caméra virtuelle prise en charge.",
    ),
    (
        Key::ServiceOnLinuxTheCameraIsA,
        "Sous Linux, la caméra est un périphérique v4l2loopback, chargé hors d’Open Record.",
    ),
    (
        Key::ServiceV4l2loopbackIsNotLoaded,
        "Le module v4l2loopback n’est pas chargé. Installez v4l2loopback, puis chargez-le avec\u{a0}: \
         sudo modprobe v4l2loopback exclusive_caps=1 card_label=\"Open Record\"",
    ),
    (
        Key::ServiceV4l2loopbackHasNoDevice,
        "Le module v4l2loopback est chargé mais n’a aucun périphérique. Déchargez-le avec\u{a0}: sudo modprobe \
         -r v4l2loopback, puis chargez-le avec\u{a0}: sudo modprobe v4l2loopback exclusive_caps=1 \
         card_label=\"Open Record\"",
    ),
    (
        Key::ServiceThisAccountMayNotWriteTo,
        "ce compte ne peut pas écrire dans {name}\u{a0}: l’administrateur de cet \
         ordinateur peut l’y autoriser",
    ),
    (
        Key::ServiceMacosTakesASignedCamera,
        "Open Record n’a pas de caméra virtuelle sur macOS\u{a0}: macOS n’en accepte que d’une \
         application signée avec un compte développeur Apple payant, qu’Open Record n’a pas.",
    ),
    (
        Key::ServiceTheStoreCopyHasNoCamera,
        "La version du Microsoft Store n’a pas de caméra virtuelle\u{a0}: Windows n’en accepte \
         que d’un installateur. La version d’openrecord.studio l’a.",
    ),
    (
        Key::ServiceTheVirtualCameraNeedsWindows11,
        "La caméra virtuelle demande Windows 11, version 22000 ou plus récente.",
    ),
    (
        Key::ServiceTheCameraIsNotInstalledYet,
        "La caméra n’est pas encore installée.",
    ),
    (
        Key::ServiceTheCameraComponentIsMissingInstall,
        "Le composant caméra est introuvable. Installez-le de nouveau.",
    ),
    (
        Key::ServiceThisWindowsAccountIsNotSet,
        "Ce compte Windows n’est pas encore configuré pour la caméra.",
    ),
    (
        Key::ServiceThisWindowsAccountCannotBeIdentified,
        "Ce compte Windows ne peut pas être identifié.",
    ),
    (
        Key::ServiceMediaFoundationVirtualCamerasAreNot,
        "Les caméras virtuelles Media Foundation ne sont pas disponibles sur cette édition de \
         Windows ({detail}). Les éditions N de Windows demandent le Media Feature Pack.",
    ),
    (
        Key::ServiceWindowsDeniedCameraAccessTurnOn,
        "Windows a refusé l’accès à la caméra. Activez «\u{a0}Autoriser les applications de \
         bureau à accéder à votre caméra\u{a0}» dans Paramètres > Confidentialité et sécurité \
         > Caméra.",
    ),
    (
        Key::ServiceTheVirtualCameraNeeds64Bit,
        "La caméra virtuelle demande Windows 11 en 64\u{a0}bits.",
    ),
    (
        Key::ServiceOpenRecordCouldNotAskWindows,
        "Open Record n’a pas pu demander l’autorisation à Windows.",
    ),
    (
        Key::ServiceTheCameraComponentOfThisBuild,
        "Le composant caméra de cette version ne fonctionne pas sur ce PC.",
    ),
    (
        Key::ServiceThisWindowsAccountCannotBeGiven,
        "Ce compte Windows ne peut pas recevoir la caméra.",
    ),
    (
        Key::ServiceTheListeningDeviceDidNotStart,
        "Le périphérique d’écoute n’a pas démarré.",
    ),
    (
        Key::ServiceNoListeningDeviceWasFound,
        "Aucun périphérique d’écoute n’a été trouvé.",
    ),
    (
        Key::ServiceTheListeningDeviceCouldNotBeOpened,
        "Le périphérique d’écoute n’a pas pu être ouvert.",
    ),
    (
        Key::ServiceTheSoundOfThisVideoStopped,
        "Le son de cette vidéo s’est arrêté.",
    ),
    (
        Key::ServiceOpenRecordCannotPlaySoundOn,
        "Open Record ne sait pas encore lire le son sur ce système.",
    ),
    (
        Key::ServiceAPictureOfThisVideoCould,
        "Une image de cette vidéo n’a pas pu être lue.",
    ),
    (
        Key::ServiceThisPictureCouldNotBeRead,
        "Cette image n’a pas pu être lue.",
    ),
    (
        Key::ServiceOpenRecordCannotPlayVideosOn,
        "Open Record ne sait pas encore lire les vidéos sur ce système.",
    ),
    (
        Key::ServiceClipsNeedMobile,
        "Pour les clips du canevas mobile, activez-le dans Paramètres > Vidéo.",
    ),
    (
        Key::ServiceClipOneCanvas,
        "Un seul des deux canevas a été enregistré. {reason}",
    ),
    (
        Key::ServiceClipsNoDisk,
        "Les clips ne peuvent pas être gardés sur le disque ici\u{a0}: ils restent en mémoire.",
    ),
    (
        Key::ServiceClipsDiskFailed,
        "Le fichier des clips n’a pas pu être créé\u{a0}: ils restent en mémoire.",
    ),
    (
        Key::ServiceClipsDiskFull,
        "Le disque est plein\u{a0}: les clips restent en mémoire.",
    ),
    (
        Key::ServiceClipsNoFolder,
        "Le dossier du délai instantané est inutilisable\u{a0}: les clips restent en mémoire. Choisissez-en un autre sur la page Délai instantané des paramètres.",
    ),
    (
        Key::ServiceClipsNeedGbOnDisk,
        "Les clips demandent {needed}\u{a0}Go sur le disque et {available}\u{a0}Go sont libres\u{a0}: ils restent en mémoire.",
    ),
    (
        Key::ServiceClipsNeedAnEncoder,
        "Les clips sans enregistrement demandent un encodeur H.264 sur la carte graphique.",
    ),
    (
        Key::ServiceClipsCouldNotStart,
        "Les clips n’ont pas pu démarrer.",
    ),
];
