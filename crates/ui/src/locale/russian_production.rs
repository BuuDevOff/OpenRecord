//! The Russian texts of `english_production.rs`.

use super::Key;

/// The keys of the Production tab with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::StreamNoServer, "Нет сервера или ключа"),
    (Key::StreamNoProtocol, "Протокол не подходит"),
    (Key::StreamNoCodec, "Кодек не принят"),
    (Key::StreamNoAac, "Нет кодировщика AAC"),
    (Key::StreamBadUrl, "Адрес не подходит"),
    (Key::StreamNoHost, "Сервер не найден"),
    (Key::StreamRefused, "В соединении отказано"),
    (Key::StreamTimedOut, "Сервер не ответил"),
    (Key::StreamLost, "Соединение потеряно"),
    (Key::StreamStalled, "Сеть не отвечает"),
    (Key::StreamCertificate, "Сертификат отклонён"),
    (Key::StreamTls, "Нет защищённой связи"),
    (Key::StreamHandshake, "Рукопожатие не прошло"),
    (Key::StreamRejected, "Ключ потока отклонён"),
    (Key::StreamProtocolError, "Плохие данные сервера"),
    (Key::StreamPluginOff, "Плагин не запущен"),
    (Key::StreamPluginBehind, "Плагин не успевает"),
    (Key::StreamPluginRefused, "Плагин недоступен"),
    (Key::StreamInternal, "Неполадка в Open Record"),
    (
        Key::StreamWhyNotConfigured,
        "у площадки нет подходящего адреса сервера или ключа потока",
    ),
    (
        Key::StreamWhyUnsupportedProtocol,
        "этот протокол пока не поддерживается",
    ),
    (
        Key::StreamWhyUnsupportedCodec,
        "протокол не может передавать кодеки трансляции",
    ),
    (
        Key::StreamWhyNoAac,
        "на этом компьютере нет кодировщика AAC для звука",
    ),
    (
        Key::StreamWhyInvalidServerUrl,
        "адрес сервера не подходит для этого протокола",
    ),
    (
        Key::StreamWhyHostNotFound,
        "не удалось определить адрес сервера по его имени",
    ),
    (
        Key::StreamWhyConnectionRefused,
        "сервер отказал в соединении или недоступен",
    ),
    (Key::StreamWhyTimedOut, "сервер не ответил вовремя"),
    (Key::StreamWhyConnectionLost, "соединение потеряно"),
    (Key::StreamWhyStalled, "сеть перестала принимать данные"),
    (
        Key::StreamWhyCertificate,
        "не удалось проверить сертификат сервера",
    ),
    (
        Key::StreamWhyTls,
        "не удалось установить защищённое соединение",
    ),
    (
        Key::StreamWhyHandshake,
        "сервер не завершил рукопожатие протокола",
    ),
    (
        Key::StreamWhyRejected,
        "сервер отклонил трансляцию; проверьте ключ потока",
    ),
    (
        Key::StreamWhyProtocol,
        "сервер прислал данные, нарушающие протокол",
    ),
    (Key::StreamWhyPluginOff, "плагин не запущен"),
    (
        Key::StreamWhyPluginBehind,
        "плагин не успевает за трансляцией",
    ),
    (
        Key::StreamWhyPluginRefused,
        "плагину нельзя принимать трансляцию, или он уже занят другим каналом",
    ),
    (
        Key::StreamWhyInternal,
        "внутренняя ошибка остановила трансляцию",
    ),
    (
        Key::StreamDoKey,
        "Заново скопируйте с платформы сервер и ключ потока в «Настройки > Площадки», затем \
         нажмите «Повторить» в строке канала.",
    ),
    (
        Key::StreamDoSetup,
        "В разделе «Настройки > Площадки» проверьте сервер и ключ потока канала. Если у канала \
         свой холст, проверьте в разделе «Настройки > Видео», что этот холст включён. Затем \
         нажмите «Повторить» в строке канала.",
    ),
    (
        Key::StreamDoCodec,
        "В разделе «Настройки > Площадки» выберите для канала другой кодек или протокол. Для WHIP \
         задайте 0 B-кадров в разделе «Настройки > Вывод», а если канал был включён во время \
         записи, остановите запись. Затем завершите трансляцию и начните её снова.",
    ),
    (
        Key::StreamDoAac,
        "В Linux установите FFmpeg через менеджер пакетов; в выпуске Windows N установите Media \
         Feature Pack. Затем перезапустите Open Record.",
    ),
    (
        Key::StreamDoAddress,
        "Проверьте адрес сервера в разделе «Настройки > Площадки» и подключение компьютера к \
         интернету, затем нажмите «Повторить» в строке канала.",
    ),
    (
        Key::StreamDoServer,
        "Проверьте адрес сервера в разделе «Настройки > Площадки» и то, что сервер работает, \
         затем нажмите «Повторить» в строке канала.",
    ),
    (
        Key::StreamDoNetwork,
        "Проверьте подключение компьютера к интернету, затем нажмите «Повторить» в строке канала. \
         Если соединение сразу теряется снова, проверьте ключ потока: при неверном ключе \
         некоторые платформы просто разрывают связь.",
    ),
    (
        Key::StreamDoCertificate,
        "Проверьте адрес сервера в разделе «Настройки > Площадки» и дату и время на компьютере. \
         Если всё верно, сообщите владельцу сервера, что его сертификат не вызывает доверия.",
    ),
    (
        Key::StreamDoPlugin,
        "В разделе «Настройки > Плагины» проверьте, что плагин включён, а в разделе «Настройки > \
         Площадки» — что его не использует другой канал. Затем нажмите «Повторить» в строке \
         канала.",
    ),
    (
        Key::StreamDoAgain,
        "Нажмите «Повторить» в строке канала. Если это не поможет, завершите трансляцию и начните \
         её снова.",
    ),
    (Key::StreamFailedShort, "Сбой: {reason}"),
    (Key::StreamFailedSentence, "Сбой: {reason}."),
    (Key::StreamKbps, "{kbps}\u{a0}кбит/с"),
    (Key::StreamMbps, "{whole},{tenth}\u{a0}Мбит/с"),
    (Key::StreamLiveFor, "В эфире {time}"),
    (Key::StreamLiveForAt, "В эфире {time} · {bitrate}"),
    (Key::StreamLive, "В эфире"),
    (Key::StreamLiveAt, "В эфире · {bitrate}"),
    (Key::StreamDroppedOne, "{count} потерян"),
    (
        Key::StreamDroppedMany,
        "{count} {count:потерян|потеряно|потеряно}",
    ),
    (
        Key::StreamDroppedSentenceOne,
        "Пока потерян {count} видеокадр ({share}).",
    ),
    (
        Key::StreamDroppedSentenceMany,
        "Пока {count:потерян|потеряно|потеряно} {count} {count:видеокадр|видеокадра|видеокадров} \
         ({share}).",
    ),
    (Key::StreamShare, "{whole},{tenth}\u{a0}%"),
    (Key::StreamShareUnder, "меньше 0,1\u{a0}%"),
    (Key::StreamCongested, "Перегрузка"),
    (
        Key::StreamCongestedSentence,
        "Перегрузка: соединение не успевает, поэтому видеокадры теряются.",
    ),
    (
        Key::StreamReconnecting,
        "Переподключение (попытка {attempt})",
    ),
    (
        Key::StreamReconnectingWhy,
        "Переподключение (попытка {attempt}): {reason}.",
    ),
    (Key::StreamChannelsOne, "{count} канал"),
    (
        Key::StreamChannelsMany,
        "{count} {count:канал|канала|каналов}",
    ),
    (Key::StreamOnOf, "{summary}, {channels}, в эфире: {live}"),
    (Key::StreamCongestedOn, "{summary}, перегрузка: {channels}"),
    (Key::StreamConnecting, "Подключение…"),
    (Key::StreamStopping, "Остановка…"),
    (Key::StreamFailedOn, "{summary}, {channels}"),
    (Key::StreamFailedOnMany, "Сбой: {channels}"),
    (Key::StreamOnAir, "В эфире уже {time}"),
    (Key::StreamNoteJoin, "{first}; {second}"),
    (
        Key::StreamLostFramesOne,
        "в «Программе» потерян {count} кадр",
    ),
    (
        Key::StreamLostFramesMany,
        "в «Программе» {count:потерян|потеряно|потеряно} {count} {count:кадр|кадра|кадров}",
    ),
    (
        Key::StreamLeftOutOne,
        "{count} пакет отброшен из-за метки времени",
    ),
    (
        Key::StreamLeftOutMany,
        "{count} {count:пакет отброшен|пакета отброшено|пакетов отброшено} из-за меток времени",
    ),
    (
        Key::StreamJumpedOne,
        "время трансляции сбивалось {count} раз",
    ),
    (
        Key::StreamJumpedMany,
        "время трансляции сбивалось {count} {count:раз|раза|раз}",
    ),
    (
        Key::StreamDriftedOne,
        "звук разошёлся с изображением {count} раз",
    ),
    (
        Key::StreamDriftedMany,
        "звук разошёлся с изображением {count} {count:раз|раза|раз}",
    ),
    (Key::ChannelOffline, "Не в эфире"),
    (Key::ChannelStopped, "Остановлен"),
    (Key::ChannelConnecting, "Подключение"),
    (Key::ChannelReconnecting, "Переподключение"),
    (Key::ChannelStopping, "Остановка"),
    (Key::ChannelFailed, "Сбой"),
    (Key::ChannelDetail, "{status} · {platform} · {protocol}"),
    (Key::ChannelUnnamed, "Канал без имени"),
    (Key::PlatformUnknown, "Неизвестная платформа"),
    (Key::ChannelRetryName, "Повторить: {channel}"),
    (Key::ChannelSwitchName, "Транслировать на {channel}"),
    (Key::NotifyDroppedOne, "Канал отключился: {reason}."),
    (Key::NotifyDroppedNamed, "Отключился {channel}: {reason}."),
    (
        Key::NotifyStoppedNamed,
        "Трансляция на {channel} прекратилась: {reason}.",
    ),
    (
        Key::NotifyDroppedMany,
        "{count:Отключился|Отключились|Отключились} {count} {count:канал|канала|каналов}: \
         {reason}.",
    ),
    (
        Key::NotifyDroppedBody,
        "Open Record подключит всё снова самостоятельно.",
    ),
    (
        Key::NotifyStoppedOne,
        "Трансляция на канал прекратилась: {reason}.",
    ),
    (
        Key::NotifyStoppedMany,
        "Трансляция прекратилась на {count} {count:канале|каналах|каналах}: {reason}.",
    ),
    (Key::GoLiveLabel, "В эфир"),
    (Key::GoLiveEnd, "Завершить"),
    (Key::GoLiveStartingLabel, "Запуск…"),
    (Key::GoLiveEndingLabel, "Завершение…"),
    (Key::GoLiveChecking, "Проверка трансляции…"),
    (Key::GoLiveNoChannel, "Сначала включите канал."),
    (Key::GoLiveNoScene, "Сначала добавьте сцену."),
    (Key::GoLiveAskTitle, "Завершить трансляцию?"),
    (Key::GoLiveAskPlain, "Она прекратится на всех каналах."),
    (
        Key::GoLiveAskDelayed,
        "Зрители отстают на {left}. Они досмотрят остальное, и трансляция завершится.",
    ),
    (Key::GoLiveCutTitle, "Прервать трансляцию сейчас?"),
    (
        Key::GoLiveCutBody,
        "Зрителям осталось досмотреть {left}. Это пропадёт.",
    ),
    (Key::GoLiveCutNow, "Прервать"),
    (Key::GoLiveCutKeep, "Дать досмотреть"),
    (Key::GoLiveEndsIn, "Конец через {left}"),
    (
        Key::GoLiveCutHint,
        "Прервать трансляцию сейчас, не дожидаясь конца.",
    ),
    (Key::GoLiveStart, "Начать трансляцию на включённых каналах."),
    (Key::GoLiveStop, "Завершить трансляцию на всех каналах."),
    (Key::GoLiveStarting, "Выход в эфир…"),
    (Key::GoLiveStopping, "Завершение трансляции…"),
    (
        Key::GoLiveUploadWarning,
        "Трансляции нужно около {need}\u{a0}кбит/с исходящего канала, это больше допустимых \
         {usable}\u{a0}кбит/с из {capacity}\u{a0}кбит/с ({margin}\u{a0}% остаётся для пиков и \
         другого трафика). Отключите канал, снизьте битрейт или нажмите «В эфир» ещё раз, чтобы \
         всё равно начать.",
    ),
    (
        Key::GoLiveTermsTitle,
        "На нескольких платформах одновременно:",
    ),
    (Key::GoLiveTermsForbidden, "Запрещено: {platforms}."),
    (
        Key::GoLiveTermsConditions,
        "Разрешено с условиями: {platforms}.",
    ),
    (Key::GoLiveTermsUnknown, "Правило неизвестно: {platforms}."),
    (
        Key::GoLiveTermsMore,
        "Это ничему не мешает. Подробности — в разделе «Настройки > Площадки».",
    ),
    (Key::RecordLabel, "Запись"),
    (Key::RecordStopLabel, "Стоп"),
    (Key::RecordStopName, "Остановить запись"),
    (Key::RecordStartingLabel, "Запуск…"),
    (Key::RecordStoppingLabel, "Остановка…"),
    (Key::RecordChecking, "Проверка записи…"),
    (Key::RecordStarting, "Запуск записи…"),
    (Key::RecordStopping, "Остановка записи…"),
    (Key::RecordStartHint, "Начать запись ({shortcut})."),
    (Key::RecordStopHint, "Остановить запись ({shortcut})."),
    (Key::RecordPauseLabel, "Пауза"),
    (Key::RecordResumeLabel, "Продолжить"),
    (Key::RecordPauseName, "Приостановить запись"),
    (Key::RecordResumeName, "Продолжить запись"),
    (
        Key::RecordPauseHint,
        "Приостановить запись; она продолжится в том же файле.",
    ),
    (Key::RecordResumeHint, "Продолжить запись в том же файле."),
    (Key::RecordSaved, "Сохранено: {file}"),
    (Key::RecordSavedLostOne, "Потерян один кадр в {file}"),
    (
        Key::RecordSavedLost,
        "{count:Потерян|Потеряно|Потеряно} {count} {count:кадр|кадра|кадров} в {file}",
    ),
    (Key::RecordPaused, "Пауза: {file}"),
    (Key::RecordRecordingTo, "Идёт запись: {file}"),
    (Key::RecordSaving, "Сохранение {file}…"),
    (
        Key::RecordMissing,
        "Последняя запись перемещена или удалена.",
    ),
];
