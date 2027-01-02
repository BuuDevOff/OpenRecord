//! The Russian texts of `english_studio.rs`.

use super::Key;

/// The keys of the transition settings with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::StudioSettingsOne, "Переход: {transition}"),
    (Key::StudioSettingsEach, "Переход: свой на каждый холст"),
    (Key::StudioSettings, "Настройки перехода"),
    (
        Key::StudioSettingsFor,
        "К каким холстам относятся настройки",
    ),
    (Key::StudioSettingsLine, "{canvas}: {transition}"),
    (Key::StudioKind, "Вид перехода"),
    (Key::StudioKindCut, "Склейка"),
    (Key::StudioKindFade, "Затухание"),
    (Key::StudioKindWipe, "Шторка"),
    (Key::StudioKindStinger, "Стингер"),
    (Key::StudioTimed, "{kind}, {ms}\u{a0}мс"),
    (Key::StudioWiped, "{kind}, {ms}\u{a0}мс · {direction}"),
    (Key::StudioDirection, "Куда движется шторка"),
    (Key::StudioWipeLeft, "Влево"),
    (Key::StudioWipeRight, "Вправо"),
    (Key::StudioWipeUp, "Вверх"),
    (Key::StudioWipeDown, "Вниз"),
    (Key::StudioDuration, "Длительность в миллисекундах"),
    (Key::StudioRange, "От {min} до {max}."),
    (
        Key::StudioNotInRange,
        "Введите целое число от {min} до {max}.",
    ),
    (Key::StudioStingerChoose, "Выбрать папку…"),
    (
        Key::StudioStingerNone,
        "Выберите папку стингера: изображения с прозрачностью, по одному на кадр, в порядке имён \
         файлов. До этого переход остаётся прежним.",
    ),
    (Key::StudioStingerFolder, "Папка: {folder}"),
    (Key::StudioStingerReading, "Чтение изображений…"),
    (Key::StudioStingerRate, "Изображений в секунду"),
    (Key::StudioStingerCut, "Точка склейки в миллисекундах"),
    (
        Key::StudioStingerCutHelp,
        "Когда новая сцена сменяет старую, до {max}.",
    ),
    (
        Key::StudioStingerRefused,
        "Стингер не использован: {reason}",
    ),
    (
        Key::StudioStingerLength,
        "При такой частоте изображения должны длиться от {min} до {max} \
         {max:миллисекунды|миллисекунд|миллисекунд}. Переход остался прежним.",
    ),
    (
        Key::StudioStingerNotReady,
        "Вместо стингера идёт склейка: {reason}",
    ),
    (
        Key::ServiceTheStingerFramesCannotBePlayed,
        "Кадры стингера нельзя воспроизвести с такой частотой кадров и точкой склейки.",
    ),
    (
        Key::ServiceStingerFrameOfFailed,
        "Кадр стингера {number} из {total}: {error}",
    ),
    (
        Key::ServiceAStingerLastsBetween,
        "стингер длится от {min} до {max} {max:миллисекунды|миллисекунд|миллисекунд}",
    ),
    (
        Key::ServiceAStingerCutPointIsWithin,
        "точка склейки стингера должна быть в пределах его длительности",
    ),
    (Key::StudioProgramMobile, "Программа, мобильный холст"),
    (Key::StudioPreviewSwitch, "{canvas}: предпросмотр холста"),
    (Key::StudioPreviewOff, "Предпросмотр выключен"),
];
