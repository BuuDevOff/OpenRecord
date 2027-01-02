//! The Russian texts of `english_card_effects.rs`.

use super::Key;

/// The keys of the effects with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::EffectReady, "Работает на видеокарте."),
    (
        Key::EffectPreparing,
        "Эффект подготавливается. Пока источник показан без него.",
    ),
    (
        Key::EffectFailed,
        "Эффект не работает, поэтому источник показан без него: {error}",
    ),
    (
        Key::EffectNoFile,
        "Файл шейдера не выбран, поэтому источник показан без этого эффекта.",
    ),
    (
        Key::EffectFileUnreadable,
        "Файла шейдера нет, он не текстовый или больше 64\u{a0}КБ, поэтому источник показан без \
         этого эффекта.",
    ),
    (
        Key::EffectTooSlow,
        "Эффект слишком долго занимал видеокарту, поэтому он выключен для этого источника. \
         Измените его настройки или повторите попытку.",
    ),
    (
        Key::EffectNotHere,
        "Эффекты плагинов недоступны в этой системе. Источник показан без этого эффекта.",
    ),
    (Key::EffectTryAgain, "Повторить"),
    (Key::EffectPreset, "Пресет"),
    (Key::EffectOwnValues, "Свои настройки"),
    (Key::EffectReset, "Сбросить настройки"),
    (
        Key::EffectNotDrawn,
        "Одно из окон просмотра не смогло нарисовать эффект, поэтому показывает источник без него.",
    ),
    (Key::EffectWhyMissing, "Его плагин не установлен."),
    (
        Key::EffectWhyOff,
        "Его плагин выключен. Включите его в разделе «Настройки > Плагины».",
    ),
    (Key::EffectWhyPreparing, "Он подготавливается."),
    (Key::EffectWhyNoFile, "Файл шейдера не выбран."),
    (
        Key::EffectWhyFile,
        "Файла шейдера нет, он не текстовый или больше 64\u{a0}КБ.",
    ),
    (
        Key::EffectWhySlow,
        "Он слишком долго занимал видеокарту и был выключен.",
    ),
    (
        Key::EffectWhyNotHere,
        "Эффекты плагинов недоступны в этой системе.",
    ),
    (
        Key::EffectWhyNotDrawn,
        "Его не удалось нарисовать, или не удалось прочитать его изображение.",
    ),
];
