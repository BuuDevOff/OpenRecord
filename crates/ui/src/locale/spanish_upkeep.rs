//! The Spanish texts of `english_upkeep.rs`.

use super::Key;

/// The keys of these sections with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CopiesSection, "Carpeta de las copias reparadas"),
    (
        Key::CopiesHelp,
        "Las reparaciones escriben su copia ahí. El original nunca se modifica.",
    ),
    (Key::CopiesReading, "Leyendo la carpeta."),
    (Key::CopiesBeside, "Las copias van junto a su grabación."),
    (
        Key::CopiesGone,
        "Carpeta inaccesible: las copias van junto a su grabación.",
    ),
    (Key::CopiesChoose, "Elegir carpeta"),
    (Key::CopiesReset, "Junto a cada grabación"),
    (
        Key::CopiesNotSaved,
        "No se pudo guardar la elección: {reason}.",
    ),
    (Key::CopiesNotRead, "No se pudo leer la carpeta: {reason}."),
    (
        Key::CopiesUnavailable,
        "En esta versión no se puede elegir una carpeta para las copias reparadas.",
    ),
    (Key::ReserveSection, "Reserva de emergencia"),
    (Key::ReserveLabel, "Tamaño, en MiB"),
    (
        Key::ReserveHelp,
        "De {min} a {max}. Se deja libre mientras grabas, para que un disco lleno aún tenga sitio \
         para terminar el archivo.",
    ),
    (
        Key::ReserveSaved,
        "Guardado. La próxima grabación lo usará.",
    ),
    (
        Key::ReserveNotSaved,
        "No se pudo guardar el tamaño: {reason}.",
    ),
    (Key::NumberWhole, "Escribe un número entero."),
    (Key::NumberBounds, "Elige un número de {min} a {max}."),
    (Key::CrashSection, "Registros de cierres inesperados"),
    (
        Key::CrashHelp,
        "Se guardan en este equipo. Puedes leerlos o eliminarlos.",
    ),
    (Key::CrashNone, "No hay ningún registro guardado."),
    (
        Key::CrashCount,
        "Registros de cierres inesperados guardados: {count} ({size}).",
    ),
    (Key::CrashOpen, "Abrir carpeta"),
    (Key::CrashDelete, "Eliminar…"),
    (
        Key::CrashQuestion,
        "¿Eliminar todos los registros de cierres inesperados? No se podrán recuperar.",
    ),
    (Key::CrashConfirm, "Eliminar los registros"),
    (
        Key::CrashDeleted,
        "Registros de cierres inesperados eliminados: {count}.",
    ),
    (Key::KeepSection, "Cuánto tiempo se conservan los archivos"),
    (
        Key::KeepWhat,
        "Elimina los registros de cierres inesperados y los instaladores de actualización \
         antiguos. Tus grabaciones, clips y ajustes se quedan.",
    ),
    (
        Key::KeepOff,
        "Desactivado: no se elimina nada por antigüedad.",
    ),
    (
        Key::KeepOn,
        "Activado: se eliminan al cerrar Open Record, cuando tienen más de {days} {days:día|días}.",
    ),
    (Key::KeepLabel, "Días de conservación"),
    (Key::KeepHelp, "De {min} a {max}."),
    (Key::KeepTurnOn, "Activar…"),
    (Key::KeepChange, "Cambiar…"),
    (Key::KeepTurnOff, "Desactivar"),
    (
        Key::KeepQuestion,
        "¿Eliminar los archivos de más de {days} {days:día|días}, ahora y cada vez que se cierre \
         Open Record?",
    ),
    (
        Key::KeepCrashNow,
        "Registros de cierres inesperados eliminados ahora: {count} ({size}).",
    ),
    (
        Key::KeepInstallersNow,
        "Instaladores de actualización eliminados ahora: {count} ({size}).",
    ),
    (Key::KeepNever, "Nunca se elimina ninguna grabación."),
    (Key::KeepConfirm, "Eliminar archivos antiguos"),
    (Key::KeepSaved, "Guardado. Archivos eliminados: {count}."),
    (
        Key::KeepStopped,
        "Desactivado. Los archivos se quedan hasta que los elimines.",
    ),
    (Key::OwnFilesCancel, "Cancelar"),
    (
        Key::OwnFilesNotRead,
        "No se pudieron leer los archivos: {reason}.",
    ),
    (
        Key::OwnFilesNotDeleted,
        "Archivos que no se pudieron eliminar, quizá abiertos en otro programa: {count}.",
    ),
    (
        Key::OwnFilesNotSaved,
        "No se pudo guardar la elección: {reason}.",
    ),
    (
        Key::RecoveryCopyChosen,
        "Está en la carpeta de las copias reparadas.",
    ),
    (
        Key::RecoveryCopyMissing,
        "No se encontró la carpeta de las copias reparadas, así que está junto a la grabación.",
    ),
    (
        Key::RecoveryCopyFull,
        "La carpeta de las copias reparadas tiene muy poco espacio, así que está junto a la \
         grabación.",
    ),
    (
        Key::RecoveryCopyUnusable,
        "No se pudo escribir en la carpeta de las copias reparadas, así que está junto a la \
         grabación.",
    ),
    (
        Key::SearchWordsCopies,
        "Reparación, copia, recuperada, ubicación",
    ),
    (Key::SearchWordsReserve, "Disco lleno, espacio, seguridad"),
    (
        Key::SearchWordsCrash,
        "Informes de cierres inesperados, archivos de registro, problemas, bugs",
    ),
    (
        Key::SearchWordsKeep,
        "Retención, limpieza, archivos antiguos, días",
    ),
];
