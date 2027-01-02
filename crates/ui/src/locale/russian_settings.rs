//! The Russian texts of `english_settings.rs`.

use super::Key;

/// The keys of the other Settings pages with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SettingsRail, "Разделы настроек"),
    (Key::CategoryGeneral, "Общие"),
    (Key::CategoryGeneralSummary, "Язык, запуск и уведомления."),
    (Key::CategoryAppearance, "Внешний вид"),
    (
        Key::CategoryAppearanceSummary,
        "Тема, стекло и холсты предпросмотра.",
    ),
    (Key::CategoryAccounts, "Аккаунты"),
    (
        Key::CategoryAccountsSummary,
        "Аккаунты платформ, в которые вы входите.",
    ),
    (Key::CategoryDestinations, "Площадки"),
    (
        Key::CategoryDestinationsSummary,
        "Куда вы ведёте трансляцию: серверы и ключи.",
    ),
    (Key::CategoryOutput, "Вывод"),
    (
        Key::CategoryOutputSummary,
        "Кодировщики, битрейт и ключевые кадры.",
    ),
    (
        Key::CategoryRecordingSummary,
        "Контейнеры, имена файлов, папки и разбивка.",
    ),
    (Key::CategoryRecovery, "Восстановление"),
    (
        Key::CategoryRecoverySummary,
        "Незавершённые записи и защита записей.",
    ),
    (Key::CategoryVideo, "Видео"),
    (
        Key::CategoryVideoSummary,
        "Холсты, разрешения и частота кадров.",
    ),
    (Key::CategoryAudio, "Звук"),
    (
        Key::CategoryAudioSummary,
        "Устройства, прослушивание, дорожки и маршрутизация.",
    ),
    (Key::CategoryVirtualCamera, "Виртуальная камера"),
    (
        Key::CategoryVirtualCameraSummary,
        "Веб-камера для других приложений и её имя.",
    ),
    (Key::CategoryHotkeys, "Горячие клавиши"),
    (
        Key::CategoryHotkeysSummary,
        "Глобальные сочетания и сочетания внутри приложения.",
    ),
    (Key::CategoryAdvanced, "Дополнительно"),
    (
        Key::CategoryAdvancedSummary,
        "Этот компьютер, резервная копия настроек и адаптивные ресурсы.",
    ),
    (Key::CategoryPrivacy, "Конфиденциальность"),
    (
        Key::CategoryPrivacySummary,
        "Отчёты, статистика и журналы сбоев.",
    ),
    (Key::CategoryUpdates, "Обновления"),
    (
        Key::CategoryUpdatesSummary,
        "Поиск более новой версии Open Record.",
    ),
    (Key::PageThisComputer, "Этот компьютер"),
    (Key::PageVersion, "Open Record {version}"),
    (Key::GeneralAtStartup, "При запуске"),
    (
        Key::PrivacyNoLogFile,
        "Журнал идёт только в стандартный вывод: Open Record не пишет файл журнала.",
    ),
    (
        Key::UpdatesNeverChecks,
        "Эта сборка не ищет обновления: она предназначена для разработки, или её версия не \
         является выпуском.",
    ),
    (
        Key::UpdatesNotSaved,
        "Не удалось сохранить настройку обновлений: {reason}.",
    ),
    (
        Key::UpdatesAtStartup,
        "Искать обновления при запуске Open Record",
    ),
    (
        Key::UpdatesAtStartupName,
        "Искать более новую версию при запуске Open Record",
    ),
    (
        Key::UpdatesAtStartupHelp,
        "Open Record спрашивает, прежде чем что-либо установить.",
    ),
    (Key::UpdatesCheckNow, "Проверить сейчас"),
    (Key::UpdatesCheckNowName, "Искать более новую версию сейчас"),
    (Key::UpdatesUpdate, "Обновить"),
    (Key::UpdatesDownload, "Скачать"),
    (Key::UpdatesUpdateName, "Обновить до Open Record {version}"),
    (Key::UpdatesDownloadName, "Скачать Open Record {version}"),
    (Key::AccountsPlatforms, "Платформы со входом в аккаунт"),
    (
        Key::AccountsNone,
        "Ни одна платформа пока не предлагает вход.",
    ),
    (Key::AccountsUnavailable, "Вход пока недоступен."),
    (
        Key::AccountsNoneSetUp,
        "Вход не настроен ни для одной платформы: нужно ваше собственное приложение на платформе, \
         указанное в файле oauth-providers.json в папке настроек.",
    ),
    (Key::AccountsConnect, "Подключить"),
    (Key::AccountsConnectName, "Подключить {platform}"),
    (Key::AccountsConnected, "Подключено"),
    (Key::AccountsConnectedName, "{platform} подключено"),
    (Key::AccountsNotYet, "Вход пока недоступен"),
    (Key::AccountsUseKeyButton, "Указать ключ потока"),
    (
        Key::AccountsUseKeyName,
        "Добавить {platform} с ключом потока",
    ),
    (Key::AccountsSignInOnly, "Только вход"),
    (Key::AccountsKind, "{category} · {auth}"),
    (
        Key::AccountsBrowserNote,
        "Вход выполняется в браузере. Его данные хранятся в системном хранилище учётных данных.",
    ),
    (Key::AccountsNotSetUp, "Вход для этой платформы не настроен"),
    (
        Key::AccountsNoDestination,
        "Добавьте площадку этой платформы, чтобы подключить к ней аккаунт.",
    ),
    (Key::AccountsWorking, "Проверка…"),
    (
        Key::AccountsReadFailed,
        "Не удалось прочитать площадки: {error}",
    ),
    (Key::AccountsLinked, "Аккаунт подключён"),
    (
        Key::AccountsLinkedScope,
        "Аккаунт подключён, доступ: {scope}",
    ),
    (Key::AccountsNotLinked, "Аккаунт не подключён"),
    (
        Key::AccountsWaiting,
        "Ожидание браузера: завершите вход там.",
    ),
    (Key::AccountsCancelSignIn, "Отмена"),
    (Key::AccountsCancelName, "Отменить вход для {channel}"),
    (
        Key::AccountsConnectChannel,
        "Подключить аккаунт к {channel} на {platform}",
    ),
    (Key::AccountsRefresh, "Обновить"),
    (Key::AccountsRefreshName, "Обновить вход для {channel}"),
    (Key::AccountsDisconnect, "Отключить"),
    (
        Key::AccountsDisconnectName,
        "Отключить аккаунт {channel} на {platform}",
    ),
    (
        Key::AccountsRefreshed,
        "Платформа по-прежнему принимает этот вход.",
    ),
    (
        Key::AccountsNotRenewable,
        "Платформа не дала способа продлить этот вход: аккаунт остаётся подключённым, пока не \
         истечёт срок или не закроется Open Record.",
    ),
    (
        Key::AccountsRelink,
        "Срок входа истёк или он отозван: подключитесь снова.",
    ),
    (
        Key::AccountsRevoked,
        "Отключено: платформа отозвала доступ Open Record.",
    ),
    (
        Key::AccountsForgottenHere,
        "Здесь отключено. Уберите доступ Open Record и на странице самой платформы {platform}.",
    ),
    (Key::AccountsSignInFailed, "Вход не завершён: {error}"),
    (
        Key::AccountsRefreshFailed,
        "Не удалось обновить вход: {error}",
    ),
    (
        Key::AccountsDisconnectFailed,
        "Не удалось отключить: {error}",
    ),
    (
        Key::AccountsReadLinkFailed,
        "Не удалось прочитать аккаунт: {error}",
    ),
    (
        Key::AccountsChannelAdded,
        "{channel} готов: он выйдет в эфир со следующей трансляцией.",
    ),
    (
        Key::AccountsChannelUpdated,
        "{channel} уже был в списке: его ключ потока обновлён.",
    ),
    (
        Key::AccountsCannotStream,
        "{platform} пока не разрешает этому аккаунту вести трансляции. Завершите настройку \
         трансляций на {platform}, затем подключитесь снова.",
    ),
    (
        Key::AccountsNoChannel,
        "У этого аккаунта нет канала на {platform}. Создайте его там, затем подключитесь снова.",
    ),
    (
        Key::AccountsKeyPages,
        "Платформы, где ключ нужно скопировать",
    ),
    (Key::AccountsOpenKeyPage, "Получить ключ"),
    (
        Key::AccountsOpenKeyPageName,
        "Получить ключ потока {platform} в браузере",
    ),
    (
        Key::AccountsTikTokKey,
        "TikTok не передаёт ключ другим приложениям. Скопируйте сервер и ключ из LIVE Center, \
         если вашему аккаунту разрешены приложения для трансляций.",
    ),
    (
        Key::AccountsInstagramKey,
        "Instagram выдаёт новый ключ для каждого эфира: на instagram.com выберите «Создать», \
         затем «Прямой эфир».",
    ),
    (Key::PlatformGaming, "Игры"),
    (Key::PlatformSocial, "Соцсети"),
    (Key::PlatformVideo, "Видео"),
    (Key::PlatformRegional, "Региональные"),
    (Key::PlatformProfessional, "Для бизнеса"),
    (Key::PlatformSelfHosted, "Свой сервер"),
    (Key::AuthKeyOnly, "Ключ потока"),
    (Key::AuthEither, "Вход или ключ потока"),
    (Key::AuthOAuth, "Только вход: пока недоступно"),
    (
        Key::StatusNotWired,
        "Open Record запущен без своих служб, поэтому прочитать ничего нельзя.",
    ),
    (Key::StatusChosen, "Выбрано для этого компьютера: {setup}"),
    (
        Key::StatusRecordingRuns,
        "Идёт запись; её параметры появятся здесь, когда она закончится.",
    ),
    (
        Key::StatusShared,
        "Трансляция и запись используют общий захват и один видеокодировщик на каждый холст.",
    ),
    (
        Key::StatusSeparate,
        "У трансляции и у записи свой захват и свой видеокодировщик.",
    ),
    (
        Key::StatusSilent,
        "Без звука, пока не готов их способ захвата: {names}.",
    ),
    (Key::StatusReadingRouting, "Чтение маршрутизации звука."),
    (
        Key::StatusReadingSetup,
        "Проверка, чем этот компьютер может записывать.",
    ),
    (
        Key::StatusNotScanned,
        "Open Record ещё не искал незавершённые записи.",
    ),
    (Key::StatusScanning, "Поиск незавершённых записей."),
    (
        Key::StatusScanFailed,
        "Последний поиск незавершённых записей не удался: {reason}.",
    ),
    (Key::StatusNoneFound, "Ни одна запись не требует внимания."),
    (
        Key::StatusOneFound,
        "Одна запись требует внимания; уведомление вверху окна открывает отчёт, если вы его не \
         скрыли.",
    ),
    (
        Key::StatusManyFound,
        "Записи, требующие внимания: {count}; уведомление вверху окна открывает отчёт, если вы \
         его не скрыли.",
    ),
    (Key::RecoverySettingsScanSection, "Незавершённые записи"),
    (Key::RecoverySettingsScanNow, "Искать сейчас"),
    (
        Key::RecoverySettingsScanNowName,
        "Искать незавершённые записи сейчас",
    ),
    (
        Key::RecoverySettingsLookedNow,
        "Поиск только что выполнен снова.",
    ),
    (
        Key::RecoverySettingsScanRefused,
        "Сейчас искать не удалось: {reason}.",
    ),
    (
        Key::RecoverySettingsAtStartup,
        "Искать незавершённые записи при запуске",
    ),
    (
        Key::RecoverySettingsAtStartupHelp,
        "Действует со следующего запуска.",
    ),
    (
        Key::RecoverySettingsNotSaved,
        "Не удалось сохранить настройку восстановления: {reason}.",
    ),
    (Key::AudioSeveralTracks, "Несколько звуковых дорожек"),
    (
        Key::AudioSeveralTracksCaption,
        "Если выключено, весь звук идёт на одну дорожку. Если включено, здесь выбирается, какие \
         дорожки записывать; добавляйте дорожки на патч-панели и подключайте их к «Записи».",
    ),
    (
        Key::AudioSeveralTracksKept,
        "В этой маршрутизации несколько дорожек: их настройки остаются на виду.",
    ),
    (
        Key::AudioOutputsRun,
        "Эти настройки нельзя менять во время записи или трансляции: они идут с теми дорожками и \
         миксом, с которыми начались.",
    ),
    (
        Key::AudioTracksCaption,
        "MP4 и MOV принимают AAC, MP4 и WebM — Opus, MKV — все четыре кодека.",
    ),
    (
        Key::AudioStreamCaption,
        "Что передают трансляции, если у канала нет своего микса. Действует со следующей \
         трансляции.",
    ),
    (
        Key::AudioDefaultCaption,
        "Дорожка, которую плеер выбирает первой, открывая запись.",
    ),
    (Key::AudioNoStreamMix, "Микс для трансляций не выбран."),
    (Key::AudioMono, "Моно"),
    (Key::AudioStereo, "Стерео"),
    (
        Key::AudioCannotStart,
        "{layout}. Записывается, но запись начать нельзя: {codec} не поддерживает такую \
         раскладку. Выберите другой кодек или раскладку.",
    ),
    (
        Key::AudioRateRefused,
        "{layout}, записывается с {kbps}\u{a0}кбит/с, а {codec} это не принимает: выберите \
         битрейт до начала записи.",
    ),
    (
        Key::AudioLastTrack,
        "{layout}, записывается. В записи должна быть хотя бы одна дорожка.",
    ),
    (Key::AudioRecorded, "{layout}, записывается."),
    (Key::AudioNotRecorded, "{layout}, не записывается."),
    (
        Key::AudioPending,
        "Пока не применено: в маршрутизации звука есть другое неверное изменение ({issue}). \
         Исправьте его в микшере на вкладке «Пульт».",
    ),
    (
        Key::AudioPendingBare,
        "Пока не применено: маршрутизация звука не проходит проверку.",
    ),
    (
        Key::AudioEditFailed,
        "Не удалось изменить маршрутизацию звука: {reason}.",
    ),
    (Key::AudioRecordedTracks, "Записываемые дорожки"),
    (Key::AudioDefaultTrack, "Дорожка по умолчанию"),
    (Key::AudioKbps, "{kbps}\u{a0}кбит/с"),
    (Key::AudioUseKbps, "Использовать {kbps}\u{a0}кбит/с"),
    (
        Key::AudioUseKbpsName,
        "Использовать {kbps}\u{a0}кбит/с для {track}",
    ),
    (Key::AudioRecordName, "Записывать {track}"),
    (Key::AudioBitrateName, "Битрейт: {track}"),
    (Key::AudioCodecName, "Кодек: {track}"),
    (
        Key::RecordingOpusNote,
        "Записываются в Opus: {tracks}. MOV его не принимает, а некоторые редакторы и плееры не \
         читают его в MP4.",
    ),
    (Key::AudioLayoutName, "Каналы: {track}"),
    (Key::AudioStreamMix, "Микс трансляции"),
    (Key::AudioStreamsCarry, "Трансляции передают {mix}."),
    (Key::AudioStreamName, "Транслировать {mix}"),
    (Key::AudioRoutingTitle, "Маршрутизация"),
    (
        Key::AudioMonitorFeedsTrack,
        "В неё идёт звук шины прослушивания {bus}: соло и фейдер прослушивания меняли бы то, что \
         записывается.",
    ),
    (
        Key::AudioMonitorFeedsStream,
        "Шина прослушивания {bus} идёт в микс трансляции: соло и фейдер прослушивания меняли бы \
         то, что передают трансляции.",
    ),
    (
        Key::AudioMonitorFeedsVod,
        "Шина прослушивания {bus} идёт на дорожку VOD: соло и фейдер прослушивания меняли бы её \
         звук.",
    ),
    (
        Key::AudioMonitorFeedsChannel,
        "Шина прослушивания {bus} идёт в собственный микс канала: соло и фейдер прослушивания \
         меняли бы то, что передаёт этот канал.",
    ),
    (
        Key::AudioMonitorFeedsNamedTrack,
        "Шина прослушивания {bus} идёт на {track}: соло и фейдер прослушивания меняли бы то, что \
         записывается.",
    ),
    (Key::MatrixMute, "Заглушить"),
    (Key::MatrixUnmute, "Включить"),
    (Key::MatrixMuteName, "Заглушить точку соединения"),
    (Key::MatrixUnmuteName, "Включить звук в точке соединения"),
    (Key::MatrixMuteHint, "Клавиша M выключает и включает звук."),
    (
        Key::UpdateAvailable,
        "Доступна версия Open Record {version}.",
    ),
    (
        Key::UpdateInstalling,
        "Скачивание и проверка Open Record {version}. Open Record закроется, когда запустится \
         установщик.",
    ),
    (Key::UpdateDidNotStart, "Обновление не началось: {reason}"),
    (
        Key::UpdateWhileRecording,
        "идёт запись. Остановите её, затем обновите приложение.",
    ),
    (
        Key::UpdateWhileLive,
        "идёт трансляция. Завершите её, затем обновите приложение.",
    ),
    (
        Key::UpdateEndedEarly,
        "установщик завершился, не заменив Open Record. Возможно, запрос разрешения Windows был \
         отклонён.",
    ),
    (
        Key::UpdateUnchecked,
        "После запуска Open Record проверки ещё не было.",
    ),
    (Key::UpdateChecking, "Поиск более новой версии."),
    (Key::UpdateUpToDate, "У вас последняя версия Open Record."),
    (
        Key::UpdateDownloading,
        "Скачивание и проверка Open Record {version}.",
    ),
    (Key::UpdateCheckFailed, "Проверка не удалась: {reason}"),
    (
        Key::UpdateInstallName,
        if cfg!(target_os = "macos") {
            "Скачать и проверить образ диска, затем открыть его"
        } else {
            "Скачать и проверить установщик; Open Record закроется и откроется снова"
        },
    ),
    (
        Key::UpdatePageName,
        "Открыть страницу выпуска, чтобы скачать обновление",
    ),
    (Key::UpdateNotesName, "Открыть описание выпуска"),
    (Key::UpdateWhatsNew, "Что нового"),
    (
        Key::UpdateHideName,
        "Скрыть до следующего запуска Open Record",
    ),
    (Key::UpdateHide, "Скрыть"),
    (Key::UpdateAskTitle, "Доступна версия Open Record {version}"),
    (
        Key::UpdateAskInstall,
        "Установить сейчас? Open Record закроется и сам откроется снова.",
    ),
    (
        Key::UpdateAskDiskImage,
        "Скачать сейчас? Open Record закроется и откроет свой образ диска: перетащите новую \
         версию в «Программы» поверх старой.",
    ),
    (
        Key::UpdateAskDownload,
        "Эта копия не может обновить сама себя: «Да» откроет страницу, где можно скачать новую \
         версию.",
    ),
    (Key::UpdateYesInstall, "Да, установить"),
    (Key::UpdateYesDownload, "Да, открыть страницу"),
    (Key::UpdateNo, "Нет"),
    (Key::UpdateStepDownload, "Скачивание"),
    (Key::UpdateDownloadTitle, "Скачивание Open Record {version}"),
    (
        Key::UpdateDownloadHelp,
        "Затем Open Record закроется и сам откроется снова.",
    ),
    (
        Key::UpdateDownloadDiskImageHelp,
        "Затем Open Record закроется. Перетащите новую версию в «Программы» и откройте её.",
    ),
    (Key::UpdatePercent, "{percent}\u{a0}%"),
    (Key::UpdateFailedTitle, "Обновление не началось"),
    (
        Key::UpdateProblemUnreachable,
        "GitHub недоступен. Проверьте подключение к интернету и повторите попытку.",
    ),
    (
        Key::UpdateProblemBusy,
        "GitHub просит подождать. Повторите попытку через час.",
    ),
    (
        Key::UpdateProblemUnavailable,
        "GitHub не отдал запрошенное. Повторите попытку позже.",
    ),
    (
        Key::UpdateProblemCut,
        "скачивание прервалось. Проверьте подключение к интернету и повторите попытку.",
    ),
    (
        Key::UpdateProblemMismatch,
        "это не тот установщик, который был опубликован, поэтому он удалён. Повторите попытку или \
         скачайте его через «Что нового».",
    ),
    (
        Key::UpdateProblemNoChecksum,
        "эта версия опубликована без данных для проверки установщика, поэтому ничего не скачано. \
         Дождитесь следующей версии.",
    ),
    (
        Key::UpdateProblemDiskFull,
        "диск заполнен. Освободите место и повторите попытку.",
    ),
    (
        Key::UpdateProblemNotSaved,
        "не удалось сохранить установщик во временную папку. Возможно, его удерживает антивирус: \
         немного подождите и повторите попытку.",
    ),
    (
        Key::UpdateProblemNotStarted,
        "установщик не запустился. Возможно, его остановил антивирус: повторите попытку или \
         скачайте его через «Что нового».",
    ),
    (
        Key::UpdateProblemOther,
        "произошло что-то непредвиденное. Повторите попытку позже.",
    ),
    (
        Key::CameraNameHelp,
        "Под этим именем камеру видят другие приложения. Включённая камера перезапускается, чтобы \
         сменить имя.",
    ),
    (Key::CameraChecking, "Проверка камеры…"),
    (Key::CameraInstalled, "Установлена."),
    (Key::CameraInstalledOn, "Установлена. Камера включена."),
    (
        Key::CameraInstallHint,
        "Нажмите «Виртуальная камера» на вкладке «Пульт», чтобы её установить.",
    ),
    (
        Key::CameraNoComponent,
        "В этой сборке Open Record нет компонента камеры.",
    ),
    (
        Key::CameraRemoveQuestion,
        "Удалить компонент камеры? Камера пропадёт из других приложений, а Windows запросит \
         разрешение.",
    ),
    (Key::CameraRemoved, "Компонент камеры удалён."),
    (Key::CameraSaved, "Сохранено."),
    (
        Key::CameraRestarted,
        "Сохранено. Камера перезапущена с новым именем.",
    ),
    (Key::CameraNameField, "Имя камеры"),
    (Key::CameraNameSection, "Имя"),
    (Key::CameraSaving, "Сохранение…"),
    (Key::CameraComponent, "Компонент"),
    (Key::CameraRemoving, "Удаление…"),
    (Key::CameraRemove, "Удалить компонент камеры"),
    (Key::CameraKeep, "Оставить"),
    (Key::CameraRemoveConfirm, "Удалить"),
    (Key::VideoNotPixels, "Введите целое число пикселей."),
    (Key::VideoTooSmall, "Не меньше 128\u{a0}пкс."),
    (Key::VideoTooLarge, "Не больше 8192\u{a0}пкс."),
    (
        Key::VideoOdd,
        "Введите чётное число: оно нужно видеокодировщикам.",
    ),
    (
        Key::VideoTooManyPixels,
        "Всего не больше 7680 × 4320 пикселей.",
    ),
    (
        Key::VideoNotWide,
        "Холст ПК шире, чем выше. Выберите форму для этого размера.",
    ),
    (
        Key::VideoNotTall,
        "Мобильный холст выше, чем шире. Выберите форму для этого размера.",
    ),
    (
        Key::VideoNotSquare,
        "У квадратного холста ширина равна высоте. Выберите форму для этого размера.",
    ),
    (
        Key::VideoNotARate,
        "Введите частоту, например 30, 59.94 или 30000/1001.",
    ),
    (Key::VideoRateOutOfRange, "От 1 до 240 кадров в секунду."),
    (
        Key::VideoRateDenominator,
        "Используйте дробь со знаменателем не больше 1001.",
    ),
    (Key::VideoSizeHelp, "От 128 до 8192\u{a0}пкс, чётное."),
    (
        Key::VideoRateHelp,
        "Кадров в секунду, например 30 или 59.94.",
    ),
    (Key::VideoReading, "Чтение холстов…"),
    (
        Key::VideoCanvasesDrawnSmall,
        "Действуют со следующей записи или трансляции. Программный кодировщик этого компьютера их \
         уменьшает: 640×360 для холста 1920×1080, не больше 30\u{a0}кадр/с.",
    ),
    (
        Key::VideoCanvasesDrawn,
        "Действуют со следующей записи или трансляции.",
    ),
    (
        Key::VideoCanvasesNotDrawn,
        "Этот компьютер использует программный кодировщик: он захватывает основной экран и не \
         рисует эти холсты.",
    ),
    (
        Key::VideoUsedAtStart,
        "Запись и трансляция рисуют эти холсты, читая их при каждом запуске; без кодировщика \
         H.264 их принимает программный кодировщик AV1 в уменьшенном виде.",
    ),
    (Key::VideoPcOnly, "Только ПК"),
    (Key::VideoMobileOnly, "Только мобильный"),
    (Key::VideoDual, "ПК и мобильный"),
    (Key::VideoCustom, "Вручную"),
    (Key::VideoCustomSize, "Свой размер"),
    (
        Key::VideoSummary,
        "{width} × {height}, {shape}, {rate}\u{a0}кадр/с",
    ),
    (
        Key::VideoSummaryCustom,
        "{width} × {height}, свой размер, {rate}\u{a0}кадр/с",
    ),
    (
        Key::VideoTooMany,
        "В профиле не больше {count} {count:холста|холстов|холстов}.",
    ),
    (
        Key::VideoNoneEnabled,
        "Хотя бы один холст остаётся включённым.",
    ),
    (Key::VideoEmpty, "Нужен хотя бы один холст."),
    (Key::VideoCanvasName, "Холст {number}"),
    (Key::VideoCanvas, "Холст"),
    (Key::VideoSaved, "Сохранено."),
    (Key::VideoNotSaved, "Не удалось сохранить холсты: {reason}."),
    (Key::VideoWidthName, "{name}: ширина в пикселях"),
    (Key::VideoHeightName, "{name}: высота в пикселях"),
    (Key::VideoRateName, "{name}: частота кадров"),
    (Key::VideoColourChoice, "Цвет"),
    (Key::VideoShapeChoice, "Форма"),
    (Key::VideoColourName, "{name}: цвет"),
    (Key::VideoRec709, "Rec. 709"),
    (Key::VideoRec709Full, "Rec. 709, полный диапазон"),
    (Key::VideoRec601, "Rec. 601"),
    (Key::VideoRec601Full, "Rec. 601, полный диапазон"),
    (Key::VideoCanvases, "Холсты"),
    (Key::VideoAdd, "Добавить холст"),
    (Key::VideoUseDefaults, "По умолчанию"),
    (
        Key::VideoCustomCaption,
        "Включайте холсты по одному, добавляйте или удаляйте их.",
    ),
    (
        Key::VideoSetupCaption,
        "Какие холсты работают. Выключенный холст сохраняет свои настройки.",
    ),
    (Key::VideoApply, "Применить"),
    (Key::VideoWidth, "Ширина"),
    (Key::VideoHeight, "Высота"),
    (Key::VideoRate, "Частота кадров"),
    (Key::VideoOnName, "{name}: включён"),
    (Key::VideoRemove, "Удалить"),
];
