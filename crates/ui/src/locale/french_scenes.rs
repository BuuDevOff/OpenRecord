//! The French table of the scenes rail (ADR-0207).

use super::Key;

/// The keys of the scenes rail whose French text is the English one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::CollectionSection,
    Key::SourceKindImage,
    Key::DeviceFormat,
    Key::SlideshowTransition,
    Key::MediaPause,
];

/// The keys of the scenes rail with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The collection menu.
    (
        Key::CollectionBusy,
        "Attendez la fin de la dernière modification",
    ),
    (
        Key::CollectionNameTaken,
        "Une autre collection porte ce nom.",
    ),
    (
        Key::CollectionDeleteOpen,
        "Ouvrez une autre collection avant de supprimer celle-ci.",
    ),
    (
        Key::CollectionUnknown,
        "Cette collection n’existe plus. La liste est maintenant à jour.",
    ),
    (
        Key::CollectionNotChanged,
        "Les collections n’ont pas pu être modifiées\u{a0}: {reason}.",
    ),
    (Key::CollectionSection, "Collections"),
    (Key::CollectionListingOthers, "{name} (lecture des autres…)"),
    (Key::CollectionOpenHint, "Ouverte"),
    (Key::CollectionNew, "Nouvelle collection"),
    (Key::CollectionDuplicate, "Dupliquer la collection"),
    (Key::CollectionRename, "Renommer la collection…"),
    (Key::CollectionListing, "Lecture des collections"),
    (
        Key::CollectionAddAnother,
        "Ajoutez d’abord une autre collection",
    ),
    (Key::CollectionRemove, "Supprimer la collection…"),
    (Key::CollectionImport, "Importer une collection…"),
    (Key::CollectionExport, "Exporter la collection…"),
    (Key::CollectionUnreadable, "Impossible à ouvrir"),
    (
        Key::CollectionRemoveUnreadable,
        "Supprimer la collection illisible {number}…",
    ),
    (
        Key::CollectionRemoveUnreadableQuestion,
        "Supprimer cette collection\u{a0}? Elle ne peut pas être ouverte et quitte la liste. \
         Son fichier est mis de côté.",
    ),
    (
        Key::CollectionRemoveOpenQuestionOne,
        "Supprimer la collection «\u{a0}{name}\u{a0}» et sa scène\u{a0}? «\u{a0}{next}\u{a0}» \
         s’ouvre à sa place. Son fichier est mis de côté.",
    ),
    (
        Key::CollectionRemoveOpenQuestionMany,
        "Supprimer la collection «\u{a0}{name}\u{a0}» et ses {count}\u{a0}scènes\u{a0}? \
         «\u{a0}{next}\u{a0}» s’ouvre à sa place. Son fichier est mis de côté.",
    ),
    (
        Key::CollectionRemoveQuestion,
        "Supprimer la collection «\u{a0}{name}\u{a0}»\u{a0}? Son fichier est mis de côté.",
    ),
    (
        Key::CollectionNotListed,
        "Les collections n’ont pas pu être listées\u{a0}: {reason}.",
    ),
    (Key::CollectionNoScenes, "Aucune scène à exporter"),
    (Key::CollectionNotOpened, "Collection non ouverte. {reason}"),
    (
        Key::CollectionMadeNotOpened,
        "Collection créée mais non ouverte. {reason}",
    ),
    (
        Key::CollectionCopyNotOpened,
        "Copie créée mais non ouverte. {reason}",
    ),
    (
        Key::CollectionNotRemoved,
        "Collection non supprimée. {reason}",
    ),
    (Key::CollectionImportPrompt, "Importer"),
    (
        Key::CollectionImportNoDialog,
        "Impossible d’importer la collection\u{a0}: la boîte de dialogue des fichiers ne s’est \
         pas ouverte.",
    ),
    (
        Key::CollectionImportFailed,
        "Impossible d’importer la collection\u{a0}: {reason}.",
    ),
    (
        Key::CollectionNotImported,
        "Collection non importée. {reason}",
    ),
    (
        Key::CollectionImportedNotOpened,
        "Collection importée mais non ouverte. {reason}",
    ),
    (Key::CollectionNameNotChanged, "Nom non modifié. {reason}"),
    (
        Key::CollectionButtonName,
        "Collection de scènes\u{a0}: {name}",
    ),
    // Scene and source files.
    (
        Key::ScenesImportNoDialog,
        "Impossible d’importer les scènes\u{a0}: la boîte de dialogue des fichiers ne s’est \
         pas ouverte.",
    ),
    (
        Key::ScenesExportNoDialog,
        "Impossible d’exporter les scènes\u{a0}: la boîte de dialogue des fichiers ne s’est \
         pas ouverte.",
    ),
    (
        Key::ScenesImportFailed,
        "Impossible d’importer les scènes\u{a0}: {reason}.",
    ),
    (
        Key::ScenesExportFailed,
        "Impossible d’exporter les scènes\u{a0}: {reason}.",
    ),
    (Key::ScenesImportedOne, "1 scène importée."),
    (Key::ScenesImportedMany, "{count} scènes importées."),
    (Key::ScenesExported, "Exporté dans {file}."),
    (
        Key::ScenesFilesMissing,
        "Des fichiers ne sont pas sur cet ordinateur. Choisissez-les de nouveau dans le menu \
         de chaque source\u{a0}: {names}.",
    ),
    (
        Key::ScenesFilesMissingMore,
        "Des fichiers ne sont pas sur cet ordinateur. Choisissez-les de nouveau dans le menu \
         de chaque source\u{a0}: {names} et {count} de plus.",
    ),
    (
        Key::ScenesImportTarget,
        "Introuvables ici, choisissez ce qu’elles capturent\u{a0}: {names}.",
    ),
    (
        Key::ScenesImportContent,
        "Redonnez leur fichier, leur adresse ou leur texte\u{a0}: {names}.",
    ),
    (
        Key::ScenesImportSound,
        "Les sons se règlent dans le mélangeur, ces sources sont donc laissées de côté\u{a0}: \
         {names}.",
    ),
    (
        Key::ScenesImportUnknown,
        "Open Record n’a pas de source de ce type, elles sont donc laissées de côté\u{a0}: \
         {names}.",
    ),
    (
        Key::ScenesImportFilters,
        "Certains de leurs filtres sont laissés de côté\u{a0}: {names}.",
    ),
    (
        Key::ScenesImportLook,
        "Leur aspect peut changer\u{a0}: {names}.",
    ),
    (Key::ScenesImportMore, "{names} et {count} de plus"),
    // The kinds of source.
    (Key::SourceKindDisplay, "Écran"),
    (Key::SourceKindWindow, "Fenêtre"),
    (Key::SourceFullScreenGame, "Jeu en plein écran"),
    (Key::SourceKindVideoDevice, "Périphérique vidéo"),
    (Key::SourceKindImage, "Image"),
    (Key::SourceKindColor, "Couleur"),
    (Key::SourceKindText, "Texte"),
    (Key::SourceKindSlideshow, "Diaporama"),
    (Key::SourceKindVideoFile, "Fichier vidéo"),
    (Key::SourceKindMediaPlaylist, "Playlist de médias"),
    (Key::SourceKindAudioFile, "Fichier audio"),
    (Key::SourceKindPlugin, "Extension"),
    (Key::PluginSourceLoading, "Recherche des extensions…"),
    (
        Key::PluginSourceNone,
        "Aucune extension installée ne fournit d’image. Installez-en une dans Paramètres > Extensions.",
    ),
    (Key::PluginSourceMissing, "L’extension choisie n’est pas installée."),
    (Key::PluginSourceUnreadable, "Les extensions installées n’ont pas pu être lues."),
    (Key::PluginSettingNoPicture, "Retirer cette image"),
    (Key::PluginPictureNotFound, "Cette image est introuvable ou illisible."),
    (Key::PluginPictureNotOne, "Ce fichier n’est pas une image PNG, JPEG, WebP, GIF ou BMP."),
    (Key::PluginPictureTooLarge, "Cette image est trop lourde\u{a0}: 16 Mo au maximum."),
    (Key::PluginSourceNotChosen, "Choisissez une extension."),
    (Key::PluginSourceNotInThisBuild, "Les extensions ne sont pas disponibles dans cette version."),
    (
        Key::PluginSourceNotRunning,
        "Cette extension n’est pas lancée. Activez-la dans Paramètres > Extensions.",
    ),
    (Key::PluginSourceTextNotDrawn, "Le texte de l’extension n’a pas pu être dessiné."),
    // Rows, captions and questions.
    (Key::ScenesMissing, "Introuvable"),
    (Key::ScenesGroup, "Groupe"),
    (Key::ScenesNestedScene, "Scène imbriquée"),
    (Key::ScenesGroupEmpty, "Groupe · vide"),
    (Key::ScenesGroupOne, "Groupe · {count}\u{a0}élément"),
    (Key::ScenesGroupMany, "Groupe · {count}\u{a0}éléments"),
    (Key::ScenesNotChosen, "non choisi"),
    (Key::ScenesTextEmpty, "vide"),
    (Key::ScenesContainsThis, "Contient cette scène"),
    (Key::ScenesTooDeep, "Imbrication trop profonde"),
    (Key::ScenesCannotPlace, "Ne peut pas être placée ici"),
    (
        Key::ScenesRemoveScene,
        "Supprimer «\u{a0}{name}\u{a0}»\u{a0}? Vous pourrez annuler.",
    ),
    (
        Key::ScenesRemoveSceneHostedOne,
        "Supprimer «\u{a0}{name}\u{a0}»\u{a0}? Elle sera aussi retirée de {count}\u{a0}autre \
         scène. Vous pourrez annuler.",
    ),
    (
        Key::ScenesRemoveSceneHostedMany,
        "Supprimer «\u{a0}{name}\u{a0}»\u{a0}? Elle sera aussi retirée de {count}\u{a0}autres \
         scènes. Vous pourrez annuler.",
    ),
    (
        Key::ScenesRemoveItem,
        "Supprimer «\u{a0}{name}\u{a0}»\u{a0}? Les sources utilisées nulle part ailleurs \
         partent aussi. Vous pourrez annuler.",
    ),
    (
        Key::ScenesRemoveInstanceOne,
        "Supprimer «\u{a0}{name}\u{a0}»\u{a0}? Sa source reste à {count}\u{a0}autre endroit. \
         Vous pourrez annuler.",
    ),
    (
        Key::ScenesRemoveInstanceMany,
        "Supprimer «\u{a0}{name}\u{a0}»\u{a0}? Sa source reste à {count}\u{a0}autres endroits. \
         Vous pourrez annuler.",
    ),
    (
        Key::ScenesRemoveGroupOne,
        "Supprimer «\u{a0}{name}\u{a0}» et l’élément qu’il contient\u{a0}? Les sources \
         utilisées nulle part ailleurs partent aussi. Vous pourrez annuler.",
    ),
    (
        Key::ScenesRemoveGroupMany,
        "Supprimer «\u{a0}{name}\u{a0}» et les {inside}\u{a0}éléments qu’il contient\u{a0}? \
         Les sources utilisées nulle part ailleurs partent aussi. Vous pourrez annuler.",
    ),
    (
        Key::ScenesRemoveItems,
        "Supprimer {count}\u{a0}éléments\u{a0}? Les sources utilisées nulle part ailleurs \
         partent aussi. Vous pourrez annuler.",
    ),
    (
        Key::ScenesRemoveItemsGroupedOne,
        "Supprimer {count}\u{a0}éléments et {inside}\u{a0}élément groupé\u{a0}? Les sources \
         utilisées nulle part ailleurs partent aussi. Vous pourrez annuler.",
    ),
    (
        Key::ScenesRemoveItemsGroupedMany,
        "Supprimer {count}\u{a0}éléments et {inside}\u{a0}éléments groupés\u{a0}? Les sources \
         utilisées nulle part ailleurs partent aussi. Vous pourrez annuler.",
    ),
    (Key::ScenesNameTaken, "Une autre scène porte ce nom."),
    (Key::ScenesNameEmpty, "Saisissez un nom."),
    (
        Key::ScenesNameTooLong,
        "Utilisez au plus {max}\u{a0}caractères.",
    ),
    (
        Key::ScenesNameControl,
        "Retirez les caractères de contrôle.",
    ),
    (
        Key::ScenesCycle,
        "Une scène ne peut pas se contenir elle-même.",
    ),
    (
        Key::ScenesNestTooDeep,
        "Les scènes s’imbriquent sur {max}\u{a0}niveaux au plus.",
    ),
    (
        Key::ScenesGroupInGroup,
        "Un groupe ne peut pas aller dans un groupe.",
    ),
    (
        Key::ScenesGroupNotUniform,
        "Les éléments ne peuvent pas entrer dans un groupe étiré de façon inégale, ni en \
         sortir.",
    ),
    (Key::ScenesLocked, "L’élément est verrouillé."),
    // A video device source's settings.
    (
        Key::DeviceLooking,
        "Recherche des caméras et des cartes d’acquisition…",
    ),
    (
        Key::DeviceNoneFound,
        "Aucune caméra ni carte d’acquisition trouvée.",
    ),
    (
        Key::DeviceChosenMissing,
        "Le périphérique choisi n’est pas branché.",
    ),
    (
        Key::DeviceUnsupported,
        "Les caméras et les cartes d’acquisition ne sont pas encore prises en charge sur ce \
         système.",
    ),
    (
        Key::DeviceNotConnected,
        "Le périphérique n’est pas branché.",
    ),
    (
        Key::DeviceAccessDenied,
        "L’accès à la caméra est désactivé dans les paramètres de confidentialité du système.",
    ),
    (
        Key::DeviceBusy,
        "Une autre application utilise le périphérique.",
    ),
    (Key::DeviceUnreadable, "Le périphérique n’a pas pu être lu."),
    (Key::DeviceFormat, "Format"),
    (
        Key::DeviceReadingFormats,
        "Lecture des formats du périphérique…",
    ),
    (Key::DeviceAutomatic, "Automatique"),
    (
        Key::DeviceMoreNotListed,
        "{count}\u{a0}de plus, non listés.",
    ),
    (
        Key::DeviceClosestFormat,
        "Le format choisi n’est pas proposé\u{a0}: le plus proche est utilisé.",
    ),
    (Key::DeviceRunsIn, "Fonctionne en {mode}, {format}."),
    (Key::DeviceReadFormats, "Relire les formats"),
    (Key::DeviceOtherFormat, "Autre format"),
    (
        Key::DeviceOtherFormatSentence,
        "Open Record utilise déjà ce périphérique en {mode}. En attendant, cette source montre \
         cette image.",
    ),
    // A slideshow source's settings.
    (Key::SlideshowNoImage, "Aucune image choisie."),
    (Key::SlideshowOneImage, "{count}\u{a0}image"),
    (Key::SlideshowImages, "{count}\u{a0}images"),
    (Key::PlaylistOneVideo, "{count}\u{a0}vidéo"),
    (Key::PlaylistVideos, "{count}\u{a0}vidéos"),
    (Key::SlideshowAFolder, "Un dossier"),
    (Key::SlideshowFolder, "Dossier\u{a0}: {name}"),
    (Key::SlideshowChooseImages, "Choisir des images…"),
    (Key::SlideshowChooseFolder, "Choisir un dossier…"),
    (Key::SlideshowDuration, "Durée"),
    (Key::SlideshowOther, "Autre"),
    (Key::SlideshowTransition, "Transition"),
    (Key::SlideshowCut, "Coupe"),
    (Key::SlideshowFade, "Fondu"),
    (Key::SlideshowAtTheEnd, "À la fin"),
    (Key::SlideshowLoop, "Boucler"),
    (Key::SlideshowStop, "Arrêter"),
    (Key::SlideshowShuffle, "Ordre aléatoire"),
    (Key::SlideshowOn, "Oui"),
    (Key::SlideshowOff, "Non"),
    (
        Key::SlideshowTooMany,
        "Un diaporama affiche au plus {max}\u{a0}images\u{a0}: choisissez-en moins, ou leur \
         dossier.",
    ),
    (
        Key::SlideshowBadPath,
        "Le chemin de ce fichier ne peut pas être utilisé.",
    ),
    (Key::SlideshowChoosePrompt, "Choisir"),
    (
        Key::SlideshowNoDialog,
        "La boîte de dialogue des fichiers du système ne s’est pas ouverte.",
    ),
    // A media playlist's and an audio file's settings.
    (Key::MediaAddVideosFirst, "Ajoutez d’abord des vidéos"),
    (Key::MediaAddVideos, "Ajouter des vidéos…"),
    (Key::MediaAddPrompt, "Ajouter"),
    (Key::MediaPlay, "Lire"),
    (Key::MediaPause, "Pause"),
    (Key::MediaPlaying, "En lecture"),
    (Key::MediaPaused, "En pause"),
    (Key::MediaPrevious, "Précédente"),
    (Key::MediaNext, "Suivante"),
    (Key::MediaOrder, "Ordre"),
    (Key::MediaInOrder, "Dans l’ordre"),
    (Key::MediaShuffled, "Aléatoire"),
    (Key::MediaWhenShown, "À l’affichage"),
    (Key::MediaRestart, "Recommencer"),
    (Key::MediaResume, "Reprendre"),
    (Key::MediaPlayOn, "Continuer"),
    (Key::MediaNoVideo, "Aucune vidéo choisie."),
    (Key::MediaVideos, "Vidéos"),
    (Key::MediaMoreVideos, "Et {count}\u{a0}de plus."),
    (Key::MediaOneVideo, "La liste n’a qu’une vidéo"),
    (Key::MediaPlayingEarlier, "Monter la vidéo en lecture"),
    (Key::MediaPlayingLater, "Descendre la vidéo en lecture"),
    (Key::MediaRemovePlaying, "Retirer la vidéo en lecture"),
    (
        Key::MediaPlayingFile,
        "Lecture de {number} sur {count}\u{a0}: {name}",
    ),
    (
        Key::MediaNotPlaying,
        "Pas de lecture\u{a0}: la playlist est lue tant que sa scène est affichée.",
    ),
    (
        Key::MediaVideoBadPath,
        "Le chemin d’un fichier ne peut pas être utilisé.",
    ),
    (
        Key::MediaPlaylistFull,
        "La playlist contient déjà autant de vidéos que possible.",
    ),
    (Key::MediaNoAudio, "Aucun fichier audio choisi."),
    (
        Key::MediaAudioHeard,
        "S’entend dans la table de mixage tant que sa scène est affichée. Fichiers WAV, MP3, AAC, FLAC et WMA.",
    ),
    (Key::MediaChooseAudio, "Choisir un fichier audio…"),
    // Les sources de réseau.
    (Key::SourceKindNetwork, "Flux réseau"),
    (Key::NetworkNoAddress, "Aucune adresse saisie."),
    (
        Key::NetworkHow,
        "Les images d’une adresse http ou https, sans leur son.",
    ),
    (Key::NetworkType, "Saisir l’adresse…"),
    (Key::NetworkField, "Adresse du flux"),
    (
        Key::NetworkRefused,
        "Saisissez une adresse qui commence par http:// ou https://, sans nom ni mot de passe.",
    ),
    (Key::MediaSoundNone, "Ce fichier n’a pas de son."),
    (
        Key::MediaSoundFormat,
        "Ne s’entend pas : cet ordinateur n’a pas de décodeur pour le son de ce fichier.",
    ),
    (
        Key::MediaSoundMissing,
        "Ne s’entend pas : le fichier est introuvable.",
    ),
    (
        Key::MediaSoundUnreadable,
        "Ne s’entend pas : le son de ce fichier n’a pas pu être lu.",
    ),
    (Key::MediaSoundOfFile, "{name} : {problem}"),
    (
        Key::MediaSoundNoRoom,
        "Ne s’entend pas : la table de mixage n’a plus de place pour une source. Supprimez-en une \
         dans sa baie de brassage, puis changez de scène.",
    ),
];
