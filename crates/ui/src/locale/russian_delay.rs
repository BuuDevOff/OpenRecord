//! The Russian texts of `english_delay.rs`.

use super::Key;

/// The keys of the Instant Delay page with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CategoryInstantDelay, "Мгновенная задержка"),
    (
        Key::CategoryInstantDelaySummary,
        "Задержка трансляции, ваши пресеты и подтверждение перед снижением.",
    ),
    (
        Key::SearchWordsInstantDelay,
        "Задержка трансляции, задержка эфира, стримснайпинг, снайпинг, латентность, защита",
    ),
    (
        Key::SearchWordsDelayPerformance,
        "Кэш, диск, запись, чтение, скорость, память",
    ),
    (
        Key::DelayNotRunning,
        "Эти настройки сохраняются для мгновенной задержки; эта сборка пока не задерживает \
         трансляцию.",
    ),
    (
        Key::DelayAppliesAtGoLive,
        "Сохранённые здесь задержки действуют со следующего выхода в эфир. Во время трансляции \
         меняйте задержку рядом с кнопкой «В эфир».",
    ),
    (Key::DelayReading, "Чтение сохранённой задержки…"),
    (Key::DelaySection, "Задержка"),
    (Key::DelayUnitTitle, "Показывать задержку в"),
    (Key::DelayUnitSeconds, "Секундах"),
    (Key::DelayUnitMinutes, "Минутах и секундах"),
    (Key::DelaySecondsLabel, "Задержка в секундах"),
    (Key::DelaySecondsHelp, "Целые секунды, от 0 до 1200."),
    (Key::DelayMinutesLabel, "Задержка в формате ММ:СС"),
    (
        Key::DelayMinutesHelp,
        "Минуты и секунды, от 00:00 до 20:00.",
    ),
    (Key::DelaySecondsValue, "{seconds}\u{a0}с"),
    (Key::DelaySliderName, "Задержка с точностью до секунды"),
    (Key::DelayLess, "На секунду меньше"),
    (Key::DelayMore, "На секунду больше"),
    (Key::DelayRevert, "Вернуть"),
    (Key::DelaySaved, "Сохранено."),
    (
        Key::DelayNotSaved,
        "Не удалось сохранить настройки задержки: {reason}.",
    ),
    (Key::DelayErrorEmpty, "Введите задержку."),
    (
        Key::DelayErrorNegative,
        "Задержка не может быть отрицательной.",
    ),
    (Key::DelayErrorFraction, "Задержка — целое число секунд."),
    (
        Key::DelayErrorAboveMaximum,
        "Задержка — не больше 1200 секунд (20:00).",
    ),
    (
        Key::DelayErrorSecondsField,
        "Секунды в ММ:СС — от 00 до 59.",
    ),
    (Key::DelayErrorInvalid, "Введите целые секунды или ММ:СС."),
    (
        Key::DelayDropQuestion,
        "Снизить задержку с {from} до {to}? Трансляция будет удерживаться меньше времени.",
    ),
    (Key::DelayDropKeep, "Оставить {from}"),
    (Key::DelayDropConfirm, "Снизить до {to}"),
    (Key::DelayDropSection, "Снижение задержки"),
    (Key::DelayDropAsk, "Спрашивать перед большим снижением"),
    (
        Key::DelayDropAskHelp,
        "Снижение на 10 секунд и больше, которое уменьшает задержку вдвое, или снижение на 5 \
         минут и больше.",
    ),
    (Key::DelayPresetsSection, "Ваши пресеты"),
    (
        Key::DelayPresetsNone,
        "Пресетов пока нет. Дайте имя задержке выше, чтобы сохранить её.",
    ),
    (Key::DelayPresetNameLabel, "Имя пресета"),
    (
        Key::DelayPresetNameHelp,
        "Сохраняет задержку выше под этим именем, не больше 32 символов.",
    ),
    (Key::DelayPresetAdd, "Добавить пресет"),
    (Key::DelayPresetUse, "Применить"),
    (Key::DelayPresetUseName, "Применить {name}, {delay}"),
    (Key::DelayPresetRename, "Переименовать"),
    (Key::DelayPresetRenameName, "Переименовать {name}"),
    (Key::DelayPresetRenameLabel, "Новое имя"),
    (Key::DelayPresetRenameCancel, "Отмена"),
    (Key::DelayPresetDelete, "Удалить"),
    (Key::DelayPresetDeleteName, "Удалить {name}"),
    (Key::DelayPresetNameEmpty, "Дайте пресету имя."),
    (
        Key::DelayPresetNameTooLong,
        "Имя пресета — не больше 32 символов.",
    ),
    (
        Key::DelayPresetNameControl,
        "Имя пресета — одна строка текста.",
    ),
    (
        Key::DelayPresetNameTaken,
        "Такое имя уже есть у другого пресета.",
    ),
    (
        Key::DelayPresetFull,
        "У вас 16 пресетов, это максимум. Удалите один, чтобы добавить другой.",
    ),
    (Key::DelayPresetMissing, "Этого пресета больше нет."),
    (Key::DelayPresetKeysSet, "Задать клавиши"),
    (
        Key::DelayPresetKeysSetName,
        "Задать сочетание клавиш для {name}",
    ),
    (Key::DelayPresetKeysChange, "Изменить клавиши"),
    (
        Key::DelayPresetKeysChangeName,
        "Изменить сочетание клавиш для {name}, сейчас {keys}",
    ),
    (Key::DelayPresetKeysCancel, "Отмена"),
    (
        Key::DelayPresetKeysCancelName,
        "Прекратить ввод клавиш для {name}",
    ),
    (Key::DelayPresetKeysRemove, "Убрать клавиши"),
    (
        Key::DelayPresetKeysRemoveName,
        "Убрать сочетание клавиш для {name}",
    ),
    (Key::DelayPresetKeysPress, "Нажмите клавиши"),
    (
        Key::DelayPresetKeysPressName,
        "Нажмите клавиши, которые будут применять {name} на вкладке «Студия». Esc — отмена.",
    ),
    (
        Key::DelayPresetKeysHeld,
        "{keys} занято другим сочетанием вкладки «Студия»: см. страницу «Горячие клавиши».",
    ),
    (
        Key::DelayPresetKeysHeldBy,
        "{keys} уже применяет ваш пресет {name}.",
    ),
    (
        Key::DelayPresetKeysRefused,
        "{keys} нельзя назначить: удерживайте клавишу-модификатор с буквой или цифрой либо \
         используйте функциональную клавишу.",
    ),
    (
        Key::DelayPresetKeysIdle,
        "Это сочетание ничего не делает: его клавиши теперь заняты другим. Задайте другие клавиши.",
    ),
    (
        Key::DelayPresetKeysInvalid,
        "Эти клавиши нельзя сохранить как сочетание.",
    ),
    (
        Key::DelayPresetKeysTaken,
        "Это сочетание уже есть у другого пресета.",
    ),
    (Key::DelayFolderSection, "Папка файла задержки"),
    (
        Key::DelayFolderHelp,
        "В ней хранится задержанная трансляция. Файл удаляется, когда задержка прекращается.",
    ),
    (Key::DelayFolderReading, "Чтение папки…"),
    (
        Key::DelayFolderOriginDefault,
        "По умолчанию: папка кэша Open Record.",
    ),
    (
        Key::DelayFolderNone,
        "В этой системе не указана папка кэша. Выберите папку.",
    ),
    (
        Key::DelayFolderFree,
        "На этом диске свободно {free}\u{a0}ГБ из {total}\u{a0}ГБ.",
    ),
    (
        Key::DelayFolderFreeUnknown,
        "Не удалось узнать свободное место на этом диске.",
    ),
    (Key::DelayFolderChoose, "Выбрать папку"),
    (Key::DelayFolderUseDefault, "По умолчанию"),
    (
        Key::DelayFolderUnavailable,
        "Выбор папки для задержки недоступен в этой сборке.",
    ),
    (Key::DelayStorageSection, "Хранение"),
    (Key::DelayProfileTitle, "Профиль"),
    (Key::DelayProfileCompetitive, "Соревнование"),
    (Key::DelayProfileBalanced, "Баланс"),
    (
        Key::DelayProfileCompetitiveHelp,
        "Минимум нагрузки во время игры: задержанная трансляция ждёт на диске, памяти нужно всего \
         несколько МБ.",
    ),
    (
        Key::DelayProfileBalancedHelp,
        "Вы сами выбираете, где ждёт задержанная трансляция.",
    ),
    (Key::DelayStorageTitle, "Хранить задержанную трансляцию"),
    (Key::DelayStorageDisk, "На диске"),
    (Key::DelayStorageHybrid, "На диске и в памяти"),
    (Key::DelayStorageMemory, "Только в памяти"),
    (
        Key::DelayStorageDiskHelp,
        "Любая задержка, несколько МБ памяти.",
    ),
    (Key::DelayPerformance, "Режим производительности"),
    (
        Key::DelayPerformanceOnHelp,
        "Пишет прямо на диск и не занимает кэш.",
    ),
    (
        Key::DelayPerformanceOffHelp,
        "Идёт через системный кэш: быстрее, но кэш может вырасти.",
    ),
    (
        Key::DelayPerformanceWhere,
        "Действует для следующей задержки и для клипов на диске. Если диск не принимает прямую \
         запись, используется кэш. На записи не влияет.",
    ),
    (
        Key::DelayStorageHybridHelp,
        "Самая свежая часть читается из памяти. На диск всё равно записывается всё.",
    ),
    (
        Key::DelayStorageMemoryHelp,
        "Для коротких задержек: на диск ничего не записывается.",
    ),
    (Key::DelayMemoryLimitLabel, "Предел памяти в МБ"),
    (
        Key::DelayMemoryLimitHelp,
        "Целое число МБ, от {least} до {most}.",
    ),
    (
        Key::DelayMemoryLimitRefused,
        "Предел памяти — целое число от {least} до {most}.",
    ),
    (Key::DelayDiskLimitLabel, "Предел диска в ГБ"),
    (
        Key::DelayDiskLimitHelp,
        "Целое число ГБ, до {disk}. При 0 предел — только свободное место.",
    ),
    (
        Key::DelayDiskLimitRefused,
        "Предел диска — целое число от 0 до {disk}.",
    ),
    (
        Key::DelayEstimateDisk,
        "{delay} при битрейте до {rate}\u{a0}Мбит/с занимает не больше {disk}\u{a0}ГБ на диске и \
         {memory}\u{a0}МБ памяти.",
    ),
    (
        Key::DelayEstimateMemory,
        "{delay} при битрейте до {rate}\u{a0}Мбит/с занимает не больше {memory}\u{a0}МБ памяти. \
         На диск ничего не записывается.",
    ),
    (
        Key::DelayEstimateWrites,
        "Записывает до {second}\u{a0}МБ в секунду, {hour}\u{a0}ГБ за час трансляции.",
    ),
    (
        Key::DelayEstimateOver,
        "Эта задержка не укладывается в пределы: с ней трансляция не начнётся.",
    ),
    (
        Key::DelayPolicyNotRead,
        "Не удалось прочитать настройки хранения: {reason}.",
    ),
    (
        Key::DelayPolicyNotSaved,
        "Не удалось сохранить настройки хранения: {reason}.",
    ),
    (
        Key::DelayEffectsSection,
        "Пока задержка накапливается и когда она уменьшается",
    ),
    (
        Key::DelayEffectsCompetitive,
        "Повторяет последние моменты, которые видели зрители. «Баланс» добавляет картинку, видео \
         или сцену, «Кино» — замедление.",
    ),
    (
        Key::DelayEffectsBalanced,
        "«Кино» добавляет замедление, надпись REPLAY и более быстрое сокращение отставания.",
    ),
    (Key::DelayProfileCinematic, "Кино"),
    (
        Key::DelayProfileCinematicHelp,
        "Повторы и ускоренные фрагменты кодируются заново, пока вы играете, для этого нужен \
         второй сеанс кодировщика.",
    ),
    (Key::DelayFiller, "Пока задержка накапливается, показывать"),
    (Key::DelayFillerReplay, "Последние моменты"),
    (Key::DelayFillerMedia, "Картинку или видео"),
    (Key::DelayFillerScene, "Сцену"),
    (
        Key::DelayFillerReplayHelp,
        "Моменты, которые зрители уже видели, или картинку паузы, если таких нет.",
    ),
    (
        Key::DelayFillerMediaHelp,
        "Первые 30 секунд файла по кругу. Они уходят без задержки: не выбирайте ничего личного.",
    ),
    (
        Key::DelayFillerSceneHelp,
        "10 секунд сцены по кругу, без звука, захватов, окон и камер: они уходят без задержки.",
    ),
    (Key::DelayFillerChooseFile, "Выбрать файл…"),
    (Key::DelayFillerPrompt, "Выбрать"),
    (Key::DelayFillerNoScene, "Сцен пока нет."),
    (
        Key::DelayFillerSceneGone,
        "Выбранной сцены нет в открытой коллекции сцен: вместо неё идут последние моменты.",
    ),
    (Key::DelayReplays, "Повторять момент не больше"),
    (Key::DelayReplaysNever, "Никогда"),
    (
        Key::DelayReplaysHelp,
        "Сколько раз один момент может вернуться за трансляцию. Моменты с отметкой «Не повторять» \
         не возвращаются.",
    ),
    (
        Key::DelayReplayBroadcastOnly,
        "Только то, что видели зрители",
    ),
    (
        Key::DelayReplayBroadcastOnlyHelp,
        "Если выключить, повтор может показать пропущенное, когда оно станет достаточно старым \
         для задержки.",
    ),
    (Key::DelayReplaySign, "Надпись REPLAY на повторах"),
    (
        Key::DelayReplaySignHelp,
        "В левом верхнем углу изображения. Нужна трансляция в H.264.",
    ),
    (Key::DelaySlowMotion, "Скорость повторов"),
    (
        Key::DelaySlowMotionHelp,
        "Высота звука не меняется. Нужна трансляция в H.264.",
    ),
    (Key::DelayOwnSpeed, "Обычная"),
    (Key::DelayCatchUp, "Постепенное снижение задержки"),
    (
        Key::DelayCatchUpHelp,
        "Пропуск кадров ничего не стоит. Ускоренное воспроизведение плавнее.",
    ),
    (Key::DelayCatchUpDrops, "Пропуском кадров"),
    (Key::DelaySkipMarked, "Перескакивать через отмеченное"),
    (
        Key::DelaySkipMarkedHelp,
        "Сначала пропускает отмеченные меню, очереди и экраны загрузки.",
    ),
    (Key::DelayMarksSection, "Отметить, что происходит сейчас"),
    (Key::DelayMarkMenu, "Меню"),
    (Key::DelayMarkMatchmaking, "Поиск матча"),
    (Key::DelayMarkLoading, "Загрузка"),
    (Key::DelayMarkBrb, "Отошёл"),
    (Key::DelayMarkNeverReplay, "Не повторять"),
    (Key::DelayLiveSection, "Источники без задержки"),
    (
        Key::DelayLiveHelp,
        "Слышны сразу, хотя остальная трансляция задержана. Их ничто не защищает.",
    ),
    (
        Key::DelayLiveCompetitive,
        "Профиль «Соревнование» задерживает все источники. Выберите «Баланс» выше, чтобы оставить \
         один без задержки.",
    ),
    (Key::DelayLiveMicrophone, "{name} (микрофон)"),
    (Key::DelayLiveBus, "Всё из {name}"),
    (Key::DelayLiveKeep, "Оставить {name} без задержки"),
    (Key::DelayLiveChannels, "Слышны сразу на"),
    (
        Key::DelayLiveChannel,
        "Слышать источники без задержки на {name}",
    ),
    (
        Key::DelayLiveQuestion,
        "Слышны без задержки: {inputs}. Зрители слышат их сразу, вместе со всем, что они выдают о \
         вашей игре или команде.",
    ),
    (Key::DelayLiveKeepDelayed, "Оставить с задержкой"),
    (Key::DelayLiveKeepLive, "Оставить без задержки"),
    (
        Key::DelayLiveOutdated,
        "Маршрутизация звука изменилась после вашего согласия: все источники задерживаются, пока \
         вы не ответите снова.",
    ),
    (Key::DelayLiveAskAgain, "Посмотреть, что будет без задержки"),
    (
        Key::DelayLiveNotRead,
        "Не удалось прочитать источники без задержки: {reason}.",
    ),
    (
        Key::DelayLiveNotSaved,
        "Не удалось сохранить источники без задержки: {reason}.",
    ),
    (
        Key::DelayLowerGradual,
        "Снижать задержку постепенно, а не скачком",
    ),
    (
        Key::DelayLowerSave,
        "Сохранять пропущенное при скачке как клип в папку записей",
    ),
    (
        Key::DelayFailureSection,
        "Когда задержанную трансляцию нельзя использовать",
    ),
    (
        Key::DelayFailureTitle,
        "После потерянного или повреждённого фрагмента, заполнения диска или нового сеанса \
         кодировщика",
    ),
    (Key::DelayFailureFill, "Заполнить и продолжить"),
    (Key::DelayFailureStop, "Остановить канал"),
    (
        Key::DelayFailureFillHelp,
        "Показывает то, что зрители уже видели, или картинку паузы. Канал никогда не выходит в \
         прямой эфир.",
    ),
    (
        Key::DelayFailureStopHelp,
        "Канал больше ничего не получает до конца трансляции. Он никогда не выходит в прямой эфир.",
    ),
    (Key::DelayPlanSection, "Каналы"),
    (
        Key::DelayPlanHelp,
        "Держит каналы всех платформ с задержкой не меньше этой. Свои серверы не затрагиваются.",
    ),
    (Key::DelayPlanModeTitle, "Задержка каналов"),
    (Key::DelayPlanModeAll, "Одна на всех"),
    (Key::DelayPlanModeEach, "У каждого своя"),
    (
        Key::DelayPlanMinimumLabel,
        "Минимум соревновательной защиты в секундах",
    ),
    (
        Key::DelayPlanMinimumHelp,
        "Целые секунды, от 0 до 1200. 0 выключает защиту.",
    ),
    (
        Key::DelayPlanPublic,
        "Публичный: соревновательная защита действует.",
    ),
    (Key::DelayPlanExempt, "Свой сервер: можно оставить 0."),
    (
        Key::DelayPlanCovered,
        "Защищён по вашему выбору: соревновательная защита действует.",
    ),
    (
        Key::DelayPlanLeftOut,
        "Не защищён по вашему выбору: можно оставить 0.",
    ),
    (
        Key::DelayPlanCover,
        "Включить соревновательную защиту для {name}",
    ),
    (Key::DelayPlanCoverShort, "Соревновательная защита"),
    (Key::DelayPlanChannelLabel, "Задержка {name} в секундах"),
    (Key::DelayPlanAllowBelow, "Разрешить {name} ниже минимума"),
    (Key::DelayPlanAllowBelowShort, "Разрешить ниже минимума"),
    (
        Key::DelayPlanBelowMinimum,
        "Внимание: задержка {name} — {seconds}\u{a0}с, это ниже минимума соревновательной защиты \
         в {minimum}\u{a0}с.",
    ),
    (
        Key::DelayPlanRaised,
        "Задержка {name} — {minimum}\u{a0}с: соревновательная защита подняла её до минимума.",
    ),
    (
        Key::DelayPlanOtherCanvas,
        "С задержкой {name} передаёт холст «{program}» вместо «{canvas}». Чтобы сохранить \
         «{canvas}», задайте все задержки равными 0.",
    ),
    (
        Key::DelayPlanNoChannels,
        "Каналов пока нет. Добавьте канал в разделе «Настройки», «Площадки», чтобы задать ему \
         свою задержку.",
    ),
    (
        Key::DelayPlanNotRead,
        "Не удалось прочитать задержку каналов: {reason}.",
    ),
    (
        Key::DelayPlanNotSaved,
        "Не удалось сохранить задержку каналов: {reason}.",
    ),
    (
        Key::DelayPlanTooMany,
        "Сохраняются задержки не более 64 каналов.",
    ),
    (
        Key::DelayPlanQuestion,
        "Сохранить это изменение? Задержка {name} станет {seconds}\u{a0}с, защита заметно \
         уменьшится.",
    ),
];
