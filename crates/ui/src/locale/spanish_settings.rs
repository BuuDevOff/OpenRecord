//! The Spanish texts of `english_settings.rs`.

use super::Key;

/// The keys of the other Settings pages with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SettingsRail, "Categorías de ajustes"),
    (Key::CategoryGeneral, "General"),
    (Key::CategoryGeneralSummary, "Idioma, inicio y notificaciones."),
    (Key::CategoryAppearance, "Apariencia"),
    (Key::CategoryAppearanceSummary, "Tema, cristal y lienzos de la vista previa."),
    (Key::CategoryAccounts, "Cuentas"),
    (Key::CategoryAccountsSummary, "Las cuentas de plataformas en las que inicias sesión."),
    (Key::CategoryDestinations, "Destinos"),
    (Key::CategoryDestinationsSummary, "Dónde transmites, con los servidores y las claves."),
    (Key::CategoryOutput, "Salida"),
    (Key::CategoryOutputSummary, "Codificadores, tasa de bits y fotogramas clave."),
    (Key::CategoryRecordingSummary, "Contenedores, nombres de archivo, carpetas y división."),
    (Key::CategoryRecovery, "Recuperación"),
    (
        Key::CategoryRecoverySummary,
        "Las grabaciones sin terminar y cómo se protegen las grabaciones.",
    ),
    (Key::CategoryVideo, "Video"),
    (Key::CategoryVideoSummary, "Lienzos, resoluciones y fotogramas por segundo."),
    (Key::CategoryAudio, "Audio"),
    (Key::CategoryAudioSummary, "Dispositivos, escucha, pistas y enrutamiento."),
    (Key::CategoryVirtualCamera, "Cámara virtual"),
    (
        Key::CategoryVirtualCameraSummary,
        "La cámara web que otras aplicaciones pueden usar, y su nombre.",
    ),
    (Key::CategoryHotkeys, "Atajos"),
    (Key::CategoryHotkeysSummary, "Atajos globales y dentro de la aplicación."),
    (Key::CategoryAdvanced, "Avanzado"),
    (
        Key::CategoryAdvancedSummary,
        "Este equipo, copia de seguridad de los ajustes y recursos adaptativos.",
    ),
    (Key::CategoryPrivacy, "Privacidad"),
    (Key::CategoryPrivacySummary, "Informes, estadísticas y registros de cierres inesperados."),
    (Key::CategoryUpdates, "Actualizaciones"),
    (Key::CategoryUpdatesSummary, "La búsqueda de una versión más reciente de Open Record."),
    (Key::PageThisComputer, "Este equipo"),
    (Key::PageVersion, "Open Record {version}"),
    (Key::GeneralAtStartup, "Al iniciar"),
    (
        Key::PrivacyNoLogFile,
        "Los registros solo van a la salida estándar: Open Record no escribe ningún archivo de \
         registro.",
    ),
    (
        Key::UpdatesNeverChecks,
        "Esta versión no busca actualizaciones: es una versión de desarrollo, o su número no es el \
         de una versión publicada.",
    ),
    (Key::UpdatesNotSaved, "No se pudo guardar el ajuste de actualizaciones: {reason}."),
    (Key::UpdatesAtStartup, "Buscar actualizaciones al iniciar Open Record"),
    (Key::UpdatesAtStartupName, "Buscar una versión más reciente al iniciar Open Record"),
    (Key::UpdatesAtStartupHelp, "Open Record pregunta antes de instalar nada."),
    (Key::UpdatesCheckNow, "Buscar ahora"),
    (Key::UpdatesCheckNowName, "Buscar ahora una versión más reciente"),
    (Key::UpdatesUpdate, "Actualizar"),
    (Key::UpdatesDownload, "Descargar"),
    (Key::UpdatesUpdateName, "Actualizar a Open Record {version}"),
    (Key::UpdatesDownloadName, "Descargar Open Record {version}"),
    (Key::AccountsPlatforms, "Plataformas con inicio de sesión"),
    (Key::AccountsNone, "Ninguna plataforma ofrece aún el inicio de sesión."),
    (Key::AccountsUnavailable, "El inicio de sesión aún no está disponible."),
    (
        Key::AccountsNoneSetUp,
        "No hay ninguna plataforma configurada para iniciar sesión: hace falta una aplicación tuya \
         en la plataforma, indicada en oauth-providers.json, en tu carpeta de ajustes.",
    ),
    (Key::AccountsConnect, "Conectar"),
    (Key::AccountsConnectName, "Conectar {platform}"),
    (Key::AccountsConnected, "Conectada"),
    (Key::AccountsConnectedName, "{platform} conectada"),
    (Key::AccountsNotYet, "Inicio de sesión aún no disponible"),
    (Key::AccountsUseKeyButton, "Usar clave de transmisión"),
    (Key::AccountsUseKeyName, "Añadir {platform} con una clave de transmisión"),
    (Key::AccountsSignInOnly, "Solo inicio de sesión"),
    (Key::AccountsKind, "{category} · {auth}"),
    (
        Key::AccountsBrowserNote,
        "Inicias sesión en tu navegador. La sesión se guarda en el almacén de credenciales del \
         sistema.",
    ),
    (Key::AccountsNotSetUp, "El inicio de sesión no está configurado para esta plataforma"),
    (Key::AccountsNoDestination, "Añade un destino en esta plataforma para conectarle una cuenta."),
    (Key::AccountsWorking, "Comprobando…"),
    (Key::AccountsReadFailed, "No se pudieron leer los destinos: {error}"),
    (Key::AccountsLinked, "Cuenta conectada"),
    (Key::AccountsLinkedScope, "Cuenta conectada, con acceso a {scope}"),
    (Key::AccountsNotLinked, "Ninguna cuenta conectada"),
    (Key::AccountsWaiting, "Esperando al navegador: termina allí el inicio de sesión."),
    (Key::AccountsCancelSignIn, "Cancelar"),
    (Key::AccountsCancelName, "Cancelar el inicio de sesión de {channel}"),
    (Key::AccountsConnectChannel, "Conectar una cuenta a {channel} en {platform}"),
    (Key::AccountsRefresh, "Actualizar"),
    (Key::AccountsRefreshName, "Actualizar la sesión de {channel}"),
    (Key::AccountsDisconnect, "Desconectar"),
    (Key::AccountsDisconnectName, "Desconectar la cuenta de {channel} en {platform}"),
    (Key::AccountsRefreshed, "La plataforma sigue aceptando esta sesión."),
    (
        Key::AccountsNotRenewable,
        "La plataforma no dio ninguna forma de renovar esta sesión: la cuenta sigue conectada \
         hasta que caduque o se cierre Open Record.",
    ),
    (Key::AccountsRelink, "La sesión caducó o se revocó: conéctate de nuevo."),
    (Key::AccountsRevoked, "Desconectada: la plataforma revocó el acceso de Open Record."),
    (
        Key::AccountsForgottenHere,
        "Desconectada aquí. Quita también el acceso de Open Record en la página de {platform}.",
    ),
    (Key::AccountsSignInFailed, "El inicio de sesión no terminó: {error}"),
    (Key::AccountsRefreshFailed, "No se pudo actualizar la sesión: {error}"),
    (Key::AccountsDisconnectFailed, "No se pudo desconectar: {error}"),
    (Key::AccountsReadLinkFailed, "No se pudo leer la cuenta: {error}"),
    (Key::AccountsChannelAdded, "{channel} está listo: saldrá en vivo con tu próxima transmisión."),
    (Key::AccountsChannelUpdated, "{channel} ya estaba: su clave de transmisión está actualizada."),
    (
        Key::AccountsCannotStream,
        "{platform} aún no permite que esta cuenta transmita en vivo. Termina de configurar las \
         transmisiones en {platform} y conéctate de nuevo.",
    ),
    (
        Key::AccountsNoChannel,
        "Esta cuenta no tiene ningún canal en {platform}. Crea uno allí y conéctate de nuevo.",
    ),
    (Key::AccountsKeyPages, "Plataformas con una clave que copiar"),
    (Key::AccountsOpenKeyPage, "Obtener la clave"),
    (Key::AccountsOpenKeyPageName, "Obtener la clave de transmisión de {platform} en el navegador"),
    (
        Key::AccountsTikTokKey,
        "TikTok no da ninguna clave a otras aplicaciones. Copia el servidor y la clave desde su \
         LIVE Center, si tu cuenta puede usar software de transmisión.",
    ),
    (
        Key::AccountsInstagramKey,
        "Instagram da una clave nueva para cada transmisión: en instagram.com, elige Crear y luego \
         Video en vivo.",
    ),
    (Key::PlatformGaming, "Videojuegos"),
    (Key::PlatformSocial, "Redes sociales"),
    (Key::PlatformVideo, "Video"),
    (Key::PlatformRegional, "Regional"),
    (Key::PlatformProfessional, "Profesional"),
    (Key::PlatformSelfHosted, "Alojada por ti"),
    (Key::AuthKeyOnly, "Clave de transmisión"),
    (Key::AuthEither, "Inicio de sesión o clave"),
    (Key::AuthOAuth, "Solo inicio de sesión: aún no disponible"),
    (
        Key::StatusNotWired,
        "Open Record se inició sin sus servicios, así que no se puede leer nada.",
    ),
    (Key::StatusChosen, "Elegido para este equipo: {setup}"),
    (
        Key::StatusRecordingRuns,
        "Hay una grabación en curso; su configuración aparecerá aquí cuando termine.",
    ),
    (
        Key::StatusShared,
        "La transmisión y la grabación comparten una captura y un codificador de video por cada \
         lienzo.",
    ),
    (
        Key::StatusSeparate,
        "La transmisión y la grabación tienen cada una su propia captura y su propio codificador \
         de video.",
    ),
    (Key::StatusSilent, "En silencio hasta que exista su tipo de captura: {names}."),
    (Key::StatusReadingRouting, "Leyendo el enrutamiento de audio."),
    (Key::StatusReadingSetup, "Leyendo con qué puede grabar este equipo."),
    (Key::StatusNotScanned, "Open Record aún no ha buscado grabaciones sin terminar."),
    (Key::StatusScanning, "Buscando grabaciones sin terminar."),
    (Key::StatusScanFailed, "La última búsqueda de grabaciones sin terminar falló: {reason}."),
    (Key::StatusNoneFound, "Ninguna grabación necesita atención."),
    (
        Key::StatusOneFound,
        "Una grabación necesita tu atención; el aviso de la parte superior de la ventana abre el \
         informe, salvo que lo hayas ocultado.",
    ),
    (
        Key::StatusManyFound,
        "Grabaciones que necesitan tu atención: {count}; el aviso de la parte superior de la \
         ventana abre el informe, salvo que lo hayas ocultado.",
    ),
    (Key::RecoverySettingsScanSection, "Grabaciones sin terminar"),
    (Key::RecoverySettingsScanNow, "Buscar ahora"),
    (Key::RecoverySettingsScanNowName, "Buscar ahora grabaciones sin terminar"),
    (Key::RecoverySettingsLookedNow, "Se acaba de buscar de nuevo."),
    (Key::RecoverySettingsScanRefused, "No se pudo buscar ahora: {reason}."),
    (Key::RecoverySettingsAtStartup, "Buscar grabaciones sin terminar al iniciar"),
    (Key::RecoverySettingsAtStartupHelp, "Se aplica en el próximo inicio."),
    (Key::RecoverySettingsNotSaved, "No se pudo guardar el ajuste de recuperación: {reason}."),
    (Key::AudioSeveralTracks, "Varias pistas de audio"),
    (
        Key::AudioSeveralTracksCaption,
        "Si se desactiva, una sola pista lleva todos los sonidos. Si se activa, cada pista se \
         graba o se excluye aquí; añade pistas en el panel de conexiones y conéctalas a Grabación.",
    ),
    (
        Key::AudioSeveralTracksKept,
        "Este enrutamiento tiene varias pistas: sus controles siguen visibles.",
    ),
    (
        Key::AudioOutputsRun,
        "Estos ajustes no pueden cambiar durante una grabación o una transmisión: cada una \
         conserva las pistas y la mezcla con las que empezó.",
    ),
    (
        Key::AudioTracksCaption,
        "MP4 y MOV admiten AAC; MP4 y WebM, Opus; MKV admite los cuatro códecs.",
    ),
    (
        Key::AudioStreamCaption,
        "Lo que llevan las transmisiones, salvo que un canal tenga su propia mezcla. Lo usará la \
         próxima transmisión.",
    ),
    (Key::AudioDefaultCaption, "La pista que un reproductor elige primero al abrir una grabación."),
    (Key::AudioNoStreamMix, "No hay ninguna mezcla elegida para las transmisiones."),
    (Key::AudioMono, "Mono"),
    (Key::AudioStereo, "Estéreo"),
    (
        Key::AudioCannotStart,
        "{layout}. Se graba, pero una grabación no puede empezar: {codec} no admite estos canales. \
         Elige otro códec u otros canales.",
    ),
    (
        Key::AudioRateRefused,
        "{layout}, grabada a {kbps}\u{a0}kbit/s, que {codec} no admite: elige una tasa de bits \
         antes de grabar.",
    ),
    (Key::AudioLastTrack, "{layout}, grabada. Las grabaciones llevan al menos una pista."),
    (Key::AudioRecorded, "{layout}, grabada."),
    (Key::AudioNotRecorded, "{layout}, no grabada."),
    (
        Key::AudioPending,
        "Aún sin aplicar: el enrutamiento de audio tiene otro cambio que no es válido ({issue}). \
         Corrígelo en el mezclador de la pestaña Producción.",
    ),
    (Key::AudioPendingBare, "Aún sin aplicar: el enrutamiento de audio no es válido."),
    (Key::AudioEditFailed, "No se pudo cambiar el enrutamiento de audio: {reason}."),
    (Key::AudioRecordedTracks, "Pistas grabadas"),
    (Key::AudioDefaultTrack, "Pista predeterminada"),
    (Key::AudioKbps, "{kbps}\u{a0}kbit/s"),
    (Key::AudioUseKbps, "Usar {kbps}\u{a0}kbit/s"),
    (Key::AudioUseKbpsName, "Usar {kbps}\u{a0}kbit/s para {track}"),
    (Key::AudioRecordName, "Grabar {track}"),
    (Key::AudioBitrateName, "Tasa de bits de {track}"),
    (Key::AudioCodecName, "Códec de {track}"),
    (
        Key::RecordingOpusNote,
        "Grabado en Opus: {tracks}. MOV no lo admite, y algunos editores y reproductores no lo \
         leen en MP4.",
    ),
    (Key::AudioLayoutName, "Canales de {track}"),
    (Key::AudioStreamMix, "Mezcla de transmisión"),
    (Key::AudioStreamsCarry, "Las transmisiones llevan {mix}."),
    (Key::AudioStreamName, "Transmitir {mix}"),
    (Key::AudioRoutingTitle, "Enrutamiento"),
    (
        Key::AudioMonitorFeedsTrack,
        "El bus de escucha {bus} la alimenta: el solo y el fader de escucha cambiarían lo que \
         graba.",
    ),
    (
        Key::AudioMonitorFeedsStream,
        "El bus de escucha {bus} alimenta la mezcla de transmisión: el solo y el fader de escucha \
         cambiarían lo que llevan las transmisiones.",
    ),
    (
        Key::AudioMonitorFeedsVod,
        "El bus de escucha {bus} alimenta la pista VOD: el solo y el fader de escucha cambiarían \
         lo que lleva.",
    ),
    (
        Key::AudioMonitorFeedsChannel,
        "El bus de escucha {bus} alimenta la mezcla propia de un canal: el solo y el fader de \
         escucha cambiarían lo que lleva ese canal.",
    ),
    (
        Key::AudioMonitorFeedsNamedTrack,
        "El bus de escucha {bus} alimenta {track}: el solo y el fader de escucha cambiarían lo que \
         graba.",
    ),
    (Key::MatrixMute, "Silenciar"),
    (Key::MatrixUnmute, "Activar sonido"),
    (Key::MatrixMuteName, "Silenciar el cruce"),
    (Key::MatrixUnmuteName, "Activar el sonido del cruce"),
    (Key::MatrixMuteHint, "M lo silencia o activa su sonido."),
    (Key::UpdateAvailable, "Open Record {version} está disponible."),
    (
        Key::UpdateInstalling,
        "Descargando y comprobando Open Record {version}. Open Record se cierra cuando se inicia \
         el instalador.",
    ),
    (Key::UpdateDidNotStart, "La actualización no empezó: {reason}"),
    (Key::UpdateWhileRecording, "hay una grabación en curso. Detenla y luego actualiza."),
    (Key::UpdateWhileLive, "hay una transmisión en curso. Termínala y luego actualiza."),
    (
        Key::UpdateEndedEarly,
        "el instalador terminó sin reemplazar Open Record. Puede que se rechazara la solicitud de \
         permiso de Windows.",
    ),
    (Key::UpdateUnchecked, "Sin comprobar desde que se inició Open Record."),
    (Key::UpdateChecking, "Buscando una versión más reciente."),
    (Key::UpdateUpToDate, "Open Record está actualizado."),
    (Key::UpdateDownloading, "Descargando y comprobando Open Record {version}."),
    (Key::UpdateCheckFailed, "La búsqueda falló: {reason}"),
    (
        Key::UpdateInstallName,
        if cfg!(target_os = "macos") {
            "Descargar y comprobar la imagen de disco, y luego abrirla"
        } else {
            "Descargar y comprobar el instalador; Open Record se cierra y vuelve a abrirse"
        },
    ),
    (Key::UpdatePageName, "Abrir la página de la versión para descargar la actualización"),
    (Key::UpdateNotesName, "Abrir las notas de la versión"),
    (Key::UpdateWhatsNew, "Novedades"),
    (Key::UpdateHideName, "Ocultar hasta que Open Record vuelva a iniciarse"),
    (Key::UpdateHide, "Ocultar"),
    (Key::UpdateAskTitle, "Open Record {version} está disponible"),
    (Key::UpdateAskInstall, "¿Instalarla ahora? Open Record se cierra y vuelve a abrirse solo."),
    (
        Key::UpdateAskDiskImage,
        "¿Descargarla ahora? Open Record se cierra y abre su imagen de disco: arrastra la versión \
         nueva a Aplicaciones, sobre la antigua.",
    ),
    (
        Key::UpdateAskDownload,
        "Esta copia no puede reemplazarse a sí misma: Sí abre la página desde la que descargar la \
         versión nueva.",
    ),
    (Key::UpdateYesInstall, "Sí, instalar"),
    (Key::UpdateYesDownload, "Sí, abrir la página"),
    (Key::UpdateNo, "No"),
    (Key::UpdateStepDownload, "Descarga"),
    (Key::UpdateDownloadTitle, "Descargando Open Record {version}"),
    (Key::UpdateDownloadHelp, "Después, Open Record se cierra y vuelve a abrirse solo."),
    (
        Key::UpdateDownloadDiskImageHelp,
        "Después, Open Record se cierra. Arrastra la versión nueva a Aplicaciones y ábrela.",
    ),
    (Key::UpdatePercent, "{percent}\u{a0}%"),
    (Key::UpdateFailedTitle, "La actualización no empezó"),
    (
        Key::UpdateProblemUnreachable,
        "No se pudo contactar con GitHub. Comprueba tu conexión a internet y vuelve a intentarlo.",
    ),
    (Key::UpdateProblemBusy, "GitHub pide esperar. Vuelve a intentarlo dentro de una hora."),
    (
        Key::UpdateProblemUnavailable,
        "GitHub no dio lo que se le pidió. Vuelve a intentarlo más tarde.",
    ),
    (
        Key::UpdateProblemCut,
        "la descarga se interrumpió. Comprueba tu conexión a internet y vuelve a intentarlo.",
    ),
    (
        Key::UpdateProblemMismatch,
        "el instalador no es el que se publicó, así que se eliminó. Vuelve a intentarlo o \
         descárgalo desde Novedades.",
    ),
    (
        Key::UpdateProblemNoChecksum,
        "esta versión se publicó sin lo necesario para comprobar su instalador, así que no se \
         descargó nada. Espera a la próxima versión.",
    ),
    (Key::UpdateProblemDiskFull, "el disco está lleno. Libera espacio y vuelve a intentarlo."),
    (
        Key::UpdateProblemNotSaved,
        "no se pudo guardar el instalador en la carpeta temporal. Puede que un antivirus lo \
         retenga: espera un momento y vuelve a intentarlo.",
    ),
    (
        Key::UpdateProblemNotStarted,
        "el instalador no se inició. Puede que un antivirus lo detuviera: vuelve a intentarlo o \
         descárgalo desde Novedades.",
    ),
    (Key::UpdateProblemOther, "pasó algo inesperado. Vuelve a intentarlo más tarde."),
    (
        Key::CameraNameHelp,
        "Las demás aplicaciones muestran la cámara con este nombre. Una cámara activa se reinicia \
         para tomar uno nuevo.",
    ),
    (Key::CameraChecking, "Comprobando la cámara…"),
    (Key::CameraInstalled, "Instalada."),
    (Key::CameraInstalledOn, "Instalada. La cámara está activa."),
    (Key::CameraInstallHint, "Pulsa Cámara virtual en Producción para instalarla."),
    (Key::CameraNoComponent, "Esta versión de Open Record no tiene el componente de cámara."),
    (
        Key::CameraRemoveQuestion,
        "¿Quitar el componente de cámara? Las aplicaciones perderán la cámara y Windows pedirá \
         permiso.",
    ),
    (Key::CameraRemoved, "Se quitó el componente de cámara."),
    (Key::CameraSaved, "Guardado."),
    (Key::CameraRestarted, "Guardado. La cámara se reinició con el nombre nuevo."),
    (Key::CameraNameField, "Nombre de la cámara"),
    (Key::CameraNameSection, "Nombre"),
    (Key::CameraSaving, "Guardando…"),
    (Key::CameraComponent, "Componente"),
    (Key::CameraRemoving, "Quitando…"),
    (Key::CameraRemove, "Quitar el componente de cámara"),
    (Key::CameraKeep, "Conservar"),
    (Key::CameraRemoveConfirm, "Quitar"),
    (Key::VideoNotPixels, "Escribe un número entero de píxeles."),
    (Key::VideoTooSmall, "Usa 128\u{a0}px o más."),
    (Key::VideoTooLarge, "Usa 8192\u{a0}px o menos."),
    (Key::VideoOdd, "Usa un número par: los codificadores de video lo necesitan."),
    (Key::VideoTooManyPixels, "Usa 7680 × 4320 píxeles en total como máximo."),
    (Key::VideoNotWide, "Un lienzo PC es más ancho que alto. Elige un formato para este tamaño."),
    (
        Key::VideoNotTall,
        "Un lienzo móvil es más alto que ancho. Elige un formato para este tamaño.",
    ),
    (
        Key::VideoNotSquare,
        "Un lienzo cuadrado es tan ancho como alto. Elige un formato para este tamaño.",
    ),
    (Key::VideoNotARate, "Escribe un valor como 30, 59.94 o 30000/1001."),
    (Key::VideoRateOutOfRange, "Usa de 1 a 240 fotogramas por segundo."),
    (Key::VideoRateDenominator, "Usa una fracción sobre 1001 o menos."),
    (Key::VideoSizeHelp, "De 128 a 8192\u{a0}px, par."),
    (Key::VideoRateHelp, "Fotogramas por segundo, por ejemplo 30 o 59.94."),
    (Key::VideoReading, "Leyendo los lienzos…"),
    (
        Key::VideoCanvasesDrawnSmall,
        "Se usarán en la próxima grabación o transmisión. El codificador por software de este \
         equipo los reduce: 640×360 para un lienzo de 1920×1080, 30\u{a0}fotogramas por segundo \
         como máximo.",
    ),
    (Key::VideoCanvasesDrawn, "Se usarán en la próxima grabación o transmisión."),
    (
        Key::VideoCanvasesNotDrawn,
        "Este equipo usa el codificador por software: captura la pantalla principal y no dibuja \
         estos lienzos.",
    ),
    (
        Key::VideoUsedAtStart,
        "La grabación y la transmisión dibujan estos lienzos, leídos cada vez que empiezan; sin \
         codificador H.264, el codificador AV1 por software los recibe reducidos.",
    ),
    (Key::VideoPcOnly, "Solo PC"),
    (Key::VideoMobileOnly, "Solo móvil"),
    (Key::VideoDual, "PC y móvil"),
    (Key::VideoCustom, "Personalizado"),
    (Key::VideoCustomSize, "Tamaño personalizado"),
    (Key::VideoSummary, "{width} × {height}, {shape}, {rate}\u{a0}fps"),
    (Key::VideoSummaryCustom, "{width} × {height}, tamaño personalizado, {rate}\u{a0}fps"),
    (Key::VideoTooMany, "Un perfil tiene {count} lienzos como máximo."),
    (Key::VideoNoneEnabled, "Al menos un lienzo sigue activo."),
    (Key::VideoEmpty, "Hace falta al menos un lienzo."),
    (Key::VideoCanvasName, "Lienzo {number}"),
    (Key::VideoCanvas, "Lienzo"),
    (Key::VideoSaved, "Guardado."),
    (Key::VideoNotSaved, "No se pudieron guardar los lienzos: {reason}."),
    (Key::VideoWidthName, "Ancho de {name} en píxeles"),
    (Key::VideoHeightName, "Alto de {name} en píxeles"),
    (Key::VideoRateName, "Fotogramas por segundo de {name}"),
    (Key::VideoColourChoice, "Color"),
    (Key::VideoShapeChoice, "Formato"),
    (Key::VideoColourName, "Color de {name}"),
    (Key::VideoRec709, "Rec. 709"),
    (Key::VideoRec709Full, "Rec. 709, rango completo"),
    (Key::VideoRec601, "Rec. 601"),
    (Key::VideoRec601Full, "Rec. 601, rango completo"),
    (Key::VideoCanvases, "Lienzos"),
    (Key::VideoAdd, "Añadir lienzo"),
    (Key::VideoUseDefaults, "Usar predeterminados"),
    (Key::VideoCustomCaption, "Activa los lienzos uno a uno, añádelos o quítalos."),
    (Key::VideoSetupCaption, "Qué lienzos funcionan. Un lienzo desactivado conserva sus ajustes."),
    (Key::VideoApply, "Aplicar"),
    (Key::VideoWidth, "Ancho"),
    (Key::VideoHeight, "Alto"),
    (Key::VideoRate, "Fotogramas por segundo"),
    (Key::VideoOnName, "{name} activado"),
    (Key::VideoRemove, "Quitar"),
];
