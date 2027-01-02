//! The Russian texts of `english_widgets.rs`.

use super::Key;

/// The keys of the widget editors and the alerts with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SourceKindAlertWidget, "Виджет оповещений"),
    (Key::WidgetFont, "Шрифт"),
    (Key::WidgetFontSans, "Без засечек"),
    (Key::WidgetFontSerif, "С засечками"),
    (Key::WidgetFontMonospace, "Моноширинный"),
    (Key::WidgetTextSize, "Размер текста: {size}\u{a0}пкс"),
    (Key::WidgetLarger, "Крупнее"),
    (Key::WidgetSmaller, "Мельче"),
    (Key::WidgetLargest, "Это самый большой размер."),
    (Key::WidgetSmallest, "Это самый маленький размер."),
    (Key::WidgetTextColor, "Цвет текста"),
    (Key::WidgetBackground, "Фон"),
    (Key::WidgetOpacityValue, "Непрозрачность: {percent}\u{a0}%"),
    (Key::WidgetMarginValue, "Внутренний отступ: {px}\u{a0}пкс"),
    (Key::WidgetColorWhite, "Белый"),
    (Key::WidgetColorBlack, "Чёрный"),
    (Key::WidgetColorViolet, "Фиолетовый"),
    (Key::WidgetColorYellow, "Жёлтый"),
    (Key::WidgetColorGrey, "Серый"),
    (Key::WidgetColorOther, "Другой"),
    (Key::WidgetBackgroundNone, "Нет"),
    (Key::WidgetBackgroundDim, "Полупрозрачный"),
    (Key::WidgetBackgroundDark, "Тёмный"),
    (Key::WidgetOn, "Включено"),
    (Key::WidgetOff, "Выключено"),
    (Key::WidgetShown, "Показано"),
    (Key::WidgetHidden, "Скрыто"),
    (Key::WidgetSizeCaption, "Размер: {width} × {height}"),
    (
        Key::WidgetLayoutLandscape,
        "Размер для горизонтального холста",
    ),
    (Key::WidgetLayoutPortrait, "Размер для вертикального холста"),
    (
        Key::WidgetNeedsChat,
        "Получает данные из ваших чатов: откройте чат до выхода в эфир, иначе виджет останется \
         пустым.",
    ),
    (Key::ChatWidgetAuthorColors, "Имена цветами платформ"),
    (Key::ChatWidgetSpacingValue, "Интервал: {px}\u{a0}пкс"),
    (Key::ChatWidgetBadges, "Значки платформ"),
    (
        Key::ChatWidgetLifetimeValue,
        "Сообщения остаются: {secs}\u{a0}с",
    ),
    (
        Key::ChatWidgetLifetimeForever,
        "Сообщения остаются, пока их не вытеснят новые",
    ),
    (Key::ChatWidgetCountValue, "Показывать сообщений: {count}"),
    (Key::ChatWidgetLinks, "Ссылки"),
    (Key::ChatWidgetPortrait, "На мобильном холсте"),
    (Key::ChatWidgetPortraitItem, "Там, где его элемент"),
    (Key::ChatWidgetPortraitTop, "Сверху"),
    (Key::ChatWidgetPortraitMiddle, "Посередине"),
    (Key::ChatWidgetPortraitBottom, "Снизу"),
    (Key::AlertWidgetAccent, "Акцентный цвет"),
    (Key::AlertWidgetAnimation, "Анимация"),
    (Key::AlertAnimationNone, "Нет"),
    (Key::AlertAnimationFade, "Затухание"),
    (Key::AlertAnimationSlide, "Сдвиг"),
    (Key::AlertAnimationPop, "Всплывание"),
    (
        Key::AlertWidgetShownValue,
        "Каждое оповещение остаётся: {secs}\u{a0}с",
    ),
    (
        Key::AlertWidgetGapValue,
        "Пауза между оповещениями: {secs}\u{a0}с",
    ),
    (
        Key::AlertWidgetPerMinuteValue,
        "Не больше {count} {count:оповещения|оповещений|оповещений} в минуту",
    ),
    (Key::AlertWidgetMessages, "Сообщения зрителей"),
    (Key::AlertWidgetKinds, "Показывать оповещения:"),
    (
        Key::AlertWidgetFrom,
        "Twitch сообщает о подписках, подарках, рейдах и Cheers. YouTube сообщает о спонсорстве, \
         подарках и платных сообщениях.",
    ),
    (
        Key::AlertWidgetNotFrom,
        "Open Record пока не получает фолловы ни с одной платформы и не получает оповещения от \
         Kick.",
    ),
    (Key::AlertKindFollow, "Фолловы"),
    (Key::AlertKindSubscription, "Подписки"),
    (Key::AlertKindGifted, "Подарочные подписки"),
    (Key::AlertKindRaid, "Рейды"),
    (Key::AlertKindCheer, "Cheers (Bits)"),
    (Key::AlertKindDonation, "Донаты"),
    (Key::AlertWidgetTestSection, "Тестовые оповещения"),
    (
        Key::AlertWidgetTestCaption,
        "Только в этом виджете. Они попадут в запись или трансляцию.",
    ),
    (Key::AlertWidgetTest, "Тест: {kind}"),
    (Key::AlertWidgetSkip, "Пропустить показанное"),
    (Key::AlertWidgetClear, "Убрать ожидающие"),
    (
        Key::AlertTestQueued,
        "Тестовое оповещение добавлено в очередь этого виджета.",
    ),
    (
        Key::AlertTestQueueFull,
        "В очереди слишком много оповещений. Сначала пропустите или уберите их.",
    ),
    (
        Key::AlertTestNoWidget,
        "Этого виджета оповещений нет в сценах.",
    ),
    (
        Key::AlertTestNotDrawn,
        "Сейчас этот виджет нигде не показан. Покажите его в предпросмотре, затем проверьте.",
    ),
    (Key::AlertPhraseFollow, "Новый фолловер: {name}"),
    (
        Key::AlertPhraseFollows,
        "{name} и ещё {count} {count:новый фолловер|новых фолловера|новых фолловеров}",
    ),
    (
        Key::AlertPhraseFollowAndOne,
        "{name} и ещё 1 новый фолловер",
    ),
    (Key::AlertPhraseSubscription, "Новая подписка: {name}"),
    (
        Key::AlertPhraseResubscription,
        "{name}: {months} {months:месяц|месяца|месяцев} подписки",
    ),
    (
        Key::AlertPhraseGiftedSubscription,
        "{name} получает подписку в подарок",
    ),
    (
        Key::AlertPhraseGiftedSubscriptions,
        "{name} дарит {count} {count:подписку|подписки|подписок}",
    ),
    (
        Key::AlertPhraseOneSubscriptionGiven,
        "{name} дарит 1 подписку",
    ),
    (
        Key::AlertPhraseRaid,
        "{name} проводит рейд: {viewers} {viewers:зритель|зрителя|зрителей}",
    ),
    (Key::AlertPhraseRaidOfOne, "{name} проводит рейд: 1 зритель"),
    (Key::AlertPhraseCheerOfOne, "{name} отправляет 1 Bit"),
    (Key::AlertPhraseCheer, "{name} отправляет {bits} Bits"),
    (Key::AlertPhraseDonation, "{name}: донат {amount}"),
    (Key::AlertTestName, "Тестовый зритель"),
    (Key::AlertTestMessage, "Это тестовое оповещение."),
];
