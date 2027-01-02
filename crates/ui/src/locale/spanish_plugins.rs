//! The Spanish texts of `english_plugins.rs`.

use super::Key;

/// The keys of the Plugins page with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CategoryPlugins, "Plugins"),
    (
        Key::CategoryPluginsSummary,
        "Los plugins instalados, lo que pueden hacer y si están en marcha.",
    ),
    (
        Key::PluginsUnavailable,
        "No se pueden usar plugins: no se pudo abrir o leer la carpeta data, en tu carpeta de \
         ajustes. Open Record lo intentará de nuevo la próxima vez que se inicie.",
    ),
    (Key::PluginsInstalled, "Plugins instalados"),
    (Key::PluginsReading, "Leyendo los plugins instalados…"),
    (Key::PluginsNone, "No hay ningún plugin instalado."),
    (Key::PluginsNotRead, "No se pudieron leer los plugins instalados en la carpeta de plugins."),
    (Key::PluginsBy, "De {publisher}, versión {version}"),
    (Key::PluginsRunsAsProgram, "Se ejecuta como un programa en este equipo, con tus permisos."),
    (Key::PluginsRunsSandboxed, "Se ejecuta en un entorno aislado dentro de Open Record."),
    (
        Key::PluginsRunsAsScript,
        "Un script. Se ejecuta en un entorno aislado, solo con los permisos de abajo.",
    ),
    (Key::PluginsRunsOnTheCard, "Se ejecuta en tu tarjeta gráfica, comprobado por Open Record"),
    (Key::PluginsRollback, "Se conserva la versión {version} para poder volver a ella."),
    (Key::PluginsPermissions, "Permisos"),
    (Key::PluginsNoPermissions, "Ningún permiso."),
    (Key::PluginsStateOff, "Desactivado"),
    (Key::PluginsStateNotStarted, "Activado, se iniciará en el próximo inicio normal"),
    (Key::PluginsStateStarting, "Iniciando"),
    (Key::PluginsStateRunning, "En marcha"),
    (
        Key::PluginsStateFaulted,
        "Detenido, se reiniciará pronto ({faults} {faults:parada|paradas} en 10 minutos)",
    ),
    (Key::PluginsStateQuarantined, "Desactivado tras detenerse 4 veces en 10 minutos"),
    (Key::PluginsSizeBytes, "{count} {count:byte|bytes}"),
    (Key::PluginsSizeKib, "{count}\u{a0}KiB"),
    (Key::PluginsSizeMib, "{count}\u{a0}MiB"),
    (Key::PluginsSizeGib, "{count}\u{a0}GiB"),
    (Key::PluginsConsentReadScenes, "Ver tus escenas y cuál está en emisión"),
    (Key::PluginsConsentSwitchScenes, "Cambiar la escena en emisión"),
    (
        Key::PluginsConsentReadOutputState,
        "Ver si estás grabando o transmitiendo, y sus estadísticas",
    ),
    (Key::PluginsConsentControlOutputs, "Iniciar y detener tus grabaciones y transmisiones"),
    (Key::PluginsConsentReadChat, "Leer los mensajes de tu chat"),
    (Key::PluginsConsentSendChat, "Enviar mensajes al chat en tu nombre"),
    (Key::PluginsConsentNotify, "Mostrar notificaciones"),
    (Key::PluginsConsentStorage, "Guardar hasta {size} de datos propios"),
    (Key::PluginsConsentVideoSource, "Ofrecer una fuente de video"),
    (Key::PluginsConsentAudioSource, "Ofrecer una fuente de audio"),
    (Key::PluginsConsentAudioEffect, "Procesar el sonido de una pista de audio"),
    (Key::PluginsConsentVideoFilter, "Procesar el video de una fuente"),
    (
        Key::PluginsConsentStreamOutput,
        "Recibir tu transmisión en vivo, imagen y sonido, y enviarla a otro sitio",
    ),
    (Key::PluginsConsentReadViewers, "Ver cuántas personas ven tus transmisiones"),
    (
        Key::PluginsConsentGpuFilter,
        "Cambiar la imagen de una fuente en tu tarjeta gráfica, sin verla",
    ),
    (
        Key::PluginsConsentAudioAnalysis,
        "Conocer el nivel, las frecuencias y la forma de onda de tus sonidos, hasta 60 veces por \
         segundo. Así sabe cuándo habla alguien, y un plugin que lo guardara todo podría \
         reconstruir una copia aproximada del sonido.",
    ),
    (
        Key::PluginsConsentRunsAsProgram,
        "Este plugin se ejecuta como un programa en este equipo, con tus permisos. Puede leer y \
         cambiar tus archivos y usar la red. Instálalo solo si confías en su editor.",
    ),
    (
        Key::PluginsConsentRunsSandboxed,
        "Este plugin se ejecuta en un entorno aislado: solo puede hacer lo que se indica arriba. \
         No puede leer tus archivos ni usar la red.",
    ),
    (Key::PluginsConsentCheckBox, "Lo entiendo y quiero permitirlo"),
    (Key::PluginsTurnOn, "Activar…"),
    (Key::PluginsTurnOff, "Desactivar"),
    (Key::PluginsTurningOn, "Activando…"),
    (Key::PluginsTurningOff, "Desactivando…"),
    (Key::PluginsConsentTitle, "¿Permitir que {name} se ejecute?"),
    (Key::PluginsConsentIntro, "{name}, de {publisher}, podrá:"),
    (Key::PluginsConsentNothing, "No pide ningún permiso."),
    (Key::PluginsConsentAllow, "Permitir y activar"),
    (Key::PluginsConsentCancel, "Cancelar"),
    (Key::PluginsNotTurnedOn, "No se pudo activar {name}: {reason}"),
    (Key::PluginsNotTurnedOff, "No se pudo desactivar {name}: {reason}"),
    (Key::PluginsWhyUntrusted, "su paquete no está firmado con una clave en la que confíes."),
    (Key::PluginsWhyDamaged, "sus archivos cambiaron desde que se instaló."),
    (Key::PluginsWhyInvalid, "no es un plugin de Open Record válido."),
    (Key::PluginsWhyIncompatible, "necesita otra versión de Open Record."),
    (Key::PluginsWhyWrongSystem, "no funciona en este sistema."),
    (
        Key::PluginsWhyNotGranted,
        "necesita permisos que no concediste para esta versión. Instálalo de nuevo desde su \
         archivo para concederlos.",
    ),
    (Key::PluginsWhyNotInstalled, "ya no está instalado."),
    (Key::PluginsWhyStorage, "no se pudo leer o escribir la carpeta de plugins."),
    (
        Key::PluginsWhyNoScriptHost,
        "falta el programa que ejecuta los scripts. Instala Open Record de nuevo.",
    ),
    (Key::PluginsNoticeStopped, "{name} se detuvo de forma inesperada"),
    (Key::PluginsNoticeStoppedBody, "Open Record lo reiniciará en un momento."),
    (
        Key::PluginsNoticeStoppedWhy,
        "El plugin informó de este error: {reason}\nOpen Record lo reiniciará en un momento.",
    ),
    (Key::PluginsNoticeTurnedOff, "{name} se desactivó"),
    (
        Key::PluginsNoticeTurnedOffBody,
        "Se detuvo 4 veces en 10 minutos. Vuelve a activarlo en Ajustes > Plugins.",
    ),
    (
        Key::PluginsNoticeTurnedOffWhy,
        "Se detuvo 4 veces en 10 minutos con este error: {reason}\nVuelve a activarlo en Ajustes > \
         Plugins.",
    ),
    (Key::PluginsNoticeNotStarted, "No se pudo iniciar {name}"),
    (Key::PluginsNoticeNotStartedBody, "Se desactivó: {reason}"),
    (Key::PluginsWhyUnsigned, "no está firmado, así que nadie responde por sus archivos."),
    (Key::PluginsWhyRevoked, "el registro retiró esta versión."),
    (
        Key::PluginsWhyNewerFormat,
        "su paquete está en un formato más nuevo, que necesita una versión más reciente de Open \
         Record.",
    ),
    (Key::PluginsInstallTitle, "Instalar un plugin"),
    (
        Key::PluginsInstallBody,
        "Elige un archivo .orplugin, u openrecord-plugin.json en la carpeta del plugin. Verás lo \
         que pide antes de instalarlo.",
    ),
    (
        Key::PluginsInstallNoTrust,
        "Aún no confías en ningún editor: se te avisa antes de instalar cualquier plugin. Para \
         confiar en uno, añade su clave a plugin-trust.json en tu carpeta de plugins y reinicia la \
         aplicación.",
    ),
    (
        Key::PluginsTrustUnreadable,
        "No se pudo leer el archivo plugin-trust.json, en tu carpeta de plugins, así que no se \
         confía en nadie y se rechazan todos los plugins. Corrige el archivo y vuelve a abrir Open \
         Record. Cada clave tiene 64 dígitos hexadecimales en minúsculas y aparece una sola vez.",
    ),
    (Key::MarketplaceTrustUnreadable, "No se pudo leer la lista de editores en los que confías"),
    (Key::PluginsInstallButton, "Instalar desde un archivo…"),
    (Key::PluginsOpenFolder, "Abrir la carpeta de plugins"),
    (Key::PluginsInstallPick, "Comprobar"),
    (Key::PluginsInstallChecking, "Comprobando el plugin…"),
    (Key::PluginsInstalling, "Instalando…"),
    (
        Key::PluginsInstallNoDialog,
        "No se instaló nada: el cuadro de diálogo de archivos no se abrió.",
    ),
    (Key::PluginsReviewNew, "¿Instalar {name}?"),
    (Key::PluginsReviewUpdate, "¿Actualizar {name} de la versión {from} a la {version}?"),
    (Key::PluginsReviewRepair, "¿Instalar de nuevo {name} {version}?"),
    (Key::PluginsReviewOlder, "¿Reemplazar {name} {from} por la versión {version}, más antigua?"),
    (Key::PluginsReviewIdentifier, "Identificador: {id}"),
    (
        Key::PluginsReviewSignedByPublisher,
        "Firmado con una clave en la que confías, a nombre de {signer}.",
    ),
    (Key::PluginsReviewSignedRegistry, "Firmado e incluido en el registro."),
    (Key::PluginsReviewUnsigned, "Sin firmar: nadie responde por él."),
    (Key::PluginsReviewUnknownKey, "Firmado con una clave desconocida: nadie responde por él."),
    (
        Key::PluginsReviewUnvouched,
        "Nadie ha comprobado este plugin, y podría ser dañino. Instálalo solo si sabes de dónde \
         viene.",
    ),
    (Key::PluginsReviewUnvouchedBox, "Entiendo el riesgo y quiero instalarlo"),
    (Key::PluginsReviewAdded, "{permission} (nuevo)"),
    (Key::PluginsReviewStaysOff, "Se instala desactivado. Lo activas en la lista de abajo."),
    (Key::PluginsStoppedFirst, "Está activado: primero se detiene y luego se reinicia."),
    (Key::PluginsReviewAllow, "Permitir e instalar"),
    (Key::PluginsDoneInstalled, "{name} {version} está instalado."),
    (Key::PluginsDoneInstalledOn, "{name} {version} está instalado y se reinicia."),
    (Key::PluginsNotInstalled, "No se instaló nada: {reason}"),
    (
        Key::PluginsNotInstalledOther,
        "No se instaló nada: este archivo es de {other}, no de {name}.",
    ),
    (
        Key::PluginsWhyPackageUntrusted,
        "su firma no corresponde a sus archivos, o el registro asigna su identificador a otro \
         editor.",
    ),
    (
        Key::PluginsWhyPackageDamaged,
        "uno de sus archivos falta, se añadió o se cambió después de la firma.",
    ),
    (
        Key::PluginsWhyPackageInvalid,
        "no es un plugin de Open Record. Elige un archivo cuyo nombre termine en .orplugin, u \
         openrecord-plugin.json en la carpeta del plugin.",
    ),
    (Key::PluginsUpdateButton, "Actualizar desde un archivo…"),
    (Key::PluginsRollBackButton, "Volver a {version}…"),
    (Key::PluginsRollBackTitle, "¿Volver a {name} {version}?"),
    (
        Key::PluginsRollBackBody,
        "Se quita la versión {current}. Si la versión {version} necesita un permiso que la \
         {current} no pedía, el plugin queda desactivado.",
    ),
    (Key::PluginsRollBackConfirm, "Volver"),
    (Key::PluginsRollingBack, "Volviendo…"),
    (Key::PluginsDoneRolledBack, "{name} volvió a la versión {version}."),
    (
        Key::PluginsRolledBackOff,
        "{name} volvió a su versión anterior y queda desactivado: necesita un permiso que la \
         versión quitada no pedía. Instálalo desde su archivo para concederlo.",
    ),
    (Key::PluginsNotRolledBack, "{name} no pudo volver a la versión anterior: {reason}"),
    (
        Key::PluginsFilesUnreadable,
        "{id} está instalado, pero no se pueden leer sus archivos. Instálalo de nuevo desde su \
         archivo o desinstálalo.",
    ),
    (Key::PluginsUninstallButton, "Desinstalar…"),
    (Key::PluginsUninstallTitle, "¿Desinstalar {name}?"),
    (
        Key::PluginsUninstallBody,
        "Sus archivos se quitan de la carpeta de plugins. La carpeta desde la que lo instalaste no \
         se toca.",
    ),
    (Key::PluginsUninstallStops, "Está activado: primero se detiene."),
    (Key::PluginsUninstallData, "Eliminar también los datos que guardó"),
    (Key::PluginsUninstallConfirm, "Desinstalar"),
    (Key::PluginsUninstalling, "Desinstalando…"),
    (Key::PluginsDoneUninstalled, "{name} se desinstaló. Los datos que guardó se conservan."),
    (Key::PluginsDoneUninstalledData, "{name} se desinstaló y se eliminaron los datos que guardó."),
    (Key::PluginsNotUninstalled, "No se pudo quitar {name} por completo: {reason}"),
    (Key::PluginsNewsTitle, "Novedades de tu registro"),
    (
        Key::PluginsNewsNone,
        "La última lista leída no trae actualizaciones para tus plugins ni retira ninguno.",
    ),
    (Key::PluginsNewsUpdate, "{name} {version} está disponible. Tienes la versión {from}."),
    (
        Key::PluginsNewsWithdrawn,
        "El registro retiró {name} {version}. Open Record lo desactivó, y esta versión ya no se \
         puede activar.",
    ),
    (Key::PluginsNewsCheck, "Buscar actualizaciones"),
    (
        Key::SearchWordsPlugins,
        "Plugins, complementos, extensiones, permisos, editor, instalar, actualizar, volver atrás, \
         desinstalar",
    ),
];
