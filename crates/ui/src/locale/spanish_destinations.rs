//! The Spanish texts of `english_destinations.rs`.

use super::Key;

/// The keys of the Destinations page with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::DestNoServer, "Ningún servidor definido"),
    (Key::DestAutomaticServer, "Automático ({url})"),
    (Key::DestAdd, "Añadir un destino"),
    (Key::DestUnreadable, "No se pudieron leer tus destinos: {error}."),
    (Key::DestYours, "Tus destinos"),
    (
        Key::DestNone,
        "Aún no hay destinos. Añade uno por cada plataforma o servidor en el que transmitas; \
         aparecerá aquí y como canal en Producción.",
    ),
    (
        Key::DestCount,
        "{count} {count:configurado|configurados} · {enabled} {enabled:activo|activos}",
    ),
    (Key::DestEdit, "Editar"),
    (Key::DestEditName, "Editar {channel}"),
    (Key::DestRemove, "Quitar"),
    (Key::DestRemoveName, "Quitar {channel}"),
    (Key::DestKeep, "Conservar"),
    (
        Key::DestRemoveQuestion,
        "¿Quitar {channel} de {platform}? También se elimina la clave guardada.",
    ),
    (Key::DestUnknownPlatform, "Plataforma desconocida"),
    (
        Key::DestMemoryNote,
        "Los destinos y las claves de transmisión se pierden al cerrar Open Record.",
    ),
    (
        Key::DestSavedNote,
        "Los destinos se guardan en tu carpeta de ajustes; las claves de transmisión, en el \
         almacén de credenciales del sistema.",
    ),
    (Key::DestSaveGone, "No se pudo guardar este destino: se quitó entretanto."),
    (Key::DestNotSaved, "No se pudo guardar este destino: {error}."),
    (Key::DestNoStorage, "El almacenamiento de destinos no está disponible."),
    (Key::DestNotChanged, "No se pudo cambiar este destino: {error}."),
    (Key::DestNotRemoved, "No se pudo quitar este destino: {error}."),
    (Key::DestPasteKey, "Pega la clave de transmisión"),
    (Key::DestPasteStreamId, "Pega el ID de transmisión o la clave"),
    (Key::DestPasteToken, "Pega el token"),
    (Key::DestSearch, "Buscar plataformas"),
    (Key::DestChannelPlaceholder, "Nombre que se muestra en Producción"),
    (Key::DestChannel, "Canal"),
    (Key::DestAddress, "Dirección del servidor"),
    (Key::DestPastePassphrase, "Pega la frase de contraseña"),
    (Key::DestSrtPassphrase, "Frase de contraseña SRT"),
    (Key::DestCancel, "Cancelar"),
    (
        Key::DestDimmed,
        "Las plataformas atenuadas piden iniciar sesión, no una clave de transmisión, así que aún \
         no se pueden añadir.",
    ),
    (Key::DestPlatforms, "Plataformas"),
    (Key::DestPick, "Elige tu plataforma."),
    (
        Key::DestSignInOnly,
        "Pide iniciar sesión, no una clave de transmisión, así que aún no se puede añadir.",
    ),
    (Key::DestAllCategories, "Todas ({count})"),
    (Key::DestCategories, "Categoría de plataforma"),
    (Key::DestNoPlatforms, "Aún no hay plataformas en la lista. Usa un servidor personalizado."),
    (
        Key::DestNoMatch,
        "Ninguna plataforma coincide con «{query}». Prueba con un servidor personalizado.",
    ),
    (Key::DestMatches, "{matched} de {total} plataformas coinciden con «{query}»."),
    (Key::DestKeyKept, "Déjalo vacío para conservar la clave guardada."),
    (Key::DestNoKeySaved, "No hay clave guardada. Opcional."),
    (Key::DestOptional, "Opcional."),
    (Key::DestKeyHelp, "En tu panel de {platform}. Nunca se copia al portapapeles."),
    (
        Key::DestPassphraseRemoved,
        "La frase de contraseña guardada se elimina al guardar. Escribe una para reemplazarla.",
    ),
    (Key::DestPassphraseKept, "Déjalo vacío para conservar la frase de contraseña guardada."),
    (Key::DestPassphraseHelp, "Solo si el servidor cifra. De {min} a {max}\u{a0}caracteres."),
    (
        Key::DestSignInNote,
        "{platform} pide iniciar sesión, no una clave de transmisión, así que aún no se puede \
         añadir aquí.",
    ),
    (Key::DestPassphrase, "Frase de contraseña"),
    (Key::DestUrlHelp, "En tu panel de {platform}, sin la clave de transmisión."),
    (Key::DestUrlHelpCustom, "Sin la clave de transmisión."),
    (Key::DestAutomaticRegion, "Automático: {region}"),
    (Key::DestCustomAddress, "Dirección personalizada"),
    (Key::DestTypedBelow, "Escrita abajo"),
    (Key::DestEditTitle, "Editar destino"),
    (Key::DestAddSummary, "Define el canal, el servidor y la clave."),
    (Key::DestEditSummary, "Cambia el canal, el servidor o la clave."),
    (Key::DestBack, "Volver a las plataformas"),
    (Key::DestNew, "Destino nuevo"),
    (Key::DestForm, "Destino"),
    (Key::DestChannelHelp, "El nombre que se muestra en Producción."),
    (Key::DestProtocol, "Protocolo"),
    (Key::DestServer, "Servidor"),
    (Key::DestGuide, "Abrir la guía de la plataforma"),
    (Key::DestGuideOpens, "Abre {url} en tu navegador"),
    (Key::DestKeepPassphrase, "Conservar la frase"),
    (Key::DestRemovePassphrase, "Quitar la frase"),
    (Key::DestSaving, "Guardando…"),
    (Key::DestSave, "Guardar cambios"),
    (Key::DestPluginName, "Plugin"),
    (Key::DestPluginDetail, "Un plugin instalado"),
    (Key::DestPluginChoice, "Qué plugin"),
    (
        Key::DestPluginHelp,
        "Recibe la imagen y el sonido de tu transmisión, y ninguna clave de transmisión. Debe \
         estar activado en Ajustes > Plugins. No recibe nada mientras la transmisión pasa por tu \
         relé.",
    ),
    (Key::DestPluginNone, "Elige un plugin."),
    (
        Key::DestPluginNoneInstalled,
        "Ningún plugin instalado puede recibir tu transmisión. En Marketplace hay plugins para \
         instalar.",
    ),
    (Key::DestPluginMissing, "No instalado, o sin permiso para recibir tu transmisión"),
    (
        Key::DestPluginTaken,
        "{channel} ya usa este plugin, que admite una sola transmisión a la vez.",
    ),
    (Key::DestAnyServer, "Cualquier servidor RTMP, RTMPS, SRT o WHIP"),
    (Key::DestRegionAccount, "Por cuenta"),
    (Key::DestRegionGlobal, "Global"),
    (Key::DestRegionStream, "Por transmisión"),
    (Key::DestSecretInUrl, "Pon los secretos en el campo de la clave, no aquí."),
    (
        Key::DestSrtSecretInUrl,
        "Pon la frase de contraseña en su campo y el ID de transmisión en el campo de la clave, no \
         aquí.",
    ),
    (Key::DestKeyStream, "Clave de transmisión"),
    (Key::DestKeyStreamId, "ID de transmisión o clave"),
    (Key::DestKeyToken, "Token"),
    (Key::DestKeyCleared, "La clave no se guardó y se borró. Pégala de nuevo."),
    (
        Key::DestPassphraseCleared,
        "La frase de contraseña no se guardó y se borró. Pégala de nuevo.",
    ),
    (Key::DestChannelEmpty, "Escribe un nombre de canal."),
    (Key::DestChannelTooLong, "Usa {max}\u{a0}caracteres como máximo."),
    (Key::DestControlCharacters, "Quita los caracteres de control."),
    (Key::DestTaken, "Ya está configurado para {platform}."),
    (Key::DestUrlEmpty, "Escribe una dirección de servidor, como {example}."),
    (Key::DestTooLong, "Demasiado largo: usa {max}\u{a0}caracteres como máximo."),
    (Key::DestSpaces, "Quita los espacios."),
    (Key::DestAscii, "Usa solo ASCII. Escribe los nombres internacionales en punycode (xn--)."),
    (Key::DestScheme, "Empieza la dirección con {scheme}://."),
    (Key::DestWhipHttps, "WHIP necesita https://."),
    (Key::DestSchemeOther, "Empieza con {written}://. Elige {protocol} o usa {scheme}://."),
    (Key::DestSchemeWrong, "Las direcciones {protocol} empiezan con {scheme}://."),
    (Key::DestIpv6Open, "Cierra la dirección IPv6 con ], como [2001:db8::1]."),
    (Key::DestIpv6, "Escribe la dirección IPv6 como [2001:db8::1]."),
    (Key::DestPort, "Usa un puerto entre 1 y 65535."),
    (Key::DestHostMissing, "Añade el nombre del servidor después de {scheme}://."),
    (Key::DestHost, "Usa solo letras, números, puntos, guiones y guiones bajos en el nombre del servidor."),
    (Key::DestSrtPort, "SRT necesita un puerto, como {example}."),
    (Key::DestPathMissing, "Añade la ruta después del nombre del servidor, como {example}."),
    (Key::DestPassphraseEmpty, "Escribe una frase de contraseña o deja el campo vacío."),
    (Key::DestPassphraseLength, "Usa de {min} a {max}\u{a0}caracteres."),
    (Key::DestKeyMissing, "Pega tu clave de transmisión."),
    (Key::DestStreamIdMissing, "Pega tu ID de transmisión o tu clave."),
    (Key::DestTokenMissing, "Pega tu token."),
    (Key::DestKeySpaces, "Quita los espacios. Pega solo la clave."),
    (Key::DestStreamIdSpaces, "Quita los espacios. Pega solo el ID o la clave."),
    (Key::DestTokenSpaces, "Quita los espacios. Pega solo el token."),
    (Key::DestTitlePlaceholder, "El título de la plataforma"),
    (Key::DestStreamTitle, "Título de la transmisión"),
    (Key::DestCategoryPlaceholder, "El identificador de la plataforma"),
    (Key::DestCategory, "Categoría"),
    (Key::DestCustomNoTitle, "Un servidor personalizado no tiene título que definir."),
    (
        Key::DestTitleApi,
        "Se define en {platform} al transmitir en vivo, una vez conectada {platform} en Ajustes > \
         Cuentas. Si lo dejas vacío, {platform} conserva el suyo.",
    ),
    (
        Key::DestTitleNoApi,
        "Open Record no encontró ninguna API oficial que defina el título en {platform}: defínelo \
         en {platform}.",
    ),
    (
        Key::DestTitleApiUnused,
        "Open Record no puede usar la API oficial de {platform} para los títulos: defínelo en \
         {platform}.",
    ),
    (Key::DestTermsAllowed, "Transmitir en otro sitio al mismo tiempo: {platform} lo permite."),
    (
        Key::DestTermsConditions,
        "Transmitir en otro sitio al mismo tiempo: {platform} lo permite con condiciones.",
    ),
    (Key::DestTermsForbidden, "Transmitir en otro sitio al mismo tiempo: {platform} lo prohíbe."),
    (
        Key::DestTermsUnknown,
        "Transmitir en otro sitio al mismo tiempo: Open Record no encontró ninguna regla de \
         {platform}. Consulta sus condiciones.",
    ),
    (Key::DestTermsSource, "Leído el {date}, y las condiciones cambian: {source}"),
    (
        Key::DestTermsTwitch,
        "Los espectadores de Twitch deben recibir al menos la misma calidad y atención que los \
         demás, nada puede enviarlos a la otra transmisión y ninguna herramienta puede mostrar el \
         chat de otras plataformas en la transmisión de Twitch. Un acuerdo de exclusividad con \
         Twitch tiene prioridad.",
    ),
    (
        Key::DestTermsYoutube,
        "La ayuda de YouTube explica cómo enviar la misma transmisión a varias plataformas a la \
         vez.",
    ),
    (
        Key::DestTermsKick,
        "En el Kick Partner Program, activa la opción de multitransmisión de Kick mientras \
         transmitas también a una plataforma que se ve sobre todo en equipos de escritorio, como \
         Twitch o YouTube: Kick paga entonces una tarifa menor. El Clipping Program no lo permite \
         en absoluto.",
    ),
    (
        Key::DestTermsTiktok,
        "Las páginas de TikTok consultadas no dan ninguna regla para un LIVE normal. Prohíben los \
         códigos QR y la información de otras plataformas en pantalla, y la política de TikTok \
         Shop para Tailandia prohíbe transmitir en otro sitio durante un LIVE de Shop.",
    ),
    (
        Key::DestTermsInstagram,
        "Instagram dice que el software de transmisión puede enviar a Instagram y a otras \
         plataformas.",
    ),
    (
        Key::DestTermsFacebook,
        "Las reglas de Facebook Live, su ayuda sobre software de transmisión y sus políticas para \
         desarrolladores no hablan de ello.",
    ),
    (
        Key::DestTermsX,
        "La ayuda de X dice que un servicio de multitransmisión puede enviar una transmisión a X y \
         a otras plataformas.",
    ),
    (
        Key::DestTermsLinkedin,
        "La ayuda de LinkedIn dice que algunas herramientas de transmisión envían a LinkedIn y a \
         otra plataforma a la vez.",
    ),
    (Key::DestTermsSteam, "Steam dice que una transmisión no tiene que ser exclusiva de Steam."),
    (
        Key::DestTermsVimeo,
        "La ayuda de Vimeo explica cómo enviar un evento a otras plataformas a la vez.",
    ),
    (
        Key::DestTermsDailymotion,
        "La ayuda de Dailymotion explica cómo transmitir en Dailymotion y en otras plataformas a \
         la vez.",
    ),
    (
        Key::DestTermsMixcloud,
        "El blog de Mixcloud solo habla de su propia vista previa sin sonido en Twitch y Facebook, \
         no de la transmisión completa enviada a otro sitio.",
    ),
    (
        Key::DestTermsTelegram,
        "Las condiciones de Telegram y su página sobre transmisiones en vivo no hablan de ello.",
    ),
    (
        Key::DestTermsHuya,
        "El acuerdo de Huya para streamers no habla de ello. Sus demás reglas no se leyeron, y un \
         contrato con Huya o con un gremio puede hacerlo.",
    ),
    (
        Key::DestTermsDouyu,
        "Sin su consentimiento por escrito, el acuerdo de transmisión de Douyu prohíbe enviar la \
         transmisión a una plataforma competidora, como Huya, Douyin, Kuaishou o Twitch.",
    ),
    (
        Key::DestTermsWeibo,
        "El acuerdo de servicio de Weibo y la página de su API de transmisión no hablan de ello. \
         No se encontró su acuerdo para transmisiones en vivo.",
    ),
    (
        Key::DestTermsNiconico,
        "El software propio de la plataforma, N Air, envía una transmisión a varios servicios a la \
         vez.",
    ),
    (
        Key::DestTermsOk,
        "El blog de Odnoklassniki explica cómo enviar sus transmisiones a otras plataformas a la \
         vez.",
    ),
    (
        Key::DestTermsRestream,
        "Las condiciones de Restream no hablan de transmitir en paralelo. Cada plataforma a la que \
         reenvía mantiene su propia regla.",
    ),
    (
        Key::DestTermsCloudflare,
        "Cloudflare Stream puede reenviar por sí mismo una transmisión a otras plataformas.",
    ),
    (
        Key::DestTermsOwncast,
        "El servidor es tuyo, y la guía de Owncast menciona una forma de transmitir a varios \
         sitios a la vez.",
    ),
    (Key::DestTitle, "Título"),
    (Key::DestTitleHelp, "Hasta {max}\u{a0}caracteres, en una línea."),
    (Key::DestCategoryTwitch, "El número de una categoría de Twitch (su ID de juego)."),
    (
        Key::DestCategoryYoutube,
        "El número de una categoría de videos de YouTube (su ID de categoría).",
    ),
    (Key::DestCategoryKick, "El número de una categoría de Kick (su ID de categoría)."),
    (Key::DestCategoryX, "El identificador de una categoría en vivo de X, como gaming."),
    (Key::DestCategoryNotANumber, "La categoría es el número que le da la plataforma."),
    (Key::DestTitleBothNeeded, "Esta plataforma necesita un título y una categoría a la vez."),
    (Key::DestTitlePlatformMax, "Esta plataforma admite un título de hasta {max}\u{a0}caracteres."),
    (Key::DestTitleRefuses, "Esta plataforma rechaza {characters} en un título."),
    (Key::DestTitleTooLong, "el título supera los {max}\u{a0}caracteres"),
    (Key::DestCategoryTooLong, "la categoría supera los {max}\u{a0}caracteres"),
    (Key::DestTitleControl, "el título debe ocupar una línea, sin caracteres de control"),
    (
        Key::DestCategoryControl,
        "la categoría es un identificador, sin espacios ni caracteres de control",
    ),
    (Key::DestAutomatic, "Automático"),
    (Key::DestCanvasNumber, "Lienzo {number}"),
    (Key::DestAutomaticCanvas, "Automático: {canvas}"),
    (Key::DestCanvasOff, "{canvas} (desactivado)"),
    (Key::DestCanvasGone, "Lienzo eliminado"),
    (
        Key::DestBitrateHelpLimit,
        "kbit/s. Vacío usa el máximo documentado por {platform}, {max}\u{a0}kbit/s, o menos: los \
         destinos de un mismo lienzo comparten su codificador, con la tasa de bits más baja que \
         todos admiten. Una elección hecha aquí puede costarle a este equipo un codificador más.",
    ),
    (
        Key::DestBitrateHelp,
        "kbit/s. Vacío deja elegir a Open Record: los destinos de un mismo lienzo comparten su \
         codificador, con la tasa de bits más baja que todos admiten. Una elección hecha aquí \
         puede costarle a este equipo un codificador más.",
    ),
    (Key::DestBitrateWhole, "Escribe la tasa de bits en kbit/s enteros, o deja el campo vacío."),
    (Key::DestBitrateTooLarge, "La tasa de bits es demasiado alta."),
    (Key::DestProgramBitrate, "la tasa de bits del programa"),
    (Key::DestAtMost, "como máximo {kbps}\u{a0}kbit/s"),
    (Key::DestProgramCodec, "el códec del programa"),
    (
        Key::DestStreamsDisplay,
        "Transmite la pantalla principal, {video} en {codec}: el codificador por software de este \
         equipo no dibuja los lienzos.",
    ),
    (
        Key::DestStreamsCanvas,
        "Transmite {canvas} a {width}x{height}, {fps}\u{a0}fps, {video} en {codec}, {audio}.",
    ),
    (
        Key::DestStreamsSmaller,
        "Transmite {canvas} reducido por el codificador por software de este equipo (640x360 para \
         un lienzo de 1920x1080, 30\u{a0}fps como máximo), {video} en {codec}, {audio}.",
    ),
    (Key::DestRoutedSound, "el sonido enrutado"),
    (Key::DestSoundAt, "sonido a {kbps}\u{a0}kbit/s en {channels}"),
    (Key::DestFrameRate, "Fotogramas por segundo"),
    (Key::DestAudioBitrate, "Tasa de bits de audio (kbit/s)"),
    (Key::DestAudioChannels, "Canales de audio"),
    (
        Key::DestLowerRate,
        "{platform} admite {max}\u{a0}fotogramas por segundo como máximo, así que se transmiten \
         {max}.",
    ),
    (Key::DestCanvas, "Lienzo"),
    (Key::DestVideoCodec, "Códec de video"),
    (Key::DestStream, "Transmisión"),
    (Key::DestVideoBitrate, "Tasa de bits de video"),
    (Key::DestLandscapeOnly, "{platform} solo documenta video horizontal."),
    (
        Key::DestLargerThanDocumented,
        "{platform} documenta hasta {limit}; este lienzo es de {size}.",
    ),
    (Key::DestWhyGone, "el destino ya no existe"),
    (Key::DestWhyPlatform, "la plataforma no está en el catálogo"),
    (Key::DestWhyChannel, "el nombre del canal no está permitido"),
    (Key::DestWhyProtocol, "{platform} no documenta la recepción por {protocol}"),
    (Key::DestWhyUrl, "la dirección del servidor no es válida"),
    (
        Key::DestWhyUrlNeeded,
        "esta plataforma da la URL del servidor por cuenta, transmisión o evento: pégala desde la \
         plataforma",
    ),
    (Key::DestWhyKey, "la clave de transmisión no es válida"),
    (Key::DestWhyPassphrase, "la frase de contraseña SRT no es válida"),
    (Key::DestWhyPassphraseSrt, "solo un destino SRT admite una frase de contraseña"),
    (
        Key::DestWhyOauth,
        "esta plataforma necesita iniciar sesión con una cuenta, algo que aún no está disponible",
    ),
    (Key::DestWhyNoKey, "no hay ninguna clave de transmisión guardada para este destino"),
    (Key::DestWhyStorage, "no se pudo guardar: {error}"),
    (Key::DestWhyNoEncoder, "ningún codificador de este equipo produce video para transmitir"),
    (Key::DestWhyNoCodec, "ningún codificador de este equipo produce {codec}; elige otro códec"),
    (
        Key::DestWhyTooLarge,
        "ningún codificador {codec} de este equipo admite {size}; elige un lienzo más pequeño",
    ),
    (
        Key::DestWhyTooFast,
        "ningún codificador {codec} de este equipo admite {fps} fotogramas por segundo con este \
         tamaño; elige una velocidad menor",
    ),
    (Key::DestWhyVideo, "video"),
    (Key::DestWhyCanvasMissing, "el lienzo elegido ya no existe; elige otro"),
    (
        Key::DestWhyCanvasOff,
        "el lienzo {name} está desactivado; actívalo en Ajustes > Video o elige otro",
    ),
    (
        Key::DestWhyCodec,
        "{platform} solo admite H.264; {codec} solo va a un servidor personalizado",
    ),
    (
        Key::DestWhyBitrateRange,
        "la tasa de bits de video debe estar entre {min} y {max}\u{a0}kbit/s",
    ),
    (Key::DestWhyBitratePlatform, "{platform} admite {max}\u{a0}kbit/s de video como máximo"),
    (Key::DestWhyRateRange, "la velocidad debe estar entre 1 y {max} fotogramas por segundo"),
    (Key::DestWhyRatePlatform, "{platform} admite {max}\u{a0}fotogramas por segundo como máximo"),
    (
        Key::DestWhyRateCanvas,
        "el lienzo {name} dibuja {fps}\u{a0}fotogramas por segundo; elige esa velocidad o una \
         menor",
    ),
    (
        Key::DestWhyAudioBitrate,
        "la tasa de bits de audio debe ser 64, 96, 128, 160, 192, 256 o 320\u{a0}kbit/s",
    ),
];
