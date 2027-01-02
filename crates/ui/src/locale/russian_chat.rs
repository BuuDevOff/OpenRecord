//! The Russian texts of `english_chat.rs`.

use super::Key;

/// The keys of the chat panel and the chat widget with their Russian
/// text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ChatTitleGlobal, "Общий чат"),
    (Key::ChatTitleProvider, "Чат {provider}"),
    (Key::ChatHide, "Скрыть чат"),
    (Key::ChatPin, "Закрепить чат"),
    (Key::ChatUnpin, "Открепить чат"),
    (
        Key::ChatPinned,
        "Закреплён: чат остаётся открытым, когда открывается другая панель.",
    ),
    (Key::ChatNotConnected, "Ни один чат не подключён"),
    (
        Key::ChatNotConnectedBody,
        "Включите в настройках площадку Twitch, YouTube или Kick, затем снова откройте чат.",
    ),
    (Key::ChatNoMessages, "Сообщений пока нет"),
    (Key::ChatNoMessagesBody, "Новые сообщения появляются внизу."),
    (
        Key::ChatNoMatch,
        "Под фильтры не подходит ни одно сообщение.",
    ),
    (Key::ChatRemoved, "Сообщение удалено."),
    (
        Key::ChatShowingLast,
        "{count:Показано последнее|Показаны последние|Показаны последние} {count} \
         {count:сообщение|сообщения|сообщений}.",
    ),
    (
        Key::ChatChannelsJoined,
        "Подключено чатов: {joined} из {total}.",
    ),
    (Key::ChatFailed, "{channel}: {reason} Нажмите «Повторить»."),
    (
        Key::ChatBadChannel,
        "{channel}: такое имя канала не подходит для этой платформы. Исправьте его в разделе \
         «Настройки > Площадки» и нажмите «Повторить».",
    ),
    (
        Key::ChatSignedOut,
        "{channel}: вход в этот аккаунт больше не действует, поэтому чат можно читать, но нельзя \
         писать в него. Войдите снова в разделе «Настройки > Аккаунты» и нажмите «Повторить».",
    ),
    (Key::ChatTryAgain, "Повторить"),
    (
        Key::ChatReconnecting,
        "{channel}: нет подключения, Open Record продолжает попытки. {reason}",
    ),
    (
        Key::ChatSignInToUse,
        "{channel}: чтобы пользоваться этим чатом, войдите в разделе «Настройки > Аккаунты» и \
         нажмите «Повторить».",
    ),
    (
        Key::ChatNotSent,
        "{channel}: ваше последнее сообщение не отправлено. {reason}",
    ),
    (
        Key::ChatWriteOnly,
        "{channel}: Open Record может писать в этот чат, но платформа не даёт его читать.",
    ),
    (
        Key::ChatNotLive,
        "{channel}: этот чат откроется вместе с трансляцией.",
    ),
    (Key::ChatNewMessages, "Новых сообщений: {count}"),
    (Key::ChatBadgeBroadcaster, "Стример"),
    (Key::ChatBadgeModerator, "Модератор"),
    (Key::ChatBadgeVip, "VIP"),
    (Key::ChatBadgeSubscriber, "Подписчик"),
    (Key::ChatBadgeVerified, "Подтверждён"),
    (Key::ChatAllPlatforms, "Все платформы"),
    (Key::ChatSearch, "Поиск по сообщениям"),
    (Key::ChatUser, "Фильтр по пользователю"),
    (Key::ChatLinksAny, "Все сообщения"),
    (Key::ChatLinksOnly, "Со ссылками"),
    (Key::ChatLinksNone, "Без ссылок"),
    (Key::ChatEmotePictures, "Картинки эмоутов"),
    (Key::ChatAvatars, "Аватары"),
    (
        Key::ChatPicturesNote,
        "Если включить, изображения загружаются с серверов платформы.",
    ),
    (Key::ChatAll, "Все"),
    (Key::ChatSearchOpen, "Поиск и фильтр"),
    (Key::ChatSearchActive, "Поиск и фильтр: фильтр включён"),
    (Key::ChatOptions, "Изображения"),
    (Key::ChatLinks, "Ссылки"),
    (Key::ChatClearFilters, "Сбросить фильтры"),
    (Key::ChatOpenDestinations, "Открыть площадки"),
    (Key::ChatCount, "{count} / {max}"),
    (Key::ChatEmoji, "Эмодзи"),
    (Key::ChatEmojiSearch, "Поиск эмодзи"),
    (Key::ChatEmojiNone, "Эмодзи не найдены."),
    (Key::ChatEmojiFound, "Результаты"),
    (Key::ChatEmojiRecent, "Недавние"),
    (Key::ChatEmojiEmotes, "Эмоуты из этого чата"),
    (Key::ChatEmojiSmileys, "Смайлики"),
    (Key::ChatEmojiGestures, "Жесты и сердца"),
    (Key::ChatEmojiGaming, "Игры и праздники"),
    (Key::ChatEmojiNature, "Животные и природа"),
    (Key::ChatEmojiFood, "Еда и напитки"),
    (Key::ChatEmojiObjects, "Предметы и поездки"),
    (Key::ChatEmojiSymbols, "Символы"),
    (Key::ChatSendTo, "Отправить в:"),
    (
        Key::ChatNoTargets,
        "Добавьте площадку в настройках, чтобы писать в её чат.",
    ),
    (Key::ChatReadOnly, "Только чтение"),
    (Key::ChatMessage, "Написать сообщение"),
    (Key::ChatSend, "Отправить"),
    (Key::ChatSent, "Отправлено во все выбранные каналы."),
    (
        Key::ChatSentToOthers,
        "Отправлено в остальные выбранные каналы.",
    ),
    (Key::ChatWriteFirst, "Сначала напишите сообщение."),
    (
        Key::ChatTooLong,
        "Сообщение длиннее {max} {max:символа|символов|символов}.",
    ),
    (Key::ChatChooseTarget, "Выберите канал для отправки."),
    (Key::ChatOutcome, "{channel}: {reason}"),
    (Key::ChatReasonNotJoined, "Этот чат не подключён."),
    (
        Key::ChatReasonReadOnly,
        "Этот чат можно читать, но писать в него нельзя.",
    ),
    (
        Key::ChatReasonNotSignedIn,
        "Войдите на эту платформу, чтобы писать в её чат.",
    ),
    (
        Key::ChatReasonTooLong,
        "Эта платформа принимает не больше {max} {max:символа|символов|символов}.",
    ),
    (
        Key::ChatReasonRateLimited,
        "Слишком много сообщений: подождите {seconds}\u{a0}с.",
    ),
    (Key::ChatReasonNetwork, "Сервер чата недоступен."),
    (
        Key::ChatReasonTls,
        "Не удалось установить защищённое соединение с сервером чата.",
    ),
    (
        Key::ChatReasonCertificate,
        "Сертификат сервера чата не вызывает доверия.",
    ),
    (Key::ChatReasonRefused, "Сервер чата отказал в подключении."),
    (
        Key::ChatReasonProtocol,
        "Сервер чата ответил неожиданным образом.",
    ),
    (Key::ChatReasonClosed, "Соединение с чатом закрыто."),
    (
        Key::ChatReasonInvalidChannel,
        "Такое имя канала не подходит для этой платформы.",
    ),
    (
        Key::ChatReasonQuotaUsed,
        "Дневной лимит платформы для этого чата исчерпан.",
    ),
    (Key::ChatReasonMessageRefused, "Платформа отклонила его."),
    (Key::ChatTimeUtc, "{time} UTC"),
    (
        Key::ChatMessageLabel,
        "{author}, {platform}, {time}: {text}",
    ),
    (Key::SourceKindChatWidget, "Виджет чата"),
];
