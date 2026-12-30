//! The French table of the Production tab's strings on the catalog. Same
//! rules as `french.rs`; numbers take a decimal comma and a no-break
//! space before `%`, and bitrates read in kbit/s and Mbit/s.

use super::Key;

/// The keys of the Production tab with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // Production: the stream's status, beside Go Live and on each channel's row.
    (Key::StreamNoServer, "Ni serveur ni clé"),
    (Key::StreamNoProtocol, "Protocole non géré"),
    (Key::StreamNoCodec, "Codec refusé"),
    (Key::StreamNoAac, "Aucun encodeur AAC"),
    (Key::StreamBadUrl, "URL du serveur erronée"),
    (Key::StreamNoHost, "Serveur introuvable"),
    (Key::StreamRefused, "Connexion refusée"),
    (Key::StreamTimedOut, "Délai dépassé"),
    (Key::StreamLost, "Connexion perdue"),
    (Key::StreamStalled, "Réseau bloqué"),
    (Key::StreamCertificate, "Certificat refusé"),
    (Key::StreamTls, "Chiffrement impossible"),
    (Key::StreamHandshake, "Négociation inachevée"),
    (Key::StreamRejected, "Clé de stream refusée"),
    (Key::StreamProtocolError, "Données serveur erronées"),
    (Key::StreamPluginOff, "Extension arrêtée"),
    (Key::StreamPluginBehind, "Extension trop lente"),
    (Key::StreamPluginRefused, "Extension indisponible"),
    (Key::StreamInternal, "Panne dans Open Record"),
    (
        Key::StreamWhyNotConfigured,
        "la destination n’a pas d’URL de serveur ni de clé de stream utilisable",
    ),
    (
        Key::StreamWhyUnsupportedProtocol,
        "ce protocole n’est pas encore pris en charge",
    ),
    (
        Key::StreamWhyUnsupportedCodec,
        "le protocole ne peut pas transporter les codecs du stream",
    ),
    (
        Key::StreamWhyNoAac,
        "cet ordinateur n’a pas d’encodeur AAC pour le son",
    ),
    (
        Key::StreamWhyInvalidServerUrl,
        "l’URL du serveur n’est pas valide pour ce protocole",
    ),
    (
        Key::StreamWhyHostNotFound,
        "le nom du serveur n’a pas pu être résolu",
    ),
    (
        Key::StreamWhyConnectionRefused,
        "le serveur a refusé la connexion ou n’a pas pu être joint",
    ),
    (Key::StreamWhyTimedOut, "le serveur n’a pas répondu à temps"),
    (Key::StreamWhyConnectionLost, "la connexion a été perdue"),
    (Key::StreamWhyStalled, "le réseau n’accepte plus de données"),
    (
        Key::StreamWhyCertificate,
        "le certificat du serveur n’a pas pu être vérifié",
    ),
    (Key::StreamWhyTls, "la connexion sécurisée a échoué"),
    (
        Key::StreamWhyHandshake,
        "le serveur n’a pas terminé la négociation du protocole",
    ),
    (
        Key::StreamWhyRejected,
        "le serveur a refusé le stream\u{a0}; vérifiez la clé de stream",
    ),
    (
        Key::StreamWhyProtocol,
        "le serveur a envoyé des données qui enfreignent le protocole",
    ),
    (Key::StreamWhyPluginOff, "l’extension n’est pas en marche"),
    (
        Key::StreamWhyPluginBehind,
        "l’extension ne suit pas le rythme du stream",
    ),
    (
        Key::StreamWhyPluginRefused,
        "l’extension ne peut pas prendre le stream, ou prend déjà celui d’une autre chaîne",
    ),
    (
        Key::StreamWhyInternal,
        "une erreur interne a arrêté le stream",
    ),
    (
        Key::StreamDoKey,
        "Copiez de nouveau le serveur et la clé de stream depuis la plateforme dans Paramètres > Destinations, puis appuyez sur Réessayer sur la ligne de la chaîne.",
    ),
    (
        Key::StreamDoSetup,
        "Dans Paramètres > Destinations, vérifiez le serveur et la clé de stream de la chaîne. Si elle diffuse un canevas à elle, vérifiez dans Paramètres > Vidéo que ce canevas est allumé. Appuyez ensuite sur Réessayer sur la ligne de la chaîne.",
    ),
    (
        Key::StreamDoCodec,
        "Dans Paramètres > Destinations, donnez un autre codec ou un autre protocole à la chaîne. En WHIP, réglez les images B sur 0 dans Paramètres > Sortie et, si vous avez allumé la chaîne pendant un enregistrement, arrêtez-le. Terminez ensuite le stream et repassez en direct.",
    ),
    (
        Key::StreamDoAac,
        "Sous Linux, installez FFmpeg avec votre gestionnaire de paquets\u{a0}; sur une édition N de Windows, installez le Media Feature Pack. Relancez ensuite Open Record.",
    ),
    (
        Key::StreamDoAddress,
        "Vérifiez l’adresse du serveur dans Paramètres > Destinations et la connexion internet de cet ordinateur, puis appuyez sur Réessayer sur la ligne de la chaîne.",
    ),
    (
        Key::StreamDoServer,
        "Vérifiez l’adresse du serveur dans Paramètres > Destinations et que le serveur fonctionne, puis appuyez sur Réessayer sur la ligne de la chaîne.",
    ),
    (
        Key::StreamDoNetwork,
        "Vérifiez la connexion internet de cet ordinateur, puis appuyez sur Réessayer sur la ligne de la chaîne. Si elle se coupe encore aussitôt, vérifiez la clé de stream\u{a0}: certaines plateformes coupent la connexion quand elle est fausse.",
    ),
    (
        Key::StreamDoCertificate,
        "Vérifiez l’adresse du serveur dans Paramètres > Destinations, ainsi que la date et l’heure de cet ordinateur. Si tout est juste, signalez au responsable du serveur que son certificat n’est pas reconnu.",
    ),
    (
        Key::StreamDoPlugin,
        "Dans Paramètres > Extensions, vérifiez que l’extension est activée, et dans Paramètres > Destinations qu’aucune autre chaîne ne l’utilise. Appuyez ensuite sur Réessayer sur la ligne de la chaîne.",
    ),
    (
        Key::StreamDoAgain,
        "Appuyez sur Réessayer sur la ligne de la chaîne. Si cela ne suffit pas, terminez le stream et repassez en direct.",
    ),
    (Key::StreamFailedShort, "Échec\u{a0}: {reason}"),
    (Key::StreamFailedSentence, "Échec\u{a0}: {reason}."),
    (Key::StreamKbps, "{kbps} kbit/s"),
    (Key::StreamMbps, "{whole},{tenth} Mbit/s"),
    (Key::StreamLiveFor, "En direct {time}"),
    (Key::StreamLiveForAt, "En direct {time} · {bitrate}"),
    (Key::StreamLive, "En direct"),
    (Key::StreamLiveAt, "En direct · {bitrate}"),
    (Key::StreamDroppedOne, "{count} perdue"),
    (Key::StreamDroppedMany, "{count} perdues"),
    (
        Key::StreamDroppedSentenceOne,
        "{count} image vidéo perdue jusqu’ici ({share}).",
    ),
    (
        Key::StreamDroppedSentenceMany,
        "{count} images vidéo perdues jusqu’ici ({share}).",
    ),
    (Key::StreamShare, "{whole},{tenth}\u{a0}%"),
    (Key::StreamShareUnder, "moins de 0,1\u{a0}%"),
    (Key::StreamCongested, "Saturée"),
    (
        Key::StreamCongestedSentence,
        "Saturée\u{a0}: la connexion ne suit pas, des images vidéo sont donc perdues.",
    ),
    (Key::StreamReconnecting, "Reconnexion (tentative {attempt})"),
    (
        Key::StreamReconnectingWhy,
        "Reconnexion (tentative {attempt})\u{a0}: {reason}.",
    ),
    (Key::StreamChannelsOne, "{count} chaîne"),
    (Key::StreamChannelsMany, "{count} chaînes"),
    (Key::StreamOnOf, "{summary}, {live} sur {channels}"),
    (Key::StreamCongestedOn, "{summary}, saturé sur {channels}"),
    (Key::StreamConnecting, "Connexion…"),
    (Key::StreamStopping, "Arrêt…"),
    (Key::StreamFailedOn, "{summary}, sur {channels}"),
    (Key::StreamFailedOnMany, "Échec sur {channels}"),
    (Key::StreamOnAir, "À l’antenne depuis {time}"),
    (Key::StreamNoteJoin, "{first}\u{a0}; {second}"),
    (
        Key::StreamLostFramesOne,
        "le programme a perdu {count} image",
    ),
    (
        Key::StreamLostFramesMany,
        "le programme a perdu {count} images",
    ),
    (
        Key::StreamLeftOutOne,
        "{count} paquet a été écarté pour son horodatage",
    ),
    (
        Key::StreamLeftOutMany,
        "{count} paquets ont été écartés pour leur horodatage",
    ),
    (
        Key::StreamJumpedOne,
        "l’horloge du stream a sauté {count} fois",
    ),
    (
        Key::StreamJumpedMany,
        "l’horloge du stream a sauté {count} fois",
    ),
    (
        Key::StreamDriftedOne,
        "le son a dérivé de l’image {count} fois",
    ),
    (
        Key::StreamDriftedMany,
        "le son a dérivé de l’image {count} fois",
    ),
    // A channel's row in the Channels panel.
    (Key::ChannelOffline, "Hors ligne"),
    (Key::ChannelStopped, "Arrêtée"),
    (Key::ChannelConnecting, "Connexion"),
    (Key::ChannelReconnecting, "Reconnexion"),
    (Key::ChannelStopping, "Arrêt"),
    (Key::ChannelFailed, "Échec"),
    (Key::ChannelDetail, "{status} · {platform} · {protocol}"),
    (Key::ChannelUnnamed, "Chaîne sans nom"),
    (Key::PlatformUnknown, "Plateforme inconnue"),
    (Key::ChannelRetryName, "Réessayer {channel}"),
    (Key::ChannelSwitchName, "Diffuser sur {channel}"),
    // The notifications of a channel that dropped (ADR-0206).
    (
        Key::NotifyDroppedOne,
        "Une chaîne a décroché\u{a0}: {reason}.",
    ),
    (
        Key::NotifyDroppedNamed,
        "{channel} a décroché\u{a0}: {reason}.",
    ),
    (
        Key::NotifyStoppedNamed,
        "{channel} ne diffuse plus\u{a0}: {reason}.",
    ),
    (
        Key::NotifyDroppedMany,
        "{count} chaînes ont décroché\u{a0}: {reason}.",
    ),
    (
        Key::NotifyDroppedBody,
        "Open Record la reconnecte de lui-même.",
    ),
    (
        Key::NotifyStoppedOne,
        "Une chaîne a cessé de diffuser\u{a0}: {reason}.",
    ),
    (
        Key::NotifyStoppedMany,
        "{count} chaînes ont cessé de diffuser\u{a0}: {reason}.",
    ),
    // Production: the Go Live and Record controls.
    (Key::GoLiveLabel, "Lancer le direct"),
    (Key::GoLiveEnd, "Arrêter le direct"),
    (Key::GoLiveStartingLabel, "Démarrage…"),
    (Key::GoLiveEndingLabel, "Arrêt…"),
    (Key::GoLiveChecking, "Vérification de la diffusion…"),
    (Key::GoLiveNoChannel, "Allumez d’abord une chaîne."),
    (Key::GoLiveNoScene, "Ajoutez d’abord une scène."),
    (Key::GoLiveAskTitle, "Arrêter le direct\u{a0}?"),
    (Key::GoLiveAskPlain, "La diffusion s’arrête sur toutes les chaînes."),
    (Key::GoLiveAskDelayed, "Les spectateurs ont {left} de retard. Ils voient la suite, puis le direct s’arrête."),
    (Key::GoLiveCutTitle, "Couper le direct maintenant\u{a0}?"),
    (Key::GoLiveCutBody, "Les spectateurs ont encore {left} à voir. Ce sera perdu."),
    (Key::GoLiveCutNow, "Couper maintenant"),
    (Key::GoLiveCutKeep, "Laisser finir"),
    (Key::GoLiveEndsIn, "Arrêt dans {left}"),
    (Key::GoLiveCutHint, "Couper le direct sans attendre la fin."),
    (
        Key::GoLiveStart,
        "Passer en direct sur les chaînes allumées.",
    ),
    (
        Key::GoLiveStop,
        "Arrêter la diffusion sur toutes les chaînes.",
    ),
    (Key::GoLiveStarting, "Passage en direct…"),
    (Key::GoLiveStopping, "Arrêt de la diffusion…"),
    (
        Key::GoLiveUploadWarning,
        "La diffusion demande environ {need} kb/s d’envoi, plus que les {usable} kb/s à ne pas \
         dépasser sur {capacity} kb/s ({margin} % laissés libres pour les pointes et le reste du \
         trafic). Désactivez une chaîne ou baissez le débit, ou appuyez de nouveau sur Lancer \
         le direct pour démarrer quand même.",
    ),
    (
        Key::GoLiveTermsTitle,
        "Sur plusieurs plateformes en même temps\u{a0}:",
    ),
    (Key::GoLiveTermsForbidden, "Interdit par {platforms}."),
    (
        Key::GoLiveTermsConditions,
        "Permis sous conditions par {platforms}.",
    ),
    (Key::GoLiveTermsUnknown, "Règle inconnue pour {platforms}."),
    (
        Key::GoLiveTermsMore,
        "Cela n’empêche rien. Les détails sont dans Paramètres > Destinations.",
    ),
    (Key::RecordLabel, "Enregistrer"),
    (Key::RecordStopLabel, "Arrêter"),
    (Key::RecordStopName, "Arrêter l’enregistrement"),
    (Key::RecordStartingLabel, "Démarrage…"),
    (Key::RecordStoppingLabel, "Arrêt…"),
    (Key::RecordChecking, "Vérification de l’enregistreur…"),
    (Key::RecordStarting, "Démarrage de l’enregistrement…"),
    (Key::RecordStopping, "Arrêt de l’enregistrement…"),
    (
        Key::RecordStartHint,
        "Démarrer l’enregistrement ({shortcut}).",
    ),
    (
        Key::RecordStopHint,
        "Arrêter l’enregistrement ({shortcut}).",
    ),
    (Key::RecordPauseLabel, "Pause"),
    (Key::RecordResumeLabel, "Reprendre"),
    (Key::RecordPauseName, "Mettre l’enregistrement en pause"),
    (Key::RecordResumeName, "Reprendre l’enregistrement"),
    (
        Key::RecordPauseHint,
        "Mettre l’enregistrement en pause\u{a0}; il reprendra dans le même fichier.",
    ),
    (
        Key::RecordResumeHint,
        "Reprendre l’enregistrement dans le même fichier.",
    ),
    (Key::RecordSaved, "Enregistré\u{a0}: {file}"),
    (Key::RecordSavedLostOne, "Une image perdue dans {file}"),
    (Key::RecordSavedLost, "{count} images perdues dans {file}"),
    (Key::RecordPaused, "En pause\u{a0}: {file}"),
    (Key::RecordRecordingTo, "En cours\u{a0}: {file}"),
    (Key::RecordSaving, "Écriture de {file}…"),
    (
        Key::RecordMissing,
        "Le dernier enregistrement a été déplacé ou supprimé.",
    ),
];
