//! The Spanish texts of `english_platforms.rs`.

use super::Key;

/// The keys of the platforms' restrictions in the destination form with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::PlatformTwitch,
        "Los servidores regionales vienen de la API Get Ingest Server, y el video vertical \
         necesita la transmisión Dual Format con Enhanced Broadcasting.",
    ),
    (
        Key::PlatformYoutube,
        "La URL del servidor se muestra para cada transmisión en Live Control Room, la primera \
         activación puede tardar hasta 24 horas y el video vertical no está documentado.",
    ),
    (
        Key::PlatformTiktok,
        "Exige tener 18 años o la mayoría de edad local y un número de seguidores que depende de \
         la región; TikTok da la URL del servidor y la clave de transmisión, y no documenta ni el \
         protocolo ni el video vertical.",
    ),
    (
        Key::PlatformInstagram,
        "El acceso a Live Producer en instagram.com es limitado, la clave de transmisión cambia en \
         cada emisión y la página no dice si la URL RTMP va cifrada.",
    ),
    (
        Key::PlatformKick,
        "La URL del servidor y la clave de transmisión son propias de cada canal, solo se acepta \
         H.264 con CBR y el video vertical no está documentado.",
    ),
    (
        Key::PlatformFacebook,
        "La URL de transmisión es propia de cada video en vivo, una emisión dura 8 horas como \
         máximo y el video vertical no está documentado.",
    ),
    (
        Key::PlatformX,
        "La URL del servidor RTMPS y la clave de transmisión pertenecen a una fuente de \
         transmisión creada en X, y el video vertical no está documentado.",
    ),
    (
        Key::PlatformLinkedin,
        "Exige acceso a LinkedIn Live, la URL y la clave de transmisión se generan para cada \
         evento y el video vertical no está documentado.",
    ),
    (
        Key::PlatformSteam,
        "Exige una cuenta sin limitar que tenga el juego y el permiso Broadcast Live o la \
         inscripción en Store Broadcast Beta; Steam da un servidor RTMP con cada token, sin decir \
         si va cifrado, y acepta H.264 en 16:9 a 30 o 60\u{a0}fps, hasta 7000\u{a0}kbit/s en CBR.",
    ),
    (
        Key::PlatformVimeo,
        "Exige un plan Professional, Studio o Enterprise con Events, la URL de transmisión es \
         propia de cada evento, SRT se limita a 1080p30 y el video vertical no está documentado.",
    ),
    (
        Key::PlatformDailymotion,
        "Dailymotion debe activar la transmisión en vivo en la cuenta, las URL de recepción son \
         propias de cada transmisión y el video vertical no está documentado.",
    ),
    (
        Key::PlatformMixcloud,
        "Exige una suscripción a Mixcloud Pro, y el video vertical no está documentado.",
    ),
    (
        Key::PlatformTelegram,
        "La URL del servidor RTMP y la clave de transmisión son propias de cada chat, y no se \
         documenta ni si RTMP va cifrado ni el video vertical.",
    ),
    (
        Key::PlatformHuya,
        "Primero hay que activar la transmisión remota en los ajustes del streamer, la dirección \
         de envío se obtiene al transmitir en vivo y el video vertical no está documentado.",
    ),
    (
        Key::PlatformDouyu,
        "Acepta cualquier herramienta RTMP con un código de transmisión fijo por streamer, pero no \
         documenta ni la URL del servidor ni el video vertical.",
    ),
    (
        Key::PlatformSinaweibo,
        "Abierto a medios verificados y cuentas oficiales Blue V; las dos direcciones de envío se \
         crean para cada transmisión y no se documenta ningún protocolo.",
    ),
    (
        Key::PlatformNiconico,
        "La URL de emisión y la clave de transmisión vienen de los ajustes de la herramienta de \
         emisión de niconico, y no se documenta ni el protocolo ni el video vertical.",
    ),
    (
        Key::PlatformOdnoklassniki,
        "La URL y la clave de transmisión vienen de los ajustes del codificador de video del \
         grupo, y no se documenta ni el protocolo ni el video vertical.",
    ),
    (
        Key::PlatformRestream,
        "Los servidores regionales vienen de la lista pública de Restream, SRT necesita ciertos \
         planes de pago y la frase de contraseña que genera Restream, y el video vertical no está \
         documentado.",
    ),
    (
        Key::PlatformAmazonIvs,
        "El servidor de recepción y la clave de transmisión se asignan a cada canal, y SRT \
         necesita una frase de contraseña salvo si el canal permite la recepción sin cifrar.",
    ),
    (
        Key::PlatformAmazonIvsRealTime,
        "Publica en un escenario con un token de participante, acepta H.264 hasta 720p y \
         8,5\u{a0}Mbit/s, y no documenta el video vertical.",
    ),
    (
        Key::PlatformCloudflare,
        "La clave de transmisión es propia de cada entrada en vivo, el envío debe quedar entre 2 y \
         14\u{a0}Mbit/s de H.264 con GOP cerrados de 2 a 10\u{a0}segundos, y el video vertical no \
         está documentado.",
    ),
    (
        Key::PlatformOwncast,
        "Alojado por ti: la URL del servidor es la de tu propio servidor Owncast y la clave de \
         transmisión se define en su administración; el video vertical no está documentado.",
    ),
];
