//! The Spanish texts of `english_studio.rs`.

use super::Key;

/// The keys of the transition settings with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::StudioSettingsOne, "Transición: {transition}"),
    (Key::StudioSettingsEach, "Transición: una por lienzo"),
    (Key::StudioSettings, "Ajustes de la transición"),
    (Key::StudioSettingsFor, "Lienzos a los que se aplican estos ajustes"),
    (Key::StudioSettingsLine, "{canvas}: {transition}"),
    (Key::StudioKind, "Tipo de transición"),
    (Key::StudioKindCut, "Corte"),
    (Key::StudioKindFade, "Fundido"),
    (Key::StudioKindWipe, "Cortinilla"),
    (Key::StudioKindStinger, "Stinger"),
    (Key::StudioTimed, "{kind}, {ms}\u{a0}ms"),
    (Key::StudioWiped, "{kind}, {ms}\u{a0}ms · {direction}"),
    (Key::StudioDirection, "Dirección de la cortinilla"),
    (Key::StudioWipeLeft, "Hacia la izquierda"),
    (Key::StudioWipeRight, "Hacia la derecha"),
    (Key::StudioWipeUp, "Hacia arriba"),
    (Key::StudioWipeDown, "Hacia abajo"),
    (Key::StudioDuration, "Duración en milisegundos"),
    (Key::StudioRange, "De {min} a {max}."),
    (Key::StudioNotInRange, "Escribe un número entero de {min} a {max}."),
    (Key::StudioStingerChoose, "Elegir carpeta…"),
    (
        Key::StudioStingerNone,
        "Elige la carpeta del stinger: imágenes con transparencia, una por fotograma, reproducidas \
         en el orden de sus nombres. Hasta entonces, la transición queda como estaba.",
    ),
    (Key::StudioStingerFolder, "Carpeta: {folder}"),
    (Key::StudioStingerReading, "Leyendo las imágenes…"),
    (Key::StudioStingerRate, "Imágenes por segundo"),
    (Key::StudioStingerCut, "Punto de corte en milisegundos"),
    (Key::StudioStingerCutHelp, "Cuándo la escena nueva reemplaza a la anterior, hasta {max}."),
    (Key::StudioStingerRefused, "No se usó el stinger: {reason}"),
    (
        Key::StudioStingerLength,
        "Las imágenes deben durar de {min} a {max} milisegundos a esta velocidad. La transición \
         queda como estaba.",
    ),
    (Key::StudioStingerNotReady, "El stinger se muestra como un corte: {reason}"),
    (
        Key::ServiceTheStingerFramesCannotBePlayed,
        "Las imágenes del stinger no se pueden reproducir a esta velocidad con este punto de \
         corte.",
    ),
    (Key::ServiceStingerFrameOfFailed, "Imagen {number} de {total} del stinger: {error}"),
    (Key::ServiceAStingerLastsBetween, "un stinger dura entre {min} y {max}\u{a0}milisegundos"),
    (
        Key::ServiceAStingerCutPointIsWithin,
        "el punto de corte de un stinger está dentro de su duración",
    ),
    (Key::StudioProgramMobile, "Programa, lienzo móvil"),
    (Key::StudioPreviewSwitch, "Vista previa del lienzo {canvas}"),
    (Key::StudioPreviewOff, "Sin vista previa"),
];
