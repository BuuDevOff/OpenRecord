//! The Spanish texts of `english_library.rs`.

use super::Key;

/// The keys of the recordings library with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::LibraryUnavailable, "La biblioteca de grabaciones no está disponible en esta versión."),
    (Key::LibraryReading, "Leyendo la carpeta de grabaciones…"),
    (
        Key::LibraryNoFolder,
        "No hay ninguna carpeta de grabaciones definida. Elige una en Ajustes, Grabación.",
    ),
    (Key::LibraryNoFolderYet, "Aún no hay ninguna carpeta de grabaciones que abrir."),
    (
        Key::LibraryEmpty,
        "Aún no hay grabaciones en esta carpeta. Pulsa Grabar y el archivo aparecerá aquí.",
    ),
    (Key::LibraryConvertUnavailable, "En esta versión no se pueden convertir grabaciones."),
    (Key::LibraryDeleteUnavailable, "En esta versión no se pueden eliminar grabaciones."),
    (Key::LibraryDeleteRecording, "Este archivo se está grabando."),
    (Key::LibraryBusy, "Se está convirtiendo, exportando o eliminando otro archivo."),
    (Key::LibraryStemsUnavailable, "En esta versión no se pueden exportar las pistas."),
    (Key::LibraryDateUnknown, "Fecha desconocida"),
    (Key::LibraryJustNow, "Ahora mismo"),
    (Key::LibraryMinutesAgo, "Hace {count}\u{a0}min"),
    (Key::LibraryHoursAgo, "Hace {count}\u{a0}h"),
    (Key::LibraryYesterday, "Ayer"),
    (Key::LibraryDaysAgo, "Hace {count}\u{a0}días"),
    (Key::LibraryFragmentedMp4, "MP4 fragmentado"),
    (Key::LibraryInterrupted, "Interrumpida: el informe de recuperación puede repararla"),
    (Key::LibraryUnreadable, "No se puede leer"),
    (Key::LibraryBeingRecorded, "Grabándose"),
    (Key::LibraryNewerVersion, "Escrita por una versión más reciente"),
    (Key::LibraryRepairedCopy, "Copia reparada"),
    (Key::LibraryBrought, "De otro programa"),
    (Key::LibraryRefresh, "Actualizar"),
    (Key::LibraryRefreshName, "Actualizar las grabaciones"),
    (Key::LibraryRefreshHint, "Vuelve a leer la carpeta de grabaciones."),
    (Key::LibraryOpenFolder, "Abrir carpeta"),
    (Key::LibraryOpenFolderName, "Abrir la carpeta de grabaciones"),
    (Key::LibraryOpenFolderHint, "Abre la carpeta de grabaciones en el administrador de archivos."),
    (Key::LibraryShowInFolder, "Mostrar en la carpeta"),
    (Key::LibraryShowInFolderHint, "Abre la carpeta del archivo con el archivo seleccionado."),
    (Key::LibraryConvert, "Convertir a MP4"),
    (
        Key::LibraryConvertHint,
        "Copia la grabación en un MP4 clásico junto a ella; la grabación se queda.",
    ),
    (Key::LibraryCancel, "Cancelar"),
    (Key::LibraryCancelName, "Cancelar la conversión"),
    (Key::LibraryDelete, "Eliminar"),
    (Key::LibraryDeleteHint, "Pregunta antes de mover el archivo a la Papelera de reciclaje."),
    (Key::LibraryDeleteName, "Eliminar {name}"),
    (
        Key::LibraryDeleteQuestion,
        "¿Mover {name} a la Papelera de reciclaje? Podrás restaurarlo desde allí. Sus copias \
         convertidas y sus pistas exportadas se quedan.",
    ),
    (Key::LibraryKeep, "Conservar"),
    (Key::LibraryRecordings, "Grabaciones"),
    (Key::LibraryStems, "Exportar pistas"),
    (Key::LibraryCopyName, "Copiar nombre"),
    (Key::LibraryCopyNameName, "Copiar el nombre de la carpeta de grabaciones"),
    (Key::LibraryCopyNameHint, "Pone el nombre de la carpeta de grabaciones en el portapapeles."),
    (Key::LibraryConvertedBody, "La copia MP4 está junto a la grabación, que queda como estaba."),
    (Key::LibraryNotConvertedBody, "La grabación queda como estaba."),
    (
        Key::LibraryStemsHint,
        "Escribe cada pista de audio AAC o PCM en un archivo WAV con el nombre de la pista, en una \
         carpeta junto a la grabación; la grabación se queda. Las pistas Opus y FLAC se omiten: \
         Open Record aún no puede decodificarlas.",
    ),
    (Key::LibraryStemsCancelName, "Cancelar la exportación de las pistas"),
    (Key::LibraryStemsProgress, "Exportando pistas… {percent}\u{a0}%"),
    (Key::LibraryConverted, "Convertida a {name}."),
    (Key::LibraryCancelled, "La conversión se canceló; no quedó nada."),
    (Key::LibraryNotConverted, "No se pudo convertir {name}: {reason}"),
    (Key::LibraryDeleted, "{name} se movió a la Papelera de reciclaje."),
    (Key::LibraryNotDeleted, "No se pudo eliminar {name}: {reason}"),
    (Key::LibraryStemsExportedOne, "Se exportó {count}\u{a0}pista a {folder}."),
    (Key::LibraryStemsExportedMany, "Se exportaron {count}\u{a0}pistas a {folder}."),
    (Key::LibraryStemSkipped, "Se omitió {track}: {reason}"),
    (Key::LibraryStemsCancelled, "La exportación se canceló; no quedó nada."),
    (Key::LibraryStemsNotExported, "No se pudieron exportar las pistas de {name}: {reason}"),
    (Key::LibraryMissing, "{name} ya no está en su carpeta."),
    (Key::LibraryNoMatch, "Ninguna grabación de aquí coincide con el filtro."),
    (
        Key::LibraryNoRecordings,
        "Open Record aún no ha guardado ninguna grabación en esta carpeta. Pulsa Grabar en \
         Producción y aparecerá aquí.",
    ),
    (
        Key::LibraryNoReplays,
        "Aún no hay repeticiones en esta carpeta. Guarda una con Repetición en Producción y \
         aparecerá aquí.",
    ),
    (
        Key::LibraryNoScreenshots,
        "Aún no hay capturas de pantalla en esta carpeta. Haz una con Captura en Producción y \
         aparecerá aquí.",
    ),
    (Key::LibraryReplays, "Repeticiones"),
    (Key::LibraryScreenshots, "Capturas de pantalla"),
    (Key::LibraryKinds, "Lo que muestra la biblioteca"),
    (Key::LibraryPlace, "{index} de {count}"),
    (Key::LibraryPrevious, "Anterior"),
    (Key::LibraryNext, "Siguiente"),
    (Key::LibraryNoResult, "Nada coincide con la búsqueda y los filtros."),
    (Key::LibrarySearch, "Buscar por nombre"),
    (Key::LibrarySort, "Orden"),
    (Key::LibraryShow, "Mostrar"),
    (Key::LibraryPeriod, "Fecha"),
    (Key::LibraryPeriodAny, "Cualquier fecha"),
    (Key::LibraryPeriodDay, "Últimas 24 horas"),
    (Key::LibraryPeriodWeek, "Últimos 7 días"),
    (Key::LibraryPeriodMonth, "Últimos 30 días"),
    (Key::LibraryShelf, "Juego"),
    (Key::LibraryShelfEvery, "Todos los juegos"),
    (Key::LibraryShelfFavourites, "Favoritos"),
    (Key::LibraryShelfNoGame, "Sin juego"),
    (Key::LibraryMark, "Añadir a favoritos"),
    (Key::LibraryUnmark, "Quitar de favoritos"),
    (Key::LibraryMarkHint, "Un favorito nunca se elimina para hacer sitio."),
    (Key::LibraryFavouriteName, "{name}, favorito"),
    (Key::LibraryNotMarked, "No se pudieron guardar los favoritos de {name}."),
    (Key::LibraryTrimStart, "Empezar aquí"),
    (Key::LibraryTrimEnd, "Terminar aquí"),
    (Key::LibraryTrimPart, "De {start} a {end}"),
    (Key::LibraryTrimSave, "Guardar esta parte"),
    (
        Key::LibraryTrimSaveHint,
        "Escribe un archivo nuevo y conserva este. Sin volver a codificar, puede empezar unos \
         segundos antes.",
    ),
    (Key::LibraryTrimNothing, "Elige primero dónde empieza o termina la parte."),
    (Key::LibraryTrimBackwards, "El final no está después del principio."),
    (Key::LibraryTrimSaved, "Parte guardada como {name}."),
    (Key::LibraryTrimCancelled, "La parte no se guardó: cancelada."),
    (Key::LibraryTrimNotSaved, "No se guardó ninguna parte de {name}. {reason}"),
    (Key::LibraryTrimExact, "Guardar la parte exacta"),
    (
        Key::LibraryTrimExactHint,
        "Escribe un archivo nuevo que empieza y termina en las imágenes exactas. Solo se vuelven a \
         codificar las pocas imágenes que necesita el corte.",
    ),
    (
        Key::LibraryEditsUnavailable,
        "Open Record aún no puede volver a codificar las imágenes de un video en este sistema.",
    ),
    (
        Key::LibraryTrimOffer,
        "No se pudo guardar la parte exacta. En su lugar puede empezar un poco antes, sin volver a \
         codificar.",
    ),
    (Key::LibraryTrimOfferSave, "Guardarla desde un poco antes"),
    (Key::LibraryTall, "Versión vertical"),
    (
        Key::LibraryTallHint,
        "Crea una copia 9:16 para teléfonos. Tú eliges qué parte de la imagen muestra.",
    ),
    (Key::LibraryTallNoPicture, "El video tiene que mostrar antes una imagen."),
    (Key::LibraryTallAlready, "Este video ya es vertical."),
    (Key::LibraryTallFrame, "Marco vertical"),
    (Key::LibraryTallWhere, "{percent}\u{a0}% de izquierda a derecha"),
    (Key::LibraryTallMove, "Arrastra el marco o muévelo con las flechas."),
    (Key::LibraryTallSave, "Guardar la versión vertical"),
    (
        Key::LibraryTallSaveHint,
        "Escribe un archivo nuevo y conserva este. Se vuelven a codificar todas las imágenes, así \
         que un video largo lleva tiempo.",
    ),
    (Key::LibraryTallCancelHint, "Vuelve atrás sin guardar nada."),
    (Key::LibraryTallSaved, "Versión vertical guardada como {name}."),
    (Key::LibraryTallCancelled, "La versión vertical no se guardó: cancelada."),
    (Key::LibraryTallNotSaved, "No se guardó ninguna versión vertical de {name}. {reason}"),
    (Key::LibraryTrimSaving, "Guardando…"),
    (Key::LibraryCloseFile, "Cerrar"),
    (
        Key::LibraryPlayLater,
        "Este archivo se está grabando. Podrás reproducirlo cuando termine la grabación.",
    ),
    (Key::LibraryPlayer, "Reproductor de video"),
    (
        Key::LibraryPlayerUnavailable,
        "Open Record aún no puede reproducir videos en este sistema. Mostrar en la carpeta permite \
         abrirlo con otro programa.",
    ),
    (Key::LibraryOpening, "Abriendo el video…"),
    (Key::LibraryPlay, "Reproducir"),
    (Key::LibraryPause, "Pausar"),
    (Key::LibraryPosition, "Posición en el video"),
    (Key::LibraryMute, "Silenciar el reproductor"),
    (Key::LibraryUnmute, "Activar el sonido del reproductor"),
    (Key::LibraryVolume, "Volumen del reproductor"),
    (Key::LibraryPhoto, "Captura de pantalla"),
    (Key::LibraryPhotoUnavailable, "En esta versión no se pueden mostrar imágenes."),
    (Key::LibraryZoom, "Zoom"),
    (Key::LibraryZoomFit, "Entera"),
    (
        Key::LibraryTrashUnavailable,
        "Al eliminar, los archivos van a la papelera, a la que Open Record aún no llega en este \
         sistema.",
    ),
    (Key::LibraryOrderName, "Ordenar: {order}"),
    (Key::LibraryOrderHint, "Cambia el orden de la lista."),
    (Key::LibraryOrderNewest, "Más recientes primero"),
    (Key::LibraryOrderOldest, "Más antiguos primero"),
    (Key::LibraryOrderByName, "Por nombre"),
    (Key::LibraryOrderLargest, "Más grandes primero"),
    (Key::LibraryOrderLongest, "Más largos primero"),
    (Key::LibraryFilterName, "Mostrar: {filter}"),
    (Key::LibraryFilterHint, "Cambia los archivos que muestra la lista."),
    (Key::LibraryFilterAll, "Todos los archivos"),
    (Key::LibraryFilterFinished, "Terminados"),
    (Key::LibraryFilterRepaired, "Copias reparadas"),
    (Key::LibraryFilterAttention, "Por revisar"),
    (Key::LibraryFilterInProgress, "Grabándose"),
    (
        Key::LibraryFolderMissing,
        "La carpeta de grabaciones no está. La próxima grabación la crea; si está en otro disco, \
         conecta ese disco.",
    ),
    (
        Key::LibraryUnreadFolder,
        "No se pudo abrir {count} subcarpeta: comprueba sus permisos. Sus grabaciones no aparecen \
         en la lista.",
    ),
    (
        Key::LibraryUnreadFolders,
        "No se pudieron abrir {count} subcarpetas: comprueba sus permisos. Sus grabaciones no \
         aparecen en la lista.",
    ),
    (Key::LibraryConverting, "Convirtiendo a MP4…"),
    (
        Key::LibraryStemsExportedBody,
        "La carpeta de las pistas está junto a la grabación, que queda como estaba.",
    ),
    (
        Key::ServiceLibraryFolderMissing,
        "La carpeta de grabaciones ya no está: se movió, se le cambió el nombre o se eliminó. \
         Elígela de nuevo en Ajustes, Grabación; si no, la próxima grabación la volverá a crear, \
         vacía.",
    ),
    (
        Key::ServiceLibraryFolderUnreachable,
        "No se puede acceder a la carpeta de grabaciones. Conecta su disco o conéctate a su red y \
         luego pulsa Actualizar.",
    ),
    (
        Key::ServiceLibraryFolderDenied,
        "No tienes permiso para leer la carpeta de grabaciones. Cambia sus permisos o elige otra \
         en Ajustes, Grabación.",
    ),
];
