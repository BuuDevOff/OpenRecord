//! The Spanish texts of `english_card_effects.rs`.

use super::Key;

/// The keys of the effects with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::EffectReady, "Se ejecuta en la tarjeta gráfica."),
    (
        Key::EffectPreparing,
        "El efecto se está preparando. Hasta entonces, la fuente se muestra sin él.",
    ),
    (Key::EffectFailed, "El efecto no funciona, así que la fuente se muestra sin él: {error}"),
    (
        Key::EffectNoFile,
        "No hay ningún archivo de shader elegido, así que la fuente se muestra sin este efecto.",
    ),
    (
        Key::EffectFileUnreadable,
        "El archivo de shader no está, no es texto o supera los 64\u{a0}KB, así que la fuente se \
         muestra sin este efecto.",
    ),
    (
        Key::EffectTooSlow,
        "El efecto ocupaba la tarjeta gráfica demasiado tiempo, así que se desactivó en esta \
         fuente. Cambia sus ajustes o vuelve a intentarlo.",
    ),
    (
        Key::EffectNotHere,
        "Los efectos de los plugins no están disponibles en este sistema. La fuente se muestra sin \
         este.",
    ),
    (Key::EffectTryAgain, "Reintentar"),
    (Key::EffectPreset, "Preajuste"),
    (Key::EffectOwnValues, "Personalizado"),
    (Key::EffectReset, "Restablecer ajustes"),
    (Key::EffectNotDrawn, "Una vista no pudo dibujar el efecto, así que muestra la fuente sin él."),
    (Key::EffectWhyMissing, "Su plugin no está instalado."),
    (Key::EffectWhyOff, "Su plugin está desactivado. Actívalo en Ajustes > Plugins."),
    (Key::EffectWhyPreparing, "Se está preparando."),
    (Key::EffectWhyNoFile, "No hay ningún archivo de shader elegido."),
    (Key::EffectWhyFile, "El archivo de shader no está, no es texto o supera los 64\u{a0}KB."),
    (Key::EffectWhySlow, "Ocupaba la tarjeta gráfica demasiado tiempo y se desactivó."),
    (Key::EffectWhyNotHere, "Los efectos de los plugins no están disponibles en este sistema."),
    (Key::EffectWhyNotDrawn, "No se pudo dibujar, o no se pudo leer su imagen."),
];
