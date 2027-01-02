//! The Russian texts of `english_indicators.rs`.

use super::Key;

/// The keys of the indicators with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::IndicatorNameEncoder, "кодировщик"),
    (Key::IndicatorNameMemory, "память"),
    (Key::IndicatorNameVram, "видеопамять"),
    (Key::IndicatorNameDropped, "потерянные кадры"),
    (Key::IndicatorNameDisk, "диск"),
    (Key::IndicatorSpoken, "{name} {value}"),
    (Key::IndicatorSpokenHigh, "{name} {value}, много"),
    (Key::IndicatorSpokenVeryHigh, "{name} {value}, очень много"),
    (Key::IndicatorJoin, "{first}; {second}"),
    (
        Key::IndicatorReadout,
        "Open Record использует: {figures}. Показывает подробности.",
    ),
    (Key::IndicatorAlsoHigh, "Также много: {figures}."),
    (Key::IndicatorCaptionEncoder, "Кодер"),
    (Key::IndicatorCaptionDropped, "Потери"),
    (Key::IndicatorCaptionDisk, "Диск"),
    (Key::IndicatorProcessor, "процессор"),
    (Key::IndicatorBusiestEngine, "самый занятый блок"),
    (
        Key::IndicatorBusyVeryHigh,
        "{label}: {what}, общая загрузка {system}; кадры, скорее всего, теряются. Закройте другие \
         приложения или снизьте настройки вывода.",
    ),
    (
        Key::IndicatorBusyHigh,
        "{label}: {what}, общая загрузка {system}; кадры могут теряться. Закройте другие \
         приложения или снизьте настройки вывода.",
    ),
    (
        Key::IndicatorBusyBoth,
        "{label}: Open Record использует {value}; {what}, общая загрузка {system}.",
    ),
    (
        Key::IndicatorBusyOwn,
        "{label}: Open Record использует {value}.",
    ),
    (
        Key::IndicatorBusySystem,
        "{label}: {what}, общая загрузка {system}.",
    ),
    (Key::IndicatorUnmeasured, "{label}: не измерено."),
    (
        Key::IndicatorMemoryInUse,
        "{used} из {total} занято на этом компьютере",
    ),
    (
        Key::IndicatorMemoryFull,
        "Память: {in_use}, почти вся; система может замедлиться. Закройте другие приложения.",
    ),
    (
        Key::IndicatorMemoryBoth,
        "Память: Open Record использует {value}; {in_use}.",
    ),
    (
        Key::IndicatorMemoryOwn,
        "Память: Open Record использует {value}.",
    ),
    (Key::IndicatorMemorySystem, "Память: {in_use}."),
    (Key::IndicatorMemoryUnmeasured, "Память: не измерено."),
    (
        Key::IndicatorVramUses,
        "Видеопамять: Open Record использует {value}.",
    ),
    (Key::IndicatorVramUnmeasured, "Видеопамять: не измерено."),
    (Key::IndicatorEncoder, "Кодировщик: загрузка {value}."),
    (
        Key::IndicatorEncoderHigh,
        "Кодировщик: загрузка {value}; кадры могут теряться. Снизьте разрешение, частоту кадров \
         или пресет кодировщика.",
    ),
    (Key::IndicatorNoFrame, "ни одного кадра"),
    (Key::IndicatorOneFrame, "{count} кадр"),
    (Key::IndicatorFrames, "{count} {count:кадр|кадра|кадров}"),
    (
        Key::IndicatorDropped,
        "Потери: {counted} с запуска вывода{share}.",
    ),
    (
        Key::IndicatorDroppedRising,
        "Потери: {counted} с запуска вывода{share}, и они продолжаются. Закройте другие \
         приложения или снизьте настройки вывода.",
    ),
    (
        Key::IndicatorDroppedMany,
        "Потери: {counted} с запуска вывода{share}, много прямо сейчас. Закройте другие \
         приложения или снизьте настройки вывода.",
    ),
    (
        Key::IndicatorDiskAmple,
        "Диск: {value} свободно там, куда идёт запись.",
    ),
    (
        Key::IndicatorDiskLow,
        "Диск: {value} свободно там, куда идёт запись, это мало; запись остановится, прежде чем \
         диск заполнится.",
    ),
    (
        Key::IndicatorDiskCritical,
        "Диск: {value} свободно, ниже порога остановки; запись останавливается, файл сохраняется.",
    ),
];
