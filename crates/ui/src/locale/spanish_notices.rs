//! The Spanish texts of `english_notices.rs`.

use super::Key;

/// The keys of system notifications with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::NoticeCentre, "Notificaciones"),
    (Key::NoticeCentreOneNew, "Notificaciones, 1 nueva"),
    (Key::NoticeCentreManyNew, "Notificaciones, {count} nuevas"),
    (Key::NoticeCentreOpens, "Abre las notificaciones de lo que pasa en segundo plano. {keys}."),
    (Key::NoticeHide, "Ocultar"),
    (Key::NoticeDismiss, "Descartar"),
    (Key::NoticeCopyDetails, "Copiar detalles"),
    (Key::NoticeCopied, "Copiado"),
    (Key::NoticeClearAll, "Borrar todo"),
    (Key::NoticeCentreClose, "Cerrar las notificaciones"),
    (Key::NoticeCentreEmpty, "Nada nuevo. Lo que pasa en segundo plano aparece aquí."),
    (Key::SystemNoticeReplaySaved, "Repetición guardada"),
    (Key::SystemNoticeReplaySavedBody, "Está en la carpeta de grabaciones."),
    (Key::SystemNoticeReplayFailed, "Repetición no guardada"),
    (Key::SystemNoticeReplayFailedBody, "Open Record explica por qué en su ventana."),
    (Key::SystemNoticeRemuxDone, "Grabación convertida"),
    (Key::SystemNoticeRemuxDoneBody, "La copia convertida está en la biblioteca de grabaciones."),
    (Key::SystemNoticeRemuxFailed, "Grabación no convertida"),
    (
        Key::SystemNoticeRemuxFailedBody,
        "La grabación se conserva como estaba. Conviértela en la Biblioteca para ver por qué.",
    ),
    (Key::SystemNoticeTitleNotSet, "Título de la transmisión sin definir"),
    (
        Key::SystemNoticeTitleNotSetBody,
        "La transmisión sigue. Vuelve a conectar la cuenta en Ajustes > Cuentas o define el título \
         en la plataforma.",
    ),
    (
        Key::SystemNoticeTitleNoBroadcastBody,
        "La transmisión sigue. La cuenta no tiene una única emisión abierta: define el título en \
         la plataforma.",
    ),
    (Key::NotifyBroadcastNotOpened, "No se abrió ninguna emisión: {channel} ({platform})"),
    (Key::NotifyBroadcastNotOpenedOn, "No se abrió ninguna emisión en {platform}"),
    (Key::SystemNoticeBroadcastNotOpened, "No se abrió ninguna emisión"),
    (
        Key::SystemNoticeBroadcastNotOpenedBody,
        "La transmisión se envía, pero quizá aún no se vea: abre una emisión en la plataforma.",
    ),
    (
        Key::SystemNoticeTitleRefusedBody,
        "La transmisión sigue. La plataforma rechazó el título o la categoría: revísalos en \
         Ajustes.",
    ),
    (
        Key::SystemNoticeTitleUnreachableBody,
        "La transmisión sigue. La plataforma no respondió: define el título en la plataforma.",
    ),
    (Key::SystemNoticeChannelDropped, "Un canal en vivo se cayó"),
    (
        Key::SystemNoticeChannelDroppedBody,
        "Open Record lo está reconectando o lo detuvo. Su notificación explica por qué.",
    ),
    (Key::SystemNoticeLowSpace, "Grabación detenida: el disco está casi lleno"),
    (Key::SystemNoticeLowSpaceBody, "Libera espacio en el disco antes de volver a grabar."),
    (Key::SystemNoticeRecordingEnded, "La grabación se detuvo sola"),
    (
        Key::SystemNoticeRecordingWriteBody,
        "No se pudo escribir su archivo. Revisa la carpeta de grabaciones y su disco, y vuelve a \
         grabar.",
    ),
    (
        Key::SystemNoticeRecordingStalledBody,
        "Su disco dejó de aceptar datos. La transmisión sigue. Graba en un disco más rápido.",
    ),
    (
        Key::SystemNoticeRecordingPipelineBody,
        "La captura o el codificador se detuvo. Lo grabado se conserva. Pulsa Grabar para \
         continuar.",
    ),
    (Key::SystemNoticeSettingsAside, "No se pudieron leer tus ajustes"),
    (
        Key::SystemNoticeSettingsAsideBody,
        "Se aplican los predeterminados. Vuelve a elegir tu carpeta de grabaciones en Ajustes. El \
         archivo anterior se conserva.",
    ),
    (Key::SystemNoticeChannelsAside, "No se pudieron leer tus canales"),
    (
        Key::SystemNoticeChannelsAsideBody,
        "La lista está vacía. Vuelve a añadir tus canales en Ajustes, Destinos. El archivo \
         anterior se conserva.",
    ),
    (Key::SystemNoticeInputMissing, "Falta un dispositivo de sonido"),
    (
        Key::SystemNoticeInputMissingBody,
        "La grabación o la transmisión sigue sin él. Vuelve a conectarlo o revisa Ajustes, Audio.",
    ),
    (Key::SystemNoticeInputBack, "Volvió un dispositivo de sonido"),
    (
        Key::SystemNoticeInputBackBody,
        "Se vuelve a grabar o a transmitir. Lo que faltó queda en silencio.",
    ),
    (Key::SystemNoticeNoSound, "Grabación o transmisión sin sonido"),
    (
        Key::SystemNoticeNoSoundBody,
        "La imagen sigue sola. Detén, revisa Ajustes, Audio, y vuelve a empezar.",
    ),
    (Key::SystemNoticeNothingHeard, "Aún no se oye nada"),
    (Key::SystemNoticeNothingHeardBody, "La grabación o la transmisión sigue en silencio. Si esperas sonido, revisa Ajustes, Audio."),
    (Key::NotifyInputMissing, "Sin sonido de {input}"),
    (Key::NotifyInputBack, "Volvió el sonido de {input}"),
    (Key::SystemNoticeAudioAside, "No se pudieron leer tus ajustes de audio"),
    (
        Key::SystemNoticeAudioAsideBody,
        "Se aplican las pistas y entradas predeterminadas. Define las tuyas en Ajustes, Audio. El \
         archivo anterior se conserva.",
    ),
    (Key::SettingsNewsNewer, "Tus ajustes son de una versión más reciente"),
    (
        Key::SettingsNewsNewerBody,
        "Lo que cambies ahora se pierde al salir. Actualiza Open Record para recuperar tus \
         ajustes.",
    ),
    (Key::SettingsNewsNotOpened, "No se pudieron abrir tus ajustes"),
    (
        Key::SettingsNewsNotOpenedBody,
        "Lo que cambies ahora se pierde al salir. Sal, espera un momento y vuelve a abrir Open \
         Record.",
    ),
    (Key::SettingsNewsScenes, "No se pudieron abrir tus escenas"),
    (
        Key::SettingsNewsScenesBody,
        "Siguen en el menú de colecciones. Si son de un Open Record más reciente, actualízalo para \
         recuperarlas.",
    ),
    (Key::SettingsNewsImported, "Ajustes importados"),
    (
        Key::SettingsNewsImportedBody,
        "Revisa las carpetas, los dispositivos y las claves de transmisión. Se conservan los \
         archivos reemplazados.",
    ),
    (Key::SettingsNewsReset, "Ajustes restablecidos"),
    (
        Key::SettingsNewsResetBody,
        "Vuelven a aplicarse los predeterminados. Se conservan los archivos reemplazados.",
    ),
    (
        Key::SettingsNewsKeysLeftBody,
        "No se pudieron eliminar algunas claves de transmisión. Elimínalas en el almacén de \
         credenciales del sistema.",
    ),
    (Key::SettingsNewsUnchanged, "Tus ajustes no cambiaron"),
    (
        Key::SettingsNewsUnreadableBody,
        "La importación o el restablecimiento pendiente está dañado. Repítelo en Ajustes, \
         Avanzado.",
    ),
    (
        Key::SettingsNewsPreparedNewerBody,
        "Una versión más reciente preparó el cambio pendiente. Actualiza Open Record para \
         aplicarlo.",
    ),
    (
        Key::SettingsNewsWaitsBody,
        "No se pudo aplicar el cambio pendiente. Open Record lo intentará de nuevo en el próximo \
         inicio.",
    ),
    (Key::HotkeyOpensNotifications, "{keys} abre y cierra las notificaciones. Elige otras teclas."),
    (Key::SystemNoticeDelayClip, "Contenido no visto guardado"),
    (
        Key::SystemNoticeDelayClipBody,
        "Lo que no vieron los espectadores de la transmisión retrasada está en la carpeta de \
         grabaciones.",
    ),
    (Key::SystemNoticeDelayClipFailed, "Contenido no visto sin guardar"),
    (
        Key::SystemNoticeDelayClipFailedBody,
        "No se pudo escribir. Revisa la carpeta de grabaciones y el espacio libre del disco.",
    ),
    (Key::SystemNoticeClipsNear, "Los clips se acercan a su límite"),
    (
        Key::SystemNoticeClipsNearBody,
        "Los próximos moverán los más antiguos a la Papelera de reciclaje, salvo los favoritos. El \
         límite está en Ajustes.",
    ),
    (Key::SystemNoticeClipsRemoved, "Clips más antiguos movidos"),
    (
        Key::SystemNoticeClipsRemovedBody,
        "Los clips superaban su límite. Los más antiguos están en la Papelera de reciclaje.",
    ),
    (Key::SystemNoticeClipsNotRemoved, "Los clips superan su límite"),
    (
        Key::SystemNoticeClipsNotRemovedBody,
        "No se pudo mover ninguno a la Papelera de reciclaje. Elimina algunos en la Biblioteca o \
         cambia el límite.",
    ),
    (Key::NotifyTitleNotSet, "Título sin definir: {channel} ({platform})"),
    (Key::NotifyTitleNotSetOn, "Título sin definir en {platform}"),
    (Key::GeneralNotifications, "Notificaciones"),
    (Key::GeneralSystemNotices, "Mostrar notificaciones del sistema"),
    (
        Key::GeneralSystemNoticesName,
        "Mostrar notificaciones del sistema cuando Open Record no está delante",
    ),
    (
        Key::GeneralSystemNoticesHelp,
        "Una repetición guardada, un canal que se cae, un dispositivo que falta o una grabación \
         que se detuvo, cuando Open Record está en segundo plano.",
    ),
    (
        Key::GeneralSystemNoticesUnavailable,
        "Esta copia no puede mostrar notificaciones del sistema: no se instaló con el instalador \
         de Open Record, o las notificaciones están desactivadas en la configuración del sistema. \
         Solo aparecen en la ventana.",
    ),
    (Key::GeneralSystemNoticesNotSaved, "No se pudo guardar el ajuste de notificaciones: {reason}"),
    (
        Key::GeneralSystemNoticesRefused,
        "Las notificaciones de Open Record están desactivadas en la configuración del sistema: \
         solo aparecen en la ventana.",
    ),
    (Key::GeneralSystemNoticesOpen, "Abrir la configuración del sistema"),
];
