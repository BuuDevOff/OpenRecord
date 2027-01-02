//! The Spanish texts of `english_backup.rs`.

use super::Key;

/// The keys of the settings backup with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::BackupTitle, "Copia de seguridad de los ajustes"),
    (
        Key::BackupIntro,
        "Exportar guarda tus ajustes en un solo archivo que puedes importar aquí o en otro equipo. \
         La importación y el restablecimiento se aplican la próxima vez que se inicie Open Record, \
         y se conserva una copia de cada archivo reemplazado junto a él.",
    ),
    (
        Key::BackupImportQuestion,
        "¿Importar estos ajustes? Se aplicarán la próxima vez que se inicie Open Record.",
    ),
    (
        Key::BackupResetQuestion,
        "¿Restablecer todos los ajustes la próxima vez que se inicie Open Record? Se conserva una \
         copia de cada archivo de ajustes junto a él, y las claves de transmisión de tus destinos \
         se eliminan del almacén de credenciales.",
    ),
    (Key::BackupExportFailed, "No se pudieron exportar los ajustes. {why}"),
    (Key::BackupImportFailed, "No se pudieron importar los ajustes. {why}"),
    (Key::BackupResetFailed, "No se pudieron restablecer los ajustes. {why}"),
    (
        Key::BackupCancelFailed,
        "No se pudo cancelar el cambio pendiente para el próximo inicio. {why}",
    ),
    (Key::BackupNoDialog, "El cuadro de diálogo de archivos no se abrió."),
    (Key::BackupListLast, "{first} y {last}"),
    (Key::BackupPreferences, "preferencias"),
    (Key::BackupWorkspace, "disposición de Producción"),
    (Key::BackupScenes, "escenas"),
    (Key::BackupCollections, "colecciones de escenas"),
    (Key::BackupAudio, "enrutamiento de audio"),
    (Key::BackupDestinations, "destinos"),
    (
        Key::BackupSecrets,
        "Las claves de transmisión, los tokens de inicio de sesión y las frases de contraseña SRT \
         nunca se incluyen: se quedan en el almacén de credenciales de este equipo. Tampoco se \
         incluyen los plugins ni los registros de inicio de sesión que añadiste. Las direcciones \
         de las fuentes de navegador, de las transmisiones de red y de los sonidos de la red se \
         incluyen tal como se escribieron, con los tokens privados que contengan: comparte el \
         archivo con cuidado.",
    ),
    (Key::BackupExported, "Ajustes exportados: {files}."),
    (Key::BackupExportedNoKeys, "Los destinos están incluidos sin sus claves de transmisión."),
    (Key::BackupLeftOut, "Se omitieron porque esta versión no puede leerlos: {files}."),
    (
        Key::BackupReplaces,
        "Se reemplazan: {files}; se conserva una copia de los archivos actuales.",
    ),
    (Key::BackupAdds, "Se añaden: {files}."),
    (Key::BackupLeaves, "Quedan sin cambios: {files}."),
    (
        Key::BackupOneKeyless,
        "1\u{a0}destino llega sin su clave de transmisión: en el equipo desde el que se exportó, \
         la clave se recupera salvo si el destino cambió después; en otro equipo, vuelve a \
         añadirla.",
    ),
    (
        Key::BackupManyKeyless,
        "{count}\u{a0}destinos llegan sin sus claves de transmisión: en el equipo desde el que se \
         exportaron, se recuperan las claves de los que no cambiaron después; en otro equipo, \
         vuelve a añadir cada clave.",
    ),
    (
        Key::BackupOneKeyDeleted,
        "1 de tus destinos es distinto o falta en este archivo: su clave de transmisión y su \
         inicio de sesión guardados se eliminan de este equipo.",
    ),
    (
        Key::BackupManyKeysDeleted,
        "{count} de tus destinos son distintos o faltan en este archivo: sus claves de transmisión \
         e inicios de sesión guardados se eliminan de este equipo.",
    ),
    (
        Key::BackupImportWaiting,
        "Hay una importación pendiente ({files}): se aplicará la próxima vez que se inicie Open \
         Record.",
    ),
    (
        Key::BackupResetWaiting,
        "Hay un restablecimiento pendiente: los ajustes vuelven a sus valores predeterminados la \
         próxima vez que se inicie Open Record.",
    ),
    (Key::BackupCancelled, "Cancelado: nada cambiará en el próximo inicio."),
    (Key::BackupImport, "Importar"),
    (Key::BackupExporting, "Exportando…"),
    (Key::BackupExport, "Exportar ajustes…"),
    (Key::BackupChecking, "Comprobando…"),
    (Key::BackupImportSettings, "Importar ajustes…"),
    (Key::BackupResetting, "Restableciendo…"),
    (Key::BackupResetAsk, "Restablecer valores…"),
    (Key::BackupCancelImport, "Cancelar la importación"),
    (Key::BackupCancelReset, "Cancelar el restablecimiento"),
    (Key::BackupReset, "Restablecer"),
    (Key::BackupCancel, "Cancelar"),
    (
        Key::BackupWhyUnavailable,
        "La copia de seguridad de los ajustes no está disponible en esta versión.",
    ),
    (Key::BackupWhyUnreadable, "No se pudo leer el archivo."),
    (Key::BackupWhyNotArchive, "Este archivo no es una copia de ajustes de Open Record."),
    (
        Key::BackupWhyTooLarge,
        "Este archivo supera los {max}\u{a0}MiB, así que no es una copia de ajustes que esta \
         versión pueda leer.",
    ),
    (
        Key::BackupWhyNewer,
        "Esta copia se creó con una versión más reciente de Open Record (formato {found}; esta \
         versión lee el formato {supported}). Actualiza Open Record para importarla.",
    ),
    (Key::BackupWhyDamaged, "Esta copia de ajustes está dañada."),
    (Key::BackupWhyEmpty, "Esta copia no contiene ajustes."),
    (
        Key::BackupWhyNewerFile,
        "Una versión más reciente de Open Record guardó una parte de esta copia: {file}. Actualiza \
         Open Record para importarla.",
    ),
    (
        Key::BackupWhyUnsupportedFile,
        "Una parte de esta copia está en un formato que esta versión no lee: {file}.",
    ),
    (Key::BackupWhyDamagedFile, "Una parte de esta copia está dañada: {file}."),
    (Key::BackupWhyNothing, "Aún no hay ajustes guardados que exportar."),
    (Key::BackupWhySettings, "No se pudo leer la carpeta de ajustes."),
    (Key::BackupWhyInside, "Para la copia, elige una carpeta fuera de la carpeta de ajustes."),
    (Key::BackupWhyUnwritable, "No se pudo escribir el archivo."),
];
