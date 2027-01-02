//! The Russian texts of `english_adaptive.rs`.

use super::Key;

/// The keys of the adaptive resource policy with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::AdaptiveSection, "Адаптивные ресурсы"),
    (Key::AdaptiveSwitch, "Подстраиваться под нагрузку"),
    (
        Key::AdaptiveSwitchHelp,
        "Когда компьютер перегружен, уменьшает размер предпросмотра, затем битрейт трансляции, и \
         сообщает вам об этом.",
    ),
    (
        Key::AdaptiveSwitchHelpPreview,
        "Когда компьютер перегружен, уменьшает размер предпросмотра и сообщает вам об этом. \
         Программный кодировщик этого компьютера не может менять битрейт трансляции на ходу.",
    ),
    (Key::AdaptiveRecording, "Разрешить снижать битрейт записи"),
    (
        Key::AdaptiveRecordingHelp,
        "У них общий кодировщик, поэтому вместе с битрейтом трансляции снижается и битрейт записи.",
    ),
    (Key::AdaptiveFloor, "Минимальный битрейт трансляции"),
    (
        Key::AdaptiveFloorHelp,
        "Трансляция никогда не опускается ниже этой доли своего битрейта.",
    ),
    (Key::AdaptiveFloorChoice, "{percent}\u{a0}%"),
    (
        Key::AdaptiveUnavailable,
        "Адаптивные ресурсы недоступны в этой сборке.",
    ),
    (
        Key::AdaptiveNotSaved,
        "Настройка адаптивных ресурсов не сохранена, но действует до закрытия Open Record: \
         {reason}",
    ),
    (
        Key::AdaptivePreviewReduced,
        "Пока компьютер перегружен, предпросмотр рисуется в три четверти своего размера.",
    ),
    (
        Key::AdaptivePreviewLowest,
        "Пока компьютер перегружен, предпросмотр рисуется в половину своего размера.",
    ),
    (
        Key::AdaptivePreviewFull,
        "Предпросмотр снова рисуется так, как вы выбрали.",
    ),
    (
        Key::AdaptiveStreamLowered,
        "Пока компьютер перегружен, трансляция отправляется с {percent}\u{a0}% своего битрейта.",
    ),
    (
        Key::AdaptiveStreamFull,
        "Трансляция вернулась к полному битрейту.",
    ),
    (
        Key::AdaptiveRecordingFollows,
        "Запись использует тот же кодировщик, что и трансляция, и следует за ней.",
    ),
];
