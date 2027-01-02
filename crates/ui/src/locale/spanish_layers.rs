//! The Spanish texts of `english_layers.rs`.

use super::Key;

/// The keys of the layers with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::LayersTitle, "Capas sobre todas las escenas"),
    (
        Key::LayersNone,
        "Un logo, una cámara web o alertas que siguen ahí al cambiar de escena.",
    ),
    (Key::LayersShowOverAll, "Mostrar sobre todas las escenas"),
    (
        Key::LayersAddName,
        "Añadir una capa sobre todas las escenas",
    ),
    (Key::LayersAddScene, "Añadir {name} como capa"),
    (Key::LayersNewScene, "Escena vacía nueva"),
    (Key::LayersNewName, "Capa"),
    (Key::LayersShow, "Mostrar la capa {name}"),
    (Key::LayersSettings, "Ajustes de la capa {name}"),
    (Key::LayersTransition, "Aparición y desaparición"),
    (Key::LayersSlide, "Deslizamiento"),
    (Key::LayersFrom, "Se desliza por el borde"),
    (Key::LayersFromLeft, "Izquierda"),
    (Key::LayersFromRight, "Derecha"),
    (Key::LayersFromTop, "Superior"),
    (Key::LayersFromBottom, "Inferior"),
    (Key::LayersDuration150, "0,15\u{a0}s"),
    (Key::LayersDuration300, "0,3\u{a0}s"),
    (Key::LayersDuration600, "0,6\u{a0}s"),
    (Key::LayersDuration1000, "1\u{a0}s"),
    (Key::LayersShownOn, "Se muestra en"),
    (Key::LayersOnPc, "Lienzo PC"),
    (Key::LayersOnMobile, "Lienzo móvil"),
    (Key::LayersShownIn, "Aparece en"),
    (Key::LayersInRecording, "Grabación"),
    (Key::LayersInStream, "Transmisión, vistas previas y clips"),
    (
        Key::LayersCost,
        "La grabación tiene entonces su propia imagen. Mientras grabas y transmites a la vez, o \
         conservas clips, se compone y se codifica una segunda vez. Esto se aplica desde la \
         próxima grabación.",
    ),
    (Key::LayersOver, "Se dibuja sobre estas escenas"),
    (Key::LayersOverScene, "Dibujar esta capa sobre {name}"),
    (Key::LayersForward, "Adelante"),
    (Key::LayersForwardName, "Traer adelante la capa {name}"),
    (Key::LayersBack, "Atrás"),
    (Key::LayersBackName, "Enviar atrás la capa {name}"),
    (Key::LayersOpenScene, "Abrir su escena"),
    (
        Key::LayersOpenSceneName,
        "Abrir la escena de la capa {name}",
    ),
    (Key::LayersRemove, "Quitar la capa"),
    (
        Key::LayersRemoveName,
        "Quitar la capa {name}; su escena se queda",
    ),
    (Key::LayersRecordingOnly, "Solo grabación"),
    (Key::LayersStreamOnly, "Solo transmisión"),
    (Key::LayersPcOnly, "Solo PC"),
    (Key::LayersMobileOnly, "Solo móvil"),
    (Key::LayersLimited, "No en todas partes"),
    (Key::LayersNowhere, "No se muestra"),
    (
        Key::LayersRefused,
        "No se puede añadir o cambiar esta capa: hay 16 como máximo, y una escena solo puede ser \
         capa una vez.",
    ),
    (Key::RailEditAddLayer, "añadir la capa"),
    (Key::RailEditRemoveLayer, "quitar la capa"),
    (Key::RailEditMoveLayer, "mover la capa"),
    (Key::RailEditShowLayer, "mostrar la capa"),
    (Key::RailEditHideLayer, "ocultar la capa"),
    (Key::RailEditEditLayer, "editar la capa"),
    (
        Key::HotkeysLayer1,
        "Mostrar u ocultar la capa 1 de la lista",
    ),
    (
        Key::HotkeysLayer2,
        "Mostrar u ocultar la capa 2 de la lista",
    ),
    (
        Key::HotkeysLayer3,
        "Mostrar u ocultar la capa 3 de la lista",
    ),
    (
        Key::HotkeysLayer4,
        "Mostrar u ocultar la capa 4 de la lista",
    ),
    (
        Key::HotkeysLayer5,
        "Mostrar u ocultar la capa 5 de la lista",
    ),
    (
        Key::HotkeysLayer6,
        "Mostrar u ocultar la capa 6 de la lista",
    ),
    (
        Key::HotkeysLayer7,
        "Mostrar u ocultar la capa 7 de la lista",
    ),
    (
        Key::HotkeysLayer8,
        "Mostrar u ocultar la capa 8 de la lista",
    ),
    (
        Key::HotkeysLayer9,
        "Mostrar u ocultar la capa 9 de la lista",
    ),
];
