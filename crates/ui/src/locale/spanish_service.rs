//! The Spanish texts of `english_service.rs`.

use super::Key;

/// The keys of the sentences the services say through their ports with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::ServiceImportingAndExportingScenesIsNot,
        "En esta versión no se pueden importar ni exportar escenas.",
    ),
    (
        Key::ServiceTheProgramViewIsNotAvailable,
        "La vista Programa no está disponible en esta versión.",
    ),
    (Key::ServiceThePreviewIsNotAvailableIn, "La vista previa no está disponible en esta versión."),
    (
        Key::ServiceTheVirtualCameraIsNotAvailable,
        "La cámara virtual aún no está disponible en esta versión.",
    ),
    (
        Key::ServiceTheDisplaysCannotBePicturedIn,
        "Esta versión no puede mostrar imágenes de las pantallas.",
    ),
    (Key::ServiceRecordingIsNotAvailableInThis, "La grabación no está disponible en esta versión."),
    (
        Key::ServiceStreamingIsNotAvailableInThis,
        "La transmisión no está disponible en esta versión.",
    ),
    (
        Key::ServiceRecoveryIsNotAvailableInThis,
        "La recuperación no está disponible en esta versión.",
    ),
    (Key::ServiceAudioIsNotAvailableInThis, "El audio no está disponible en esta versión."),
    (
        Key::ServiceProjectorsAreNotAvailableInThis,
        "Los proyectores no están disponibles en esta versión.",
    ),
    (
        Key::ServiceEffectPresetsCannotBeExportedOr,
        "En esta versión no se pueden exportar ni importar preajustes de efectos.",
    ),
    (
        Key::ServiceChoosingARecordingsFolderIsNot,
        "En esta versión no se puede elegir una carpeta de grabaciones.",
    ),
    (
        Key::ServiceSettingsAreNotSavedInThis,
        "Los ajustes no se guardan en esta sesión, así que no se pueden exportar, importar ni \
         restablecer.",
    ),
    (
        Key::ServiceNoStreamRunsSetADelay,
        "No hay ninguna transmisión en curso: define un retraso antes de transmitir en vivo para \
         protegerla desde el principio.",
    ),
    (
        Key::ServiceTheDelayNeedsMoreThanItsLimitOnDisk,
        "El retraso necesita {needed}\u{a0}GB en el disco, más que su límite de {most}\u{a0}GB: \
         elige un retraso más corto o sube el límite en la página Retraso instantáneo de Ajustes.",
    ),
    (
        Key::ServiceTheDelayNeedsMoreThanItsLimitOfMemory,
        "El retraso necesita {needed}\u{a0}MB de memoria, más que su límite de {most}\u{a0}MB: \
         elige un retraso más corto, sube el límite o guárdalo en el disco en la página Retraso \
         instantáneo de Ajustes.",
    ),
    (
        Key::ServiceDisplayCaptureIsNotAvailableOn,
        "La captura de pantalla aún no está disponible en este sistema.",
    ),
    (
        Key::ServiceRecordingIsNotAvailableOnThis,
        "La grabación aún no está disponible en este sistema.",
    ),
    (Key::ServiceThisBuildRecordsThePcCanvas, "Esta versión solo graba el lienzo PC."),
    (
        Key::ServiceThisBuildRecordsEveryAudioTrack,
        "Esta versión graba todas las pistas de audio; elige Todas las pistas en la página \
         Grabación.",
    ),
    (Key::ServiceThisEncoderRecordsThePcCanvas, "Este codificador solo graba el lienzo PC."),
    (Key::ServiceThisEncoderRecordsMp4Only, "Este codificador solo graba en MP4."),
    (Key::ServiceThisCannotBeDoneHere, "esto no se puede hacer aquí"),
    (Key::ServiceNotImplementedOnThisPlatform, "aún no está disponible en este sistema: {what}"),
    (Key::ServiceStorageFailed, "no se pudo guardar: {error}"),
    (
        Key::ServiceCouldNotReadTheSavedAppearance,
        "No se pudo leer la apariencia guardada, así que se usan los valores predeterminados: \
         {error}.",
    ),
    (Key::ServiceOperationCancelled, "la operación se canceló"),
    (
        Key::ServiceDisplayCaptureNeedsANewerWindows,
        "La captura de pantalla necesita una versión más reciente de Windows.",
    ),
    (Key::ServiceARecordingThreadFailed, "Un proceso interno de la grabación falló."),
    (
        Key::ServiceTheRecordingHasNotStartedYet,
        "La grabación aún no ha empezado; vuelve a intentarlo en un momento.",
    ),
    (Key::ServiceTheRecordingCouldNotResume, "No se pudo reanudar la grabación."),
    (Key::ServiceNoDisplayToRecord, "No hay ninguna pantalla que grabar."),
    (Key::ServiceTheCanvasCouldNotBeMade, "No se pudo crear el lienzo."),
    (Key::ServiceTheFolderMayNotBeWritten, "No se puede escribir en la carpeta."),
    (Key::ServiceTheDiskIsFull, "El disco está lleno."),
    (Key::ServiceTheFileCouldNotBeCreated, "No se pudo crear el archivo."),
    (Key::ServiceTheDisplayCaptureFailed, "La captura de la pantalla falló."),
    (Key::ServiceTheEncoderCouldNotStart, "No se pudo iniciar el codificador."),
    (
        Key::ServiceOneEncoderMoreCouldNotStart,
        "No se pudo iniciar el codificador: cierra otras aplicaciones que graben o transmitan, o \
         desactiva un lienzo que no necesites, y vuelve a intentarlo.",
    ),
    (Key::ServiceTheEncoderCouldNotOpen, "No se pudo abrir el codificador."),
    (Key::ServiceTheFileCouldNotBeWritten, "No se pudo escribir el archivo."),
    (Key::ServiceTheThreadsCouldNotStart, "No se pudieron iniciar los procesos internos."),
    (Key::ServiceTheSettingsAreNotValid, "Los ajustes no son válidos."),
    (Key::ServiceTheNameHasAnotherFileType, "El nombre tiene otro tipo de archivo."),
    (
        Key::ServicePrimaryDisplayAtFps,
        "Pantalla principal, {size} a {fps}\u{a0}fps, {codec} ({encoder}).",
    ),
    (
        Key::ServiceTheActiveSceneAtFps,
        "La escena activa, {size} a {fps}\u{a0}fps, {codec} ({encoder}).",
    ),
    (Key::ServiceSoftware, "por software"),
    (Key::ServiceCannotHoldSound, "{container} no admite sonido {codec}."),
    (Key::ServiceCannotHoldVideo, "{container} no admite video {codec}."),
    (Key::ServiceTheRecordingCouldNotStart, "No se pudo iniciar la grabación."),
    (
        Key::ServicePauseIsNotAvailableWhileLive,
        "No se puede pausar durante una transmisión en vivo.",
    ),
    (
        Key::ServiceTheSceneShowsNothingTheRecording,
        "La escena no muestra nada: la grabación está en negro.",
    ),
    (
        Key::ServiceNoSourceOfTheSceneIs,
        "Aún no se dibuja ninguna fuente de la escena: la grabación está en negro.",
    ),
    (
        Key::ServiceTheVendorsEncoderGaveWayToMicrosofts,
        "El codificador de la tarjeta gráfica {vendor} no se abrió: en su lugar se usa el \
         codificador H.264 por software.",
    ),
    (
        Key::ServiceTheVendorsEncoderGaveWayToAv1,
        "El codificador de la tarjeta gráfica {vendor} no se abrió: en su lugar se usa el \
         codificador AV1 por software.",
    ),
    (
        Key::ServiceTheChosenCardIsNotThere,
        "La tarjeta gráfica elegida en Ajustes no está: en su lugar se usa la elección automática.",
    ),
    (
        Key::ServiceTheCardsEncoderGaveWayToMicrosofts,
        "El codificador de la tarjeta gráfica no se abrió: en su lugar se usa el codificador H.264 \
         por software.",
    ),
    (
        Key::ServiceTheCardsEncoderGaveWayToAv1,
        "El codificador de la tarjeta gráfica no se abrió: en su lugar se usa el codificador AV1 \
         por software.",
    ),
    (
        Key::ServiceMicrosoftsEncoderGaveWayToAv1,
        "El codificador H.264 por software no se abrió: en su lugar se usa el codificador AV1 por \
         software.",
    ),
    (
        Key::ServiceRecordingOnTheStreamEncoderThe,
        "Grabación con el codificador de la transmisión: el archivo recibe los paquetes \
         transmitidos.",
    ),
    (Key::ServiceRecordingInVp9OnAnEncoder, "Grabación en VP9 con un codificador propio."),
    (
        Key::ServiceVp9HasNoWorkingEncoderOn,
        "Ningún codificador VP9 funciona en este equipo: se graba con el códec habitual.",
    ),
    (Key::ServiceNoVp9EncoderWorksHere, "Aquí no funciona ningún codificador VP9."),
    (Key::ServiceRecordingInAv1OnAnEncoder, "Grabación en AV1 con un codificador propio."),
    (
        Key::ServiceAv1HasNoWorkingEncoderOn,
        "Ningún codificador AV1 funciona en este equipo: se graba con el códec habitual.",
    ),
    (Key::ServiceNoAv1EncoderWorksHere, "Aquí no funciona ningún codificador AV1."),
    (
        Key::ServiceNoSceneIsOnAirOn,
        "No hay ninguna escena en emisión en este lienzo: añade primero una escena.",
    ),
    (Key::ServiceTheEncoderRefusesASetting, "El codificador rechaza un ajuste."),
    (Key::Service1SourceOfTheSceneIs, "1\u{a0}fuente de la escena no se dibuja."),
    (
        Key::ServiceSourcesOfTheSceneAreNot,
        "{count}\u{a0}{count:fuente|fuentes} de la escena no se {count:dibuja|dibujan}.",
    ),
    (
        Key::ServiceRecordingWithoutSoundNoAudioOn,
        "Grabación sin sonido: no hay audio en este sistema.",
    ),
    (Key::ServiceRecordingWithoutSoundAudioDidNot, "Grabación sin sonido: el audio no se inició."),
    (
        Key::ServiceRecordingWithoutSoundAudioIsStill,
        "Grabación sin sonido: el audio todavía se está iniciando.",
    ),
    (Key::ServiceRecordingWithoutSoundAudioHasStopped, "Grabación sin sonido: el audio se detuvo."),
    (
        Key::ServiceRecordingWithoutSoundTheRoutingIs,
        "Grabación sin sonido: el enrutamiento no es válido.",
    ),
    (
        Key::ServiceRecordingWithoutSoundTheTracksFailed,
        "Grabación sin sonido: las pistas fallaron.",
    ),
    (
        Key::ServiceARecordingIsAlreadyStartingRunning,
        "ya hay una grabación iniciándose, en curso o deteniéndose",
    ),
    (Key::ServiceNothingIsBeingRecorded, "no se está grabando nada"),
    (Key::ServiceTheFileAlreadyExists, "el archivo ya existe"),
    (Key::ServiceThisRecordingCannotBePaused, "Esta grabación no se puede pausar."),
    (
        Key::ServiceTheRecordingEndedWithAnError,
        "La grabación terminó por un fallo; el archivo se conservó.",
    ),
    (
        Key::ServiceNothingWasRecordedStopped,
        "No se grabó nada: se detuvo antes de la primera imagen.",
    ),
    (Key::ServiceEveryNameIsTakenTryAgain, "Todos los nombres están en uso; vuelve a intentarlo."),
    (Key::ServiceTheCanvasIsNotRecorded, "El lienzo {name} no se graba: {error}"),
    (Key::ServiceCouldNotStartRecording, "No se pudo iniciar la grabación: {error}"),
    (Key::ServiceCouldNotStopRecording, "No se pudo detener la grabación: {reason}"),
    (
        Key::ServiceTheRecordingStoppedBecauseItsFile,
        "La grabación se detuvo porque no se pudo escribir su archivo.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseItsFileCould,
        "La grabación se detuvo porque no se pudo escribir su archivo; lo grabado se conservó.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseItsDisk,
        "La grabación se detuvo porque su disco dejó de aceptar datos, para que la transmisión \
         pudiera seguir; lo grabado se conservó.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseTheCapture,
        "La grabación se detuvo porque la captura o el codificador falló; lo grabado se conservó.",
    ),
    (Key::ServiceTheRecordingHasNoFrameYet, "la grabación aún no tiene ningún fotograma"),
    (Key::ServiceTheRecordingIsPausedAlready, "la grabación ya está en pausa"),
    (Key::ServiceTheRecordingIsNotPaused, "la grabación no está en pausa"),
    (Key::ServiceTheTimeCannotBePlacedOn, "ese momento no coincide con ningún fotograma"),
    (Key::ServiceTheRecordingFolderIsNotKnown, "No se conoce la carpeta de la grabación."),
    (Key::ServiceTheChannelsCouldNotBeRead, "No se pudieron leer los canales."),
    (Key::ServiceTheStreamCouldNotStart, "No se pudo iniciar la transmisión."),
    (
        Key::ServiceResumeTheRecordingBeforeGoingLive,
        "Reanuda la grabación antes de transmitir en vivo.",
    ),
    (Key::ServiceTheChannelCouldNotBeConnected, "No se pudo volver a conectar el canal."),
    (Key::ServiceTheRelaySettingsCouldNotBe, "No se pudieron leer los ajustes del relé."),
    (Key::ServiceThatChannelIsAlreadyOn, "Ese canal ya está activado."),
    (
        Key::ServiceThatChannelIsNotPartOf,
        "Ese canal no forma parte de esta transmisión; se unirá la próxima vez que transmitas en \
         vivo.",
    ),
    (
        Key::ServiceTheChannelCouldNotBeStopped,
        "No se pudo detener el canal: termina la transmisión para detenerlo.",
    ),
    (
        Key::ServiceTheStreamGoesThroughYourRelay,
        "La transmisión pasa por tu relé: activa o desactiva allí sus canales.",
    ),
    (Key::ServiceCouldNotGoLive, "No se pudo transmitir en vivo: {error}"),
    (
        Key::ServiceAStreamIsAlreadyStartingRunning,
        "ya hay una transmisión iniciándose, en curso o deteniéndose",
    ),
    (Key::ServiceNoStreamIsRunning, "no hay ninguna transmisión en curso"),
    (Key::ServiceTurnOnAChannelFirst, "Activa primero un canal."),
    (Key::ServiceAddASceneFirst, "Añade primero una escena."),
    (Key::ServiceThatChannelHasNotFailed, "Ese canal no ha fallado."),
    (
        Key::ServiceThisStreamCannotStopOrStart,
        "Esta transmisión no puede detener ni iniciar un solo canal.",
    ),
    (
        Key::ServiceTheStreamStoppedBecauseTheCapture,
        "La transmisión se detuvo porque la captura o el codificador falló.",
    ),
    (Key::ServiceTheCanvasCannotStream, "El lienzo {name} no puede transmitir: {reason}."),
    (Key::ServiceItsStreamCouldNotStart, "no se pudo iniciar su transmisión"),
    (Key::ServiceTheChosenCanvasNoLongerExists, "el lienzo elegido ya no existe"),
    (
        Key::ServiceTheChosenCanvasIsTurnedOff,
        "el lienzo elegido está desactivado en Ajustes > Video",
    ),
    (Key::ServiceThisBuildComposesOneCanvasOnly, "esta versión solo compone un lienzo"),
    (Key::ServiceTheCanvasesCouldNotBeRead, "no se pudieron leer los lienzos"),
    (Key::ServiceTooManyCanvases, "demasiados lienzos"),
    (
        Key::ServiceThisEncoderCannotChangeItsBitrate,
        "Este codificador no puede cambiar su tasa de bits mientras graba, así que no puede \
         transmitir al mismo tiempo.",
    ),
    (Key::ServiceTheEncoderCouldNotChangeIts, "El codificador no pudo cambiar su tasa de bits."),
    (Key::ServiceTheProgramPipelineHasEnded, "El proceso del programa terminó."),
    (Key::ServiceTheProgramPipelineEnded, "el proceso del programa terminó"),
    (Key::ServiceARecordingIsAlreadyRunning, "ya hay una grabación en curso"),
    (Key::ServiceAStreamIsAlreadyRunning, "ya hay una transmisión en curso"),
    (
        Key::ServiceARecordingCannotPauseWhileLive,
        "una grabación no se puede pausar durante una transmisión en vivo",
    ),
    (Key::ServiceTheRecordingIsPaused, "la grabación está en pausa"),
    (
        Key::ServiceTheDelayIsFixedWhileThe,
        "El retraso es fijo durante la transmisión: detén la transmisión para cambiarlo.",
    ),
    (
        Key::ServiceTheStreamStartedWithoutADelay,
        "La transmisión empezó sin retraso: detenla, define el retraso y vuelve a transmitir en \
         vivo.",
    ),
    (
        Key::ServiceEmergencyProtectionHoldsEveryChannelBack,
        "La protección de emergencia retiene todos los canales: vuelve al vivo o define antes un \
         retraso para todos.",
    ),
    (
        Key::ServiceYourRelayGivesAllItsChannels,
        "Tu relé da el mismo retraso a todos sus canales: defínelo para todos.",
    ),
    (
        Key::ServiceThisChannelIsFinishingWhatIt,
        "Este canal está terminando lo que retiene: su retraso ya no puede cambiar.",
    ),
    (Key::ServiceThisChannelIsNoLongerIn, "Este canal ya no está en tu lista."),
    (
        Key::ServiceTooManyChannelsToGiveEach,
        "Demasiados canales para dar a cada uno su propio retraso.",
    ),
    (Key::ServiceTheDelaySettingCouldNotBe, "No se pudo leer o guardar el ajuste del retraso."),
    (
        Key::ServiceTheStorageSettingsOfTheDelay,
        "No se pudieron leer los ajustes de almacenamiento del retraso.",
    ),
    (
        Key::ServiceTheStreamEndedBecauseEveryChannel,
        "La transmisión terminó porque todos los canales habían fallado.",
    ),
    (Key::ServiceThisStreamIsNotDelayed, "Esta transmisión no tiene retraso."),
    (
        Key::ServiceTheStreamIsStartingChangeThe,
        "La transmisión se está iniciando: cambia el retraso cuando esté en marcha.",
    ),
    (
        Key::ServiceThisStreamCannotBeDelayedWhile,
        "Esta transmisión no se puede retrasar en marcha: detenla, define el retraso y vuelve a \
         transmitir en vivo.",
    ),
    (
        Key::ServiceTheStreamIsFinishingWhatIt,
        "La transmisión está terminando lo que retiene: el retraso ya no puede cambiar.",
    ),
    (Key::ServiceTheDelayCouldNotStart, "No se pudo iniciar el retraso."),
    (
        Key::ServiceNoFolderCanHoldTheDelay,
        "Ninguna carpeta puede contener el retraso: elige una en la página Retraso instantáneo de \
         Ajustes.",
    ),
    (Key::ServiceTheFolderForTheDelayCould, "No se pudo leer la carpeta del retraso."),
    (
        Key::ServiceTheDelayNeedsGbOnDisk,
        "El retraso necesita {needed}\u{a0}GB en el disco y hay {available}\u{a0}GB libres: elige \
         un retraso más corto u otra carpeta en la página Retraso instantáneo de Ajustes.",
    ),
    (Key::ServiceTheDelayIsTooLongFor, "El retraso es demasiado largo para su archivo."),
    (
        Key::ServiceMarksAreForADelayedStream,
        "Las marcas son para una transmisión con retraso: transmite en vivo con un retraso y luego \
         marca lo que juegas.",
    ),
    (Key::ServiceTheReplayBufferIsOff, "El búfer de repetición está desactivado."),
    (
        Key::ServiceTheReplayBufferHoldsNothingYet,
        "El búfer de repetición aún no contiene nada: antes graba, transmite en vivo o ten clips \
         listos.",
    ),
    (
        Key::ServiceTheReplayBufferKeepsTheCanvas,
        "El búfer de repetición solo conserva el lienzo {name}: graba o transmite antes ese \
         lienzo.",
    ),
    (
        Key::ServiceTheReplayBufferHoldsNothingTo,
        "El búfer de repetición aún no contiene nada que guardar.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDisk,
        "No hay suficiente espacio libre en el disco para la repetición.",
    ),
    (Key::ServiceTooManyReplaysHaveTheSame, "Demasiadas repeticiones tienen el mismo nombre."),
    (
        Key::ServiceTheDiskFilledUpWhileThe,
        "El disco se llenó mientras se guardaba la repetición, así que no se conservó: libera \
         espacio y vuelve a guardar.",
    ),
    (Key::ServiceTheClipSettingsCouldNotBeRead, "No se pudieron leer los ajustes de los clips."),
    (Key::ServiceTheReplayCouldNotBeWritten, "No se pudo escribir la repetición."),
    (
        Key::ServiceThereIsNoProgramPictureTo,
        "Aún no hay ninguna imagen del programa que guardar: se toma de la vista previa del lienzo \
         PC, así que actívala y mantenla a la vista.",
    ),
    (Key::ServiceTheProgramPictureCannotBeSaved, "No se puede guardar la imagen del programa."),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpace,
        "No hay suficiente espacio libre en el disco para la captura de pantalla.",
    ),
    (Key::ServiceTheFrameCannotBeSavedAs, "El fotograma no se puede guardar como imagen."),
    (
        Key::ServiceTooManyScreenshotsHaveTheSame,
        "Demasiadas capturas de pantalla tienen el mismo nombre.",
    ),
    (Key::ServiceTheImageCouldNotBeWritten, "No se pudo escribir la imagen."),
    (Key::ServiceTheFolderOrItsDriveIs, "La carpeta o su disco no está disponible."),
    (Key::ServiceTheFolderIsNotAvailable, "La carpeta no está disponible."),
    (Key::ServiceNoPermissionForTheFolder, "No tienes permiso para usar la carpeta."),
    (Key::ServiceWindowsProtectsThisFolder, "Windows protege esta carpeta."),
    (Key::ServiceFreeSpaceCouldNotBeRead, "No se pudo leer el espacio libre."),
    (Key::ServiceTheRecordingsCouldNotBeListed, "No se pudieron listar las grabaciones: {reason}."),
    (Key::ServiceThisRecordingIsStillBeingWritten, "Esta grabación todavía se está escribiendo."),
    (
        Key::ServiceThisRecordingCannotBeConvertedTo,
        "Esta grabación no se puede convertir a ese formato.",
    ),
    (
        Key::ServiceThisRecordingFormatCannotBeConverted,
        "El formato de esta grabación no se puede convertir.",
    ),
    (
        Key::ServiceTheRecordingIsNotCompleteRepair,
        "La grabación no está completa; repárala primero.",
    ),
    (Key::ServiceTheRecordingHasAGapAnd, "La grabación tiene un hueco y no se puede convertir."),
    (Key::ServiceTheRecordingCouldNotBeRead, "No se pudo leer la grabación."),
    (
        Key::ServiceTooManyConvertedCopiesHaveThe,
        "Demasiadas copias convertidas tienen el mismo nombre.",
    ),
    (Key::ServiceTheConversionWasCancelled, "La conversión se canceló."),
    (Key::ServiceTheRecordingChangedTryAgain, "La grabación cambió; vuelve a intentarlo."),
    (Key::ServiceTheConvertedFileCouldNotBe, "No se pudo escribir el archivo convertido."),
    (
        Key::ServiceEditOtherSettings,
        "Este video se codificó con ajustes distintos de los actuales.",
    ),
    (Key::ServiceEditNotHere, "En este sistema aún no se pueden volver a codificar las imágenes."),
    (Key::ServiceEditNoEncoder, "El codificador no pudo volver a codificar las imágenes."),
    (Key::ServiceEditHdr, "Un video HDR solo se puede cortar en un fotograma clave."),
    (Key::ServiceEditAlreadyTall, "Este video ya es vertical."),
    (Key::ServiceEditOtherPictures, "No se pudieron leer una a una las imágenes de este video."),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpaceTo,
        "No hay suficiente espacio libre en el disco para convertir la grabación.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStop,
        "El espacio libre bajó del límite de parada, así que la conversión se detuvo y se eliminó \
         su copia sin terminar; la grabación no ha cambiado.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpaceToExport,
        "No hay suficiente espacio libre en el disco para exportar las pistas.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStopLevel,
        "El espacio libre bajó del límite de parada, así que la exportación se detuvo y se \
         eliminaron sus archivos sin terminar; la grabación no ha cambiado.",
    ),
    (
        Key::ServiceOpenRecordCannotDecodeTracksYet,
        "Open Record aún no puede decodificar pistas {codec}.",
    ),
    (Key::ServiceThisTrackCannotBeDecoded, "Esta pista {codec} no se puede decodificar: {what}."),
    (
        Key::ServiceThisRecordingFormatCannotBeRead,
        "El formato de esta grabación no se puede leer para exportar.",
    ),
    (Key::ServiceTheRecordingHasNoAudioTrack, "La grabación no tiene ninguna pista de audio."),
    (
        Key::ServiceNoAudioTrackCanBeExported,
        "No se puede exportar ninguna pista de audio: {reason}",
    ),
    (
        Key::ServiceTooManyStemFoldersHaveThe,
        "Demasiadas carpetas de pistas tienen el mismo nombre.",
    ),
    (Key::ServiceTheExportWasCancelled, "La exportación se canceló."),
    (Key::ServiceATrackCouldNotBeDecoded, "No se pudo decodificar una pista."),
    (Key::ServiceTheStemsCouldNotBeWritten, "No se pudieron escribir las pistas."),
    (
        Key::ServiceMovingFilesToTheTrashIs,
        "Aún no se pueden mover archivos a la papelera en {system}.",
    ),
    (Key::ServiceTheFileIsNoLongerThere, "El archivo ya no está."),
    (Key::ServiceTheFileWasKept, "El archivo se conservó."),
    (
        Key::ServiceThisDriveHasNoRecycleBin,
        "Este disco no tiene Papelera de reciclaje, así que Open Record no eliminará el archivo. \
         Elimínalo tú si ya no lo quieres.",
    ),
    (
        Key::ServiceTheRecycleBinOfThisDrive,
        "La Papelera de reciclaje de este disco borra los archivos al instante, así que Open \
         Record no eliminará el archivo. Elimínalo tú si ya no lo quieres.",
    ),
    (
        Key::ServiceTheFileIsLargerThanThe,
        "El archivo es demasiado grande para la Papelera de reciclaje de este disco, así que Open \
         Record no lo eliminará. Elimínalo tú si ya no lo quieres.",
    ),
    (
        Key::ServiceThisFileCannotGoToThe,
        "Este archivo no puede ir a la Papelera de reciclaje, así que Open Record no lo eliminará. \
         Elimínalo tú si ya no lo quieres.",
    ),
    (
        Key::ServiceTheSystemRemovedTheFileFor,
        "El sistema eliminó el archivo definitivamente en lugar de moverlo a la Papelera de \
         reciclaje.",
    ),
    (
        Key::ServiceTheSystemDidNotMoveThe,
        "El sistema no movió el archivo. Puede que esté abierto en otro programa.",
    ),
    (Key::ServiceAnotherRecoveryStepIsStillRunning, "otro paso de recuperación sigue en curso"),
    (Key::ServiceTheRecordingFileIsMissing, "falta el archivo de la grabación"),
    (Key::ServiceTheRecordingFileCouldNotBe, "no se pudo leer el archivo de la grabación"),
    (Key::ServiceTheFileIsEmpty, "el archivo está vacío"),
    (
        Key::ServiceTheFileEndsBeforeItsHeader,
        "el archivo termina antes de que se escribiera toda su cabecera",
    ),
    (Key::ServiceTheFileHeaderIsDamaged, "la cabecera del archivo está dañada"),
    (Key::ServiceTheFileIsNotAFragmented, "el archivo no es una grabación fragmentada"),
    (
        Key::ServiceTheFileIsAClassicMp4,
        "el archivo es un MP4 o MOV clásico cuyo índice solo se escribe al terminar, y ese índice \
         nunca se escribió",
    ),
    (Key::ServiceNoFragmentWasCompletelyWritten, "ningún fragmento se escribió por completo"),
    (
        Key::ServiceTheRecordingUsesAFormatRecovery,
        "la grabación usa un formato que la recuperación no admite",
    ),
    (Key::ServiceItIsCompleteAndWasStopped, "está completa y se detuvo correctamente"),
    (Key::ServiceItIsNotAnOpenRecord, "no es una grabación de Open Record"),
    (Key::ServiceItDoesNotReadAsComplete, "ya no se lee como completa"),
    (Key::ServiceNotEnoughFreeSpace, "no hay suficiente espacio libre"),
    (Key::ServiceTheCopyDoesNotMatchThe, "la copia «{copy}» no coincide con la grabación"),
    (Key::ServiceTheCopyCouldNotBeChecked, "no se pudo comprobar la copia «{copy}»: {error}"),
    (Key::ServiceTheCopyWasNotChecked, "la copia «{copy}» no se comprobó"),
    (Key::ServiceTheFolderCouldNotBeRead, "no se pudo leer la carpeta «{folder}» ({error})"),
    (Key::ServiceTheFolderCouldNotBeReadNamed, "no se pudo leer la carpeta"),
    (Key::ServicePermissionDenied, "permiso denegado"),
    (
        Key::ServiceThisRecordingIsNoLongerListed,
        "esta grabación ya no está en la lista; compruébala de nuevo",
    ),
    (Key::ServiceThisRecordingCannotBeRepaired, "esta grabación no se puede reparar"),
    (Key::ServiceThisRecordingWasAlreadyRepaired, "esta grabación ya se reparó"),
    (
        Key::ServiceTheOriginalCanOnlyBeRemoved,
        "el original solo se puede eliminar después de una reparación comprobada",
    ),
    (
        Key::ServiceTheQuestionNoLongerMatchesThe,
        "la pregunta ya no corresponde a la copia; confirma de nuevo",
    ),
    (Key::ServiceItIsBeingRecorded, "se está grabando"),
    (
        Key::ServiceOnlyACompleteRecordingCanBe,
        "solo una grabación completa se puede conservar como está",
    ),
    (Key::ServiceThisRecordingWasAlreadyKeptAs, "esta grabación ya se conservó como está"),
    (
        Key::ServiceOnlyARecordingNothingCanBe,
        "solo se puede descartar una grabación de la que no se puede recuperar nada",
    ),
    (Key::ServiceNoShorterPartOfItIs, "no hay ninguna parte más corta confirmada en el disco"),
    (Key::ServiceCanBeKept, "Se puede conservar: {content}."),
    (Key::ServiceConfirmedAsSavedToDisk, "Confirmado en el disco: {duration}."),
    (Key::ServiceRepairedCopiesMadeEarlier, "Copias reparadas hechas antes: {names}."),
    (Key::ServiceInFragments, "{duration} en {count}\u{a0}{count:fragmento|fragmentos}, {size}"),
    (Key::ServiceIn1Fragment, "{duration} en 1\u{a0}fragmento, {size}"),
    (Key::ServiceBytes, "{count}\u{a0}{count:byte|bytes}"),
    (Key::ServiceKb, "{count}\u{a0}KB"),
    (Key::ServiceMb, "{count}\u{a0}MB"),
    (Key::ServiceGb, "{count}\u{a0}GB"),
    (Key::ServiceTb, "{count}\u{a0}TB"),
    (
        Key::ServiceLostAtLeastFramesStillBeing,
        "Perdido: al menos {duration}. Los fotogramas que aún se codificaban en el momento del \
         cierre nunca llegaron al archivo.",
    ),
    (
        Key::ServiceLostAtLeastInTheLast,
        "Perdido: al menos {duration}, en los últimos {size} del archivo. Los fotogramas que aún \
         se codificaban en el momento del cierre nunca llegaron al archivo.",
    ),
    (
        Key::ServiceLostTheLastOfTheFile,
        "Perdido: los últimos {size} del archivo; no se sabe cuánto duraban. Los fotogramas que \
         aún se codificaban en el momento del cierre nunca llegaron al archivo.",
    ),
    (
        Key::ServiceTheLastWereWrittenButNot,
        "Los últimos {duration} se escribieron, pero sin confirmación del disco; pueden tener \
         daños si el equipo se quedó sin corriente.",
    ),
    (
        Key::ServiceTheFileLastsButItsJournal,
        "El archivo dura {found}, pero su diario registró {expected}.",
    ),
    (
        Key::ServiceAnEarlierRepairWasInterruptedAnd,
        "Una reparación anterior se interrumpió y dejó 1\u{a0}archivo sin terminar; la próxima \
         reparación lo eliminará.",
    ),
    (
        Key::ServiceAnEarlierRepairWasInterruptedAndLeft,
        "Una reparación anterior se interrumpió y dejó {count}\u{a0}{count:archivo|archivos} sin \
         terminar; la próxima reparación los eliminará.",
    ),
    (Key::ServiceTheFileCouldNotBeRead, "No se pudo leer el archivo ({cause})."),
    (
        Key::ServiceTheRecoveryJournalIsDamagedAnd,
        "El diario de recuperación está dañado y se ignoró; el archivo se comprobó por sí solo.",
    ),
    (
        Key::ServiceTheRecoveryJournalCouldNotBe,
        "No se pudo leer el diario de recuperación y se ignoró; el archivo se comprobó por sí \
         solo.",
    ),
    (
        Key::ServicePartOfTheRecoveryJournalIs,
        "Una parte del diario de recuperación está dañada; solo se usaron las entradas anteriores \
         al daño.",
    ),
    (
        Key::ServiceTheRecoveryJournalNamesADifferent,
        "El diario de recuperación indica otro archivo y se ignoró; el archivo se comprobó por sí \
         solo.",
    ),
    (
        Key::ServiceTheRecoveryJournalSaysMoreWas,
        "El diario de recuperación indica más datos guardados de los que contiene ahora el \
         archivo; puede que el disco haya perdido datos.",
    ),
    (
        Key::ServiceTheRecoveryJournalDoesNotMatch,
        "El diario de recuperación no coincide con el archivo; el archivo se comprobó por sí solo.",
    ),
    (
        Key::ServiceTheRecordingWasStoppedCleanlyBut,
        "La grabación se detuvo correctamente, pero el archivo ya no coincide con lo que se \
         escribió; puede que se haya cortado o cambiado después.",
    ),
    (
        Key::ServiceThisFileChangedAFewSeconds,
        "Este archivo cambió hace unos segundos y puede que aún se esté grabando.",
    ),
    (
        Key::ServiceItWasDismissedEarlierButIt,
        "Se había descartado, pero cambió desde entonces o ahora se puede recuperar, así que \
         vuelve a la lista.",
    ),
    (
        Key::ServiceANoteThatItWasDismissed,
        "No se pudo leer la nota que indicaba que se había descartado, así que vuelve a la lista.",
    ),
    (
        Key::ServiceTheFileEndsInTheMiddle,
        "El archivo termina en medio de un fragmento: los últimos {size} no estaban completos.",
    ),
    (
        Key::ServiceTheFragmentIndexAtTheEnd,
        "El índice de fragmentos del final del archivo está dañado; sus {size} no se usan. Todos \
         los fragmentos anteriores están completos.",
    ),
    (
        Key::ServiceThisRecordingShowsTheDisplay,
        "Esta grabación muestra la pantalla, no la escena: detenla y vuelve a grabar.",
    ),
    (Key::ServiceRecoveryNotRepairable, "«{name}» no se puede reparar ni validar: {reason}"),
    (
        Key::ServiceRecoveryNothingConfirmed,
        "nada de «{name}» está confirmado en el disco; repara en su lugar todos los fragmentos \
         completos",
    ),
    (
        Key::ServiceRecoveryChangedSinceScan,
        "«{name}» cambió desde que se comprobó; vuelve a comprobar la carpeta",
    ),
    (
        Key::ServiceRecoveryNoSpace,
        "no hay suficiente espacio libre: la copia necesita {size} con su margen de seguridad y \
         hay {free} libres",
    ),
    (
        Key::ServiceRecoveryFreeSpaceUnknown,
        "no se pudo leer el espacio libre de la carpeta «{name}» ({reason})",
    ),
    (
        Key::ServiceRecoveryNoCopyName,
        "todos los nombres para una copia reparada de «{name}» están en uso",
    ),
    (Key::ServiceRecoveryCancelled, "la operación se canceló"),
    (Key::ServiceRecoveryNotACopy, "«{name}» no es una copia reparada de esta grabación"),
    (
        Key::ServiceRecoveryCopyRemoved,
        "la copia «{name}» no era correcta después de escribirse y se eliminó",
    ),
    (
        Key::ServiceRecoveryNotValidated,
        "«{name}» no se ha validado en esta sesión; valídalo primero",
    ),
    (
        Key::ServiceRecoveryChangedSinceCheck,
        "«{name}» cambió desde que se validó; valídalo de nuevo",
    ),
    (
        Key::ServiceRecoveryMayStillRecord,
        "«{name}» cambió hace unos segundos y puede que aún se esté grabando; no se eliminó nada",
    ),
    (Key::ServiceRecoveryNotDismissable, "«{name}» no se puede descartar: {reason}"),
    (Key::ServiceRecoveryDismissUnsupported, "aquí no se pueden descartar grabaciones"),
    (Key::ServiceRecoveryFileFailed, "«{name}» no se pudo leer, escribir o eliminar ({reason})"),
    (
        Key::ServiceRecoveryFileHeld,
        "«{name}» está abierto en otro programa; ciérralo allí y vuelve a intentarlo",
    ),
    (Key::ServiceRecoveryFileGone, "«{name}» ya no está; comprueba la carpeta de nuevo"),
    (
        Key::ServiceRecoveryNoRoomFor,
        "en el disco no queda sitio para «{name}»; libera espacio y vuelve a intentarlo",
    ),
    (Key::ServiceRecoveryAnotherProgram, "Otro programa tiene abierto este archivo."),
    (
        Key::ServiceRecoveryFolderGone,
        "no se encontró la carpeta de grabaciones que elegiste; conecta su disco y comprueba de \
         nuevo",
    ),
    (Key::ServiceRecoveryIsWhole, "está completa, pero no se detuvo correctamente"),
    (Key::ServiceRecoveryIsPart, "se puede recuperar una parte"),
    (Key::ServiceRecoveryIsLost, "no se puede recuperar nada: {reason}"),
    (
        Key::ServiceRecoveryIsNewer,
        "la grabó una versión más reciente de Open Record (versión {version} del diario)",
    ),
    (
        Key::ServiceRecoveryDamaged,
        "El fragmento {fragment} está dañado ({reason}); ni él ni todo lo que sigue, {size}, se \
         puede usar.",
    ),
    (
        Key::ServiceRecoveryBlank,
        "El archivo contiene un espacio vacío donde debería empezar el siguiente fragmento; los \
         últimos {size} no se pueden usar.",
    ),
    (
        Key::ServiceRecoveryTrackSkips,
        "La pista {track} salta {duration} en el fragmento {fragment}.",
    ),
    (
        Key::ServiceRecoveryTrackGoesBack,
        "La pista {track} retrocede {duration} en el fragmento {fragment}.",
    ),
    (Key::ServiceRecoveryMoreJumps, "La línea de tiempo salta {count} {count:vez|veces} más."),
    (Key::ServiceRecoveryBoxSize, "un bloque tiene un tamaño imposible"),
    (Key::ServiceRecoveryUnexpectedBox, "contiene un bloque que no debería estar ahí"),
    (
        Key::ServiceRecoveryHeaderTooLarge,
        "su cabecera es mucho mayor que la que escribe cualquier grabación",
    ),
    (Key::ServiceRecoveryOutOfSequence, "su número no sigue al del fragmento anterior"),
    (Key::ServiceRecoveryUnknownTrack, "indica una pista que el archivo no declara"),
    (Key::ServiceRecoveryMalformedHeader, "su cabecera está mal formada"),
    (Key::ServiceRecoveryDataLayout, "sus datos no coinciden con su cabecera"),
    (
        Key::ServiceRecoveryChecksum,
        "su contenido no coincide con la suma de comprobación que registró su diario",
    ),
    (
        Key::ServiceTheGraphicsDeviceWasResetThe,
        "El dispositivo gráfico se reinició; la captura se está abriendo de nuevo.",
    ),
    (Key::ServiceThePreviewCouldNotStart, "No se pudo iniciar la vista previa."),
    (Key::ServiceThePreviewCouldNotBeDrawn, "No se pudo dibujar la vista previa."),
    (Key::ServiceTheSceneCouldNotBeLaid, "No se pudo componer la escena."),
    (Key::ServiceTheTransitionCouldNotBeDrawn, "No se pudo dibujar la transición."),
    (Key::ServiceTheFiltersCouldNotBeDrawn, "No se pudieron dibujar los filtros."),
    (Key::ServiceTheMaskImageCouldNotBe, "No se pudo leer la imagen de la máscara."),
    (Key::ServiceThisSourceHasNotSentA, "Esta fuente aún no ha enviado ninguna imagen."),
    (Key::ServiceChooseACameraOrCaptureCard, "Elige una cámara o una capturadora."),
    (Key::ServiceChooseAnImageFile, "Elige un archivo de imagen."),
    (Key::ServiceChooseADisplay, "Elige una pantalla."),
    (Key::ServiceChooseAWindow, "Elige una ventana."),
    (Key::ServiceTextIsNotDrawnYet, "El texto aún no se dibuja."),
    (Key::ServiceTheChatWidgetIsNotDrawn, "El widget de chat aún no se dibuja en el lienzo."),
    (Key::ServiceTheAlertWidgetIsNotDrawn, "El widget de alertas aún no se dibuja en el lienzo."),
    (Key::ServiceTheSourceStoppedBeforeItWas, "La fuente se detuvo antes de estar lista."),
    (
        Key::ServiceTheCaptureDeliveredFramesThePreview,
        "La captura entregó imágenes que la vista previa no puede dibujar.",
    ),
    (Key::ServiceTheSourceCouldNotBeOpened, "No se pudo abrir la fuente."),
    (Key::ServiceTheDisplaysCouldNotBeListed, "No se pudieron listar las pantallas."),
    (Key::ServiceThisDisplayIsNotConnected, "Esta pantalla no está conectada."),
    (Key::ServiceTheDisplayCouldNotBeCaptured, "No se pudo capturar la pantalla."),
    (Key::ServicePortalChooseAScreen, "Elegir una pantalla…"),
    (Key::ServicePortalChooseAWindow, "Elegir una ventana…"),
    (Key::ServiceChosenScreen, "Pantalla elegida {count}"),
    (Key::ServiceChosenWindow, "Ventana elegida {count}"),
    (
        Key::ServiceNoDesktopSession,
        "No se puede capturar la pantalla: Open Record no se ejecuta en una sesión de escritorio.",
    ),
    (
        Key::ServiceNoCapturePortal,
        "No se puede capturar la pantalla: este escritorio Wayland no tiene un portal de captura \
         de pantalla. Instala xdg-desktop-portal y el portal hecho para este escritorio.",
    ),
    (Key::ServiceNoPipeWire, "No se puede capturar la pantalla: PipeWire no está instalado."),
    (Key::ServiceNoXServer, "No se puede capturar la pantalla: el servidor X no responde."),
    (
        Key::ServiceXDesktopColours,
        "No se puede capturar la pantalla: este escritorio X11 no usa colores de 24 bits.",
    ),
    (
        Key::ServiceMacosKeepsFromRecordingTheScreen,
        "Open Record aún no puede grabar la pantalla. Permítelo en Ajustes del Sistema, Privacidad \
         y seguridad, y vuelve a abrirlo.",
    ),
    (Key::ServiceTheSystemDoesNotAllowDisplays, "El sistema no permite capturar pantallas."),
    (Key::ServiceTheDisplayIsNoLongerAvailable, "La pantalla ya no está disponible."),
    (Key::ServiceTheWindowsCouldNotBeListed, "No se pudieron listar las ventanas."),
    (Key::ServiceThisWindowIsNotOpen, "Esta ventana no está abierta."),
    (Key::ServiceTheWindowCouldNotBeCaptured, "No se pudo capturar la ventana."),
    (Key::ServiceTheSystemDoesNotAllowWindows, "El sistema no permite capturar ventanas."),
    (Key::ServiceThisVersionOfWindowsDoesNot, "Este sistema no permite capturar esta ventana."),
    (Key::ServiceTheWindowWasClosed, "La ventana se cerró."),
    (
        Key::ServiceThisBuildCannotCapturePartOf,
        "Esta versión no puede capturar una parte de una pantalla.",
    ),
    (Key::ServiceTheChosenPartDoesNotFit, "La parte elegida no cabe en la pantalla."),
    (Key::ServiceWaitingForTheFirstFrame, "Esperando el primer fotograma."),
    (Key::ServiceSkewedItemsAreNotDrawnYet, "Los elementos inclinados aún no se dibujan."),
    (
        Key::ServiceItemsCutByANestedScene,
        "Los elementos cortados por los bordes de una escena anidada aún no se dibujan.",
    ),
    (Key::ServiceThePictureOfTheDisplayCould, "No se pudo mostrar la imagen de la pantalla."),
    (Key::ServiceTheDisplaysCouldNotBePlaced, "No se pudieron colocar las pantallas."),
    (Key::ServiceNoPictureOfTheDisplayCould, "No se pudo tomar ninguna imagen de la pantalla."),
    (Key::ServiceTheDisplayIsNotConnected, "La pantalla no está conectada."),
    (
        Key::ServiceScreenCaptureIsNotAllowedFor,
        "Open Record no tiene permiso para capturar la pantalla.",
    ),
    (Key::ServiceTheSlideshowFolderCouldNotBe, "No se pudo abrir la carpeta de la presentación."),
    (
        Key::ServiceChooseTheSlideshowFolderNotA,
        "Elige la carpeta de la presentación, no un archivo.",
    ),
    (
        Key::ServiceTheSlideshowFolderCouldNotBeRead,
        "No se pudo leer la carpeta de la presentación.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsNoPng,
        "La carpeta de la presentación no contiene ninguna imagen PNG, JPEG, BMP, GIF o WebP.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsImagesAt,
        "La carpeta de la presentación contiene {count}\u{a0}imágenes; se muestran {most} como \
         máximo.",
    ),
    (
        Key::ServiceTheImageIsTooLargeAt,
        "La imagen es demasiado grande: como máximo {side}\u{a0}píxeles por lado y \
         {area}\u{a0}megapíxeles.",
    ),
    (Key::ServiceTheImageFileCouldNotBe, "No se pudo abrir el archivo de imagen."),
    (Key::ServiceChooseAFileNotAFolder, "Elige un archivo, no una carpeta."),
    (Key::ServiceTheImageFileIsLargerThan, "El archivo de imagen supera los {size}\u{a0}MiB."),
    (Key::ServiceChooseAPngJpegBmpGif, "Elige una imagen PNG, JPEG, BMP, GIF o WebP."),
    (Key::ServiceTheImageIsTooLarge, "La imagen es demasiado grande."),
    (Key::ServiceTheImageFileCouldNotBeRead, "No se pudo leer el archivo de imagen."),
    (Key::ServiceTheImageFileIsDamagedOr, "El archivo de imagen está dañado o no es una imagen."),
    (Key::ServiceTheVideoFileIsMissing, "Falta el archivo de video."),
    (Key::ServiceThisIsAFolderNotA, "Esto es una carpeta, no un archivo de video."),
    (Key::ServiceTheVideoCouldNotBeOpened, "No se pudo abrir el video."),
    (
        Key::ServiceMediaFoundationIsNotAvailableOn,
        "Media Foundation no está disponible en este sistema.",
    ),
    (
        Key::ServiceTheVideoFileCannotBeRead,
        "No se puede leer el archivo de video: acceso denegado.",
    ),
    (Key::ServiceTheVideoFileIsInUse, "Otro programa está usando el archivo de video."),
    (Key::ServiceWindowsCannotReadThisKindOf, "Este sistema no puede leer este tipo de archivo."),
    (
        Key::ServiceThisComputerCannotReadThisKindOf,
        "Este equipo no puede leer este tipo de archivo.",
    ),
    (Key::ServiceTheVideoFileCouldNotBe, "No se pudo abrir el archivo de video."),
    (
        Key::ServiceWindowsHasNoDecoderForThis,
        "Este sistema no tiene un decodificador para el formato de este video ({name}).",
    ),
    (
        Key::ServiceThisComputerHasNoDecoderForThis,
        "Este equipo no tiene un decodificador para el formato de este video ({name}).",
    ),
    (
        Key::ServiceWindowsHasNoDecoderForThisVideo,
        "Este sistema no tiene un decodificador para el formato de este video.",
    ),
    (
        Key::ServiceThisComputerHasNoDecoderForThisVideo,
        "Este equipo no tiene un decodificador para el formato de este video.",
    ),
    (Key::ServiceThisFileHasNoVideo, "Este archivo no tiene video."),
    (Key::ServiceTheVideoFileCouldNotBeRead, "No se pudo leer el archivo de video."),
    (Key::ServiceTheVideoFileCannotBeReadFrom, "No se puede leer el archivo de video desde ahí."),
    (Key::ServiceAPictureOfTheVideoCould, "No se pudo leer una imagen del video."),
    (Key::ServiceThatDisplayIsNotConnected, "Esa pantalla no está conectada."),
    (Key::ServiceThatCanvasNoLongerExists, "Ese lienzo ya no existe."),
    (Key::ServiceThatCanvasIsTurnedOff, "Ese lienzo está desactivado."),
    (Key::ServiceThatSceneNoLongerExists, "Esa escena ya no existe."),
    (Key::ServiceStudioModeIsOff, "el modo estudio está desactivado"),
    (
        Key::ServiceInStudioModeTheProgramChanges,
        "en el modo estudio, el programa solo cambia mediante una transición",
    ),
    (Key::ServiceSceneDoesNotExist, "la escena {id} no existe"),
    (Key::ServiceTheRequestedSizeIsEmpty, "El tamaño pedido está vacío."),
    (Key::ServiceTheRequestedFrameRateIsNot, "Los fotogramas por segundo pedidos no son válidos."),
    (Key::ServiceTheDeviceListsNoVideoModes, "El dispositivo no ofrece ningún modo de video."),
    (
        Key::ServiceTheDeviceOnlyOffersFormatsOpen,
        "El dispositivo solo ofrece formatos que Open Record no puede leer.",
    ),
    (Key::ServiceTheDeviceDoesNotOfferThe, "El dispositivo no ofrece el formato {format}."),
    (Key::ServiceTheDeviceDoesNotOffer, "El dispositivo no ofrece {size}."),
    (
        Key::ServiceTheDeviceOffersNoModeAt,
        "El dispositivo no ofrece ningún modo a {rate}\u{a0}fotogramas por segundo que se ajuste a \
         lo pedido.",
    ),
    (Key::ServiceEnterAName, "Escribe un nombre."),
    (Key::ServiceUseAtMost64Characters, "Usa 64\u{a0}caracteres como máximo."),
    (Key::ServiceRemoveControlCharacters, "Quita los caracteres de control."),
    (
        Key::ServiceWindowsDidNotGetPermissionSo,
        "Windows no obtuvo permiso, así que no cambió nada.",
    ),
    (
        Key::ServiceThisBuildOfOpenRecordHas,
        "Esta versión de Open Record no tiene el componente de cámara.",
    ),
    (
        Key::ServiceAnAppIsUsingTheCamera,
        "Una aplicación está usando la cámara. Cierra las aplicaciones de cámara y vuelve a \
         intentarlo.",
    ),
    (Key::ServiceCouldNotSaveTheName, "No se pudo guardar el nombre: {error}"),
    (Key::ServiceVirtualCamera, "cámara virtual: {reason}"),
    (Key::ServiceVirtualCameraFeed, "imágenes de la cámara virtual: {reason}"),
    (
        Key::ServiceTheProgramStoppedSendingPicturesTo,
        "El programa dejó de enviar imágenes a la cámara.",
    ),
    (Key::ServiceTheCameraAskedForAPicture, "La cámara pidió una imagen sin tamaño ni velocidad."),
    (Key::ServiceTheProgramHasNoPictureFor, "El programa no tiene ninguna imagen para la cámara."),
    (
        Key::ServiceCannotStoreTheAudioRouting,
        "no se pudo guardar el enrutamiento de audio: {error}",
    ),
    (
        Key::ServiceTheAudioEngineRefusedTheRouting,
        "el motor de audio rechazó el enrutamiento: {error}",
    ),
    (Key::ServiceDoesNotExist, "{node} no existe"),
    (Key::ServiceAtMostPresetsAreAllowed, "se permiten {max}\u{a0}preajustes como máximo"),
    (Key::ServiceInvalidPresetName, "el nombre del preajuste no es válido"),
    (Key::ServiceCannotReadThePreset, "no se puede leer el preajuste: {error}"),
    (
        Key::ServiceThePresetIsNotAValid,
        "el preajuste no es un enrutamiento válido ({count} {count:problema|problemas})",
    ),
    (
        Key::ServiceTheEffectPresetHasNoEffect,
        "el preajuste de efectos no tiene efectos, tiene demasiados o contiene un valor fuera de \
         los límites",
    ),
    (Key::ServiceAChainHoldsAtMostEffects, "una cadena contiene {max}\u{a0}efectos como máximo"),
    (
        Key::ServiceThereIsNoEffectTheChain,
        "no existe el efecto {number} (la cadena contiene {count})",
    ),
    (Key::ServiceAtMostNodesMayCarryEffects, "como máximo {max}\u{a0}nodos pueden llevar efectos"),
    (Key::ServiceCannotBeMonitored, "{name} no se puede escuchar: {reason}"),
    (Key::ServiceThereIsNothingToPaste, "no hay nada que pegar"),
    (Key::ServiceANodeCannotFeedItself, "un nodo no puede alimentarse a sí mismo"),
    (Key::ServiceAnInputDoesNotReceiveSignal, "una entrada no recibe señal"),
    (
        Key::ServiceAlreadyJoinsTheseNodes,
        "{link} ya une estos nodos; duplícala para leer la fuente en otro punto",
    ),
    (Key::ServiceAlreadyReadsThatPoint, "{link} ya lee la fuente en ese punto"),
    (
        Key::ServiceEveryPointIsRead,
        "las conexiones entre estos nodos ya leen la fuente en todos los puntos",
    ),
    (Key::ServiceThisLinkWouldMakeAFeedback, "esta conexión crearía un bucle"),
    (
        Key::ServiceARecordingTakesTracksOnly,
        "una grabación solo admite pistas: envía antes este sonido a una pista",
    ),
    (
        Key::ServiceAChannelTakesATrackOrABus,
        "un canal admite una pista o un bus: envía antes este sonido a una pista",
    ),
    (
        Key::ServiceAChannelCannotCarryAMonitoring,
        "un canal no puede llevar un bus de escucha ni una salida a un dispositivo",
    ),
    (
        Key::ServiceAChannelCarriesTwoAudioChannels,
        "un canal lleva dos canales de audio como máximo",
    ),
    (Key::ServiceTheseTwoAreAlreadyWired, "estos dos ya están conectados"),
    (Key::ServiceTheseTwoAreNotWired, "estos dos no están conectados"),
    (Key::ServiceARecordingKeepsAtLeastOneTrack, "una grabación conserva al menos una pista"),
    (
        Key::ServiceAChannelAlwaysCarriesOneSound,
        "un canal siempre lleva un sonido: conéctale otra pista para reemplazar esta",
    ),
    (
        Key::ServiceAtMostChannelsCarryTheirOwn,
        "como máximo {limit} canales llevan un sonido propio",
    ),
    (
        Key::ServiceTheGainMustBeFromSilence,
        "la ganancia debe estar entre el silencio y +24\u{a0}dB",
    ),
    (Key::ServiceAlwaysHasAColour, "{node} siempre tiene un color"),
    (Key::ServiceHasNoFaderToMute, "{node} no tiene un fader que silenciar"),
    (Key::ServiceNothingIsSelected, "no hay nada seleccionado"),
    (Key::ServiceIsNotAnAuxBus, "{bus} no es un bus auxiliar"),
    (Key::ServiceIsNotASend, "{link} no es un envío"),
    (
        Key::ServiceAudioDevicesAreNotSupported,
        "los dispositivos de audio no son compatibles: {what}",
    ),
    (Key::ServiceAudioEndpointNotFound, "no se encontró el dispositivo de audio"),
    (
        Key::ServiceSeveralAudioEndpointsShareTheRemembered,
        "varios dispositivos de audio tienen el nombre recordado",
    ),
    (Key::ServiceUnsupportedAudioFormat, "este formato de audio no es compatible: {format}"),
    (Key::ServiceAudioDeviceLost, "se perdió el dispositivo de audio"),
    (Key::ServiceAudioEngineStopped, "el motor de audio se detuvo"),
    (Key::ServiceTheMonitorWouldFeedBack, "la escucha se acoplaría: {reason}"),
    (
        Key::ServiceThisDeviceDoesNotReportThe,
        "este dispositivo no indica los tamaños de búfer que admite; se usa el predeterminado",
    ),
    (
        Key::ServiceThisDeviceReportsBufferSizesThat,
        "este dispositivo indica tamaños de búfer que no se pueden usar",
    ),
    (Key::ServiceThisInputIsNoLongerIn, "esta entrada ya no está en el enrutamiento de audio"),
    (
        Key::ServiceSafeModeTheSavedAudioRouting,
        "Modo seguro: el enrutamiento de audio guardado no se abre en esta sesión.",
    ),
    (
        Key::ServiceTheAudioRoutingCouldNotBe,
        "No se pudo cargar o guardar el enrutamiento de audio: consulta el registro.",
    ),
    (
        Key::ServiceTheLowestStreamBitrateMustBe,
        "La tasa de bits mínima de la transmisión debe estar entre el 25 y el 100\u{a0}%.",
    ),
    (
        Key::ServiceTheSignInConfigurationIsInvalid,
        "la configuración del inicio de sesión no es válida: {what}",
    ),
    (
        Key::ServiceTheSignInListenerCouldNot,
        "no se pudo abrir la escucha local del inicio de sesión",
    ),
    (Key::ServiceTheSignInTimedOut, "el inicio de sesión tardó demasiado"),
    (Key::ServiceTheSignInWasCancelled, "el inicio de sesión se canceló"),
    (Key::ServiceTheSignInReplyCouldNot, "no se pudo verificar la respuesta del inicio de sesión"),
    (
        Key::ServiceTheSignInReplyCarriedNo,
        "la respuesta del inicio de sesión no incluía ningún código de autorización",
    ),
    (Key::ServiceThePlatformRefusedTheSignIn, "la plataforma rechazó el inicio de sesión ({code})"),
    (Key::ServiceThePlatformRefusedTheRequest, "la plataforma rechazó la solicitud ({code})"),
    (
        Key::ServiceThePlatformAnsweredWithHttpStatus,
        "la plataforma respondió con el estado HTTP {status}",
    ),
    (Key::ServiceThePlatformAnswerCouldNotBe, "no se pudo leer la respuesta de la plataforma"),
    (Key::ServiceThePlatformCouldNotBeReached, "no se pudo contactar con la plataforma"),
    (
        Key::ServiceSigningInToThisPlatformIs,
        "ahora no se puede iniciar sesión en esta plataforma; vuelve a intentarlo más tarde",
    ),
    (Key::ServiceNoAccountIsLinkedToThis, "no hay ninguna cuenta vinculada a este destino"),
    (Key::ServiceTheSignInHasExpiredOr, "la sesión caducó o se revocó; inicia sesión de nuevo"),
    (
        Key::ServiceThePlatformGaveNoWayTo,
        "la plataforma no dio ninguna forma de renovar esta sesión; dura hasta que caduque",
    ),
    (Key::ServiceSecureCredentialStorageFailed, "el almacén de credenciales del sistema falló"),
    (
        Key::ServiceNoSecretService,
        "el almacén de credenciales del sistema no está disponible: ningún Secret Service, como \
         GNOME Keyring o KWallet, responde en esta sesión",
    ),
    (Key::ServiceTheSystemRandomSourceFailed, "la fuente de números aleatorios del sistema falló"),
    (
        Key::ServiceARecordingIsRunningStopIt,
        "hay una grabación en curso. Detenla y luego actualiza",
    ),
    (
        Key::ServiceAStreamIsRunningEndIt,
        "hay una transmisión en curso. Termínala y luego actualiza",
    ),
    (
        Key::ServiceCannotListTheReleasesOnGithub,
        "no se pueden listar las versiones en GitHub: {reason}",
    ),
    (Key::ServiceCannotStartTheInstaller, "no se puede iniciar el instalador: {reason}"),
    (Key::ServiceThePackageIsNotSignedBy, "El paquete no está firmado con una clave de confianza."),
    (Key::ServiceThePackageIsDamagedOrWas, "El paquete está dañado o se modificó."),
    (Key::ServiceThePackageIsNotAValid, "El paquete no es un plugin de Open Record válido."),
    (
        Key::ServiceThisPluginNeedsADifferentVersion,
        "Este plugin necesita otra versión de Open Record.",
    ),
    (Key::ServiceThisPluginDoesNotRunOn, "Este plugin no funciona en este sistema."),
    (
        Key::ServiceThePluginNeedsPermissionsThatWere,
        "El plugin necesita permisos que no se concedieron.",
    ),
    (Key::ServiceNoSuchPluginIsInstalled, "Ese plugin no está instalado."),
    (Key::ServicePluginsCouldNotBeReadOr, "No se pudieron leer o escribir los plugins."),
    (
        Key::ServiceTooLittleFreeSpaceToRecord,
        "Hay muy poco espacio libre para grabar: libera espacio, elige otra carpeta o baja el \
         límite de parada en Ajustes.",
    ),
    (
        Key::ServiceDiskSpaceIsLowTheRecording,
        "Queda poco espacio en el disco: la grabación se detiene antes de que el disco se llene.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStopLevelSo,
        "El espacio libre bajó del límite de parada, así que la grabación se detuvo; el archivo se \
         conservó.",
    ),
    (
        Key::ServiceNoMobileCanvasIsOnTurn,
        "No hay ningún lienzo móvil activado: activa uno en Ajustes > Video o graba otro lienzo.",
    ),
    (
        Key::ServiceNoPcCanvasIsOnTurn,
        "No hay ningún lienzo PC activado: activa uno en Ajustes > Video o graba otro lienzo.",
    ),
    (
        Key::ServiceDoesNotTakeSoundChooseMp4,
        "{container} no admite sonido {codec}: elige {formats}, otro códec en Ajustes > Audio o \
         ninguna pista.",
    ),
    (Key::ServiceMp4OrMkv, "MP4 o MKV"),
    (Key::ServiceMp4MkvOrWebm, "MP4, MKV o WebM"),
    (
        Key::ServiceThereIsNotEnoughFreeSpace,
        "No hay suficiente espacio libre para la reserva de emergencia.",
    ),
    (
        Key::ServiceTheEmergencyReserveCouldNotBe,
        "No se pudo escribir o eliminar la reserva de emergencia.",
    ),
    (
        Key::ServiceChoosingAFolderForTheDelay,
        "En esta versión no se puede elegir una carpeta para el retraso.",
    ),
    (Key::ServiceThisPermissionCannotBeAskedFor, "Este permiso no se puede pedir aquí."),
    (Key::ServiceThePermissionRequestFailed, "La solicitud de permiso falló."),
    (Key::ServiceTooManyAlertsAreWaitingTo, "Hay demasiadas alertas esperando a mostrarse."),
    (Key::ServiceThisAlertWidgetIsNotIn, "Este widget de alertas no está en las escenas."),
    (Key::ServiceTheCouldNotBeListed, "No se pudo leer la lista ({what})."),
    (Key::ServiceTheChatWidgetCouldNotBe, "No se pudo dibujar el widget de chat."),
    (
        Key::ServiceThisBuildCannotCaptureCamerasOr,
        "Esta versión no puede capturar cámaras ni capturadoras.",
    ),
    (Key::ServiceAddVideosToThePlaylist, "Añade videos a la lista de reproducción."),
    (Key::ServiceVideoFilesAreNotPlayedIn, "En esta versión no se reproducen archivos de video."),
    (Key::ServiceThePlaylistCouldNotBeOpened, "No se pudo abrir la lista de reproducción."),
    (Key::ServiceThisVideoHasNoPicture, "Este video no tiene imagen."),
    (Key::ServiceThisVideoIsLargerThan3840, "Este video supera los 3840 × 2160."),
    (Key::ServiceConnectingToTheAddress, "Conectando con la dirección."),
    (Key::ServiceTheAddressCouldNotBeOpened, "No se pudo abrir la dirección."),
    (Key::ServiceTheStreamEnded, "La transmisión terminó."),
    (Key::ServiceTypeTheAddressOfTheStream, "Escribe la dirección de la transmisión."),
    (
        Key::ServiceNetworkStreamsAreNotPlayedIn,
        "En esta versión no se reproducen transmisiones de red.",
    ),
    (
        Key::ServiceWindowsCannotReadWhatThis,
        "Este sistema no puede leer lo que envía esta dirección.",
    ),
    (
        Key::ServiceThisComputerCannotReadWhatThisAddress,
        "Este equipo no puede leer lo que envía esta dirección.",
    ),
    (Key::ServiceChooseTheSlideshowImages, "Elige las imágenes de la presentación."),
    (
        Key::ServiceSlideshowFoldersAreNotReadIn,
        "En esta versión no se leen carpetas de presentaciones.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsNoImage,
        "La carpeta de la presentación no contiene ninguna imagen.",
    ),
    (Key::ServiceTheImageCouldNotBeDecoded, "No se pudo decodificar la imagen."),
    (Key::ServiceTheImageWasNotDecodedInto, "No se pudo cargar la imagen en la memoria."),
    (
        Key::ServiceTheImageWasDecodedIntoA,
        "La imagen se decodificó en un formato que las presentaciones no pueden mostrar.",
    ),
    (Key::ServiceTheDecodedImageIsIncomplete, "La imagen decodificada está incompleta."),
    (Key::ServiceTheImageIsEmpty, "La imagen está vacía."),
    (Key::ServiceChooseAVideoFile, "Elige un archivo de video."),
    (Key::ServiceTheCameraOrCaptureCardIs, "La cámara o la capturadora no está conectada."),
    (
        Key::ServiceAnotherApplicationIsUsingTheCamera,
        "Otra aplicación está usando la cámara o la capturadora.",
    ),
    (
        Key::ServiceCameraAccessIsTurnedOffIn,
        "El acceso a la cámara está desactivado en la configuración de privacidad del sistema.",
    ),
    (
        Key::ServiceTheDeviceOffersNoFormatThe,
        "El dispositivo no ofrece ningún formato que la fuente pueda usar.",
    ),
    (
        Key::ServiceTheDeviceCouldNotBeOpened,
        "No se pudo abrir el dispositivo después de varios intentos.",
    ),
    (
        Key::ServiceTheCameraOrCaptureCardStopped,
        "La cámara o la capturadora se detuvo; se está abriendo de nuevo.",
    ),
    (Key::ServiceTheCameraOrCaptureCardCould, "No se pudo abrir la cámara o la capturadora."),
    (Key::ServiceTheStingerFolderCouldNotBe, "No se pudo abrir la carpeta del stinger."),
    (
        Key::ServiceChooseTheFolderOfTheStinger,
        "Elige la carpeta de los fotogramas del stinger, no un archivo.",
    ),
    (Key::ServiceTheStingerFolderCouldNotBeRead, "No se pudo leer la carpeta del stinger."),
    (
        Key::ServiceTheStingerFolderHoldsNoPng,
        "La carpeta del stinger no contiene ningún fotograma PNG, JPEG, BMP, GIF o WebP.",
    ),
    (
        Key::ServiceTheStingerHasFramesAtMost,
        "El stinger tiene {count}\u{a0}fotogramas; se reproducen {most} como máximo.",
    ),
    (
        Key::ServiceStingerFrameIsXPixelsAnd,
        "El fotograma {number} del stinger mide {width} x {height}\u{a0}píxeles y el primero, \
         {first}: todos deben tener el mismo tamaño.",
    ),
    (
        Key::ServiceTheStingerFramesOfPixelsWould,
        "Los {count}\u{a0}fotogramas del stinger de {size}\u{a0}píxeles ocuparían \
         {memory}\u{a0}MiB de memoria; {most}\u{a0}MiB como máximo.",
    ),
    (
        Key::ServiceChooseTheFolderOfTheStingerFrames,
        "elige la carpeta de los fotogramas del stinger",
    ),
    (
        Key::ServiceThisOperatingSystemHasNoSupported,
        "Este sistema operativo no tiene una cámara virtual compatible.",
    ),
    (
        Key::ServiceOnLinuxTheCameraIsA,
        "En Linux, la cámara es un dispositivo v4l2loopback, que se carga fuera de Open Record.",
    ),
    (
        Key::ServiceV4l2loopbackIsNotLoaded,
        "El módulo v4l2loopback no está cargado. Instala v4l2loopback y cárgalo con: sudo modprobe \
         v4l2loopback exclusive_caps=1 card_label=\"Open Record\"",
    ),
    (
        Key::ServiceV4l2loopbackHasNoDevice,
        "El módulo v4l2loopback está cargado, pero no tiene ningún dispositivo. Descárgalo de la \
         memoria con: sudo modprobe -r v4l2loopback, y vuelve a cargarlo con: sudo modprobe \
         v4l2loopback exclusive_caps=1 card_label=\"Open Record\"",
    ),
    (
        Key::ServiceThisAccountMayNotWriteTo,
        "esta cuenta no puede escribir en {name}: el administrador de este equipo puede permitirlo",
    ),
    (
        Key::ServiceMacosTakesASignedCamera,
        "Open Record no tiene cámara virtual en macOS: macOS solo la acepta de una aplicación \
         firmada con una cuenta de desarrollador de Apple de pago, que Open Record no tiene.",
    ),
    (
        Key::ServiceTheStoreCopyHasNoCamera,
        "La versión de Microsoft Store no tiene cámara virtual: Windows solo la acepta de un \
         instalador. La versión de openrecord.studio sí la tiene.",
    ),
    (
        Key::ServiceTheVirtualCameraNeedsWindows11,
        "La cámara virtual necesita Windows 11, compilación 22000 o posterior.",
    ),
    (Key::ServiceTheCameraIsNotInstalledYet, "La cámara aún no está instalada."),
    (
        Key::ServiceTheCameraComponentIsMissingInstall,
        "Falta el componente de cámara. Instálalo de nuevo.",
    ),
    (
        Key::ServiceThisWindowsAccountIsNotSet,
        "Esta cuenta de Windows aún no está configurada para la cámara.",
    ),
    (
        Key::ServiceThisWindowsAccountCannotBeIdentified,
        "No se puede identificar esta cuenta de Windows.",
    ),
    (
        Key::ServiceMediaFoundationVirtualCamerasAreNot,
        "Las cámaras virtuales de Media Foundation no están disponibles en esta edición de Windows \
         ({detail}). Las ediciones N de Windows necesitan el Media Feature Pack.",
    ),
    (
        Key::ServiceWindowsDeniedCameraAccessTurnOn,
        "Windows denegó el acceso a la cámara. Activa «Permitir que las aplicaciones de escritorio \
         accedan a la cámara» en Configuración > Privacidad y seguridad > Cámara.",
    ),
    (
        Key::ServiceTheVirtualCameraNeeds64Bit,
        "La cámara virtual necesita Windows 11 de 64\u{a0}bits.",
    ),
    (Key::ServiceOpenRecordCouldNotAskWindows, "Open Record no pudo pedir permiso a Windows."),
    (
        Key::ServiceTheCameraComponentOfThisBuild,
        "El componente de cámara de esta versión no funciona en este PC.",
    ),
    (
        Key::ServiceThisWindowsAccountCannotBeGiven,
        "No se puede dar la cámara a esta cuenta de Windows.",
    ),
    (Key::ServiceTheListeningDeviceDidNotStart, "El dispositivo de escucha no se inició."),
    (Key::ServiceNoListeningDeviceWasFound, "No se encontró ningún dispositivo de escucha."),
    (Key::ServiceTheListeningDeviceCouldNotBeOpened, "No se pudo abrir el dispositivo de escucha."),
    (Key::ServiceTheSoundOfThisVideoStopped, "El sonido de este video se detuvo."),
    (
        Key::ServiceOpenRecordCannotPlaySoundOn,
        "Open Record aún no puede reproducir sonido en este sistema.",
    ),
    (Key::ServiceAPictureOfThisVideoCould, "No se pudo leer una imagen de este video."),
    (Key::ServiceThisPictureCouldNotBeRead, "No se pudo leer esta imagen."),
    (
        Key::ServiceOpenRecordCannotPlayVideosOn,
        "Open Record aún no puede reproducir videos en este sistema.",
    ),
    (Key::ServiceClipsNeedMobile, "Para los clips del lienzo móvil, actívalo en Ajustes > Video."),
    (Key::ServiceClipOneCanvas, "Solo se guardó uno de los dos lienzos. {reason}"),
    (
        Key::ServiceClipsNoDisk,
        "Aquí no se pueden guardar los clips en el disco: se quedan en la memoria.",
    ),
    (
        Key::ServiceClipsDiskFailed,
        "No se pudo crear el archivo de los clips: se quedan en la memoria.",
    ),
    (Key::ServiceClipsDiskFull, "El disco está lleno: los clips se quedan en la memoria."),
    (
        Key::ServiceClipsNoFolder,
        "No se puede usar la carpeta del Retraso instantáneo: los clips se quedan en la memoria. \
         Elige otra en la página Retraso instantáneo de Ajustes.",
    ),
    (
        Key::ServiceClipsNeedGbOnDisk,
        "Los clips necesitan {needed}\u{a0}GB en el disco y hay {available}\u{a0}GB libres: se \
         quedan en la memoria.",
    ),
    (
        Key::ServiceClipsNeedAnEncoder,
        "Los clips sin grabación necesitan un codificador H.264 en la tarjeta gráfica.",
    ),
    (Key::ServiceClipsCouldNotStart, "No se pudieron iniciar los clips."),
];
