//! The Spanish texts of `english_import_report.rs`.

use super::Key;

/// The keys of the report with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ImportReportTitle, "Informe de importación"),
    (
        Key::ImportReportIntro,
        "Qué pasó con cada elemento del archivo. Open Record solo leyó el archivo y no lo \
         modificó.",
    ),
    (Key::ImportReportClose, "Cerrar el informe de importación"),
    (Key::ImportReportShow, "Mostrar por estado"),
    (
        Key::ImportReportAgain,
        "Mostrar el último informe de importación",
    ),
    (Key::ImportReportCount, "{state} ({count})"),
    (Key::ImportReportAll, "Todo"),
    (Key::ImportReportCompatible, "Compatible"),
    (Key::ImportReportConverted, "Convertido"),
    (Key::ImportReportPartly, "Importado en parte"),
    (Key::ImportReportPluginNeeded, "Requiere un plugin"),
    (Key::ImportReportNotSupported, "No compatible"),
    (Key::ImportReportNone, "No hay nada en este estado."),
    (Key::ImportReportMore, "Mostrar {count} más"),
    (Key::ImportReportScene, "Escena"),
    (Key::ImportReportGroup, "Grupo"),
    (Key::ImportReportSource, "Fuente"),
    (Key::ImportReportFilter, "Filtro"),
    (Key::ImportReportFilterOf, "Filtro de {name}"),
    (Key::ImportReportShortcuts, "Atajos de teclado"),
    (Key::ImportReportTransition, "Transición"),
    (Key::ImportReportScript, "Script"),
    (Key::ImportReportRow, "{name}. {thing}. {state}. {why}"),
    (
        Key::ImportReportOffered,
        "El plugin {plugin} está hecho para esto. Cuando lo instales, añádelo tú a tus escenas.",
    ),
    (Key::ImportReportOpen, "Ver en Marketplace"),
    (
        Key::ImportReportOpenName,
        "Ver {plugin} en Marketplace, para {name}",
    ),
    (
        Key::ImportReportNotYet,
        "Open Record aún no tiene un equivalente.",
    ),
    (
        Key::ImportReportNothing,
        "Open Record no tiene nada de este tipo.",
    ),
    (
        Key::ImportWhyTarget,
        "Lo que captura no se encontró aquí. Elígelo de nuevo.",
    ),
    (
        Key::ImportWhyContent,
        "No se pudo usar su archivo, su dirección o su texto. Defínelo de nuevo.",
    ),
    (
        Key::ImportWhySound,
        "Los sonidos se ajustan en el mezclador. Añádelo allí.",
    ),
    (
        Key::ImportWhySoundEffect,
        "Los efectos de un sonido se ajustan en el mezclador. Añádelo allí.",
    ),
    (
        Key::ImportWhyVolume,
        "No se importó su volumen, su balance, su retraso de audio, su escucha o su silencio. \
         Ajústalos en el mezclador.",
    ),
    (
        Key::ImportWhyUnused,
        "Ninguna escena importada lo muestra, así que se omitió.",
    ),
    (
        Key::ImportWhyMissing,
        "Una escena lo muestra, pero el archivo no lo contiene.",
    ),
    (
        Key::ImportWhyOwnerLeftOut,
        "Se omitió el elemento en el que estaba.",
    ),
    (
        Key::ImportWhyNotOnSource,
        "Estaba en una escena o en un grupo. Aquí, los filtros solo van en las fuentes.",
    ),
    (Key::ImportWhyBlend, "No se importó su modo de fusión."),
    (
        Key::ImportWhyScaling,
        "Su filtro de escala no se importó tal como era.",
    ),
    (
        Key::ImportWhyBounds,
        "Ahora se puede dibujar más grande que su propio tamaño.",
    ),
    (
        Key::ImportWhyGroupBox,
        "No se importó el recorte o el marco del grupo.",
    ),
    (
        Key::ImportWhyItemTransition,
        "No se importó la transición que se reproduce al mostrarlo u ocultarlo.",
    ),
    (
        Key::ImportWhyNested,
        "Se quitaron las escenas que mostraba: formaban un bucle o estaban demasiado anidadas.",
    ),
    (
        Key::ImportWhyFolders,
        "No se importaron sus carpetas, pero sí lo que contenían.",
    ),
    (
        Key::ImportWhyTooMany,
        "El archivo contiene más de lo que Open Record puede guardar en un mismo sitio.",
    ),
    (
        Key::ImportWhyFont,
        "No se importó su tipo de letra. Open Record dibuja los textos con el suyo.",
    ),
    (
        Key::ImportWhyCropOff,
        "Este recorte estaba desactivado, así que se omitió.",
    ),
    (
        Key::ImportWhyCropBySize,
        "Este recorte indica un tamaño y una posición. Solo se importan los recortes desde los \
         bordes.",
    ),
    (
        Key::ImportWhyMaskKind,
        "Esta máscara suma o multiplica una imagen. Solo se importan las máscaras que ocultan.",
    ),
    (
        Key::ImportWhyStrength,
        "Se importaron sus valores, pero la imagen puede ser un poco distinta.",
    ),
    (
        Key::ImportWhySettings,
        "No se leyeron estos ajustes: {names}.",
    ),
    (
        Key::ImportWhyNeverBrought,
        "Open Record no importa esto. Vuelve a configurarlo aquí.",
    ),
];
