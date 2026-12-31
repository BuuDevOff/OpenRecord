//! The English table of what the plugins are told of the keyboard, the
//! mouse and the gamepads (ADR-0461).

use super::Key;

/// Its keys with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::PluginsConsentInputEvents,
        "See the keys and buttons you press while its overlay is shown in a scene. Hide them \
         before you type a password",
    ),
    (
        Key::HotkeysHideInputs,
        "Hide the inputs from plugins, or show them again",
    ),
    (Key::InputsShown, "Inputs shown"),
    (Key::InputsHidden, "Inputs hidden"),
    (Key::InputsNotSeen, "No inputs"),
    (
        Key::InputsShownTip,
        "{plugins} sees the keys and buttons you press. Hide them before you type a password: \
         press here or {keys}.",
    ),
    (
        Key::InputsHiddenTip,
        "No plugin sees the keys and buttons you press. To show them again, press here or {keys}.",
    ),
    (
        Key::InputsProblemTip,
        "{plugins} cannot be told of the keys and buttons you press. {reason}",
    ),
    (
        Key::InputsNotInThisBuild,
        "This build does not tell plugins of them.",
    ),
    (
        Key::InputsLinux,
        "Linux lets a program see the keys typed in others only with rights over every key of \
         the computer, which Open Record does not ask for.",
    ),
    (
        Key::InputsMacOs,
        "It takes the permission Input Monitoring of macOS, which this version does not ask for.",
    ),
    (
        Key::InputsRefused,
        "Windows did not let Open Record see them, or cannot say where a password is typed. It \
         tries again every few seconds.",
    ),
];
