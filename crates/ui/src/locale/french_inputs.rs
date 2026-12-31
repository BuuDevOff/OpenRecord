//! The French table of what the plugins are told of the keyboard, the
//! mouse and the gamepads (ADR-0461).

use super::Key;

/// Its keys with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::PluginsConsentInputEvents,
        "Voir les touches et les boutons que vous pressez tant que son incrustation est affichée \
         dans une scène. Masquez-les avant de taper un mot de passe",
    ),
    (
        Key::HotkeysHideInputs,
        "Masquer les touches aux extensions, ou les montrer à nouveau",
    ),
    (Key::InputsShown, "Touches visibles"),
    (Key::InputsHidden, "Touches masquées"),
    (Key::InputsNotSeen, "Aucune touche"),
    (
        Key::InputsShownTip,
        "{plugins} voit les touches et les boutons que vous pressez. Masquez-les avant de taper \
         un mot de passe\u{a0}: cliquez ici ou pressez {keys}.",
    ),
    (
        Key::InputsHiddenTip,
        "Aucune extension ne voit les touches et les boutons que vous pressez. Pour les montrer \
         à nouveau, cliquez ici ou pressez {keys}.",
    ),
    (
        Key::InputsProblemTip,
        "{plugins} ne peut pas voir les touches et les boutons que vous pressez. {reason}",
    ),
    (
        Key::InputsNotInThisBuild,
        "Cette version ne les transmet pas aux extensions.",
    ),
    (
        Key::InputsLinux,
        "Linux ne laisse un programme voir les touches tapées dans les autres qu’avec des droits \
         sur toutes les touches de l’ordinateur, qu’Open Record ne demande pas.",
    ),
    (
        Key::InputsMacOs,
        "Il faut l’autorisation Surveillance de l’entrée de macOS, que cette version ne demande pas.",
    ),
    (
        Key::InputsRefused,
        "Windows n’a pas laissé Open Record les voir, ou ne sait pas dire où un mot de passe est \
         tapé. Open Record réessaie toutes les quelques secondes.",
    ),
];
