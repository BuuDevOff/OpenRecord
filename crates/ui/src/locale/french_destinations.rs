//! The French table of the Destinations page (ADR-0294).

use super::Key;

/// The keys whose French text is the English one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[Key::DestForm, Key::DestStream];

/// The keys of the Destinations page with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The list.
    (Key::DestNoServer, "Aucun serveur choisi"),
    (Key::DestAutomaticServer, "Automatique ({url})"),
    (Key::DestAdd, "Ajouter une destination"),
    (
        Key::DestUnreadable,
        "Impossible de lire vos destinations\u{a0}: {error}.",
    ),
    (Key::DestYours, "Vos destinations"),
    (
        Key::DestNone,
        "Aucune destination pour l’instant. Ajoutez-en une pour chaque plateforme ou serveur \
         où vous diffusez\u{a0}; elle apparaît ici et comme chaîne dans Production.",
    ),
    (
        Key::DestCount,
        "Total\u{a0}: {count} · Activées\u{a0}: {enabled}",
    ),
    (Key::DestEdit, "Modifier"),
    (Key::DestEditName, "Modifier {channel}"),
    (Key::DestRemove, "Supprimer"),
    (Key::DestRemoveName, "Supprimer {channel}"),
    (Key::DestKeep, "Garder"),
    (
        Key::DestRemoveQuestion,
        "Supprimer {channel} de {platform}\u{a0}? La clé enregistrée est supprimée aussi.",
    ),
    (Key::DestUnknownPlatform, "Plateforme inconnue"),
    // Where destinations are kept, and changes that failed.
    (
        Key::DestMemoryNote,
        "Les destinations et les clés de stream sont perdues à la fermeture d’Open Record.",
    ),
    (
        Key::DestSavedNote,
        "Les destinations sont enregistrées dans votre dossier de paramètres, les clés de \
         stream dans le coffre d’identifiants du système.",
    ),
    (
        Key::DestSaveGone,
        "Impossible d’enregistrer cette destination\u{a0}: elle a été supprimée entre-temps.",
    ),
    (
        Key::DestNotSaved,
        "Impossible d’enregistrer cette destination\u{a0}: {error}.",
    ),
    (
        Key::DestNoStorage,
        "L’enregistrement des destinations n’est pas disponible.",
    ),
    (
        Key::DestNotChanged,
        "Impossible de modifier cette destination\u{a0}: {error}.",
    ),
    (
        Key::DestNotRemoved,
        "Impossible de supprimer cette destination\u{a0}: {error}.",
    ),
    // What the fields say while they are empty, and their names.
    (Key::DestPasteKey, "Collez la clé de stream"),
    (
        Key::DestPasteStreamId,
        "Collez l’identifiant de stream ou la clé",
    ),
    (Key::DestPasteToken, "Collez le jeton"),
    (Key::DestSearch, "Chercher une plateforme"),
    (Key::DestChannelPlaceholder, "Nom affiché dans Production"),
    (Key::DestChannel, "Chaîne"),
    (Key::DestAddress, "Adresse du serveur"),
    (Key::DestPastePassphrase, "Collez la phrase secrète"),
    (Key::DestSrtPassphrase, "Phrase secrète SRT"),
    // The platform picker.
    (Key::DestCancel, "Annuler"),
    (
        Key::DestDimmed,
        "Les plateformes grisées demandent une connexion au compte, pas une clé de \
         stream\u{a0}: elles ne peuvent pas encore être ajoutées.",
    ),
    (Key::DestPlatforms, "Plateformes"),
    (Key::DestPick, "Choisissez votre plateforme."),
    (
        Key::DestSignInOnly,
        "Demande une connexion au compte, pas une clé de stream\u{a0}: elle ne peut pas encore \
         être ajoutée.",
    ),
    (Key::DestAllCategories, "Toutes {count}"),
    (Key::DestCategories, "Catégorie de plateforme"),
    (
        Key::DestNoPlatforms,
        "Aucune plateforme listée pour l’instant. Utilisez un serveur personnalisé.",
    ),
    (
        Key::DestNoMatch,
        "Aucune plateforme ne correspond à «\u{a0}{query}\u{a0}». Essayez un serveur \
         personnalisé.",
    ),
    (
        Key::DestMatches,
        "Plateformes correspondant à «\u{a0}{query}\u{a0}»\u{a0}: {matched} sur {total}.",
    ),
    // The form.
    (
        Key::DestKeyKept,
        "Laissez vide pour garder la clé enregistrée.",
    ),
    (Key::DestNoKeySaved, "Aucune clé enregistrée. Facultatif."),
    (Key::DestOptional, "Facultatif."),
    (
        Key::DestKeyHelp,
        "Dans votre tableau de bord {platform}. Jamais copiée dans le presse-papiers.",
    ),
    (
        Key::DestPassphraseRemoved,
        "La phrase secrète enregistrée est supprimée quand vous enregistrez. Saisissez-en une \
         pour la remplacer.",
    ),
    (
        Key::DestPassphraseKept,
        "Laissez vide pour garder la phrase secrète enregistrée.",
    ),
    (
        Key::DestPassphraseHelp,
        "Seulement si le serveur chiffre. De {min} à {max}\u{a0}caractères.",
    ),
    (
        Key::DestSignInNote,
        "{platform} demande une connexion au compte, pas une clé de stream, et ne peut pas \
         encore être ajoutée ici.",
    ),
    (Key::DestPassphrase, "Phrase secrète"),
    (
        Key::DestUrlHelp,
        "Dans votre tableau de bord {platform}, sans la clé de stream.",
    ),
    (Key::DestUrlHelpCustom, "Sans la clé de stream."),
    (Key::DestAutomaticRegion, "Automatique\u{a0}: {region}"),
    (Key::DestCustomAddress, "Adresse personnalisée"),
    (Key::DestTypedBelow, "Saisie ci-dessous"),
    (Key::DestEditTitle, "Modifier la destination"),
    (
        Key::DestAddSummary,
        "Indiquez la chaîne, le serveur et la clé.",
    ),
    (
        Key::DestEditSummary,
        "Changez la chaîne, le serveur ou la clé.",
    ),
    (Key::DestBack, "Retour aux plateformes"),
    (Key::DestNew, "Nouvelle destination"),
    (Key::DestForm, "Destination"),
    (Key::DestChannelHelp, "Le nom affiché dans Production."),
    (Key::DestProtocol, "Protocole"),
    (Key::DestServer, "Serveur"),
    (Key::DestGuide, "Ouvrir le guide de la plateforme"),
    (Key::DestGuideOpens, "Ouvre {url} dans votre navigateur"),
    (Key::DestKeepPassphrase, "Garder la phrase secrète"),
    (Key::DestRemovePassphrase, "Supprimer la phrase secrète"),
    (Key::DestSaving, "Enregistrement…"),
    (Key::DestSave, "Enregistrer les modifications"),
    (Key::DestPluginName, "Extension"),
    (Key::DestPluginDetail, "Une extension installée"),
    (Key::DestPluginChoice, "Quelle extension"),
    (
        Key::DestPluginHelp,
        "Elle reçoit l’image et le son de votre stream, et aucune clé de stream. Elle doit être activée dans Paramètres > Extensions. Elle ne reçoit rien quand le stream passe par votre relais.",
    ),
    (Key::DestPluginNone, "Choisissez une extension."),
    (
        Key::DestPluginNoneInstalled,
        "Aucune extension installée ne peut recevoir votre stream. Le Marketplace liste des extensions à installer.",
    ),
    (
        Key::DestPluginMissing,
        "Pas installée, ou pas autorisée à recevoir votre stream",
    ),
    (
        Key::DestPluginTaken,
        "{channel} utilise déjà cette extension, qui prend un seul stream à la fois.",
    ),
    (
        Key::DestAnyServer,
        "N’importe quel serveur RTMP, RTMPS, SRT ou WHIP",
    ),
    (Key::DestRegionAccount, "Par compte"),
    (Key::DestRegionGlobal, "Mondial"),
    (Key::DestRegionStream, "Par diffusion"),
    // What is wrong with a field.
    (
        Key::DestSecretInUrl,
        "Mettez les secrets dans le champ de la clé, pas ici.",
    ),
    (
        Key::DestSrtSecretInUrl,
        "Mettez la phrase secrète dans son champ et l’identifiant de stream dans le champ de \
         la clé, pas ici.",
    ),
    (Key::DestKeyStream, "Clé de stream"),
    (Key::DestKeyStreamId, "Identifiant de stream ou clé"),
    (Key::DestKeyToken, "Jeton"),
    (
        Key::DestKeyCleared,
        "La clé n’a pas été enregistrée et a été effacée. Collez-la de nouveau.",
    ),
    (
        Key::DestPassphraseCleared,
        "La phrase secrète n’a pas été enregistrée et a été effacée. Collez-la de nouveau.",
    ),
    (Key::DestChannelEmpty, "Saisissez un nom de chaîne."),
    (
        Key::DestChannelTooLong,
        "Utilisez au plus {max}\u{a0}caractères.",
    ),
    (
        Key::DestControlCharacters,
        "Retirez les caractères de contrôle.",
    ),
    (Key::DestTaken, "Déjà configurée pour {platform}."),
    (
        Key::DestUrlEmpty,
        "Saisissez une adresse de serveur, comme {example}.",
    ),
    (
        Key::DestTooLong,
        "Trop long\u{a0}: utilisez au plus {max}\u{a0}caractères.",
    ),
    (Key::DestSpaces, "Retirez les espaces."),
    (
        Key::DestAscii,
        "Utilisez seulement des caractères ASCII. Écrivez les noms internationaux en punycode \
         (xn--).",
    ),
    (Key::DestScheme, "Commencez l’adresse par {scheme}://."),
    (Key::DestWhipHttps, "WHIP demande https://."),
    (
        Key::DestSchemeOther,
        "Commence par {written}://. Choisissez {protocol} ou utilisez {scheme}://.",
    ),
    (
        Key::DestSchemeWrong,
        "Les adresses {protocol} commencent par {scheme}://.",
    ),
    (
        Key::DestIpv6Open,
        "Fermez l’adresse IPv6 par ], comme [2001:db8::1].",
    ),
    (Key::DestIpv6, "Écrivez l’adresse IPv6 comme [2001:db8::1]."),
    (Key::DestPort, "Utilisez un port entre 1 et 65535."),
    (
        Key::DestHostMissing,
        "Ajoutez le nom du serveur après {scheme}://.",
    ),
    (
        Key::DestHost,
        "N’utilisez que des lettres, des chiffres, des points, des traits d’union et des \
         tirets bas dans le nom du serveur.",
    ),
    (Key::DestSrtPort, "SRT demande un port, comme {example}."),
    (
        Key::DestPathMissing,
        "Ajoutez le chemin après le nom du serveur, comme {example}.",
    ),
    (
        Key::DestPassphraseEmpty,
        "Saisissez une phrase secrète, ou laissez le champ vide.",
    ),
    (
        Key::DestPassphraseLength,
        "Utilisez de {min} à {max}\u{a0}caractères.",
    ),
    (Key::DestKeyMissing, "Collez votre clé de stream."),
    (
        Key::DestStreamIdMissing,
        "Collez votre identifiant de stream ou votre clé.",
    ),
    (Key::DestTokenMissing, "Collez votre jeton."),
    (
        Key::DestKeySpaces,
        "Retirez les espaces. Collez seulement la clé.",
    ),
    (
        Key::DestStreamIdSpaces,
        "Retirez les espaces. Collez seulement l’identifiant ou la clé.",
    ),
    (
        Key::DestTokenSpaces,
        "Retirez les espaces. Collez seulement le jeton.",
    ),
    // The Title section.
    (Key::DestTitlePlaceholder, "Le titre de la plateforme"),
    (Key::DestStreamTitle, "Titre du stream"),
    (
        Key::DestCategoryPlaceholder,
        "L’identifiant de la plateforme",
    ),
    (Key::DestCategory, "Catégorie"),
    (
        Key::DestCustomNoTitle,
        "Un serveur personnalisé n’a pas de titre à définir.",
    ),
    (
        Key::DestTitleApi,
        "Défini sur {platform} quand vous passez en direct, une fois {platform} connectée dans \
         Paramètres > Comptes. Laissé vide, {platform} garde le sien.",
    ),
    (
        Key::DestTitleNoApi,
        "Open Record n’a pas trouvé d’API officielle qui définit le titre sur \
         {platform}\u{a0}: définissez-le sur {platform}.",
    ),
    (
        Key::DestTitleApiUnused,
        "Open Record ne peut pas utiliser l’API officielle de {platform} pour les \
         titres\u{a0}: définissez-le sur {platform}.",
    ),
    (
        Key::DestTermsAllowed,
        "Diffuser ailleurs en même temps\u{a0}: {platform} le permet.",
    ),
    (
        Key::DestTermsConditions,
        "Diffuser ailleurs en même temps\u{a0}: {platform} le permet sous conditions.",
    ),
    (
        Key::DestTermsForbidden,
        "Diffuser ailleurs en même temps\u{a0}: {platform} l’interdit.",
    ),
    (
        Key::DestTermsUnknown,
        "Diffuser ailleurs en même temps\u{a0}: Open Record n’a pas trouvé de règle de \
         {platform}. Vérifiez ses conditions.",
    ),
    (
        Key::DestTermsSource,
        "Lu le {date}, et les conditions changent\u{a0}: {source}",
    ),
    (
        Key::DestTermsTwitch,
        "Les spectateurs de Twitch doivent avoir au moins la qualité et l’attention des \
         autres, rien ne doit les envoyer vers l’autre diffusion, et aucun outil ne doit \
         montrer le chat des autres plateformes sur le direct Twitch. Un accord d’exclusivité \
         avec Twitch passe avant.",
    ),
    (
        Key::DestTermsYoutube,
        "L’aide de YouTube explique comment envoyer le même direct à plusieurs plateformes à \
         la fois.",
    ),
    (
        Key::DestTermsKick,
        "Dans le Kick Partner Program, activez l’option de multidiffusion de Kick tant que \
         vous diffusez aussi sur une plateforme surtout regardée sur ordinateur, comme Twitch \
         ou YouTube\u{a0}: Kick paie alors à un taux réduit. Le Clipping Program ne le permet \
         pas du tout.",
    ),
    (
        Key::DestTermsTiktok,
        "Les pages de TikTok lues ne donnent pas de règle pour un LIVE ordinaire. Elles \
         interdisent les QR codes et les informations d’autres plateformes à l’écran, et la \
         règle de TikTok Shop pour la Thaïlande interdit de diffuser ailleurs pendant un LIVE \
         Shop.",
    ),
    (
        Key::DestTermsInstagram,
        "Instagram dit qu’un logiciel de streaming peut envoyer à la fois vers Instagram et \
         vers d’autres plateformes.",
    ),
    (
        Key::DestTermsFacebook,
        "Les règles de Facebook Live, son aide sur les logiciels de streaming et ses règles \
         pour développeurs n’en parlent pas.",
    ),
    (
        Key::DestTermsX,
        "L’aide de X dit qu’un service de multidiffusion peut envoyer un même flux à X et à \
         d’autres plateformes.",
    ),
    (
        Key::DestTermsLinkedin,
        "L’aide de LinkedIn dit que certains outils de streaming envoient à LinkedIn et à une \
         autre plateforme à la fois.",
    ),
    (
        Key::DestTermsSteam,
        "Steam dit qu’un direct n’a pas à lui être réservé.",
    ),
    (
        Key::DestTermsVimeo,
        "L’aide de Vimeo explique comment envoyer un événement à d’autres plateformes à la fois.",
    ),
    (
        Key::DestTermsDailymotion,
        "L’aide de Dailymotion explique comment diffuser sur Dailymotion et sur d’autres \
         plateformes à la fois.",
    ),
    (
        Key::DestTermsMixcloud,
        "Le blog de Mixcloud ne parle que de son propre aperçu muet sur Twitch et Facebook, \
         pas du direct entier envoyé ailleurs.",
    ),
    (
        Key::DestTermsTelegram,
        "Les conditions de Telegram et sa page sur les directs n’en parlent pas.",
    ),
    (
        Key::DestTermsHuya,
        "Le contrat de Huya pour les streamers n’en parle pas. Ses autres règles n’ont pas été \
         lues, et un contrat avec Huya ou une guilde peut en parler.",
    ),
    (
        Key::DestTermsDouyu,
        "Sans son accord écrit, le contrat de diffusion de Douyu interdit d’envoyer le direct \
         à une plateforme concurrente, comme Huya, Douyin, Kuaishou ou Twitch.",
    ),
    (
        Key::DestTermsWeibo,
        "Le contrat de service de Weibo et la page de son API de direct n’en parlent pas. Son \
         contrat pour les directs n’a pas été trouvé.",
    ),
    (
        Key::DestTermsNiconico,
        "Le logiciel de niconico, N Air, envoie un direct à plusieurs services à la fois.",
    ),
    (
        Key::DestTermsOk,
        "Le blog d’Odnoklassniki explique comment envoyer ses directs à d’autres plateformes à \
         la fois.",
    ),
    (
        Key::DestTermsRestream,
        "Les conditions de Restream ne parlent pas de diffuser à côté. Chaque plateforme vers \
         laquelle il renvoie garde sa propre règle.",
    ),
    (
        Key::DestTermsCloudflare,
        "Cloudflare Stream peut lui-même renvoyer un direct vers d’autres plateformes.",
    ),
    (
        Key::DestTermsOwncast,
        "Le serveur est le vôtre, et le guide d’Owncast cite un moyen de diffuser à plusieurs \
         endroits à la fois.",
    ),
    (Key::DestTitle, "Titre"),
    (
        Key::DestTitleHelp,
        "Jusqu’à {max}\u{a0}caractères, sur une ligne.",
    ),
    (
        Key::DestCategoryTwitch,
        "Le numéro d’une catégorie Twitch (son identifiant de jeu).",
    ),
    (
        Key::DestCategoryYoutube,
        "Le numéro d’une catégorie de vidéos YouTube (son identifiant de catégorie).",
    ),
    (
        Key::DestCategoryKick,
        "Le numéro d’une catégorie Kick (son identifiant de catégorie).",
    ),
    (
        Key::DestCategoryX,
        "L’identifiant d’une catégorie de directs de X, comme gaming.",
    ),
    (
        Key::DestCategoryNotANumber,
        "La catégorie est le numéro que la plateforme lui donne.",
    ),
    (
        Key::DestTitleBothNeeded,
        "Cette plateforme demande un titre et une catégorie ensemble.",
    ),
    (
        Key::DestTitlePlatformMax,
        "Cette plateforme accepte un titre de {max}\u{a0}caractères au plus.",
    ),
    (
        Key::DestTitleRefuses,
        "Cette plateforme refuse {characters} dans un titre.",
    ),
    (
        Key::DestTitleTooLong,
        "le titre dépasse {max}\u{a0}caractères",
    ),
    (
        Key::DestCategoryTooLong,
        "la catégorie dépasse {max}\u{a0}caractères",
    ),
    (
        Key::DestTitleControl,
        "le titre doit tenir sur une ligne, sans caractère de contrôle",
    ),
    (
        Key::DestCategoryControl,
        "la catégorie est un identifiant, sans espace ni caractère de contrôle",
    ),
    // The Stream section.
    (Key::DestAutomatic, "Automatique"),
    (Key::DestCanvasNumber, "Canevas {number}"),
    (Key::DestAutomaticCanvas, "Automatique\u{a0}: {canvas}"),
    (Key::DestCanvasOff, "{canvas} (éteint)"),
    (Key::DestCanvasGone, "Canevas supprimé"),
    (
        Key::DestBitrateHelpLimit,
        "kbit/s. Vide\u{a0}: le maximum documenté par {platform}, {max}\u{a0}kbit/s, ou moins. \
         Les destinations d’un même canevas partagent son encodeur, au débit le plus bas \
         qu’elles acceptent toutes. Un choix fait ici peut coûter un encodeur de plus à cet \
         ordinateur.",
    ),
    (
        Key::DestBitrateHelp,
        "kbit/s. Vide\u{a0}: Open Record choisit. Les destinations d’un même canevas partagent \
         son encodeur, au débit le plus bas qu’elles acceptent toutes. Un choix fait ici peut \
         coûter un encodeur de plus à cet ordinateur.",
    ),
    (
        Key::DestBitrateWhole,
        "Saisissez le débit en kbit/s entiers, ou laissez vide.",
    ),
    (Key::DestBitrateTooLarge, "Le débit est trop élevé."),
    (Key::DestProgramBitrate, "au débit du programme"),
    (Key::DestAtMost, "au plus {kbps}\u{a0}kbit/s"),
    (Key::DestProgramCodec, "le codec du programme"),
    (
        Key::DestStreamsDisplay,
        "Diffuse l’écran principal, {video}, avec {codec}\u{a0}: l’encodeur logiciel de cet \
         ordinateur ne dessine pas les canevas.",
    ),
    (
        Key::DestStreamsCanvas,
        "Diffuse {canvas} en {width}x{height}, {fps}\u{a0}images/s, {video}, avec {codec}, \
         {audio}.",
    ),
    (
        Key::DestStreamsSmaller,
        "Diffuse {canvas} réduit par l’encodeur logiciel de cet ordinateur (640x360 pour un \
         canevas de 1920x1080, 30\u{a0}images/s au plus), {video}, avec {codec}, {audio}.",
    ),
    (Key::DestRoutedSound, "le son du routage"),
    (
        Key::DestSoundAt,
        "le son à {kbps}\u{a0}kbit/s en {channels}",
    ),
    (Key::DestFrameRate, "Cadence"),
    (Key::DestAudioBitrate, "Débit audio (kbit/s)"),
    (Key::DestAudioChannels, "Canaux audio"),
    (
        Key::DestLowerRate,
        "{platform} accepte au plus {max}\u{a0}images par seconde\u{a0}: {max} sont diffusées.",
    ),
    (Key::DestCanvas, "Canevas"),
    (Key::DestVideoCodec, "Codec vidéo"),
    (Key::DestStream, "Stream"),
    (Key::DestVideoBitrate, "Débit vidéo"),
    (
        Key::DestLandscapeOnly,
        "{platform} ne documente que la vidéo horizontale.",
    ),
    (
        Key::DestLargerThanDocumented,
        "{platform} documente jusqu’à {limit}\u{a0}; ce canevas fait {size}.",
    ),
    // Why the service refuses a destination.
    (Key::DestWhyGone, "la destination n’existe plus"),
    (
        Key::DestWhyPlatform,
        "la plateforme n’est pas dans le catalogue",
    ),
    (Key::DestWhyChannel, "le nom de la chaîne n’est pas permis"),
    (
        Key::DestWhyProtocol,
        "{platform} ne documente pas la réception en {protocol}",
    ),
    (Key::DestWhyUrl, "l’adresse du serveur n’est pas correcte"),
    (
        Key::DestWhyUrlNeeded,
        "cette plateforme donne l’URL du serveur par compte, diffusion ou événement\u{a0}: \
         collez-la depuis la plateforme",
    ),
    (Key::DestWhyKey, "la clé de stream n’est pas correcte"),
    (
        Key::DestWhyPassphrase,
        "la phrase secrète SRT n’est pas correcte",
    ),
    (
        Key::DestWhyPassphraseSrt,
        "seule une destination SRT prend une phrase secrète",
    ),
    (
        Key::DestWhyOauth,
        "cette plateforme demande une connexion au compte, pas encore disponible",
    ),
    (
        Key::DestWhyNoKey,
        "aucune clé de stream n’est enregistrée pour cette destination",
    ),
    (
        Key::DestWhyStorage,
        "l’enregistrement a échoué\u{a0}: {error}",
    ),
    (
        Key::DestWhyNoEncoder,
        "aucun encodeur de cet ordinateur ne produit de vidéo à diffuser",
    ),
    (
        Key::DestWhyNoCodec,
        "aucun encodeur de cet ordinateur ne produit de {codec}\u{a0}; choisissez un autre codec",
    ),
    (
        Key::DestWhyTooLarge,
        "aucun encodeur {codec} de cet ordinateur n’accepte {size}\u{a0}; choisissez un \
         canevas plus petit",
    ),
    (
        Key::DestWhyTooFast,
        "aucun encodeur {codec} de cet ordinateur n’accepte {fps}\u{a0}images par seconde à \
         cette taille\u{a0}; choisissez une cadence plus basse",
    ),
    (Key::DestWhyVideo, "vidéo"),
    (
        Key::DestWhyCanvasMissing,
        "le canevas choisi n’existe plus\u{a0}; choisissez-en un autre",
    ),
    (
        Key::DestWhyCanvasOff,
        "le canevas {name} est éteint\u{a0}; allumez-le dans Paramètres > Vidéo ou \
         choisissez-en un autre",
    ),
    (
        Key::DestWhyCodec,
        "{platform} n’accepte que H.264\u{a0}; {codec} ne va que vers un serveur personnalisé",
    ),
    (
        Key::DestWhyBitrateRange,
        "le débit vidéo doit être compris entre {min} et {max}\u{a0}kbit/s",
    ),
    (
        Key::DestWhyBitratePlatform,
        "{platform} accepte au plus {max}\u{a0}kbit/s de vidéo",
    ),
    (
        Key::DestWhyRateRange,
        "la cadence doit être comprise entre 1 et {max}\u{a0}images par seconde",
    ),
    (
        Key::DestWhyRatePlatform,
        "{platform} accepte au plus {max}\u{a0}images par seconde",
    ),
    (
        Key::DestWhyRateCanvas,
        "le canevas {name} dessine {fps}\u{a0}images par seconde\u{a0}; choisissez cette \
         cadence ou une plus basse",
    ),
    (
        Key::DestWhyAudioBitrate,
        "le débit audio doit être 64, 96, 128, 160, 192, 256 ou 320\u{a0}kbit/s",
    ),
];
