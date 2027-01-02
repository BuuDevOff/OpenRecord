//! The Russian texts of `english_inspector.rs`.

use super::Key;

/// The keys of the source inspector with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::InspectorColorCorrection, "Цветокоррекция"),
    (Key::InspectorChroma, "Хромакей"),
    (Key::InspectorImageMask, "Маска изображения"),
    (Key::InspectorAddColorCorrection, "Добавить цветокоррекцию"),
    (Key::InspectorAddChroma, "Добавить хромакей"),
    (Key::InspectorAddImageMask, "Добавить маску изображения"),
    (Key::InspectorBlendNormal, "Обычный"),
    (Key::InspectorBlendAdd, "Сложение"),
    (Key::InspectorBlendMultiply, "Умножение"),
    (Key::InspectorBlendScreen, "Экран"),
    (Key::InspectorBrightness, "Яркость"),
    (Key::InspectorContrast, "Контраст"),
    (Key::InspectorSaturation, "Насыщенность"),
    (Key::InspectorGamma, "Гамма"),
    (Key::InspectorHueShift, "Сдвиг оттенка"),
    (Key::InspectorOpacity, "Непрозрачность"),
    (Key::InspectorSimilarity, "Сходство"),
    (Key::InspectorSmoothness, "Сглаживание"),
    (Key::InspectorSpill, "Подавление ореола"),
    (Key::InspectorKeyRed, "Красный ключа"),
    (Key::InspectorKeyGreen, "Зелёный ключа"),
    (Key::InspectorKeyBlue, "Синий ключа"),
    (Key::InspectorSource, "Источник"),
    (Key::InspectorScene, "Сцена"),
    (Key::InspectorKnobName, "{filter}, {knob}"),
    (Key::InspectorFilterName, "{filter} {place} из {count}"),
    (
        Key::InspectorFilterNameOff,
        "{filter} {place} из {count}, выключен",
    ),
    (Key::InspectPluginFilters, "Фильтры из плагинов"),
    (Key::InspectPluginAdd, "Добавить {name}"),
    (
        Key::InspectPluginRunning,
        "Выполняется плагином. Применяется до собственных фильтров Open Record.",
    ),
    (
        Key::InspectPluginStarting,
        "Плагин запускается. До этого источник показан без этого фильтра.",
    ),
    (
        Key::InspectPluginOff,
        "Плагин выключен, поэтому источник показан без этого фильтра. Включите его в разделе \
         «Настройки > Плагины».",
    ),
    (
        Key::InspectPluginStopped,
        "Плагин неожиданно остановился, поэтому источник показан без этого фильтра. В разделе \
         «Настройки > Плагины» видно, запустится ли он снова.",
    ),
    (
        Key::InspectPluginMissing,
        "Плагин не установлен, поэтому источник показан без этого фильтра.",
    ),
    (
        Key::InspectPluginLate,
        "Плагин отвечает слишком долго, поэтому источник показан без этого фильтра, пока он не \
         ответит.",
    ),
    (
        Key::InspectPluginUnreadable,
        "Изображение этого источника остаётся на видеокарте, где плагины не могут его обработать, \
         поэтому он показан без этого фильтра.",
    ),
    (
        Key::InspectPluginLateCount,
        "Сколько раз с запуска Open Record источник показан без него, потому что плагин работал \
         слишком долго: {count}.",
    ),
];
