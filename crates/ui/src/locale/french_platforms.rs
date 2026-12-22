//! The French table of the platforms' restrictions in the destination form (ADR-0294).

use super::Key;

/// The keys of the platforms' restrictions in the destination form with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // What each platform asks for, by its catalog identifier.
    (
        Key::PlatformTwitch,
        "Les serveurs régionaux viennent de l’API Get Ingest Server, et la vidéo verticale \
         demande la diffusion Dual Format avec Enhanced Broadcasting.",
    ),
    (
        Key::PlatformYoutube,
        "L’URL du serveur est indiquée pour chaque diffusion dans Live Control Room, la \
         première activation peut prendre 24 heures, et la vidéo verticale n’est pas \
         documentée.",
    ),
    (
        Key::PlatformTiktok,
        "Il faut avoir 18 ans ou la majorité locale et un nombre d’abonnés qui dépend de la \
         région\u{a0}; TikTok fournit l’URL du serveur et la clé de stream, et ni le protocole \
         ni la vidéo verticale ne sont documentés.",
    ),
    (
        Key::PlatformInstagram,
        "L’accès à Live Producer sur instagram.com est limité, la clé de stream change à \
         chaque diffusion, et la page ne dit pas si l’URL RTMP est chiffrée.",
    ),
    (
        Key::PlatformKick,
        "L’URL du serveur et la clé de stream sont propres à chaque chaîne, seul H.264 en CBR \
         est accepté, et la vidéo verticale n’est pas documentée.",
    ),
    (
        Key::PlatformFacebook,
        "L’URL de diffusion est propre à chaque vidéo en direct, une diffusion dure au plus 8 \
         heures, et la vidéo verticale n’est pas documentée.",
    ),
    (
        Key::PlatformX,
        "L’URL du serveur RTMPS et la clé de stream appartiennent à une source de stream créée \
         dans X, et la vidéo verticale n’est pas documentée.",
    ),
    (
        Key::PlatformLinkedin,
        "Il faut un accès à LinkedIn Live, l’URL et la clé de stream sont créées pour chaque \
         événement, et la vidéo verticale n’est pas documentée.",
    ),
    (
        Key::PlatformSteam,
        "Il faut un compte non limité qui possède le jeu et l’autorisation Broadcast Live, ou \
         l’inscription à Store Broadcast Beta\u{a0}; Steam donne un serveur RTMP avec chaque \
         jeton, sans dire s’il est chiffré, et accepte du H.264 en 16:9 à 30 ou \
         60\u{a0}images/s, jusqu’à 7000\u{a0}kbit/s en CBR.",
    ),
    (
        Key::PlatformVimeo,
        "Il faut une offre Professional, Studio ou Enterprise avec Events, l’URL de diffusion \
         est propre à chaque événement, SRT est limité à 1080p30, et la vidéo verticale n’est \
         pas documentée.",
    ),
    (
        Key::PlatformDailymotion,
        "Dailymotion doit activer la diffusion en direct sur le compte, les URL de réception \
         sont propres à chaque direct, et la vidéo verticale n’est pas documentée.",
    ),
    (
        Key::PlatformMixcloud,
        "Il faut un abonnement Mixcloud Pro, et la vidéo verticale n’est pas documentée.",
    ),
    (
        Key::PlatformTelegram,
        "L’URL du serveur RTMP et la clé de stream sont propres à chaque discussion, et ni le \
         chiffrement du RTMP ni la vidéo verticale ne sont documentés.",
    ),
    (
        Key::PlatformHuya,
        "La diffusion à distance doit d’abord être activée dans les paramètres du streameur, \
         l’adresse d’envoi s’obtient au passage en direct, et la vidéo verticale n’est pas \
         documentée.",
    ),
    (
        Key::PlatformDouyu,
        "Accepte tout outil RTMP avec un code de stream fixe par streameur, mais ni l’URL du \
         serveur ni la vidéo verticale ne sont documentées.",
    ),
    (
        Key::PlatformSinaweibo,
        "Ouvert aux médias vérifiés et aux comptes officiels Blue V\u{a0}; les deux adresses \
         d’envoi sont créées pour chaque direct, et aucun protocole n’est documenté.",
    ),
    (
        Key::PlatformNiconico,
        "L’URL de diffusion et la clé de stream viennent des réglages de l’outil de diffusion \
         de niconico, et ni le protocole ni la vidéo verticale ne sont documentés.",
    ),
    (
        Key::PlatformOdnoklassniki,
        "L’URL et la clé de stream viennent des réglages de l’encodeur vidéo du groupe, et ni \
         le protocole ni la vidéo verticale ne sont documentés.",
    ),
    (
        Key::PlatformRestream,
        "Les serveurs régionaux viennent de la liste publique de Restream, SRT demande \
         certaines offres payantes et la phrase secrète créée par Restream, et la vidéo \
         verticale n’est pas documentée.",
    ),
    (
        Key::PlatformAmazonIvs,
        "Le serveur de réception et la clé de stream sont attribués à chaque chaîne, et SRT \
         demande une phrase secrète sauf si la chaîne accepte une réception non chiffrée.",
    ),
    (
        Key::PlatformAmazonIvsRealTime,
        "Publie sur une scène avec un jeton de participant, accepte H.264 jusqu’à 720p et \
         8,5\u{a0}Mbit/s, et ne documente pas la vidéo verticale.",
    ),
    (
        Key::PlatformCloudflare,
        "La clé de stream est propre à chaque entrée en direct, l’envoi doit rester entre 2 et \
         14\u{a0}Mbit/s de H.264 avec des GOP fermés de 2 à 10\u{a0}secondes, et la vidéo \
         verticale n’est pas documentée.",
    ),
    (
        Key::PlatformOwncast,
        "Auto-hébergé\u{a0}: l’URL du serveur est celle de votre propre serveur Owncast et la \
         clé de stream se définit dans son administration\u{a0}; la vidéo verticale n’est pas \
         documentée.",
    ),
];
