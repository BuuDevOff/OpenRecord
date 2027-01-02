//! The Russian texts of `english_inspect.rs`.

use super::Key;

/// The keys of the source inspector's panel with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::InspectCloseName, "Закрыть инспектор"),
    (Key::InspectClose, "Закрыть"),
    (
        Key::InspectInstances,
        "Этот источник используется в {count} {count:месте|местах|местах}. Настройки здесь \
         относятся только к этому экземпляру.",
    ),
    (Key::InspectItemOpacity, "Непрозрачность элемента"),
    (Key::InspectBlend, "Режим наложения"),
    (Key::InspectBlendName, "Режим наложения: {mode}"),
    (Key::InspectFilterOn, "{filter} {number} включён"),
    (Key::InspectUp, "Вверх"),
    (Key::InspectDown, "Вниз"),
    (Key::InspectRemove, "Удалить"),
    (Key::InspectUpName, "Передвинуть {filter} {number} вверх"),
    (Key::InspectDownName, "Передвинуть {filter} {number} вниз"),
    (Key::InspectRemoveName, "Удалить {filter} {number}"),
    (Key::InspectKeyColor, "Цвет ключа"),
    (Key::InspectKeyColorName, "Цвет ключа: {name}"),
    (Key::InspectChooseName, "Выбрать изображение маски"),
    (Key::InspectChoose, "Выбрать…"),
    (
        Key::InspectNoImage,
        "Нет изображения: ничего не маскируется.",
    ),
    (Key::InspectClearName, "Убрать изображение маски"),
    (Key::InspectClear, "Убрать"),
    (Key::InspectMaskChannel, "Канал маски"),
    (Key::InspectChannel, "Канал"),
    (Key::InspectAlpha, "Альфа"),
    (Key::InspectLuma, "Яркость"),
    (Key::InspectMaskChannelName, "Канал маски: {name}"),
    (Key::InspectInvertName, "Инвертировать маску"),
    (Key::InspectInvert, "Инвертировать"),
    (Key::InspectTitle, "Эффекты: {name}"),
    (Key::InspectFilters, "Фильтры в порядке применения"),
    (Key::InspectNoFilter, "Фильтров пока нет."),
    (
        Key::InspectNoSource,
        "Непрозрачность, режим наложения и фильтры есть только у элемента, который показывает \
         источник.",
    ),
    (Key::InspectNotApplied, "Изменение не применено: {error}."),
    (Key::InspectMagenta, "Пурпурный"),
    (Key::InspectReconnectName, "Переподключить источник"),
];
