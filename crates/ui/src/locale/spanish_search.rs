//! The Spanish texts of `english_search.rs`.

use super::Key;

/// The keys of the Settings search with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SearchField, "Buscar en los ajustes"),
    (Key::SearchResults, "Resultados de la búsqueda"),
    (
        Key::SearchNone,
        "Nada en Ajustes coincide con «{query}». Prueba con otra palabra.",
    ),
    (
        Key::SearchKeys,
        "Arriba y Abajo eligen un resultado, Entrar lo abre y Escape borra la búsqueda.",
    ),
    (
        Key::SearchWordsTheme,
        "Tema, oscuro, claro, colores, modo noche",
    ),
    (
        Key::SearchWordsGlass,
        "Cristal, vidrio, transparencia, translúcido, esmerilado",
    ),
    (Key::SearchWordsDisplay, "Pantalla, tamaño, zoom, animación"),
    (
        Key::SearchWordsOpacity,
        "Opacidad de la ventana, transparencia, translúcido",
    ),
    (
        Key::SearchWordsBlur,
        "Desenfoque, difuminado, esmerilado, fondo, detrás",
    ),
    (
        Key::SearchWordsMaterial,
        "Material, acrílico, Mica, fondo de pantalla",
    ),
    (
        Key::SearchWordsLight,
        "Luz ambiental, color, reflejos, bordes",
    ),
    (
        Key::SearchWordsGlow,
        "Halo, resplandor, brillo, controles activos",
    ),
    (
        Key::SearchWordsOpaque,
        "Modo opaco, sólido, sin cristal, transparencia",
    ),
    (
        Key::SearchWordsOpaqueCanvases,
        "Lienzos opacos, vista previa, sólido, fondo",
    ),
    (
        Key::SearchWordsPointer,
        "Luz del puntero, ratón, mouse, cursor, reflejo",
    ),
    (
        Key::SearchWordsScale,
        "Escala de la interfaz, tamaño, zoom, más grande, más pequeño, texto",
    ),
    (
        Key::SearchWordsMotion,
        "Movimiento, animación, reducir las animaciones",
    ),
    (
        Key::SearchWordsPreviewQuality,
        "Calidad de la vista previa, resolución, rendimiento, píxeles",
    ),
    (
        Key::SearchWordsLayout,
        "Disposición, organizar, paneles, mezclador, preajustes",
    ),
    (
        Key::SearchWordsSelection,
        "Lienzos y pistas, pistas grabadas",
    ),
    (
        Key::SearchWordsClips,
        "Repetición, últimos momentos, juego, duración, sonido, inicio",
    ),
    (
        Key::SearchWordsEncoder,
        "Codificador, códec, tasa de bits, calidad, H.264, HEVC, AV1, tarjeta gráfica",
    ),
    (
        Key::SearchWordsSources,
        "Micrófono, entrada, aplicación, juego, añadir, agregar, retraso, sincronizar, búfer, \
         latencia",
    ),
    (
        Key::SearchWordsSystem,
        "Equipo, ordenador, computadora, GPU, capacidades, controladores",
    ),
    (
        Key::SearchWordsOther,
        "OBS Studio, Streamlabs, Medal, importar, perfil, colección de escenas, clips",
    ),
    (
        Key::SearchWordsNotifications,
        "Notificaciones del sistema, alertas, avisos, Windows, segundo plano",
    ),
    (
        Key::SearchWordsBackground,
        "Atajos globales, teclas, segundo plano, juego, detrás",
    ),
];
