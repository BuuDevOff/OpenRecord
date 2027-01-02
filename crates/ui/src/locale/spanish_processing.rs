//! The Spanish texts of `english_processing.rs`.

use super::Key;

/// The keys of the section with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ProcessingSection, "Tarjeta gráfica e hilos"),
    (
        Key::ProcessingUnavailable,
        "En esta versión no se pueden elegir la tarjeta gráfica ni los hilos.",
    ),
    (Key::ProcessingReading, "Buscando las tarjetas gráficas."),
    (Key::ProcessingNotRead, "No se pudieron leer estos ajustes: {reason}"),
    (Key::ProcessingNotSaved, "No guardado: {reason}"),
    (Key::ProcessingApplies, "Se usará en la próxima grabación o transmisión."),
    (Key::ProcessingAutomatic, "Automático"),
    (Key::ProcessingCard, "Tarjeta gráfica para grabar y transmitir"),
    (
        Key::ProcessingCardHelp,
        "Compone y codifica la escena. El codificador por software toma el relevo si la tarjeta no \
         tiene ninguno que se abra.",
    ),
    (Key::ProcessingCardNumbered, "{name} (n.º\u{a0}{number})"),
    (Key::ProcessingCardGone, "La tarjeta elegida, ausente"),
    (
        Key::ProcessingCardGoneHelp,
        "La tarjeta gráfica que elegiste no está ahora en este equipo. Se usa la elección \
         automática hasta que vuelva.",
    ),
    (
        Key::ProcessingOneCard,
        "Este equipo tiene una sola tarjeta gráfica: {name}. No hay nada que elegir.",
    ),
    (
        Key::ProcessingNoCard,
        "No se encontró ninguna tarjeta gráfica: el procesador compone la escena.",
    ),
    (Key::ProcessingCardsNotListed, "No se pudieron listar las tarjetas gráficas: {reason}"),
    (Key::ProcessingThreads, "Hilos del codificador por software"),
    (
        Key::ProcessingThreadsHelp,
        "Solo cuando codifica el procesador. Menos hilos dejan más para tu juego, pero se pueden \
         perder fotogramas.",
    ),
];
