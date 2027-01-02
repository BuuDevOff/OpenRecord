//! The Spanish texts of `english_inspect.rs`.

use super::Key;

/// The keys of the source inspector's panel with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::InspectCloseName, "Cerrar el inspector"),
    (Key::InspectClose, "Cerrar"),
    (
        Key::InspectInstances,
        "Esta fuente se usa en {count} sitios. Lo que ajustes aquí es solo para este.",
    ),
    (Key::InspectItemOpacity, "Opacidad del elemento"),
    (Key::InspectBlend, "Modo de fusión"),
    (Key::InspectBlendName, "Modo de fusión {mode}"),
    (Key::InspectFilterOn, "{filter} {number} activado"),
    (Key::InspectUp, "Subir"),
    (Key::InspectDown, "Bajar"),
    (Key::InspectRemove, "Quitar"),
    (Key::InspectUpName, "Subir {filter} {number}"),
    (Key::InspectDownName, "Bajar {filter} {number}"),
    (Key::InspectRemoveName, "Quitar {filter} {number}"),
    (Key::InspectKeyColor, "Color de croma"),
    (Key::InspectKeyColorName, "Color de croma {name}"),
    (Key::InspectChooseName, "Elegir la imagen de la máscara"),
    (Key::InspectChoose, "Elegir…"),
    (Key::InspectNoImage, "Sin imagen: no se oculta nada."),
    (Key::InspectClearName, "Quitar la imagen de la máscara"),
    (Key::InspectClear, "Borrar"),
    (Key::InspectMaskChannel, "Canal de la máscara"),
    (Key::InspectChannel, "Canal"),
    (Key::InspectAlpha, "Alfa"),
    (Key::InspectLuma, "Luminancia"),
    (Key::InspectMaskChannelName, "Canal de la máscara {name}"),
    (Key::InspectInvertName, "Invertir la máscara"),
    (Key::InspectInvert, "Invertir"),
    (Key::InspectTitle, "Efectos de {name}"),
    (
        Key::InspectFilters,
        "Filtros, en el orden en que se aplican",
    ),
    (Key::InspectNoFilter, "Aún no hay filtros."),
    (
        Key::InspectNoSource,
        "Solo un elemento que muestra una fuente admite opacidad, modo de fusión o filtros.",
    ),
    (Key::InspectNotApplied, "No se aplicó el cambio: {error}."),
    (Key::InspectMagenta, "Magenta"),
    (Key::InspectReconnectName, "Reconectar la fuente"),
];
