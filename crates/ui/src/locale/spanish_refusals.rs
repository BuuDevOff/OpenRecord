//! The Spanish texts of `english_refusals.rs`.

use super::Key;

/// The keys of those refusals with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::RefusedItemFlattened,
        "Este elemento está aplastado hasta desaparecer.",
    ),
    (
        Key::RefusedItemCut,
        "Demasiadas escenas anidadas recortan este elemento.",
    ),
    (
        Key::RefusedItemHidden,
        "La fuente está oculta: su efecto no puede ejecutarse.",
    ),
    (
        Key::RefusedAlertsNotDrawn,
        "No se pudo dibujar el widget de alertas.",
    ),
    (
        Key::RefusedAlertsRange,
        "Los ajustes del widget de alertas están fuera de los límites.",
    ),
    (
        Key::RefusedAlertsNoFont,
        "No hay ningún tipo de letra instalado para dibujar el widget de alertas.",
    ),
    (
        Key::RefusedChatRange,
        "Los ajustes del widget de chat están fuera de los límites.",
    ),
    (
        Key::RefusedChatNoFont,
        "No hay ningún tipo de letra instalado para dibujar el widget de chat.",
    ),
    (Key::RefusedTextNotDrawn, "No se pudo dibujar el texto."),
    (
        Key::RefusedTextNoFont,
        "No hay ningún tipo de letra instalado para dibujar texto.",
    ),
    (
        Key::RefusedTextTooLarge,
        "El texto es demasiado grande para dibujarlo: como máximo {side}\u{a0}píxeles por lado y \
         {area}\u{a0}megapíxeles.",
    ),
    (
        Key::RefusedPlaylistNone,
        "No se puede reproducir ningún video de la lista. {reason}",
    ),
    (
        Key::RefusedSlideImage,
        "Imagen {number} de {total}: {reason}",
    ),
    (
        Key::RefusedNoVideoHere,
        "En este sistema aún no se pueden leer archivos de video.",
    ),
    (
        Key::RefusedSwitchNotSaved,
        "No se guardó la elección ({reason}).",
    ),
    (
        Key::RefusedSetupNotFinished,
        "Windows no pudo terminar {action} de la cámara.",
    ),
    (Key::RefusedSetupInstalling, "la instalación"),
    (Key::RefusedSetupRemoving, "la eliminación"),
    (
        Key::RefusedOwnEncoder,
        "Grabación con un codificador propio.",
    ),
    (
        Key::RefusedOwnEncoderWhy,
        "Grabación con un codificador propio: {reason}.",
    ),
    (
        Key::RefusedOwnPicture,
        "graba una imagen distinta de la transmisión",
    ),
    (
        Key::RefusedOwnCodec,
        "usa un códec distinto del de la transmisión",
    ),
    (
        Key::RefusedOwnSize,
        "usa un tamaño distinto del de la transmisión",
    ),
    (
        Key::RefusedOwnRate,
        "usa otros fotogramas por segundo que la transmisión",
    ),
    (
        Key::RefusedOwnContainer,
        "su tipo de archivo no admite el video de la transmisión",
    ),
    (
        Key::RefusedOwnFixedRate,
        "el codificador de la transmisión no puede cambiar su tasa de bits en marcha",
    ),
    (
        Key::RefusedDelayNotHere,
        "El Retraso instantáneo no funciona en esta versión",
    ),
    (
        Key::RefusedDelayAsk,
        "esto baja mucho el retraso: necesita una confirmación",
    ),
    (
        Key::RefusedStreamSettings,
        "demasiados ajustes de transmisión distintos a la vez; da los mismos a varios canales",
    ),
    (
        Key::RefusedRelayUrl,
        "la URL del relé no es válida: {reason}",
    ),
    (
        Key::RefusedRelayKey,
        "la clave de transmisión del relé no es válida: {reason}",
    ),
    (Key::RefusedRelayNone, "no hay ningún relé definido"),
    (
        Key::RefusedRelayTaken,
        "un canal usa el identificador reservado para la clave del relé; quítalo primero",
    ),
    (
        Key::RefusedUploadRange,
        "la subida debe estar entre 1 y {max}\u{a0}kb/s",
    ),
    (Key::RefusedUrlTooLong, "la URL supera los 2048\u{a0}bytes"),
    (
        Key::RefusedUrlAscii,
        "la URL contiene caracteres que no son ASCII",
    ),
    (Key::RefusedUrlSpaces, "la URL contiene espacios"),
    (
        Key::RefusedUrlControl,
        "la URL contiene un carácter de control",
    ),
    (
        Key::RefusedUrlNoScheme,
        "la URL no empieza con un esquema como rtmps://",
    ),
    (
        Key::RefusedUrlScheme,
        "la URL debe empezar con {scheme}:// para este protocolo",
    ),
    (
        Key::RefusedUrlWhip,
        "una URL WHIP debe usar https, o http solo hacia este equipo",
    ),
    (Key::RefusedUrlNoHost, "la URL no tiene servidor"),
    (
        Key::RefusedUrlHost,
        "el servidor de la URL no es un nombre ni una dirección válida",
    ),
    (
        Key::RefusedUrlPort,
        "el puerto de la URL no es un número de 1 a 65535",
    ),
    (
        Key::RefusedUrlUser,
        "la URL contiene un nombre de usuario o una contraseña; pon las credenciales en el campo \
         de la clave de transmisión",
    ),
    (Key::RefusedUrlFragment, "la URL contiene un fragmento #"),
    (
        Key::RefusedUrlSecret,
        "la URL SRT contiene una frase de contraseña o un streamid; pon la frase de contraseña en \
         su campo y el ID de transmisión en el campo de la clave de transmisión",
    ),
    (Key::RefusedKeyEmpty, "la clave de transmisión está vacía"),
    (
        Key::RefusedKeyTooLong,
        "la clave de transmisión supera los 1024\u{a0}bytes",
    ),
    (
        Key::RefusedKeySpaces,
        "la clave de transmisión contiene espacios",
    ),
    (
        Key::RefusedKeyControl,
        "la clave de transmisión contiene un carácter de control",
    ),
    (Key::RefusedNodeInput, "entrada {id}"),
    (Key::RefusedNodeTrack, "pista {id}"),
    (Key::RefusedNodeProcessor, "procesador {id}"),
    (Key::RefusedNodeConnection, "conexión {id}"),
    (Key::RefusedNodeGroup, "grupo {id}"),
    (Key::RefusedNodePreset, "preajuste {id}"),
    (Key::RefusedNodeEffectPreset, "preajuste de efectos {id}"),
    (Key::RefusedWhatTracks, "pistas"),
    (Key::RefusedWhatInputs, "entradas"),
    (Key::RefusedWhatNodes, "nodos"),
    (Key::RefusedWhatConnections, "conexiones"),
    (Key::RefusedWhatMixes, "mezclas de destino"),
    (Key::RefusedWhatGroups, "grupos"),
    (Key::RefusedWhatMetadata, "entradas de metadatos"),
    (Key::RefusedWhatChains, "cadenas de efectos"),
    (Key::RefusedRouteRecording, "grabación"),
    (Key::RefusedRouteStreaming, "transmisión"),
    (Key::RefusedRouteMonitoring, "escucha"),
    (Key::RefusedOutputRecorded, "la pista grabada {id}"),
    (Key::RefusedOutputStreaming, "la mezcla de transmisión"),
    (Key::RefusedOutputVod, "la pista VOD"),
    (Key::RefusedOutputDestination, "la mezcla del destino {id}"),
    (Key::RefusedIdInUse, "el identificador {id} ya está en uso"),
    (
        Key::RefusedIndexPastEnd,
        "la posición {index} va más allá del final ({len})",
    ),
    (
        Key::RefusedWrongEffect,
        "el efecto {number} es de tipo {found}, no {expected}",
    ),
    (
        Key::RefusedSendLevel,
        "el nivel debe estar entre el silencio y +24\u{a0}dB ({link})",
    ),
    (
        Key::RefusedLimitReached,
        "el límite es de {most}\u{a0}{what}",
    ),
    (
        Key::RefusedPasteLimit,
        "al pegar se superaría el límite de {most}\u{a0}{what}",
    ),
    (
        Key::RefusedNameRules,
        "un nombre tiene de 1 a {max}\u{a0}caracteres, sin caracteres de control",
    ),
    (
        Key::RefusedNoRoom,
        "el enrutamiento no tiene sitio para otra entrada o salida",
    ),
    (Key::RefusedAlreadyCaptured, "{name} ya captura esto"),
    (
        Key::RefusedNoFactoryPreset,
        "el preajuste de efectos integrado {number} no existe",
    ),
    (
        Key::RefusedEffectPresetLimit,
        "se permiten {max}\u{a0}preajustes de efectos como máximo",
    ),
    (
        Key::RefusedNoEffectToSave,
        "{node}: no hay ningún efecto que guardar",
    ),
    (
        Key::RefusedTrimRange,
        "la ganancia de entrada debe estar entre el silencio y +24\u{a0}dB ({node})",
    ),
    (
        Key::RefusedSyncRange,
        "el ajuste de sincronización debe estar entre 0 y 1000\u{a0}ms ({node})",
    ),
    (
        Key::RefusedLinkGainRange,
        "conexión de {from} a {to}: la ganancia debe estar entre el silencio y +24\u{a0}dB",
    ),
    (Key::RefusedNoLink, "no hay conexión de {from} a {to}"),
    (Key::RefusedNothingToUndo, "nada que deshacer"),
    (Key::RefusedNothingToRedo, "nada que rehacer"),
    (
        Key::RefusedIdTwice,
        "el identificador {id} se usa más de una vez",
    ),
    (
        Key::RefusedIdCounter,
        "el contador de identificadores ({next}) no supera el identificador {used}",
    ),
    (
        Key::RefusedOverLimit,
        "{count}\u{a0}{what}, el límite es de {max}",
    ),
    (
        Key::RefusedInvalidName,
        "{subject}: este nombre no es válido",
    ),
    (
        Key::RefusedGainOutside,
        "{subject}: la ganancia no está entre 0 y {max}",
    ),
    (
        Key::RefusedPanOutside,
        "{subject}: el panorama no está entre -1 y 1",
    ),
    (
        Key::RefusedTrimOutside,
        "{subject}: la ganancia de entrada no está entre el silencio y +24\u{a0}dB",
    ),
    (
        Key::RefusedSyncOutside,
        "{subject}: el ajuste de sincronización supera un segundo",
    ),
    (
        Key::RefusedMetadataInvalid,
        "{subject}: una clave o un valor de los metadatos no es válido",
    ),
    (
        Key::RefusedBalanceOutside,
        "{subject}: el balance no está entre -1 y 1",
    ),
    (
        Key::RefusedBalanceStereo,
        "{subject}: el balance necesita una entrada estéreo",
    ),
    (
        Key::RefusedKeyNodeMissing,
        "{subject}: controla un nodo que no existe",
    ),
    (
        Key::RefusedKeyOfKey,
        "{subject}: una entrada sidechain no puede controlar otra entrada sidechain",
    ),
    (
        Key::RefusedKeyTwice,
        "{subject}: otra entrada sidechain controla el mismo nodo",
    ),
    (
        Key::RefusedLinkIntoInput,
        "{link}: una entrada no puede recibir una conexión",
    ),
    (
        Key::RefusedLinkFromKey,
        "{link}: una entrada sidechain no alimenta ningún nodo",
    ),
    (
        Key::RefusedLinkToItself,
        "{link}: un nodo no puede alimentarse a sí mismo",
    ),
    (
        Key::RefusedLinkMissingNode,
        "{link} indica {node}, que no existe",
    ),
    (
        Key::RefusedLinkTwice,
        "{link} une los mismos nodos que {other}",
    ),
    (Key::RefusedLoop, "el sonido circula en bucle: {path}"),
    (
        Key::RefusedChannelOutside,
        "{subject}: la ruta {index} usa un canal que no existe",
    ),
    (Key::RefusedNoRecordedTrack, "no se graba ninguna pista"),
    (
        Key::RefusedDefaultTrack,
        "la pista de reproducción predeterminada debe ser una de las pistas grabadas",
    ),
    (
        Key::RefusedRouteNoTrack,
        "la ruta de {route} indica la pista {id}, que no existe",
    ),
    (Key::RefusedTrackTwice, "la pista {id} se graba dos veces"),
    (
        Key::RefusedRouteNoBus,
        "la ruta de {route} indica {bus}, que no existe",
    ),
    (Key::RefusedNotMonitorBus, "{bus} no es un bus de escucha"),
    (
        Key::RefusedNotDeviceOutput,
        "{bus} no es una salida a un dispositivo",
    ),
    (Key::RefusedTwoMasters, "hay más de un bus Master"),
    (
        Key::RefusedMixNoInput,
        "la mezcla del destino {id} indica {node}, que no existe",
    ),
    (
        Key::RefusedTwoMixes,
        "el destino {id} tiene más de una mezcla",
    ),
    (
        Key::RefusedMonitorFeeds,
        "{bus} es un bus de escucha y alimenta {output}",
    ),
    (
        Key::RefusedLayoutNoNode,
        "la disposición del editor indica {node}, que no existe",
    ),
    (
        Key::RefusedChainNoNode,
        "una cadena de efectos está en {node}, que no existe",
    ),
    (
        Key::RefusedEffectAt,
        "efectos de {node}, efecto {number}: {error}",
    ),
    (Key::RefusedEffectsOf, "efectos de {node}: {error}"),
    (
        Key::RefusedLayoutNotEncoded,
        "la pista {id} es {layout}, y {codec} no puede codificarla así",
    ),
    (
        Key::RefusedBitrateNotEncoded,
        "la pista {id} se graba a {kbps}\u{a0}kbit/s, y {codec} no lo admite en {layout}",
    ),
    (Key::RefusedLayoutStereo, "estéreo"),
    (
        Key::RefusedNoDefaultOutput,
        "no hay ningún dispositivo de reproducción predeterminado",
    ),
    (
        Key::RefusedNoDefaultInput,
        "no hay ningún dispositivo de grabación predeterminado",
    ),
    (
        Key::RefusedNotAnOutput,
        "este dispositivo de audio es una entrada, no una salida",
    ),
    (
        Key::RefusedNotAnInput,
        "este dispositivo de audio es una salida, no una entrada",
    ),
    (
        Key::RefusedDeviceDisabled,
        "el dispositivo de audio está deshabilitado",
    ),
    (
        Key::RefusedDeviceNotPresent,
        "el dispositivo de audio no está presente",
    ),
    (
        Key::RefusedDeviceUnplugged,
        "no hay nada conectado a este dispositivo de audio",
    ),
    (
        Key::RefusedAudioBackend,
        "el sistema de audio {backend} no funcionó: {error}",
    ),
    (Key::RefusedMixPlan, "esta mezcla no es posible: {error}"),
    (Key::RefusedNoTap, "el punto de escucha {number} no existe"),
    (
        Key::RefusedTapLimit,
        "demasiados puntos de escucha ({max} como máximo)",
    ),
    (
        Key::RefusedBufferShort,
        "{frames}\u{a0}muestras son menos de las que permite este dispositivo ({min} como mínimo)",
    ),
    (
        Key::RefusedBufferLong,
        "{frames}\u{a0}muestras son más de las que permite este dispositivo ({max} como máximo)",
    ),
    (
        Key::RefusedBufferStep,
        "este dispositivo admite búferes de {min}\u{a0}muestras, más pasos de {step}; {frames} no \
         es uno de ellos, el más cercano es {nearest}",
    ),
    (
        Key::RefusedBufferLatency,
        "un búfer de entrada de {period} supera la latencia del motor de audio, {latency}; esta \
         entrada quedaría en silencio",
    ),
    (Key::RefusedAtCapture, "captura: {error}"),
    (Key::RefusedAtEncoder, "codificador: {error}"),
    (Key::RefusedAtFile, "escritura del archivo: {error}"),
    (Key::RefusedAtThread, "hilo de proceso: {error}"),
    (Key::RefusedAtSound, "sonido: {error}"),
    (Key::RefusedAtPause, "pausa: {error}"),
    (
        Key::RefusedBadPlan,
        "estos ajustes de grabación no son válidos: {error}",
    ),
    (
        Key::RefusedCapturePermission,
        "el sistema no permite esta captura: {what}",
    ),
    (
        Key::RefusedCaptureWindowRefused,
        "el sistema se niega a capturar esta ventana",
    ),
    (
        Key::RefusedCaptureConfig,
        "esta captura no es compatible: {error}",
    ),
    (
        Key::RefusedCaptureInit,
        "no se pudo iniciar la captura: {error}",
    ),
    (
        Key::RefusedCaptureLost,
        "se perdió el dispositivo, puede volver",
    ),
    (Key::RefusedCaptureLostForGood, "se perdió el dispositivo"),
    (Key::RefusedSourceClosed, "la fuente se cerró"),
    (
        Key::RefusedBackendFailed,
        "el módulo {backend} no funcionó: {error}",
    ),
    (
        Key::RefusedEncoderConfig,
        "estos ajustes del codificador no son compatibles: {error}",
    ),
    (
        Key::RefusedEncoderInit,
        "no se pudo iniciar el codificador: {error}",
    ),
    (Key::RefusedEncoderLost, "se perdió el dispositivo"),
    (
        Key::RefusedEncoderFrame,
        "una imagen no tiene el formato correcto: {error}",
    ),
    (Key::RefusedEncoderBusy, "el codificador está ocupado"),
    (Key::RefusedFileUnsupported, "no compatible: {error}"),
    (
        Key::RefusedFilePacket,
        "no se pudo escribir un paquete: {error}",
    ),
    (
        Key::RefusedFileState,
        "el archivo no esperaba esta escritura: {error}",
    ),
    (
        Key::RefusedFileIo,
        "no se pudo escribir el archivo: {error}",
    ),
    (
        Key::RefusedStingerRate,
        "un stinger se reproduce entre {min} y {max}\u{a0}fotogramas por segundo",
    ),
    (
        Key::RefusedDefectIndex,
        "el índice de los fragmentos está mal formado",
    ),
];
