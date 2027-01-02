//! The Spanish texts of `english_chat.rs`.

use super::Key;

/// The keys of the chat panel and the chat widget with their Spanish
/// text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ChatTitleGlobal, "Chat global"),
    (Key::ChatTitleProvider, "Chat de {provider}"),
    (Key::ChatHide, "Ocultar el chat"),
    (Key::ChatPin, "Fijar el chat"),
    (Key::ChatUnpin, "Dejar de fijar el chat"),
    (
        Key::ChatPinned,
        "Fijado: el chat sigue abierto cuando se abre otro panel.",
    ),
    (Key::ChatNotConnected, "Ningún chat conectado"),
    (
        Key::ChatNotConnectedBody,
        "Activa un destino de Twitch, YouTube o Kick en Ajustes y vuelve a abrir el chat.",
    ),
    (Key::ChatNoMessages, "Aún no hay mensajes"),
    (
        Key::ChatNoMessagesBody,
        "Los mensajes nuevos aparecen abajo.",
    ),
    (Key::ChatNoMatch, "Ningún mensaje coincide con los filtros."),
    (Key::ChatRemoved, "Mensaje eliminado."),
    (
        Key::ChatShowingLast,
        "Se muestran los últimos {count} mensajes.",
    ),
    (
        Key::ChatChannelsJoined,
        "{joined} de {total} {total:chat conectado|chats conectados}.",
    ),
    (Key::ChatFailed, "{channel}: {reason} Pulsa Reintentar."),
    (
        Key::ChatBadChannel,
        "{channel}: este nombre de canal no es válido en esta plataforma. Corrígelo en Ajustes > \
         Destinos y luego pulsa Reintentar.",
    ),
    (
        Key::ChatSignedOut,
        "{channel}: la sesión de esta cuenta ya no funciona, así que puedes leer este chat, pero \
         no escribir en él. Vuelve a iniciar sesión en Ajustes > Cuentas y luego pulsa Reintentar.",
    ),
    (Key::ChatTryAgain, "Reintentar"),
    (
        Key::ChatReconnecting,
        "{channel}: sin conexión, Open Record lo sigue intentando. {reason}",
    ),
    (
        Key::ChatSignInToUse,
        "{channel}: inicia sesión en Ajustes > Cuentas para usar este chat y luego pulsa \
         Reintentar.",
    ),
    (
        Key::ChatNotSent,
        "{channel}: tu último mensaje no se envió. {reason}",
    ),
    (
        Key::ChatWriteOnly,
        "{channel}: Open Record puede escribir en este chat, pero la plataforma no le permite \
         leerlo.",
    ),
    (
        Key::ChatNotLive,
        "{channel}: este chat se abre con la transmisión en vivo.",
    ),
    (Key::ChatNewMessages, "Mensajes nuevos: {count}"),
    (Key::ChatBadgeBroadcaster, "Streamer"),
    (Key::ChatBadgeModerator, "Moderador"),
    (Key::ChatBadgeVip, "VIP"),
    (Key::ChatBadgeSubscriber, "Suscriptor"),
    (Key::ChatBadgeVerified, "Verificado"),
    (Key::ChatAllPlatforms, "Todas las plataformas"),
    (Key::ChatSearch, "Buscar mensajes"),
    (Key::ChatUser, "Filtrar por usuario"),
    (Key::ChatLinksAny, "Todos los mensajes"),
    (Key::ChatLinksOnly, "Con enlaces"),
    (Key::ChatLinksNone, "Sin enlaces"),
    (Key::ChatEmotePictures, "Imágenes de los emotes"),
    (Key::ChatAvatars, "Fotos de perfil"),
    (
        Key::ChatPicturesNote,
        "Si se activan, las imágenes se cargan desde los servidores de la plataforma.",
    ),
    (Key::ChatAll, "Todo"),
    (Key::ChatSearchOpen, "Buscar y filtrar"),
    (
        Key::ChatSearchActive,
        "Buscar y filtrar: hay un filtro activo",
    ),
    (Key::ChatOptions, "Imágenes"),
    (Key::ChatLinks, "Enlaces"),
    (Key::ChatClearFilters, "Borrar los filtros"),
    (Key::ChatOpenDestinations, "Abrir Destinos"),
    (Key::ChatCount, "{count} / {max}"),
    (Key::ChatEmoji, "Emojis"),
    (Key::ChatEmojiSearch, "Buscar un emoji"),
    (Key::ChatEmojiNone, "No se encontró ningún emoji."),
    (Key::ChatEmojiFound, "Resultados"),
    (Key::ChatEmojiRecent, "Recientes"),
    (Key::ChatEmojiEmotes, "Emotes vistos en este chat"),
    (Key::ChatEmojiSmileys, "Caritas"),
    (Key::ChatEmojiGestures, "Gestos y corazones"),
    (Key::ChatEmojiGaming, "Juegos y fiestas"),
    (Key::ChatEmojiNature, "Animales y naturaleza"),
    (Key::ChatEmojiFood, "Comida y bebida"),
    (Key::ChatEmojiObjects, "Objetos y viajes"),
    (Key::ChatEmojiSymbols, "Símbolos"),
    (Key::ChatSendTo, "Enviar a:"),
    (
        Key::ChatNoTargets,
        "Añade un destino en Ajustes para escribir en su chat.",
    ),
    (Key::ChatReadOnly, "Solo lectura"),
    (Key::ChatMessage, "Escribe un mensaje"),
    (Key::ChatSend, "Enviar"),
    (Key::ChatSent, "Enviado a todos los canales elegidos."),
    (
        Key::ChatSentToOthers,
        "Enviado a los demás canales elegidos.",
    ),
    (Key::ChatWriteFirst, "Escribe primero un mensaje."),
    (Key::ChatTooLong, "El mensaje supera los {max} caracteres."),
    (Key::ChatChooseTarget, "Elige un canal al que enviarlo."),
    (Key::ChatOutcome, "{channel}: {reason}"),
    (Key::ChatReasonNotJoined, "Este chat no está conectado."),
    (
        Key::ChatReasonReadOnly,
        "Este chat se puede leer, pero no se puede escribir en él.",
    ),
    (
        Key::ChatReasonNotSignedIn,
        "Inicia sesión en esta plataforma para escribir en su chat.",
    ),
    (
        Key::ChatReasonTooLong,
        "Esta plataforma admite {max} caracteres como máximo.",
    ),
    (
        Key::ChatReasonRateLimited,
        "Demasiados mensajes: espera {seconds}\u{a0}s.",
    ),
    (
        Key::ChatReasonNetwork,
        "No se pudo contactar con el servidor del chat.",
    ),
    (
        Key::ChatReasonTls,
        "No se pudo establecer la conexión segura con el servidor del chat.",
    ),
    (
        Key::ChatReasonCertificate,
        "El certificado del servidor del chat no es de confianza.",
    ),
    (
        Key::ChatReasonRefused,
        "El servidor del chat rechazó la conexión.",
    ),
    (
        Key::ChatReasonProtocol,
        "El servidor del chat respondió de forma inesperada.",
    ),
    (Key::ChatReasonClosed, "La conexión del chat está cerrada."),
    (
        Key::ChatReasonInvalidChannel,
        "Este nombre de canal no es válido en esta plataforma.",
    ),
    (
        Key::ChatReasonQuotaUsed,
        "Se agotó el límite diario de la plataforma para este chat.",
    ),
    (Key::ChatReasonMessageRefused, "La plataforma lo rechazó."),
    (Key::ChatTimeUtc, "{time} UTC"),
    (
        Key::ChatMessageLabel,
        "{author} en {platform} a las {time}: {text}",
    ),
    (Key::SourceKindChatWidget, "Widget de chat"),
];
