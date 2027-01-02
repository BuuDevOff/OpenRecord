//! The Spanish texts of `english_inputs.rs`.

use super::Key;

/// Its keys with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::PluginsConsentInputEvents,
        "Ver las teclas y los botones que pulsas mientras su superposición se muestra en una \
         escena. Ocúltalos antes de escribir una contraseña",
    ),
    (Key::HotkeysHideInputs, "Ocultar las teclas a los plugins o volver a mostrarlas"),
    (Key::InputsShown, "Teclas visibles"),
    (Key::InputsHidden, "Teclas ocultas"),
    (Key::InputsNotSeen, "Sin teclas"),
    (
        Key::InputsShownTip,
        "{plugins} ve las teclas y los botones que pulsas. Ocúltalos antes de escribir una \
         contraseña: haz clic aquí o pulsa {keys}.",
    ),
    (
        Key::InputsHiddenTip,
        "Ningún plugin ve las teclas y los botones que pulsas. Para volver a mostrarlos, haz clic \
         aquí o pulsa {keys}.",
    ),
    (Key::InputsProblemTip, "{plugins} no puede ver las teclas y los botones que pulsas. {reason}"),
    (Key::InputsNotInThisBuild, "Esta versión no los comunica a los plugins."),
    (
        Key::InputsLinux,
        "Linux solo deja que un programa vea las teclas escritas en otros con derechos sobre todas \
         las teclas del equipo, que Open Record no pide.",
    ),
    (
        Key::InputsMacOs,
        "Hace falta el permiso Monitorización de entrada de macOS, que esta versión no pide.",
    ),
    (
        Key::InputsRefused,
        "Windows no dejó que Open Record los viera, o no puede indicar dónde se escribe una \
         contraseña. Se vuelve a intentar cada pocos segundos.",
    ),
];
