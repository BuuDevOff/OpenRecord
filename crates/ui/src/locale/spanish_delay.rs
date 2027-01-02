//! The Spanish texts of `english_delay.rs`.

use super::Key;

/// The keys of the Instant Delay page with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CategoryInstantDelay, "Retraso instantáneo"),
    (
        Key::CategoryInstantDelaySummary,
        "El retraso de la transmisión, tus preajustes y la confirmación antes de bajarlo.",
    ),
    (
        Key::SearchWordsInstantDelay,
        "Retraso de transmisión, retardo, diferido, delay, sniping, latencia, protección",
    ),
    (Key::SearchWordsDelayPerformance, "Caché, disco, escritura, lectura, velocidad, memoria"),
    (
        Key::DelayNotRunning,
        "Estos ajustes se guardan para el Retraso instantáneo; esta versión aún no retrasa la \
         transmisión.",
    ),
    (
        Key::DelayAppliesAtGoLive,
        "Los retrasos guardados aquí se aplican la próxima vez que transmitas en vivo. Durante la \
         transmisión, cambia el retraso junto a «Transmitir en vivo».",
    ),
    (Key::DelayReading, "Leyendo el retraso guardado…"),
    (Key::DelaySection, "Retraso"),
    (Key::DelayUnitTitle, "Mostrar los retrasos en"),
    (Key::DelayUnitSeconds, "Segundos"),
    (Key::DelayUnitMinutes, "Minutos y segundos"),
    (Key::DelaySecondsLabel, "Retraso en segundos"),
    (Key::DelaySecondsHelp, "Segundos enteros, de 0 a 1200."),
    (Key::DelayMinutesLabel, "Retraso en MM:SS"),
    (Key::DelayMinutesHelp, "Minutos y segundos, de 00:00 a 20:00."),
    (Key::DelaySecondsValue, "{seconds}\u{a0}s"),
    (Key::DelaySliderName, "Retraso, al segundo"),
    (Key::DelayLess, "Un segundo menos"),
    (Key::DelayMore, "Un segundo más"),
    (Key::DelayRevert, "Revertir"),
    (Key::DelaySaved, "Guardado."),
    (Key::DelayNotSaved, "No se pudieron guardar los ajustes del retraso: {reason}."),
    (Key::DelayErrorEmpty, "Escribe un retraso."),
    (Key::DelayErrorNegative, "Un retraso no puede ser negativo."),
    (Key::DelayErrorFraction, "Un retraso es un número entero de segundos."),
    (Key::DelayErrorAboveMaximum, "Un retraso es de 1200 segundos (20:00) como máximo."),
    (Key::DelayErrorSecondsField, "Los segundos de MM:SS van de 00 a 59."),
    (Key::DelayErrorInvalid, "Escribe segundos enteros o MM:SS."),
    (
        Key::DelayDropQuestion,
        "¿Bajar el retraso de {from} a {to}? La transmisión se retendrá menos tiempo.",
    ),
    (Key::DelayDropKeep, "Mantener {from}"),
    (Key::DelayDropConfirm, "Bajar a {to}"),
    (Key::DelayDropSection, "Al bajar el retraso"),
    (Key::DelayDropAsk, "Preguntar antes de una bajada grande"),
    (
        Key::DelayDropAskHelp,
        "Una bajada de 10 segundos o más que reduce el retraso a la mitad, o que quita 5 minutos o \
         más.",
    ),
    (Key::DelayPresetsSection, "Tus preajustes"),
    (
        Key::DelayPresetsNone,
        "Aún no hay preajustes. Ponle un nombre al retraso de arriba para guardarlo.",
    ),
    (Key::DelayPresetNameLabel, "Nombre del preajuste"),
    (
        Key::DelayPresetNameHelp,
        "Guarda el retraso de arriba con este nombre, de 32 caracteres como máximo.",
    ),
    (Key::DelayPresetAdd, "Añadir preajuste"),
    (Key::DelayPresetUse, "Usar"),
    (Key::DelayPresetUseName, "Usar {name}, {delay}"),
    (Key::DelayPresetRename, "Cambiar nombre"),
    (Key::DelayPresetRenameName, "Cambiar el nombre de {name}"),
    (Key::DelayPresetRenameLabel, "Nombre nuevo"),
    (Key::DelayPresetRenameCancel, "Cancelar"),
    (Key::DelayPresetDelete, "Eliminar"),
    (Key::DelayPresetDeleteName, "Eliminar {name}"),
    (Key::DelayPresetNameEmpty, "Ponle un nombre al preajuste."),
    (Key::DelayPresetNameTooLong, "El nombre de un preajuste tiene 32 caracteres como máximo."),
    (Key::DelayPresetNameControl, "El nombre de un preajuste ocupa una sola línea."),
    (Key::DelayPresetNameTaken, "Otro preajuste tiene este nombre."),
    (Key::DelayPresetFull, "Tienes 16 preajustes, el máximo. Elimina uno para añadir otro."),
    (Key::DelayPresetMissing, "Ese preajuste ya no existe."),
    (Key::DelayPresetKeysSet, "Definir atajo"),
    (Key::DelayPresetKeysSetName, "Definir el atajo de {name}"),
    (Key::DelayPresetKeysChange, "Cambiar atajo"),
    (Key::DelayPresetKeysChangeName, "Cambiar el atajo de {name}, ahora {keys}"),
    (Key::DelayPresetKeysCancel, "Cancelar"),
    (Key::DelayPresetKeysCancelName, "Dejar de registrar las teclas de {name}"),
    (Key::DelayPresetKeysRemove, "Quitar atajo"),
    (Key::DelayPresetKeysRemoveName, "Quitar el atajo de {name}"),
    (Key::DelayPresetKeysPress, "Pulsa las teclas"),
    (
        Key::DelayPresetKeysPressName,
        "Pulsa las teclas que aplicarán {name} en la pestaña Producción. Escape cancela.",
    ),
    (
        Key::DelayPresetKeysHeld,
        "{keys} ya se usa en otro atajo de la pestaña Producción: consulta la página Atajos.",
    ),
    (Key::DelayPresetKeysHeldBy, "{keys} ya aplica tu preajuste {name}."),
    (
        Key::DelayPresetKeysRefused,
        "{keys} no puede ser un atajo: mantén pulsada una tecla modificadora con una letra o un \
         número, o usa una tecla de función.",
    ),
    (
        Key::DelayPresetKeysIdle,
        "Este atajo no hace nada: otro tiene ahora sus teclas. Define otras teclas.",
    ),
    (Key::DelayPresetKeysInvalid, "Estas teclas no se pueden guardar como atajo."),
    (Key::DelayPresetKeysTaken, "Otro preajuste tiene este atajo."),
    (Key::DelayFolderSection, "Carpeta del archivo de retraso"),
    (
        Key::DelayFolderHelp,
        "Contiene la transmisión retrasada. Su archivo se elimina cuando el retraso se detiene.",
    ),
    (Key::DelayFolderReading, "Leyendo la carpeta…"),
    (Key::DelayFolderOriginDefault, "Predeterminada: la carpeta de caché de Open Record."),
    (Key::DelayFolderNone, "Este sistema no indica ninguna carpeta de caché. Elige una."),
    (Key::DelayFolderFree, "{free}\u{a0}GB libres de {total}\u{a0}GB en este disco."),
    (Key::DelayFolderFreeUnknown, "No se pudo leer el espacio libre de este disco."),
    (Key::DelayFolderChoose, "Elegir carpeta"),
    (Key::DelayFolderUseDefault, "Usar predeterminada"),
    (
        Key::DelayFolderUnavailable,
        "En esta versión no se puede elegir una carpeta para el retraso.",
    ),
    (Key::DelayStorageSection, "Almacenamiento"),
    (Key::DelayProfileTitle, "Perfil"),
    (Key::DelayProfileCompetitive, "Competitivo"),
    (Key::DelayProfileBalanced, "Equilibrado"),
    (
        Key::DelayProfileCompetitiveHelp,
        "El mínimo trabajo mientras juegas: la transmisión retrasada espera en el disco, con unos \
         pocos MB de memoria.",
    ),
    (Key::DelayProfileBalancedHelp, "Tú eliges dónde espera la transmisión retrasada."),
    (Key::DelayStorageTitle, "Guardar la transmisión retrasada"),
    (Key::DelayStorageDisk, "En el disco"),
    (Key::DelayStorageHybrid, "En el disco y en memoria"),
    (Key::DelayStorageMemory, "Solo en memoria"),
    (Key::DelayStorageDiskHelp, "Cualquier retraso, con unos pocos MB de memoria."),
    (Key::DelayPerformance, "Modo rendimiento"),
    (Key::DelayPerformanceOnHelp, "Escribe directamente en el disco y deja libre la caché."),
    (Key::DelayPerformanceOffHelp, "Pasa por la caché del sistema: más rápido, pero puede crecer."),
    (
        Key::DelayPerformanceWhere,
        "Lo usarán el próximo retraso y los clips guardados en el disco. Un disco que rechaza la \
         escritura directa usa la caché. Las grabaciones no cambian.",
    ),
    (
        Key::DelayStorageHybridHelp,
        "Lee la parte más reciente desde la memoria. Aun así, todo se escribe en el disco.",
    ),
    (Key::DelayStorageMemoryHelp, "Para retrasos cortos: no se escribe nada en el disco."),
    (Key::DelayMemoryLimitLabel, "Límite de memoria en MB"),
    (Key::DelayMemoryLimitHelp, "MB enteros, de {least} a {most}."),
    (Key::DelayMemoryLimitRefused, "El límite de memoria es un número entero de {least} a {most}."),
    (Key::DelayDiskLimitLabel, "Límite de disco en GB"),
    (
        Key::DelayDiskLimitHelp,
        "GB enteros, hasta {disk}. Con 0, el único límite es el espacio libre.",
    ),
    (Key::DelayDiskLimitRefused, "El límite de disco es un número entero de 0 a {disk}."),
    (
        Key::DelayEstimateDisk,
        "{delay} a un máximo de {rate}\u{a0}Mbit/s ocupa como mucho {disk}\u{a0}GB en el disco y \
         {memory}\u{a0}MB de memoria.",
    ),
    (
        Key::DelayEstimateMemory,
        "{delay} a un máximo de {rate}\u{a0}Mbit/s ocupa como mucho {memory}\u{a0}MB de memoria. \
         No se escribe nada en el disco.",
    ),
    (
        Key::DelayEstimateWrites,
        "Escribe hasta {second}\u{a0}MB por segundo, {hour}\u{a0}GB por hora de transmisión.",
    ),
    (
        Key::DelayEstimateOver,
        "Este retraso no cabe en estos límites: la transmisión en vivo no empezará con él.",
    ),
    (Key::DelayPolicyNotRead, "No se pudieron leer los ajustes de almacenamiento: {reason}."),
    (Key::DelayPolicyNotSaved, "No se pudieron guardar los ajustes de almacenamiento: {reason}."),
    (Key::DelayEffectsSection, "Mientras el retraso se forma y cuando se reduce"),
    (
        Key::DelayEffectsCompetitive,
        "Repite los últimos momentos que vieron tus espectadores. Equilibrado añade una imagen, un \
         video o una escena; Cinemático añade cámara lenta.",
    ),
    (
        Key::DelayEffectsBalanced,
        "Cinemático añade cámara lenta, el rótulo REPLAY y una recuperación más rápida.",
    ),
    (Key::DelayProfileCinematic, "Cinemático"),
    (
        Key::DelayProfileCinematicHelp,
        "Las repeticiones y las recuperaciones se vuelven a codificar mientras juegas, lo que usa \
         una segunda sesión del codificador.",
    ),
    (Key::DelayFiller, "Mientras se forma un retraso, mostrar"),
    (Key::DelayFillerReplay, "Últimos momentos"),
    (Key::DelayFillerMedia, "Imagen o video"),
    (Key::DelayFillerScene, "Escena"),
    (
        Key::DelayFillerReplayHelp,
        "Momentos que tus espectadores ya vieron, o una imagen de pausa si no hay ninguno.",
    ),
    (
        Key::DelayFillerMediaHelp,
        "Los primeros 30 segundos del archivo, en bucle. Sale sin retraso: no elijas nada privado.",
    ),
    (
        Key::DelayFillerSceneHelp,
        "10 segundos de la escena en bucle, sin sonido, capturas, ventanas ni cámaras: sale sin \
         retraso.",
    ),
    (Key::DelayFillerChooseFile, "Elegir archivo…"),
    (Key::DelayFillerPrompt, "Elegir"),
    (Key::DelayFillerNoScene, "Aún no tienes ninguna escena."),
    (
        Key::DelayFillerSceneGone,
        "La escena elegida no está en la colección de escenas abierta: en su lugar se muestran los \
         últimos momentos.",
    ),
    (Key::DelayReplays, "Repetir un momento como máximo"),
    (Key::DelayReplaysNever, "Nunca"),
    (
        Key::DelayReplaysHelp,
        "Veces que el mismo momento puede volver en una transmisión. Los momentos marcados como \
         «No repetir nunca» no vuelven.",
    ),
    (Key::DelayReplayBroadcastOnly, "Solo lo que vieron tus espectadores"),
    (
        Key::DelayReplayBroadcastOnlyHelp,
        "Si se desactiva, una repetición puede mostrar contenido que un salto omitió, cuando ya \
         sea lo bastante antiguo para el retraso.",
    ),
    (Key::DelayReplaySign, "Rótulo REPLAY en las repeticiones"),
    (
        Key::DelayReplaySignHelp,
        "Escrito en la esquina superior izquierda de la imagen. Necesita una transmisión H.264.",
    ),
    (Key::DelaySlowMotion, "Reproducir las repeticiones a"),
    (
        Key::DelaySlowMotionHelp,
        "Mantiene el tono original del sonido. Necesita una transmisión H.264.",
    ),
    (Key::DelayOwnSpeed, "Su velocidad"),
    (Key::DelayCatchUp, "Bajar un retraso poco a poco"),
    (
        Key::DelayCatchUpHelp,
        "Omitir fotogramas no cuesta nada. Reproducir más rápido es más fluido.",
    ),
    (Key::DelayCatchUpDrops, "Omitiendo fotogramas"),
    (Key::DelaySkipMarked, "Saltar lo que marcaste"),
    (
        Key::DelaySkipMarkedHelp,
        "Salta primero los menús, las colas y las pantallas de carga que marcaste.",
    ),
    (Key::DelayMarksSection, "Marcar lo que juegas ahora"),
    (Key::DelayMarkMenu, "Menú"),
    (Key::DelayMarkMatchmaking, "Buscando partida"),
    (Key::DelayMarkLoading, "Cargando"),
    (Key::DelayMarkBrb, "Ausente"),
    (Key::DelayMarkNeverReplay, "No repetir nunca"),
    (Key::DelayLiveSection, "Fuentes que siguen en vivo"),
    (
        Key::DelayLiveHelp,
        "Se oyen al momento mientras el resto de la transmisión va con retraso. Nada las protege.",
    ),
    (
        Key::DelayLiveCompetitive,
        "El perfil Competitivo retrasa todas las fuentes. Elige Equilibrado arriba para dejar una \
         en vivo.",
    ),
    (Key::DelayLiveMicrophone, "{name} (micrófono)"),
    (Key::DelayLiveBus, "Todo {name}"),
    (Key::DelayLiveKeep, "Dejar {name} en vivo"),
    (Key::DelayLiveChannels, "Se oyen en vivo en"),
    (Key::DelayLiveChannel, "Oír en vivo las fuentes elegidas en {name}"),
    (
        Key::DelayLiveQuestion,
        "Se oyen sin el retraso: {inputs}. Los espectadores las oyen en el momento, con todo lo \
         que revelan de tu partida o de tu equipo.",
    ),
    (Key::DelayLiveKeepDelayed, "Mantenerlas con retraso"),
    (Key::DelayLiveKeepLive, "Dejarlas en vivo"),
    (
        Key::DelayLiveOutdated,
        "El enrutamiento de audio cambió desde que aceptaste: todas las fuentes van con retraso \
         hasta que vuelvas a responder.",
    ),
    (Key::DelayLiveAskAgain, "Ver qué saldría en vivo"),
    (Key::DelayLiveNotRead, "No se pudieron leer las fuentes que siguen en vivo: {reason}."),
    (Key::DelayLiveNotSaved, "No se pudieron guardar las fuentes que siguen en vivo: {reason}."),
    (
        Key::DelayLowerGradual,
        "Llegar a un retraso menor poco a poco, en lugar de saltar hacia delante",
    ),
    (
        Key::DelayLowerSave,
        "Guardar lo que omite un salto como un clip en la carpeta de grabaciones",
    ),
    (Key::DelayFailureSection, "Cuando no se puede usar la transmisión retrasada"),
    (
        Key::DelayFailureTitle,
        "Tras una parte perdida o dañada, un disco lleno o una nueva sesión del codificador",
    ),
    (Key::DelayFailureFill, "Rellenar y continuar"),
    (Key::DelayFailureStop, "Detener el canal"),
    (
        Key::DelayFailureFillHelp,
        "Muestra lo que los espectadores ya vieron, o una imagen de pausa. El canal nunca pasa a \
         emitir en vivo.",
    ),
    (
        Key::DelayFailureStopHelp,
        "El canal no recibe nada más hasta que termine la transmisión. Nunca pasa a emitir en \
         vivo.",
    ),
    (Key::DelayPlanSection, "Canales"),
    (
        Key::DelayPlanHelp,
        "Mantiene los canales de todas las plataformas al menos con este retraso. Los servidores \
         personalizados quedan fuera.",
    ),
    (Key::DelayPlanModeTitle, "Retraso de los canales"),
    (Key::DelayPlanModeAll, "Un retraso para todos"),
    (Key::DelayPlanModeEach, "Un retraso por canal"),
    (Key::DelayPlanMinimumLabel, "Mínimo de la Protección competitiva en segundos"),
    (Key::DelayPlanMinimumHelp, "Segundos enteros, de 0 a 1200. Con 0 se desactiva."),
    (Key::DelayPlanPublic, "Público: se aplica la Protección competitiva."),
    (Key::DelayPlanExempt, "Servidor personalizado: puede quedarse en 0."),
    (Key::DelayPlanCovered, "Cubierto porque lo elegiste: se aplica la Protección competitiva."),
    (Key::DelayPlanLeftOut, "Excluido porque lo elegiste: puede quedarse en 0."),
    (Key::DelayPlanCover, "Cubrir {name} con la Protección competitiva"),
    (Key::DelayPlanCoverShort, "Protección competitiva"),
    (Key::DelayPlanChannelLabel, "Retraso de {name} en segundos"),
    (Key::DelayPlanAllowBelow, "Permitir {name} por debajo del mínimo"),
    (Key::DelayPlanAllowBelowShort, "Permitir por debajo del mínimo"),
    (
        Key::DelayPlanBelowMinimum,
        "Atención: {name} sale con {seconds}\u{a0}s, por debajo del mínimo de {minimum}\u{a0}s de \
         la Protección competitiva.",
    ),
    (
        Key::DelayPlanRaised,
        "{name} sale con {minimum}\u{a0}s: la Protección competitiva lo subió al mínimo.",
    ),
    (
        Key::DelayPlanOtherCanvas,
        "Con un retraso, {name} transmite el lienzo {program} en lugar de {canvas}. Para mantener \
         {canvas}, pon todos los retrasos a 0.",
    ),
    (
        Key::DelayPlanNoChannels,
        "Aún no hay canales. Añade uno en Ajustes, Destinos, para darle su propio retraso.",
    ),
    (Key::DelayPlanNotRead, "No se pudo leer el retraso de cada canal: {reason}."),
    (Key::DelayPlanNotSaved, "No se pudo guardar el retraso de cada canal: {reason}."),
    (Key::DelayPlanTooMany, "Se guardan los retrasos de 64\u{a0}canales como máximo."),
    (
        Key::DelayPlanQuestion,
        "¿Guardar este cambio? {name} saldría con {seconds}\u{a0}s, una gran bajada de la \
         protección.",
    ),
];
