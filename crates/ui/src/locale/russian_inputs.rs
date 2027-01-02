//! The Russian texts of `english_inputs.rs`.

use super::Key;

/// Its keys with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::PluginsConsentInputEvents,
        "Видеть клавиши и кнопки, которые вы нажимаете, пока его оверлей показан в сцене. Скройте \
         их, прежде чем вводить пароль",
    ),
    (
        Key::HotkeysHideInputs,
        "Скрыть нажатия от плагинов или снова показать",
    ),
    (Key::InputsShown, "Нажатия видны"),
    (Key::InputsHidden, "Нажатия скрыты"),
    (Key::InputsNotSeen, "Нет нажатий"),
    (
        Key::InputsShownTip,
        "{plugins} видит клавиши и кнопки, которые вы нажимаете. Скройте их, прежде чем вводить \
         пароль: нажмите здесь или {keys}.",
    ),
    (
        Key::InputsHiddenTip,
        "Ни один плагин не видит клавиши и кнопки, которые вы нажимаете. Чтобы снова их показать, \
         нажмите здесь или {keys}.",
    ),
    (
        Key::InputsProblemTip,
        "{plugins} не может получать клавиши и кнопки, которые вы нажимаете. {reason}",
    ),
    (
        Key::InputsNotInThisBuild,
        "Эта сборка не сообщает о них плагинам.",
    ),
    (
        Key::InputsLinux,
        "В Linux приложение видит клавиши, нажатые в других приложениях, только с правами на все \
         клавиши компьютера, а Open Record их не запрашивает.",
    ),
    (
        Key::InputsMacOs,
        "Для этого нужно разрешение macOS «Мониторинг ввода», которое эта версия не запрашивает.",
    ),
    (
        Key::InputsRefused,
        "Windows не дала Open Record их увидеть или не может сообщить, где вводится пароль. \
         Попытка повторяется каждые несколько секунд.",
    ),
];
