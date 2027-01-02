//! The Russian texts of `english_destinations.rs`.

use super::Key;

/// The keys of the Destinations page with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::DestNoServer, "Сервер не задан"),
    (Key::DestAutomaticServer, "Автоматически ({url})"),
    (Key::DestAdd, "Добавить площадку"),
    (
        Key::DestUnreadable,
        "Не удалось прочитать ваши площадки: {error}.",
    ),
    (Key::DestYours, "Ваши площадки"),
    (
        Key::DestNone,
        "Площадок пока нет. Добавьте по одной для каждой платформы или сервера, куда вы ведёте \
         трансляцию; она появится здесь и как канал на вкладке «Пульт».",
    ),
    (Key::DestCount, "Всего: {count} · Включено: {enabled}"),
    (Key::DestEdit, "Изменить"),
    (Key::DestEditName, "Изменить {channel}"),
    (Key::DestRemove, "Удалить"),
    (Key::DestRemoveName, "Удалить {channel}"),
    (Key::DestKeep, "Оставить"),
    (
        Key::DestRemoveQuestion,
        "Удалить {channel} ({platform})? Сохранённый ключ тоже будет удалён.",
    ),
    (Key::DestUnknownPlatform, "Неизвестная платформа"),
    (
        Key::DestMemoryNote,
        "Площадки и ключи потока пропадут, когда Open Record закроется.",
    ),
    (
        Key::DestSavedNote,
        "Площадки хранятся в папке настроек, а ключи потока — в системном хранилище учётных \
         данных.",
    ),
    (
        Key::DestSaveGone,
        "Не удалось сохранить эту площадку: её тем временем удалили.",
    ),
    (
        Key::DestNotSaved,
        "Не удалось сохранить эту площадку: {error}.",
    ),
    (Key::DestNoStorage, "Хранилище площадок недоступно."),
    (
        Key::DestNotChanged,
        "Не удалось изменить эту площадку: {error}.",
    ),
    (
        Key::DestNotRemoved,
        "Не удалось удалить эту площадку: {error}.",
    ),
    (Key::DestPasteKey, "Вставьте ключ потока"),
    (Key::DestPasteStreamId, "Вставьте ID потока или ключ"),
    (Key::DestPasteToken, "Вставьте токен"),
    (Key::DestSearch, "Поиск платформ"),
    (Key::DestChannelPlaceholder, "Имя на вкладке «Пульт»"),
    (Key::DestChannel, "Канал"),
    (Key::DestAddress, "Адрес сервера"),
    (Key::DestPastePassphrase, "Вставьте парольную фразу"),
    (Key::DestSrtPassphrase, "Парольная фраза SRT"),
    (Key::DestCancel, "Отмена"),
    (
        Key::DestDimmed,
        "Для затемнённых платформ нужен вход в аккаунт, а не ключ потока, поэтому добавить их \
         пока нельзя.",
    ),
    (Key::DestPlatforms, "Платформы"),
    (Key::DestPick, "Выберите платформу."),
    (
        Key::DestSignInOnly,
        "Нужен вход в аккаунт, а не ключ потока, поэтому добавить её пока нельзя.",
    ),
    (Key::DestAllCategories, "Все {count}"),
    (Key::DestCategories, "Категория платформ"),
    (
        Key::DestNoPlatforms,
        "Платформ в списке пока нет. Используйте свой сервер.",
    ),
    (
        Key::DestNoMatch,
        "По запросу «{query}» платформ не найдено. Попробуйте свой сервер.",
    ),
    (
        Key::DestMatches,
        "Платформы по запросу «{query}»: {matched} из {total}.",
    ),
    (
        Key::DestKeyKept,
        "Оставьте пустым, чтобы сохранить прежний ключ.",
    ),
    (Key::DestNoKeySaved, "Ключ не сохранён. Необязательно."),
    (Key::DestOptional, "Необязательно."),
    (
        Key::DestKeyHelp,
        "Возьмите его в панели управления {platform}. Он никогда не копируется в буфер обмена.",
    ),
    (
        Key::DestPassphraseRemoved,
        "Сохранённая парольная фраза будет удалена при сохранении. Введите другую, чтобы заменить \
         её.",
    ),
    (
        Key::DestPassphraseKept,
        "Оставьте пустым, чтобы сохранить прежнюю парольную фразу.",
    ),
    (
        Key::DestPassphraseHelp,
        "Только если сервер использует шифрование. От {min} до {max} \
         {max:символа|символов|символов}.",
    ),
    (
        Key::DestSignInNote,
        "Для {platform} нужен вход в аккаунт, а не ключ потока, поэтому здесь её пока добавить \
         нельзя.",
    ),
    (Key::DestPassphrase, "Парольная фраза"),
    (
        Key::DestUrlHelp,
        "Возьмите в панели управления {platform}, без ключа потока.",
    ),
    (Key::DestUrlHelpCustom, "Без ключа потока."),
    (Key::DestAutomaticRegion, "Автоматически: {region}"),
    (Key::DestCustomAddress, "Свой адрес"),
    (Key::DestTypedBelow, "Введён ниже"),
    (Key::DestEditTitle, "Изменить площадку"),
    (Key::DestAddSummary, "Укажите канал, сервер и ключ."),
    (Key::DestEditSummary, "Измените канал, сервер или ключ."),
    (Key::DestBack, "Назад к платформам"),
    (Key::DestNew, "Новая площадка"),
    (Key::DestForm, "Площадка"),
    (
        Key::DestChannelHelp,
        "Имя, которое видно на вкладке «Пульт».",
    ),
    (Key::DestProtocol, "Протокол"),
    (Key::DestServer, "Сервер"),
    (Key::DestGuide, "Открыть руководство платформы"),
    (Key::DestGuideOpens, "Откроет {url} в браузере"),
    (Key::DestKeepPassphrase, "Оставить парольную фразу"),
    (Key::DestRemovePassphrase, "Удалить парольную фразу"),
    (Key::DestSaving, "Сохранение…"),
    (Key::DestSave, "Сохранить изменения"),
    (Key::DestPluginName, "Плагин"),
    (Key::DestPluginDetail, "Установленный плагин"),
    (Key::DestPluginChoice, "Какой плагин"),
    (
        Key::DestPluginHelp,
        "Он получает изображение и звук вашей трансляции, но не ключ потока. Он должен быть \
         включён в разделе «Настройки > Плагины». Пока трансляция идёт через ваш ретранслятор, он \
         ничего не получает.",
    ),
    (Key::DestPluginNone, "Выберите плагин."),
    (
        Key::DestPluginNoneInstalled,
        "Ни один установленный плагин не может получать вашу трансляцию. Плагины для установки \
         есть в Маркетплейсе.",
    ),
    (
        Key::DestPluginMissing,
        "Не установлен или не имеет права получать вашу трансляцию",
    ),
    (
        Key::DestPluginTaken,
        "{channel} уже использует этот плагин, а он принимает одну трансляцию за раз.",
    ),
    (Key::DestAnyServer, "Любой сервер RTMP, RTMPS, SRT или WHIP"),
    (Key::DestRegionAccount, "Для аккаунта"),
    (Key::DestRegionGlobal, "Весь мир"),
    (Key::DestRegionStream, "Для трансляции"),
    (
        Key::DestSecretInUrl,
        "Секреты вводите в поле ключа, а не здесь.",
    ),
    (
        Key::DestSrtSecretInUrl,
        "Парольную фразу введите в её поле, а ID потока — в поле ключа, не здесь.",
    ),
    (Key::DestKeyStream, "Ключ потока"),
    (Key::DestKeyStreamId, "ID потока или ключ"),
    (Key::DestKeyToken, "Токен"),
    (
        Key::DestKeyCleared,
        "Ключ не сохранён и стёрт из поля. Вставьте его снова.",
    ),
    (
        Key::DestPassphraseCleared,
        "Парольная фраза не сохранена и стёрта из поля. Вставьте её снова.",
    ),
    (Key::DestChannelEmpty, "Введите имя канала."),
    (
        Key::DestChannelTooLong,
        "Не больше {max} {max:символа|символов|символов}.",
    ),
    (Key::DestControlCharacters, "Уберите управляющие символы."),
    (Key::DestTaken, "Уже настроено для {platform}."),
    (
        Key::DestUrlEmpty,
        "Введите адрес сервера, например {example}.",
    ),
    (
        Key::DestTooLong,
        "Слишком длинно: не больше {max} {max:символа|символов|символов}.",
    ),
    (Key::DestSpaces, "Уберите пробелы."),
    (
        Key::DestAscii,
        "Только символы ASCII. Национальные имена пишите в punycode (xn--).",
    ),
    (Key::DestScheme, "Начните адрес с {scheme}://."),
    (Key::DestWhipHttps, "Для WHIP нужен https://."),
    (
        Key::DestSchemeOther,
        "Начинается с {written}://. Выберите {protocol} или используйте {scheme}://.",
    ),
    (
        Key::DestSchemeWrong,
        "Адреса {protocol} начинаются с {scheme}://.",
    ),
    (
        Key::DestIpv6Open,
        "Закройте адрес IPv6 скобкой ], например [2001:db8::1].",
    ),
    (Key::DestIpv6, "Запишите адрес IPv6 так: [2001:db8::1]."),
    (Key::DestPort, "Порт — от 1 до 65535."),
    (
        Key::DestHostMissing,
        "Добавьте имя сервера после {scheme}://.",
    ),
    (
        Key::DestHost,
        "В имени сервера допустимы только буквы, цифры, точки, дефисы и подчёркивания.",
    ),
    (Key::DestSrtPort, "Для SRT нужен порт, например {example}."),
    (
        Key::DestPathMissing,
        "Добавьте путь после имени сервера, например {example}.",
    ),
    (
        Key::DestPassphraseEmpty,
        "Введите парольную фразу или оставьте поле пустым.",
    ),
    (
        Key::DestPassphraseLength,
        "От {min} до {max} {max:символа|символов|символов}.",
    ),
    (Key::DestKeyMissing, "Вставьте ключ потока."),
    (Key::DestStreamIdMissing, "Вставьте ID потока или ключ."),
    (Key::DestTokenMissing, "Вставьте токен."),
    (Key::DestKeySpaces, "Уберите пробелы. Вставьте только ключ."),
    (
        Key::DestStreamIdSpaces,
        "Уберите пробелы. Вставьте только ID или ключ.",
    ),
    (
        Key::DestTokenSpaces,
        "Уберите пробелы. Вставьте только токен.",
    ),
    (Key::DestTitlePlaceholder, "Название на платформе"),
    (Key::DestStreamTitle, "Название трансляции"),
    (Key::DestCategoryPlaceholder, "Идентификатор на платформе"),
    (Key::DestCategory, "Категория"),
    (
        Key::DestCustomNoTitle,
        "У своего сервера нет названия трансляции.",
    ),
    (
        Key::DestTitleApi,
        "Задаётся на {platform} при выходе в эфир, если аккаунт {platform} подключён в разделе \
         «Настройки > Аккаунты». Если оставить пустым, на {platform} останется прежнее.",
    ),
    (
        Key::DestTitleNoApi,
        "Open Record не нашёл официального API, который задаёт название на {platform}: укажите \
         его на самой {platform}.",
    ),
    (
        Key::DestTitleApiUnused,
        "Open Record не может использовать официальный API {platform} для названий: укажите \
         название на самой {platform}.",
    ),
    (
        Key::DestTermsAllowed,
        "Одновременная трансляция в другие места: {platform} разрешает.",
    ),
    (
        Key::DestTermsConditions,
        "Одновременная трансляция в другие места: {platform} разрешает с условиями.",
    ),
    (
        Key::DestTermsForbidden,
        "Одновременная трансляция в другие места: {platform} запрещает.",
    ),
    (
        Key::DestTermsUnknown,
        "Одновременная трансляция в другие места: Open Record не нашёл правила {platform}. \
         Проверьте её условия.",
    ),
    (
        Key::DestTermsSource,
        "Прочитано {date}, условия могут меняться: {source}",
    ),
    (
        Key::DestTermsTwitch,
        "Зрители Twitch должны получать не худшее качество и внимание, чем остальные, ничто не \
         должно уводить их на другую трансляцию, и ни один инструмент не должен показывать чат \
         других платформ в трансляции на Twitch. Договор об эксклюзивности с Twitch имеет \
         приоритет.",
    ),
    (
        Key::DestTermsYoutube,
        "В справке YouTube объясняется, как отправлять одну трансляцию сразу на несколько \
         платформ.",
    ),
    (
        Key::DestTermsKick,
        "В партнёрской программе Kick включите переключатель мультистриминга Kick, если \
         одновременно ведёте трансляцию на платформе, которую смотрят в основном на компьютерах, \
         например Twitch или YouTube: тогда Kick платит по сниженной ставке. Программа Clipping \
         этого вовсе не разрешает.",
    ),
    (
        Key::DestTermsTiktok,
        "Прочитанные страницы TikTok не содержат правила для обычного LIVE. Они запрещают QR-коды \
         и сведения о других платформах на экране, а политика TikTok Shop для Таиланда запрещает \
         трансляции в других местах во время Shop LIVE.",
    ),
    (
        Key::DestTermsInstagram,
        "Instagram сообщает, что приложения для трансляций могут отправлять поток и в Instagram, \
         и на другие платформы.",
    ),
    (
        Key::DestTermsFacebook,
        "Правила Facebook Live, справка Facebook о приложениях для трансляций и правила для \
         разработчиков об этом не говорят.",
    ),
    (
        Key::DestTermsX,
        "В справке X сказано, что сервис мультистриминга может отправлять одну трансляцию в X и \
         на другие платформы.",
    ),
    (
        Key::DestTermsLinkedin,
        "В справке LinkedIn сказано, что некоторые приложения ведут трансляцию одновременно в \
         LinkedIn и на другую платформу.",
    ),
    (
        Key::DestTermsSteam,
        "Steam сообщает, что трансляция не обязана быть эксклюзивной.",
    ),
    (
        Key::DestTermsVimeo,
        "В справке Vimeo объясняется, как вести трансляцию мероприятия одновременно и на других \
         платформах.",
    ),
    (
        Key::DestTermsDailymotion,
        "В справке Dailymotion объясняется, как вести трансляцию одновременно туда и на другие \
         платформы.",
    ),
    (
        Key::DestTermsMixcloud,
        "В блоге Mixcloud говорится только о собственном беззвучном анонсе на Twitch и Facebook, \
         а не о полной трансляции в другом месте.",
    ),
    (
        Key::DestTermsTelegram,
        "Условия Telegram и его страница о трансляциях об этом не говорят.",
    ),
    (
        Key::DestTermsHuya,
        "Соглашение Huya для стримеров об этом не говорит. Другие правила Huya не прочитаны, а \
         договор с Huya или гильдией может это оговаривать.",
    ),
    (
        Key::DestTermsDouyu,
        "Соглашение Douyu о трансляциях запрещает без письменного согласия отправлять трансляцию \
         на конкурирующую платформу, например Huya, Douyin, Kuaishou или Twitch.",
    ),
    (
        Key::DestTermsWeibo,
        "Соглашение об услугах Weibo и страница его API трансляций об этом не говорят. Соглашение \
         о трансляциях не найдено.",
    ),
    (
        Key::DestTermsNiconico,
        "Собственное приложение платформы, N Air, отправляет трансляцию сразу в несколько \
         сервисов.",
    ),
    (
        Key::DestTermsOk,
        "В блоге Одноклассников объясняется, как отправлять трансляции одновременно на другие \
         платформы.",
    ),
    (
        Key::DestTermsRestream,
        "Условия Restream не говорят о трансляциях параллельно с ним. Каждая платформа, куда он \
         пересылает поток, сохраняет свои правила.",
    ),
    (
        Key::DestTermsCloudflare,
        "Cloudflare Stream сам умеет пересылать трансляцию на другие платформы.",
    ),
    (
        Key::DestTermsOwncast,
        "Сервер принадлежит вам, а в руководстве Owncast описан способ вести трансляцию сразу в \
         несколько мест.",
    ),
    (Key::DestTitle, "Название"),
    (
        Key::DestTitleHelp,
        "До {max} {max:символа|символов|символов}, одной строкой.",
    ),
    (Key::DestCategoryTwitch, "Номер категории Twitch (ID игры)."),
    (
        Key::DestCategoryYoutube,
        "Номер категории видео YouTube (ID категории).",
    ),
    (
        Key::DestCategoryKick,
        "Номер категории Kick (ID категории).",
    ),
    (
        Key::DestCategoryX,
        "Идентификатор категории трансляций X, например gaming.",
    ),
    (
        Key::DestCategoryNotANumber,
        "Категория — это её номер на платформе.",
    ),
    (
        Key::DestTitleBothNeeded,
        "Этой платформе нужны и название, и категория.",
    ),
    (
        Key::DestTitlePlatformMax,
        "Эта платформа принимает название до {max} {max:символа|символов|символов}.",
    ),
    (
        Key::DestTitleRefuses,
        "Эта платформа не принимает в названии {characters}.",
    ),
    (
        Key::DestTitleTooLong,
        "название длиннее {max} {max:символа|символов|символов}",
    ),
    (
        Key::DestCategoryTooLong,
        "категория длиннее {max} {max:символа|символов|символов}",
    ),
    (
        Key::DestTitleControl,
        "название должно быть одной строкой без управляющих символов",
    ),
    (
        Key::DestCategoryControl,
        "категория — это идентификатор без пробелов и управляющих символов",
    ),
    (Key::DestAutomatic, "Автоматически"),
    (Key::DestCanvasNumber, "Холст {number}"),
    (Key::DestAutomaticCanvas, "Автоматически: {canvas}"),
    (Key::DestCanvasOff, "{canvas} (выключен)"),
    (Key::DestCanvasGone, "Удалённый холст"),
    (
        Key::DestBitrateHelpLimit,
        "кбит/с. Если пусто, используется максимум из документации {platform}, {max}\u{a0}кбит/с, \
         или меньше: площадки с одного холста делят его кодировщик с наименьшим битрейтом, \
         который подходит всем. Значение, выбранное здесь, может потребовать от компьютера ещё \
         одного кодировщика.",
    ),
    (
        Key::DestBitrateHelp,
        "кбит/с. Если пусто, выбирает Open Record: площадки с одного холста делят его кодировщик \
         с наименьшим битрейтом, который подходит всем. Значение, выбранное здесь, может \
         потребовать от компьютера ещё одного кодировщика.",
    ),
    (
        Key::DestBitrateWhole,
        "Введите битрейт целым числом кбит/с или оставьте поле пустым.",
    ),
    (Key::DestBitrateTooLarge, "Битрейт слишком большой."),
    (Key::DestProgramBitrate, "битрейт «Программы»"),
    (Key::DestAtMost, "не больше {kbps}\u{a0}кбит/с"),
    (Key::DestProgramCodec, "кодек «Программы»"),
    (
        Key::DestStreamsDisplay,
        "Передаёт основной экран, видео: {video}, {codec}. Программный кодировщик этого \
         компьютера не рисует холсты.",
    ),
    (
        Key::DestStreamsCanvas,
        "Передаёт {canvas}, {width}x{height}, {fps}\u{a0}кадр/с, видео: {video}, {codec}; {audio}.",
    ),
    (
        Key::DestStreamsSmaller,
        "Передаёт {canvas}, уменьшенный программным кодировщиком этого компьютера (640x360 для \
         холста 1920x1080, не больше 30\u{a0}кадр/с), видео: {video}, {codec}; {audio}.",
    ),
    (Key::DestRoutedSound, "звук из маршрутизации"),
    (Key::DestSoundAt, "звук {kbps}\u{a0}кбит/с, {channels}"),
    (Key::DestFrameRate, "Частота кадров"),
    (Key::DestAudioBitrate, "Битрейт звука (кбит/с)"),
    (Key::DestAudioChannels, "Звуковые каналы"),
    (
        Key::DestLowerRate,
        "{platform} принимает не больше {max}\u{a0}кадр/с, поэтому передаётся {max}.",
    ),
    (Key::DestCanvas, "Холст"),
    (Key::DestVideoCodec, "Видеокодек"),
    (Key::DestStream, "Трансляция"),
    (Key::DestVideoBitrate, "Битрейт видео"),
    (
        Key::DestLandscapeOnly,
        "В документации {platform} есть только горизонтальное видео.",
    ),
    (
        Key::DestLargerThanDocumented,
        "В документации {platform} — до {limit}; этот холст — {size}.",
    ),
    (Key::DestWhyGone, "этой площадки больше нет"),
    (Key::DestWhyPlatform, "этой платформы нет в каталоге"),
    (Key::DestWhyChannel, "такое имя канала недопустимо"),
    (
        Key::DestWhyProtocol,
        "{platform}: в документации нет приёма по {protocol}",
    ),
    (Key::DestWhyUrl, "адрес сервера недействителен"),
    (
        Key::DestWhyUrlNeeded,
        "эта платформа выдаёт адрес сервера для аккаунта, трансляции или мероприятия: скопируйте \
         его с платформы",
    ),
    (Key::DestWhyKey, "ключ потока недействителен"),
    (
        Key::DestWhyPassphrase,
        "парольная фраза SRT недействительна",
    ),
    (
        Key::DestWhyPassphraseSrt,
        "парольная фраза нужна только площадке SRT",
    ),
    (
        Key::DestWhyOauth,
        "для этой платформы нужен вход в аккаунт, которого пока нет",
    ),
    (
        Key::DestWhyNoKey,
        "для этой площадки не сохранён ключ потока",
    ),
    (Key::DestWhyStorage, "не удалось сохранить: {error}"),
    (
        Key::DestWhyNoEncoder,
        "ни один кодировщик на этом компьютере не создаёт видео для трансляции",
    ),
    (
        Key::DestWhyNoCodec,
        "ни один кодировщик на этом компьютере не создаёт {codec}; выберите другой кодек",
    ),
    (
        Key::DestWhyTooLarge,
        "ни один кодировщик {codec} на этом компьютере не принимает {size}; выберите холст \
         поменьше",
    ),
    (
        Key::DestWhyTooFast,
        "ни один кодировщик {codec} на этом компьютере не принимает {fps}\u{a0}кадр/с при таком \
         размере; выберите частоту ниже",
    ),
    (Key::DestWhyVideo, "видео"),
    (
        Key::DestWhyCanvasMissing,
        "выбранного холста больше нет; выберите другой",
    ),
    (
        Key::DestWhyCanvasOff,
        "холст {name} выключен; включите его в разделе «Настройки > Видео» или выберите другой",
    ),
    (
        Key::DestWhyCodec,
        "{platform} принимает только H.264; {codec} можно отправить только на свой сервер",
    ),
    (
        Key::DestWhyBitrateRange,
        "битрейт видео должен быть от {min} до {max}\u{a0}кбит/с",
    ),
    (
        Key::DestWhyBitratePlatform,
        "{platform} принимает не больше {max}\u{a0}кбит/с видео",
    ),
    (
        Key::DestWhyRateRange,
        "частота должна быть от 1 до {max}\u{a0}кадр/с",
    ),
    (
        Key::DestWhyRatePlatform,
        "{platform} принимает не больше {max}\u{a0}кадр/с",
    ),
    (
        Key::DestWhyRateCanvas,
        "холст {name} рисует {fps}\u{a0}кадр/с; выберите эту частоту или ниже",
    ),
    (
        Key::DestWhyAudioBitrate,
        "битрейт звука должен быть 64, 96, 128, 160, 192, 256 или 320\u{a0}кбит/с",
    ),
];
