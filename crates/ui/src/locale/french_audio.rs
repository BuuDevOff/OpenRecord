//! The French table of the audio views: the routing matrix and the
//! messages the routing views share.

use super::Key;

/// The keys of the audio views whose French text is the English one:
/// names and words French spells the same way.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::RoutingModeSimple,
    Key::SimpleMicrophones,
    Key::SimpleApplications,
    Key::PanCentreShort,
    Key::PanCentre,
    Key::RouteShown,
    Key::SendPost,
    Key::ColourViolet,
    Key::ColourCyan,
];

/// The keys of the audio views with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // What the routing views say about a change.
    (
        Key::RoutingPendingOne,
        "Le routage a 1\u{a0}problème à corriger\u{a0}; le moteur garde le dernier routage \
         valide.",
    ),
    (
        Key::RoutingPendingMany,
        "Le routage a {count}\u{a0}problèmes à corriger\u{a0}; le moteur garde le dernier \
         routage valide.",
    ),
    (
        Key::RoutingUnsaved,
        "Vos changements audio fonctionnent mais seront perdus au prochain démarrage\u{a0}: {error}",
    ),
    (
        Key::RoutingNotApplied,
        "La modification du routage n’a pas été appliquée\u{a0}: {error}",
    ),
    // The routing matrix.
    (
        Key::MatrixHint,
        "Les flèches déplacent, Espace connecte ou déconnecte, + et - changent le gain, \
         0 le remet à 0\u{a0}dB, F2 renomme la piste, Ctrl+Z annule.",
    ),
    (
        Key::MatrixUnavailable,
        "La matrice de routage n’est pas disponible",
    ),
    (Key::MatrixReading, "Lecture du routage audio"),
    (
        Key::MatrixReadingDetail,
        "La matrice s’affiche une fois le routage lu.",
    ),
    (Key::MatrixEmpty, "Rien à router pour l’instant"),
    (
        Key::MatrixEmptyDetail,
        "Ajoutez une source audio et une piste pour les relier ici.",
    ),
    (
        Key::MatrixName,
        "Matrice de routage\u{a0}: sources audio par pistes de sortie",
    ),
    (Key::MatrixCorner, "Sources \u{2192} Pistes"),
    (Key::MatrixCellName, "{source} vers {track}"),
    (Key::MatrixSaid, "{source} vers {track}\u{a0}: {state}"),
    (
        Key::MatrixGainReset,
        "Remettre le gain du point de croisement à 0\u{a0}dB",
    ),
    (
        Key::MatrixGainRaise,
        "Monter le gain du point de croisement de 1\u{a0}dB",
    ),
    (
        Key::MatrixGainLower,
        "Baisser le gain du point de croisement de 1\u{a0}dB",
    ),
    (Key::MatrixConnected, "connecté à {gain}"),
    (Key::MatrixConnectedMuted, "connecté à {gain}, coupé"),
    (Key::MatrixNotConnected, "non connecté"),
    (
        Key::MatrixThrough,
        "non connecté\u{a0}; l’atteint par {bus}",
    ),
    (
        Key::MatrixBadName,
        "Nommez la piste avec 1 à 64\u{a0}caractères, sans caractère de contrôle.",
    ),
    (Key::MatrixTrackName, "Nom de la piste"),
    (Key::MatrixRenameField, "Nom de {name}"),
    (Key::MatrixRenameTitle, "Renommer {name}"),
    (
        Key::MatrixNotRenamed,
        "La piste n’a pas été renommée\u{a0}: {error}",
    ),
    (
        Key::MatrixHistoryFailed,
        "Le routage n’a pas pu annuler ou rétablir\u{a0}: {error}",
    ),
    // The Simple and Advanced modes on the Audio page.
    (Key::RoutingModeName, "Mode de routage"),
    (Key::RoutingModeSimple, "Simple"),
    (Key::RoutingModeAdvanced, "Avancé"),
    (
        Key::RoutingModeSimpleCaption,
        "Chaque source avec son volume, sa coupure et les pistes qu’elle atteint. Une case \
         grisée est une piste que la source atteint par un bus\u{a0}; le mode Avancé la \
         modifie. Les modifications s’appliquent aussitôt.",
    ),
    (
        Key::RoutingModeAdvancedCaption,
        "Quelles sources alimentent quelles pistes directement, et avec quel gain. Un anneau \
         marque une source qui atteint une piste par un bus. Les modifications s’appliquent \
         aussitôt.",
    ),
    (
        Key::RoutingModeNotSaved,
        "Le mode reste en usage jusqu’à la fermeture d’Open Record\u{a0}: il n’a pas pu être \
         enregistré.",
    ),
    (Key::SimpleMicrophones, "Microphones"),
    (Key::SimpleDesktopAudio, "Audio du bureau"),
    (Key::SimpleApplications, "Applications"),
    (
        Key::SimpleSourceGone,
        "La source n’est plus dans le routage.",
    ),
    (Key::SimpleUnavailable, "Le routage n’est pas disponible"),
    (
        Key::SimpleReadingDetail,
        "Les sources s’affichent une fois le routage lu.",
    ),
    (
        Key::SimpleEmpty,
        "Aucun microphone, audio du bureau ni application",
    ),
    (
        Key::SimpleEmptyDetail,
        "Ajoutez-en avec Ajouter une source, sur cette page.",
    ),
    (
        Key::SimpleHiddenOne,
        "{count}\u{a0}autre source du routage s’affiche en mode Avancé.",
    ),
    (
        Key::SimpleHiddenMany,
        "{count}\u{a0}autres sources du routage s’affichent en mode Avancé.",
    ),
    (Key::SimpleVolumeName, "Volume de {name}"),
    (Key::SimpleMuteName, "Couper {name}"),
    (Key::SimpleMuted, "Coupé"),
    (Key::SimpleMute, "Couper"),
    (
        Key::SimpleThroughName,
        "{source} vers {track}, par {bus}\u{a0}: à modifier en mode Avancé",
    ),
    (Key::SimpleVia, "par {bus}"),
    // The mixer's dock, strips, sends and colours.
    (Key::MixerTitle, "Table de mixage"),
    (Key::MixerDockRight, "Ancrer à droite"),
    (
        Key::MixerDockRightName,
        "Ancrer la table de mixage à droite",
    ),
    (Key::MixerDockBelow, "Ancrer en bas"),
    (
        Key::MixerDockBelowName,
        "Ancrer la table de mixage sous l’aperçu",
    ),
    (Key::MixerShowName, "Afficher la table de mixage"),
    (Key::MixerHideName, "Masquer la table de mixage"),
    (Key::MixerShow, "Afficher"),
    (Key::MixerHide, "Masquer"),
    (Key::MixerViewName, "Vue de la table de mixage"),
    (Key::MixerTabStrips, "Tranches"),
    (Key::MixerTabStripsName, "Tranches de la table de mixage"),
    (Key::MixerTabPatchbay, "Baie de brassage"),
    (Key::MixerTabPatchbayName, "Baie de brassage du routage"),
    (Key::MixerUnavailable, "Pas de table de mixage audio"),
    (Key::MixerEmpty, "Aucune source audio"),
    (
        Key::MixerEmptyDetail,
        "Le routage audio n’a ni entrée, ni bus, ni piste.",
    ),
    (
        Key::MixerNotApplied,
        "La modification de la table de mixage n’a pas été appliquée\u{a0}: {error}",
    ),
    (
        Key::MixerTrimNotApplied,
        "La modification du gain d’entrée n’a pas été appliquée\u{a0}: {error}",
    ),
    (
        Key::MixerHistoryFailed,
        "La table de mixage n’a pas pu annuler ou rétablir\u{a0}: {error}",
    ),
    (
        Key::StripLabelName,
        "{name}\u{a0}: renommer ou changer la couleur",
    ),
    (Key::StripFaderName, "Fader de {name}"),
    (
        Key::StripSoloName,
        "Écouter {name} en solo sur le bus de retour",
    ),
    (
        Key::StripClipName,
        "Saturation sur {name}\u{a0}: appuyez pour effacer",
    ),
    (Key::StripEffectsName, "Effets de {name}"),
    (Key::StripPanName, "Panoramique de {name}"),
    (Key::StripTrimName, "Gain d’entrée de {name}"),
    (Key::PanCentreShort, "C"),
    (Key::PanLeftShort, "G{at}"),
    (Key::PanRightShort, "D{at}"),
    (Key::PanCentre, "Centre"),
    (Key::PanLeft, "{at}\u{a0}% à gauche"),
    (Key::PanRight, "{at}\u{a0}% à droite"),
    (
        Key::MonitorRecorded,
        "{input} enregistre votre retour une seconde fois. Choisissez un autre périphérique de \
         retour dans Paramètres > Audio.",
    ),
    (
        Key::MonitorFeedback,
        "Cette entrée enregistre le périphérique où joue le retour\u{a0}: il y aurait un larsen",
    ),
    (Key::MonitorOff, "Retour coupé"),
    (Key::MonitorOnly, "Retour seul (sortie coupée)"),
    (Key::MonitorAndOutput, "Retour et sortie"),
    (Key::MonitorShortOff, "Ret"),
    (Key::MonitorShortOnly, "Seul"),
    (Key::MonitorShortBoth, "Ret+"),
    (Key::MonitorSpoken, "Retour de {name}\u{a0}: {mode}"),
    (
        Key::MonitorNotChanged,
        "Le retour n’a pas été modifié\u{a0}: {error}",
    ),
    (Key::MonitorMenuName, "Retour"),
    (Key::RouteNoSend, "aucun envoi Aux"),
    (Key::RouteOneSend, "envoie à 1\u{a0}bus Aux"),
    (Key::RouteSends, "envoie à {count}\u{a0}bus Aux"),
    (Key::RouteHeard, "entendu sur le retour"),
    (Key::RouteNotHeard, "pas entendu sur le retour"),
    (Key::RouteShown, "{count} aux"),
    (Key::RouteSpoken, "{name}\u{a0}: {sent}\u{a0}; {monitor}"),
    (Key::SendLevelName, "Niveau de l’envoi de {from} vers {aux}"),
    (
        Key::SendTapName,
        "Envoyer {from} vers {aux} avant son fader",
    ),
    (
        Key::SendTapEffectsName,
        "Envoyer {from} vers {aux} avant ses effets",
    ),
    (Key::SendMuteName, "Couper l’envoi de {from} vers {aux}"),
    (Key::SendPreEffects, "Pré-FX"),
    (Key::SendPre, "Pré"),
    (Key::SendPost, "Post"),
    (Key::SendGone, "{connection} n’est plus un envoi"),
    (
        Key::SendNotApplied,
        "La modification de l’envoi n’a pas été appliquée\u{a0}: {error}",
    ),
    (Key::ColourSection, "Couleur"),
    (Key::ColourBlue, "Bleu"),
    (Key::ColourGreen, "Vert"),
    (Key::ColourAmber, "Ambre"),
    (Key::ColourRed, "Rouge"),
    (Key::ColourViolet, "Violet"),
    (Key::ColourCyan, "Cyan"),
    (Key::ColourSilver, "Argent"),
    (Key::ColourNone, "Sans couleur"),
    (
        Key::LabelBadName,
        "Nommez-le avec 1 à 64\u{a0}caractères, sans caractère de contrôle.",
    ),
    (Key::LabelFieldName, "Nom"),
    (
        Key::LabelNotChanged,
        "Le nom ou la couleur n’a pas été modifié\u{a0}: {error}",
    ),
    (Key::LabelMenuName, "Nom et couleur"),
    (Key::LabelRename, "Renommer…"),
    // The patchbay's menus, fields and link labels.
    (Key::PatchCurrent, "Actuelle"),
    (Key::PatchAddNode, "Ajouter un nœud…"),
    (Key::PatchPaste, "Coller"),
    (Key::PatchNothingCopied, "Rien n’a été copié"),
    (Key::PatchFit, "Ajuster à la vue"),
    (Key::PatchNothingToFit, "Rien à ajuster"),
    (Key::PatchUnmute, "Rétablir le son"),
    (Key::PatchNoFader, "Un processeur n’a pas de fader"),
    (Key::PatchGroup, "Grouper"),
    (Key::PatchGroupNodes, "Grouper {count}\u{a0}nœuds"),
    (Key::PatchRemove, "Supprimer"),
    (Key::PatchRemoveNodes, "Supprimer {count}\u{a0}nœuds"),
    (Key::PatchArrange, "Disposer"),
    (
        Key::PatchSelectBoxes,
        "Sélectionnez {count}\u{a0}boîtes ou plus",
    ),
    (Key::PatchAlignLeft, "Aligner les bords gauches"),
    (Key::PatchAlignRight, "Aligner les bords droits"),
    (Key::PatchAlignTop, "Aligner les bords supérieurs"),
    (Key::PatchAlignBottom, "Aligner les bords inférieurs"),
    (Key::PatchAlignCentresX, "Aligner les centres verticalement"),
    (
        Key::PatchAlignCentresY,
        "Aligner les centres horizontalement",
    ),
    (Key::PatchDistributeX, "Répartir horizontalement"),
    (Key::PatchDistributeY, "Répartir verticalement"),
    (Key::PatchExpand, "Déplier"),
    (Key::PatchCollapse, "Replier"),
    (Key::PatchUngroup, "Dégrouper"),
    (Key::PatchMakePre, "Passer avant le fader"),
    (
        Key::PatchMakePreMany,
        "Passer {count}\u{a0}liens avant le fader",
    ),
    (Key::PatchMakePreEffects, "Passer avant les effets"),
    (
        Key::PatchMakePreEffectsMany,
        "Passer {count}\u{a0}liens avant les effets",
    ),
    (
        Key::PatchTapTaken,
        "Un autre lien entre ces nœuds lit déjà à cet endroit",
    ),
    (Key::PatchDuplicate, "Dupliquer"),
    (Key::PatchDuplicateLinks, "Dupliquer {count}\u{a0}liens"),
    (
        Key::PatchEveryTapRead,
        "Les liens entre ces nœuds lisent déjà la source partout où c’est possible",
    ),
    (
        Key::PatchCopyPreEffects,
        "La copie lit sa source avant les effets. Les deux liens s’additionnent.",
    ),
    (
        Key::PatchCopyPre,
        "La copie lit sa source avant le fader. Les deux liens s’additionnent.",
    ),
    (
        Key::PatchCopyPost,
        "La copie lit sa source après le fader. Les deux liens s’additionnent.",
    ),
    (
        Key::PatchCopies,
        "Chaque copie lit sa source à un autre endroit. Elle s’additionne à son lien.",
    ),
    (Key::PatchMakePost, "Passer après le fader"),
    (
        Key::PatchMakePostMany,
        "Passer {count}\u{a0}liens après le fader",
    ),
    (Key::PatchMuteLinks, "Couper {count}\u{a0}liens"),
    (
        Key::PatchUnmuteLinks,
        "Rétablir le son de {count}\u{a0}liens",
    ),
    (Key::PatchRemoveLinks, "Supprimer {count}\u{a0}liens"),
    (Key::PatchResetGain, "Remettre le gain à 0\u{a0}dB"),
    (Key::PatchAtUnity, "Déjà à 0\u{a0}dB"),
    (Key::PatchNodeActions, "Actions du nœud"),
    (Key::PatchGroupActions, "Actions du groupe"),
    (Key::PatchLinkActions, "Actions des liens"),
    (Key::PatchActions, "Actions de la baie de brassage"),
    (Key::PatchFind, "Trouver un nœud"),
    (Key::PatchAdd, "Ajouter un nœud"),
    (Key::PatchGroupName, "Nom du groupe"),
    (Key::PatchNodeName, "Nom du nœud"),
    (Key::PatchRenameGroup, "Renommer le groupe"),
    (Key::PatchRenameNode, "Renommer le nœud"),
    (Key::PatchNoMatch, "Aucun résultat"),
    (Key::PatchOneMatch, "{count}\u{a0}résultat"),
    (Key::PatchMatches, "{count}\u{a0}résultats"),
    (Key::PatchNothingToAdd, "Rien à ajouter sous ce nom"),
    (Key::PatchPreEffectsGain, "Pré-FX {gain}"),
    (Key::PatchPreGain, "Pré {gain}"),
    (Key::PatchKeySection, "Son son fait baisser"),
    (Key::PatchKeyNothing, "Rien"),
    (
        Key::PatchKeyNoCompressor,
        "Ajoutez d’abord un compresseur à une tranche",
    ),
    (Key::PatchPlaysOn, "Joue sur"),
    (Key::PatchPlaysNowhere, "Aucun périphérique"),
    (Key::PatchPlaysDevices, "Un périphérique de lecture"),
    (Key::PatchSilent, "Silence"),
    // The sources of the Audio page.
    (Key::AudioSourcesTitle, "Sources sonores"),
    (
        Key::AudioSourcesCaption,
        "Ce qu’entend la console, et de combien chaque source est mixée plus tard, pour caler \
         son son sur une image qui arrive en retard. Une application fait aussi partie du son \
         du bureau\u{a0}: coupez l’un des deux pour ne l’entendre qu’une fois.",
    ),
    (Key::AudioSourcesAdd, "Ajouter une source"),
    (Key::AudioSourcesLookAgain, "Chercher à nouveau"),
    (Key::AudioSourcesClose, "Fermer"),
    (
        Key::AudioSourcesReading,
        "Recherche des périphériques audio.",
    ),
    (
        Key::AudioSourcesNotRead,
        "Les périphériques audio n’ont pas pu être listés\u{a0}: {reason}",
    ),
    (Key::AudioSourcesDevices, "Périphériques"),
    (Key::AudioSourcesApplications, "Applications audio"),
    (
        Key::AudioSourcesNoDevice,
        "Aucun autre périphérique à ajouter.",
    ),
    (
        Key::AudioSourcesNoApplication,
        "Aucune autre application ne joue de son. Lancez le sien, puis cherchez à nouveau.",
    ),
    (
        Key::AudioSourcesRefused,
        "Les applications ne peuvent pas être captées sur cet ordinateur\u{a0}: {reason}",
    ),
    (Key::AudioSourceAdd, "Ajouter"),
    (Key::AudioSourceAddName, "Ajouter {source}"),
    (Key::AudioSourceRemove, "Retirer"),
    (Key::AudioSourceRemoveName, "Retirer {source}"),
    (Key::AudioSourceMicrophone, "Micro"),
    (Key::AudioSourceDesktop, "Son du bureau"),
    (
        Key::AudioSourceDefaultMic,
        "Le micro par défaut, quel qu’il soit",
    ),
    (
        Key::AudioSourceDefaultPlayback,
        "Ce que joue le périphérique de lecture par défaut",
    ),
    (Key::AudioSourcePlayedBy, "Ce que joue {device}"),
    (
        Key::AudioSourceApplication,
        "L’application {name}, tant qu’elle joue",
    ),
    (
        Key::AudioSourceNetwork,
        "Le son en direct de {address}, tant qu’il est servi",
    ),
    (Key::AudioSourceNetworkName, "Réseau"),
    (
        Key::AudioSourcesPlugins,
        "Extensions qui fournissent du son",
    ),
    (
        Key::AudioSourcesNoPlugin,
        "Aucune autre extension installée ne fournit de son. Installez-en une dans Paramètres > Extensions.",
    ),
    (Key::AudioSourcePluginUnread, "Le son d’une extension"),
    (Key::AudioSourcePlugin, "Le son de l’extension {name}"),
    (
        Key::AudioSourcePluginStarting,
        "Le son de l’extension {name}, qui démarre",
    ),
    (
        Key::AudioSourcePluginOff,
        "Muette\u{a0}: l’extension {name} n’est pas en marche. Activez-la dans Paramètres > Extensions.",
    ),
    (
        Key::AudioSourcePluginStopped,
        "Muette\u{a0}: l’extension {name} s’est arrêtée de façon inattendue. Paramètres > Extensions indique si elle redémarre.",
    ),
    (
        Key::AudioSourcePluginMissing,
        "Muette\u{a0}: aucune extension installée ne fournit le son de {plugin}.",
    ),
    (
        Key::AudioSourcePluginLate,
        "Morceaux de son arrivés trop tard depuis le démarrage d’Open Record, remplacés par du silence\u{a0}: {count}.",
    ),
    (Key::AudioNetworkAdd, "Ajouter un son du réseau"),
    (Key::AudioNetworkClose, "Fermer le son du réseau"),
    (
        Key::AudioNetworkCaption,
        "Un autre ordinateur, ou un programme de celui-ci, peut servir son son en direct en WAV \
         sur HTTP, comme VLC et ffmpeg. Open Record s’y connecte tant que la source est dans la \
         console. Le son traverse le réseau en clair. S’il se coupe, mixez la source plus tard.",
    ),
    (Key::AudioNetworkAddress, "Adresse du son"),
    (
        Key::AudioNetworkAddressHelp,
        "Par exemple http://192.168.1.20:8000/live.wav.",
    ),
    (
        Key::AudioNetworkAddressWrong,
        "Saisissez l’adresse du son, par exemple http://192.168.1.20:8000/live.wav.",
    ),
    (
        Key::AudioNetworkProtocol,
        "Seules les adresses http:// peuvent être écoutées.",
    ),
    (
        Key::AudioNetworkPassword,
        "Retirez le nom d’utilisateur et le mot de passe\u{a0}: l’adresse est enregistrée telle \
         quelle.",
    ),
    (Key::AudioNetworkAddThis, "Ajouter ce son"),
    (Key::AudioSourceFile, "Un fichier audio"),
    (
        Key::AudioSourceSilent,
        "Muette\u{a0}: ce type de source n’est pas encore capté",
    ),
    (Key::AudioSourceUnnamed, "Un périphérique sans nom"),
    (Key::AudioDelayShown, "{ms}\u{a0}ms plus tard"),
    (
        Key::AudioDelayLess,
        "Mixer {source} 10\u{a0}ms plus tôt",
    ),
    (
        Key::AudioDelayMore,
        "Mixer {source} 10\u{a0}ms plus tard",
    ),
    // The VOD track and each channel's mix on the Audio page.
    (Key::AudioChannelsTitle, "Chaînes et VOD"),
    (
        Key::AudioChannelsCaption,
        "Ce qu’envoie chaque chaîne, et la piste gardée pour la rediffusion. La prochaine \
         diffusion les utilise.",
    ),
    (Key::AudioVodTrack, "Piste VOD"),
    (
        Key::AudioVodCaption,
        "Envoyée à côté du son du direct à Twitch, qui la garde pour la vidéo à la demande. \
         Les autres plateformes ne reçoivent que le son du direct.",
    ),
    (Key::AudioVodNone, "Aucune"),
    (
        Key::AudioChannelsNone,
        "Aucune chaîne n’est enregistrée. Ajoutez-en une dans Réglages, Destinations.",
    ),
    (
        Key::AudioChannelsNotRead,
        "Les chaînes n’ont pas pu être lues\u{a0}: {reason}",
    ),
    (Key::AudioMixStream, "Mix de diffusion"),
    (Key::AudioMixOwn, "Son propre mix"),
    (Key::AudioMixName, "Mix de {channel}"),
    (Key::AudioMixCarries, "Porte {mix}."),
    (
        Key::AudioMixCarriesOwn,
        "Porte son propre mix\u{a0}: chaque entrée à son fader, puis au niveau réglé ici.",
    ),
    (
        Key::AudioMixTooWide,
        "Réglée sur {mix}, qui a plus de deux canaux\u{a0}: le mix de diffusion est envoyé à \
         la place.",
    ),
    (Key::AudioOwnHeard, "{input} dans le mix de {channel}"),
    (
        Key::AudioOwnLower,
        "Baisser {input} de 1\u{a0}dB dans le mix de {channel}",
    ),
    (
        Key::AudioOwnRaise,
        "Monter {input} de 1\u{a0}dB dans le mix de {channel}",
    ),
    (Key::AudioOwnLeftOut, "Absente"),
    // The choice of the monitoring device on the Audio page.
    (Key::MonitorDeviceTitle, "Périphérique de retour"),
    (
        Key::MonitorDeviceCaption,
        "Le bus de retour joue ici tant qu’une entrée est dans le retour\u{a0}; rien ne joue sinon.",
    ),
    (Key::MonitorDeviceDefault, "Périphérique de lecture par défaut"),
    (Key::MonitorDeviceMissing, "{name} (non connecté)"),
    (Key::MonitorDeviceUnnamed, "Un périphérique sans nom"),
    (Key::MonitorDeviceReading, "Lecture des périphériques de lecture…"),
    (
        Key::MonitorDeviceReadFailed,
        "Les périphériques de lecture ne peuvent pas être lus\u{a0}: {error}.",
    ),
    (
        Key::MonitorDeviceNotChanged,
        "Le périphérique de retour n’a pas été changé\u{a0}: {error}.",
    ),
];
