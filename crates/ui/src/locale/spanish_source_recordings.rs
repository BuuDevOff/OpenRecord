//! The Spanish texts of `english_source_recordings.rs`.

use super::Key;

/// The keys of the recordings of sources with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SourceRecTitle, "Grabaciones de fuentes"),
    (
        Key::SourceRecHelp,
        "Cada una graba una fuente, un grupo, una escena o un lienzo en su propio archivo, junto a \
         la grabación principal.",
    ),
    (Key::SourceRecNone, "Ninguna por ahora. Añade una para grabar una fuente por separado."),
    (Key::SourceRecNothingToRecord, "Añade primero una fuente a una escena."),
    (Key::SourceRecAdd, "Añadir una grabación"),
    (Key::SourceRecStartAll, "Iniciar todas"),
    (Key::SourceRecStopAll, "Detener todas"),
    (Key::SourceRecStart, "Iniciar"),
    (Key::SourceRecStartName, "Iniciar {name}"),
    (Key::SourceRecStop, "Detener"),
    (Key::SourceRecStopName, "Detener {name}"),
    (Key::SourceRecEdit, "Ajustes"),
    (Key::SourceRecEditName, "Ajustes de {name}"),
    (Key::SourceRecRemove, "Quitar"),
    (Key::SourceRecRemoveName, "Quitar {name}, sus archivos se quedan"),
    (Key::SourceRecReady, "Lista"),
    (Key::SourceRecStarting, "Iniciando…"),
    (Key::SourceRecRunning, "{time}, {size}"),
    (Key::SourceRecStopping, "Terminando el archivo…"),
    (Key::SourceRecLast, "Último archivo: {file}, {time}"),
    (Key::SourceRecName, "Nombre"),
    (Key::SourceRecNameWrong, "Escribe un nombre de 1 a 100 caracteres."),
    (Key::SourceRecTarget, "Lo que graba"),
    (Key::SourceRecTargetGone, "Lo que grababa no está en estas escenas"),
    (Key::SourceRecTargetCanvas, "Lienzo: {name}"),
    (Key::SourceRecTargetScene, "Escena: {name}"),
    (Key::SourceRecTargetGroup, "Grupo: {name}, de {scene}"),
    (Key::SourceRecTargetGroupUnnamed, "Un grupo de {scene}"),
    (Key::SourceRecTargetSource, "Fuente: {name}"),
    (Key::SourceRecTargetFiltered, "Fuente: {name}, con sus filtros en {scene}"),
    (
        Key::SourceRecTargetHelp,
        "Una pantalla, una ventana, un juego o una cámara se puede grabar en cuanto es una fuente \
         de una escena, esté en emisión o no.",
    ),
    (Key::SourceRecSize, "Tamaño"),
    (Key::SourceRecFrameRate, "Fotogramas por segundo"),
    (Key::SourceRecCodec, "Códec"),
    (Key::SourceRecEncoder, "Codificador"),
    (Key::SourceRecEncoderAutomatic, "Automático"),
    (Key::SourceRecEncoderProcessor, "Procesador"),
    (
        Key::SourceRecEncoderHelp,
        "El procesador deja los codificadores de la tarjeta gráfica para las demás salidas. HEVC \
         necesita la tarjeta gráfica, y AV1 en el procesador se graba más pequeño.",
    ),
    (Key::SourceRecBitrate, "Tasa de bits"),
    (Key::SourceRecBitrateQuality, "Según la calidad"),
    (Key::SourceRecBitrateMbps, "{count}\u{a0}Mb/s"),
    (Key::SourceRecContainer, "Formato"),
    (Key::SourceRecSound, "Sonido"),
    (Key::SourceRecSoundAll, "Todas las pistas"),
    (Key::SourceRecSoundNone, "Ninguno"),
    (Key::SourceRecSoundSome, "Algunas pistas"),
    (Key::SourceRecFolder, "Carpeta"),
    (Key::SourceRecFolderMain, "La carpeta de grabaciones"),
    (Key::SourceRecFolderReset, "Usar la carpeta de grabaciones"),
    (Key::SourceRecFileName, "Nombre de archivo"),
    (
        Key::SourceRecFileNameHelp,
        "{date}, {time}, {scene} y {counter} se completan al crear el archivo.",
    ),
    (Key::SourceRecShortcut, "Atajo"),
    (Key::SourceRecShortcutNone, "Ninguno"),
    (Key::SourceRecShortcutSet, "Elegir las teclas"),
    (Key::SourceRecShortcutPress, "Pulsa las teclas…"),
    (Key::SourceRecShortcutClear, "Sin atajo"),
    (Key::SourceRecKeysHeld, "{keys} ya inicia y detiene tu grabación {name}."),
    (
        Key::SourceRecShortcutHelp,
        "Inicia y detiene esta grabación, también con Open Record en segundo plano cuando las \
         teclas lo permiten.",
    ),
    (Key::SourceRecWithMain, "Iniciar y detener con la grabación principal"),
    (Key::SourceRecCancel, "Cancelar"),
    (Key::ServiceThisRecordingWasRemoved, "Esta grabación se quitó."),
    (Key::ServiceStopThisRecordingFirst, "Detén primero esta grabación."),
    (Key::ServiceThereAreAlreadyRecordingsOfSources, "Ya hay {count} grabaciones de fuentes."),
    (Key::ServiceTheseSettingsDoNotGoTogether, "Estos ajustes no son compatibles entre sí."),
    (
        Key::ServiceRecordingsOfSourcesNotSaved,
        "No se pudieron guardar las grabaciones de fuentes: {reason}",
    ),
    (Key::ServiceOpenRecordIsClosing, "Open Record se está cerrando."),
    (Key::ServiceCannotComposeASource, "Este equipo no puede componer la imagen de una fuente."),
    (Key::ServiceWhatItRecordsIsGone, "Lo que graba ya no está en las escenas."),
    (Key::ServiceItsCanvasIsOff, "Su lienzo está desactivado o se quitó."),
    (Key::ServiceNoSceneOnItsCanvas, "No hay ninguna escena en emisión en su lienzo."),
    (
        Key::ServiceCardOpenedNoEncoder,
        "La tarjeta gráfica no abrió un codificador para ella: detén otra salida o haz que \
         codifique el procesador.",
    ),
    (Key::ServiceProcessorOpenedNoEncoder, "El codificador del procesador no se abrió."),
    (
        Key::ServiceNoEncoderForItsCodec,
        "Este equipo no tiene un codificador para su códec: elige otro.",
    ),
    (
        Key::ServiceAv1OnTheProcessorIsSmaller,
        "AV1 en el procesador se graba más pequeño, a 30 fotogramas por segundo como máximo.",
    ),
    (Key::ServiceOpenItsSceneCollection, "Abre la colección de escenas en la que se configuró."),
    (
        Key::ServiceItsDiskStoppedTakingData,
        "Su disco dejó de aceptar datos, así que se detuvo para que las demás siguieran; lo \
         grabado se conservó.",
    ),
];
