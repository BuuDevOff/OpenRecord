//! The Russian texts of `english_refusals.rs`.

use super::Key;

/// The keys of those refusals with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::RefusedItemFlattened, "Этот элемент сплющен до нуля."),
    (
        Key::RefusedItemCut,
        "Этот элемент обрезан слишком большим числом вложенных сцен.",
    ),
    (
        Key::RefusedItemHidden,
        "Источник скрыт: его эффект не может работать.",
    ),
    (
        Key::RefusedAlertsNotDrawn,
        "Не удалось нарисовать виджет оповещений.",
    ),
    (
        Key::RefusedAlertsRange,
        "Настройки виджета оповещений вне допустимых пределов.",
    ),
    (
        Key::RefusedAlertsNoFont,
        "Не установлен шрифт, которым можно нарисовать виджет оповещений.",
    ),
    (
        Key::RefusedChatRange,
        "Настройки виджета чата вне допустимых пределов.",
    ),
    (
        Key::RefusedChatNoFont,
        "Не установлен шрифт, которым можно нарисовать виджет чата.",
    ),
    (Key::RefusedTextNotDrawn, "Не удалось нарисовать текст."),
    (
        Key::RefusedTextNoFont,
        "Не установлен шрифт, которым можно нарисовать текст.",
    ),
    (
        Key::RefusedTextTooLarge,
        "Текст слишком большой для отрисовки: не больше {side} пикселей по стороне и {area} \
         мегапикселей.",
    ),
    (
        Key::RefusedPlaylistNone,
        "Ни одно видео из плейлиста нельзя воспроизвести. {reason}",
    ),
    (
        Key::RefusedSlideImage,
        "Изображение {number} из {total}: {reason}",
    ),
    (
        Key::RefusedNoVideoHere,
        "В этой системе пока нельзя читать видеофайлы.",
    ),
    (Key::RefusedSwitchNotSaved, "Выбор не сохранён ({reason})."),
    (
        Key::RefusedSetupNotFinished,
        "Windows не удалось завершить {action} камеры.",
    ),
    (Key::RefusedSetupInstalling, "установку"),
    (Key::RefusedSetupRemoving, "удаление"),
    (
        Key::RefusedOwnEncoder,
        "Запись идёт через отдельный кодировщик.",
    ),
    (
        Key::RefusedOwnEncoderWhy,
        "Запись идёт через отдельный кодировщик: {reason}.",
    ),
    (
        Key::RefusedOwnPicture,
        "у записи другое изображение, чем у трансляции",
    ),
    (
        Key::RefusedOwnCodec,
        "у записи другой кодек, чем у трансляции",
    ),
    (
        Key::RefusedOwnSize,
        "у записи другой размер, чем у трансляции",
    ),
    (
        Key::RefusedOwnRate,
        "у записи другая частота кадров, чем у трансляции",
    ),
    (
        Key::RefusedOwnContainer,
        "её тип файла не может содержать видео трансляции",
    ),
    (
        Key::RefusedOwnFixedRate,
        "кодировщик трансляции не может менять битрейт на ходу",
    ),
    (
        Key::RefusedDelayNotHere,
        "Мгновенная задержка не работает в этой сборке",
    ),
    (
        Key::RefusedDelayAsk,
        "это сильно снижает задержку: нужно подтверждение",
    ),
    (
        Key::RefusedStreamSettings,
        "слишком много разных настроек трансляции одновременно; задайте нескольким каналам \
         одинаковые",
    ),
    (
        Key::RefusedRelayUrl,
        "адрес ретранслятора не подходит: {reason}",
    ),
    (
        Key::RefusedRelayKey,
        "ключ потока ретранслятора не подходит: {reason}",
    ),
    (Key::RefusedRelayNone, "ретранслятор не задан"),
    (
        Key::RefusedRelayTaken,
        "один из каналов использует идентификатор, зарезервированный для ключа ретранслятора; \
         сначала удалите этот канал",
    ),
    (
        Key::RefusedUploadRange,
        "скорость отправки должна быть от 1 до {max}\u{a0}кбит/с",
    ),
    (Key::RefusedUrlTooLong, "адрес длиннее 2048 байт"),
    (Key::RefusedUrlAscii, "в адресе есть символы не из ASCII"),
    (Key::RefusedUrlSpaces, "в адресе есть пробелы"),
    (Key::RefusedUrlControl, "в адресе есть управляющий символ"),
    (
        Key::RefusedUrlNoScheme,
        "адрес не начинается с протокола, например rtmps://",
    ),
    (
        Key::RefusedUrlScheme,
        "для этого протокола адрес должен начинаться с {scheme}://",
    ),
    (
        Key::RefusedUrlWhip,
        "адрес WHIP должен использовать https; http — только для этого компьютера",
    ),
    (Key::RefusedUrlNoHost, "в адресе нет имени сервера"),
    (
        Key::RefusedUrlHost,
        "сервер в адресе — не имя и не IP-адрес",
    ),
    (
        Key::RefusedUrlPort,
        "порт в адресе — не число от 1 до 65535",
    ),
    (
        Key::RefusedUrlUser,
        "в адресе есть имя пользователя или пароль; введите их в поле ключа потока",
    ),
    (Key::RefusedUrlFragment, "в адресе есть фрагмент #"),
    (
        Key::RefusedUrlSecret,
        "в адресе SRT есть парольная фраза или streamid; парольную фразу введите в её поле, а ID \
         потока — в поле ключа потока",
    ),
    (Key::RefusedKeyEmpty, "ключ потока пуст"),
    (Key::RefusedKeyTooLong, "ключ потока длиннее 1024 байт"),
    (Key::RefusedKeySpaces, "в ключе потока есть пробелы"),
    (
        Key::RefusedKeyControl,
        "в ключе потока есть управляющий символ",
    ),
    (Key::RefusedNodeInput, "вход {id}"),
    (Key::RefusedNodeTrack, "дорожка {id}"),
    (Key::RefusedNodeProcessor, "обработчик {id}"),
    (Key::RefusedNodeConnection, "связь {id}"),
    (Key::RefusedNodeGroup, "группа {id}"),
    (Key::RefusedNodePreset, "пресет {id}"),
    (Key::RefusedNodeEffectPreset, "пресет эффектов {id}"),
    (Key::RefusedWhatTracks, "дорожки"),
    (Key::RefusedWhatInputs, "входы"),
    (Key::RefusedWhatNodes, "узлы"),
    (Key::RefusedWhatConnections, "связи"),
    (Key::RefusedWhatMixes, "миксы площадок"),
    (Key::RefusedWhatGroups, "группы"),
    (Key::RefusedWhatMetadata, "метаданные"),
    (Key::RefusedWhatChains, "цепочки эффектов"),
    (Key::RefusedRouteRecording, "запись"),
    (Key::RefusedRouteStreaming, "трансляция"),
    (Key::RefusedRouteMonitoring, "прослушивание"),
    (Key::RefusedOutputRecorded, "записываемая дорожка {id}"),
    (Key::RefusedOutputStreaming, "микс трансляции"),
    (Key::RefusedOutputVod, "дорожка VOD"),
    (Key::RefusedOutputDestination, "микс площадки {id}"),
    (Key::RefusedIdInUse, "идентификатор {id} уже используется"),
    (
        Key::RefusedIndexPastEnd,
        "позиция {index} выходит за конец ({len})",
    ),
    (
        Key::RefusedWrongEffect,
        "эффект {number} имеет тип {found}, а не {expected}",
    ),
    (
        Key::RefusedSendLevel,
        "уровень должен быть от тишины до +24\u{a0}дБ ({link})",
    ),
    (
        Key::RefusedLimitReached,
        "превышен предел: {what}, не больше {most}",
    ),
    (
        Key::RefusedPasteLimit,
        "после вставки будет превышен предел: {what}, не больше {most}",
    ),
    (
        Key::RefusedNameRules,
        "имя — от 1 до {max} {max:символа|символов|символов}, без управляющих символов",
    ),
    (
        Key::RefusedNoRoom,
        "в маршрутизации нет места для ещё одного входа или выхода",
    ),
    (Key::RefusedAlreadyCaptured, "{name} уже захватывает это"),
    (
        Key::RefusedNoFactoryPreset,
        "встроенного пресета эффектов {number} нет",
    ),
    (
        Key::RefusedEffectPresetLimit,
        "пресетов эффектов может быть не больше {max}",
    ),
    (
        Key::RefusedNoEffectToSave,
        "{node}: нет эффектов для сохранения",
    ),
    (
        Key::RefusedTrimRange,
        "входное усиление должно быть от тишины до +24\u{a0}дБ ({node})",
    ),
    (
        Key::RefusedSyncRange,
        "сдвиг синхронизации должен быть от 0 до 1000\u{a0}мс ({node})",
    ),
    (
        Key::RefusedLinkGainRange,
        "усиление связи {from} → {to} должно быть от тишины до +24\u{a0}дБ",
    ),
    (Key::RefusedNoLink, "нет связи {from} → {to}"),
    (Key::RefusedNothingToUndo, "нечего отменять"),
    (Key::RefusedNothingToRedo, "нечего возвращать"),
    (
        Key::RefusedIdTwice,
        "идентификатор {id} используется несколько раз",
    ),
    (
        Key::RefusedIdCounter,
        "счётчик идентификаторов ({next}) не больше идентификатора {used}",
    ),
    (
        Key::RefusedOverLimit,
        "{what}: {count}, а можно не больше {max}",
    ),
    (Key::RefusedInvalidName, "{subject}: недопустимое имя"),
    (
        Key::RefusedGainOutside,
        "{subject}: усиление вне пределов от 0 до {max}",
    ),
    (
        Key::RefusedPanOutside,
        "{subject}: панорама вне пределов от -1 до 1",
    ),
    (
        Key::RefusedTrimOutside,
        "{subject}: входное усиление должно быть от тишины до +24\u{a0}дБ",
    ),
    (
        Key::RefusedSyncOutside,
        "{subject}: сдвиг синхронизации больше секунды",
    ),
    (
        Key::RefusedMetadataInvalid,
        "{subject}: недопустимый ключ или значение метаданных",
    ),
    (
        Key::RefusedBalanceOutside,
        "{subject}: баланс вне пределов от -1 до 1",
    ),
    (
        Key::RefusedBalanceStereo,
        "{subject}: для баланса нужен стереовход",
    ),
    (
        Key::RefusedKeyNodeMissing,
        "{subject}: управляет узлом, которого нет",
    ),
    (
        Key::RefusedKeyOfKey,
        "{subject}: вход сайдчейна не может управлять другим входом сайдчейна",
    ),
    (
        Key::RefusedKeyTwice,
        "{subject}: тем же узлом управляет другой вход сайдчейна",
    ),
    (
        Key::RefusedLinkIntoInput,
        "{link}: вход не может принимать связь",
    ),
    (
        Key::RefusedLinkFromKey,
        "{link}: вход сайдчейна не питает ни один узел",
    ),
    (
        Key::RefusedLinkToItself,
        "{link}: узел не может питать сам себя",
    ),
    (
        Key::RefusedLinkMissingNode,
        "{link} ссылается на несуществующий узел: {node}",
    ),
    (
        Key::RefusedLinkTwice,
        "{link} соединяет те же узлы, что и {other}",
    ),
    (Key::RefusedLoop, "звук зациклен: {path}"),
    (
        Key::RefusedChannelOutside,
        "{subject}: маршрут {index} использует несуществующий канал",
    ),
    (
        Key::RefusedNoRecordedTrack,
        "не записывается ни одна дорожка",
    ),
    (
        Key::RefusedDefaultTrack,
        "дорожка воспроизведения по умолчанию должна быть одной из записываемых",
    ),
    (
        Key::RefusedRouteNoTrack,
        "маршрут «{route}» ссылается на дорожку {id}, которой нет",
    ),
    (Key::RefusedTrackTwice, "дорожка {id} записывается дважды"),
    (
        Key::RefusedRouteNoBus,
        "маршрут «{route}» ссылается на несуществующую шину: {bus}",
    ),
    (Key::RefusedNotMonitorBus, "{bus} — не шина прослушивания"),
    (
        Key::RefusedNotDeviceOutput,
        "{bus} — не выход на устройство",
    ),
    (Key::RefusedTwoMasters, "шин Master больше одной"),
    (
        Key::RefusedMixNoInput,
        "микс площадки {id} ссылается на несуществующий узел: {node}",
    ),
    (Key::RefusedTwoMixes, "у площадки {id} больше одного микса"),
    (
        Key::RefusedMonitorFeeds,
        "{bus} — шина прослушивания, но питает {output}",
    ),
    (
        Key::RefusedLayoutNoNode,
        "раскладка редактора ссылается на несуществующий узел: {node}",
    ),
    (
        Key::RefusedChainNoNode,
        "цепочка эффектов относится к несуществующему узлу: {node}",
    ),
    (
        Key::RefusedEffectAt,
        "эффекты ({node}), эффект {number}: {error}",
    ),
    (Key::RefusedEffectsOf, "эффекты ({node}): {error}"),
    (
        Key::RefusedLayoutNotEncoded,
        "дорожка {id} — {layout}, а {codec} не может это кодировать",
    ),
    (
        Key::RefusedBitrateNotEncoded,
        "дорожка {id} записывается с {kbps}\u{a0}кбит/с, а {codec} не принимает это для {layout}",
    ),
    (Key::RefusedLayoutStereo, "стерео"),
    (
        Key::RefusedNoDefaultOutput,
        "нет устройства воспроизведения по умолчанию",
    ),
    (
        Key::RefusedNoDefaultInput,
        "нет устройства записи по умолчанию",
    ),
    (
        Key::RefusedNotAnOutput,
        "это звуковое устройство — вход, а не выход",
    ),
    (
        Key::RefusedNotAnInput,
        "это звуковое устройство — выход, а не вход",
    ),
    (Key::RefusedDeviceDisabled, "звуковое устройство отключено"),
    (
        Key::RefusedDeviceNotPresent,
        "звуковое устройство отсутствует",
    ),
    (
        Key::RefusedDeviceUnplugged,
        "к этому звуковому устройству ничего не подключено",
    ),
    (
        Key::RefusedAudioBackend,
        "звуковая система {backend} отказала: {error}",
    ),
    (Key::RefusedMixPlan, "такой микс невозможен: {error}"),
    (Key::RefusedNoTap, "точки прослушивания {number} нет"),
    (
        Key::RefusedTapLimit,
        "слишком много точек прослушивания (не больше {max})",
    ),
    (
        Key::RefusedBufferShort,
        "{frames} {frames:кадр|кадра|кадров} — меньше, чем допускает это устройство (минимум \
         {min})",
    ),
    (
        Key::RefusedBufferLong,
        "{frames} {frames:кадр|кадра|кадров} — больше, чем допускает это устройство (максимум \
         {max})",
    ),
    (
        Key::RefusedBufferStep,
        "это устройство принимает буферы от {min} {min:кадра|кадров|кадров} с шагом {step}; \
         {frames} не подходит, ближайшее значение — {nearest}",
    ),
    (
        Key::RefusedBufferLatency,
        "входной буфер {period} больше задержки звукового движка {latency}; вместо этого входа \
         микшер воспроизводил бы тишину",
    ),
    (Key::RefusedAtCapture, "захват: {error}"),
    (Key::RefusedAtEncoder, "кодировщик: {error}"),
    (Key::RefusedAtFile, "запись файла: {error}"),
    (Key::RefusedAtThread, "рабочий поток: {error}"),
    (Key::RefusedAtSound, "звук: {error}"),
    (Key::RefusedAtPause, "пауза: {error}"),
    (
        Key::RefusedBadPlan,
        "эти настройки записи несовместимы: {error}",
    ),
    (
        Key::RefusedCapturePermission,
        "система не разрешает этот захват: {what}",
    ),
    (
        Key::RefusedCaptureWindowRefused,
        "система не разрешает захватывать это окно",
    ),
    (
        Key::RefusedCaptureConfig,
        "такой захват не поддерживается: {error}",
    ),
    (Key::RefusedCaptureInit, "не удалось начать захват: {error}"),
    (
        Key::RefusedCaptureLost,
        "устройство потеряно, оно может вернуться",
    ),
    (Key::RefusedCaptureLostForGood, "устройство потеряно"),
    (Key::RefusedSourceClosed, "источник закрыт"),
    (
        Key::RefusedBackendFailed,
        "модуль {backend} отказал: {error}",
    ),
    (
        Key::RefusedEncoderConfig,
        "такие настройки кодировщика не поддерживаются: {error}",
    ),
    (
        Key::RefusedEncoderInit,
        "не удалось запустить кодировщик: {error}",
    ),
    (Key::RefusedEncoderLost, "устройство потеряно"),
    (Key::RefusedEncoderFrame, "неподходящий кадр: {error}"),
    (Key::RefusedEncoderBusy, "кодировщик занят"),
    (Key::RefusedFileUnsupported, "не поддерживается: {error}"),
    (Key::RefusedFilePacket, "не удалось записать пакет: {error}"),
    (Key::RefusedFileState, "файл не ожидал этой записи: {error}"),
    (Key::RefusedFileIo, "не удалось записать файл: {error}"),
    (
        Key::RefusedStingerRate,
        "стингер воспроизводится с частотой от {min} до {max}\u{a0}кадр/с",
    ),
    (
        Key::RefusedDefectIndex,
        "индекс фрагментов составлен неправильно",
    ),
];
