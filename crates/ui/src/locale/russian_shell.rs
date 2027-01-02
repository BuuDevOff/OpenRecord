//! The Russian texts of `english_shell.rs`.

use super::Key;

/// The keys of the frame with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::TitleBarAlpha, "альфа"),
    (Key::TitleBarBeta, "бета"),
    (Key::TitleBarDeveloperMode, "режим-разработчика"),
    (Key::TitleBarMinimize, "Свернуть"),
    (Key::TitleBarMaximize, "Развернуть"),
    (Key::TitleBarRestore, "Восстановить"),
    (Key::TitleBarClose, "Закрыть"),
    (Key::MarketplaceTitle, "Маркетплейс"),
    (Key::MarketplaceSources, "Источники"),
    (Key::MarketplaceAudioEffects, "Звуковые эффекты"),
    (Key::MarketplaceWidgets, "Виджеты"),
    (Key::MarketplaceDestinations, "Площадки"),
    (Key::MarketplaceThemes, "Темы"),
    (
        Key::MarketplacePlanned,
        "Категории, по которым реестр будет раскладывать плагины:",
    ),
    (Key::MarketplaceNoRegistry, "Реестр плагинов не настроен"),
    (
        Key::MarketplaceNoRegistryBody,
        "Реестр — это онлайн-список плагинов. На этом компьютере он не настроен, поэтому здесь \
         нечего просматривать, искать и обновлять.",
    ),
    (
        Key::MarketplaceCannotBrowse,
        "Эта версия не умеет просматривать реестр",
    ),
    (
        Key::MarketplaceCannotBrowseBody,
        "В вашем файле plugin-trust.json указан реестр, но эта версия не подключается ни к \
         одному. Ему ничего не отправлено.",
    ),
    (
        Key::MarketplaceFromFile,
        "Плагин, который есть у вас в виде файлов, можно установить в разделе «Настройки > \
         Плагины».",
    ),
    (
        Key::MarketplaceRights,
        "Плагин работает как программа с вашими правами или в песочнице, только с теми \
         разрешениями, которые запросил. Open Record сообщает, как именно, проверяет файлы \
         плагина и подпись издателя и спрашивает вас перед запуском.",
    ),
    (Key::MarketplaceOpenPlugins, "Открыть «Настройки > Плагины»"),
    (Key::SystemTitle, "Система"),
    (
        Key::SystemIntro,
        "Что этот компьютер даёт Open Record. Если чего-то нет, Open Record использует следующий \
         вариант из списка.",
    ),
    (Key::SystemChecking, "Проверка этого компьютера…"),
    (Key::SystemNotWired, "Эта сборка не проверяет компьютер."),
    (Key::SystemFound, "Найдено"),
    (Key::SystemUsed, "Используется"),
    (Key::SystemCheckAgain, "Проверить снова"),
    (Key::SystemCheckingButton, "Проверка…"),
    (
        Key::SystemAllPreferred,
        "Всё, что предпочитает Open Record, доступно.",
    ),
    (Key::SystemNoticeLine, "{severity}: {notice}"),
    (Key::SystemSeverityError, "Ошибка"),
    (Key::SystemSeverityWarning, "Предупреждение"),
    (Key::SystemSeverityNote, "Примечание"),
    (Key::SystemAvailable, "Доступно"),
    (Key::SystemUnavailable, "Недоступно"),
    (Key::SystemNotChecked, "Не проверяется в этой системе"),
    (Key::SystemNotUsed, "Не используется в этой системе"),
    (Key::SystemNone, "Нет"),
    (Key::SystemLabelOs, "Операционная система"),
    (Key::SystemOsUnread, "Не читается"),
    (Key::SystemLabelAdapter, "Видеокарта"),
    (Key::SystemAdaptersNone, "Не найдено"),
    (
        Key::SystemAdaptersUnlisted,
        "В этой системе список недоступен",
    ),
    (Key::SystemAdapterGb, "Видеопамять: {count}\u{a0}ГБ"),
    (Key::SystemAdapterMb, "Видеопамять: {count}\u{a0}МБ"),
    (Key::SystemAdapterSoftware, "программная"),
    (
        Key::SystemDirect3dHardware,
        "Аппаратное устройство, уровень возможностей {level}; {warp}",
    ),
    (
        Key::SystemDirect3dNoHardware,
        "Нет аппаратного устройства; {warp}",
    ),
    (
        Key::SystemWarpAvailable,
        "программный растеризатор (WARP) доступен",
    ),
    (
        Key::SystemWarpUnavailable,
        "нет программного растеризатора (WARP)",
    ),
    (
        Key::SystemWarpUnknown,
        "программный растеризатор (WARP) не проверен",
    ),
    (Key::SystemLabelNvenc, "Кодировщик NVIDIA"),
    (
        Key::SystemNvencPresent,
        "Драйвер установлен, NVENC API {major}.{minor}",
    ),
    (
        Key::SystemNvencTooOld,
        "Драйвер слишком старый, NVENC API {major}.{minor}",
    ),
    (Key::SystemNvencAbsent, "Нет драйвера NVIDIA"),
    (Key::SystemLabelTransparency, "Прозрачность окон"),
    (Key::SystemLabelCapture, "Захват экрана"),
    (
        Key::SystemCaptureDuplication,
        "Desktop Duplication, только экраны",
    ),
    (Key::SystemLabelDrawing, "Отрисовка"),
    (
        Key::SystemRenderHardware,
        "Видеокарта, Direct3D 11, уровень {level}",
    ),
    (
        Key::SystemRenderWarp,
        "Программный растеризатор (WARP), медленнее",
    ),
    (Key::SystemLabelEncoder, "Видеокодировщик"),
    (Key::SystemEncoderSoftware, "Программный кодировщик"),
    (
        Key::SystemEncoderWindows,
        "Кодировщик H.264 из Windows, на видеокарте, если возможно",
    ),
    (Key::SystemEncoderOnOutput, "Указан на странице «Вывод»"),
    (Key::SystemLabelSurfaces, "Поверхности окон"),
    (
        Key::SystemSurfacesGlass,
        "Стекло, как задано в разделе «Внешний вид»",
    ),
    (
        Key::SystemSurfacesOpaque,
        "Советуем непрозрачные: система не может показать стекло",
    ),
    (
        Key::SystemNoticeUnsupportedWindows,
        "Эта версия Windows не поддерживается. Open Record требует Windows 10 или новее.",
    ),
    (
        Key::SystemNoticeUnknownOs,
        "Не удалось узнать версию системы.",
    ),
    (
        Key::SystemNoticeNoVirtualCamera,
        "Виртуальная камера требует Windows 11.",
    ),
    (
        Key::SystemNoticeCaptureByDuplication,
        "Windows.Graphics.Capture недоступен, поэтому экраны захватываются через Desktop \
         Duplication, а окна захватить нельзя.",
    ),
    (
        Key::SystemNoticeNoScreenCapture,
        "Не найдено ни одного способа захватить экран.",
    ),
    (
        Key::SystemNoticeSoftwareRendering,
        "Ни одна видеокарта не поддерживает Direct3D 11, поэтому рисует программный растеризатор. \
         Предпросмотр и вывод будут медленными.",
    ),
    (
        Key::SystemNoticeSoftwareAdapter,
        "Видеокарта по умолчанию — программная. Если установить драйвер видеокарты, отрисовка \
         станет быстрее.",
    ),
    (
        Key::SystemNoticeNoDirect3d11,
        "Direct3D 11 недоступен, поэтому ничего нельзя нарисовать.",
    ),
    (
        Key::SystemNoticeNvencDriverTooOld,
        "Драйвер NVIDIA слишком старый для кодировщика NVIDIA. После обновления кодировщик станет \
         доступен.",
    ),
    (
        Key::SystemNoticeSoftwareEncoding,
        "Видео кодируется программно, это сильнее нагружает процессор.",
    ),
    (
        Key::SystemNoticeOpaqueWindows,
        "Система не может показывать полупрозрачные окна. Здесь подойдут непрозрачные поверхности \
         из раздела «Внешний вид».",
    ),
    (Key::AppearanceThemeTitle, "Тема"),
    (Key::AppearanceDarkGlass, "Тёмное стекло"),
    (Key::AppearanceLightGlass, "Светлое стекло"),
    (Key::AppearanceGlassTitle, "Стекло"),
    (
        Key::AppearanceHighContrast,
        "В настройках компьютера включён высокий контраст, поэтому Open Record рисует \
         непрозрачные контрастные цвета без подсветки, а настройки стекла ниже не действуют. Они \
         снова заработают, когда вы его выключите.",
    ),
    (
        Key::AppearanceNoTransparency,
        "В настройках компьютера выключены эффекты прозрачности, поэтому Open Record рисует \
         непрозрачные поверхности, а непрозрачность и размытие ниже не действуют. Они снова \
         заработают, когда вы включите эффекты.",
    ),
    (Key::AppearanceOpacity, "Непрозрачность окна"),
    (
        Key::AppearanceOpacityCaption,
        "Насколько сильно просвечивает рабочий стол.",
    ),
    (Key::AppearanceBlur, "Размытие фона"),
    (
        Key::AppearanceBlurCaption,
        "Размывает то, что находится за окном.",
    ),
    (Key::AppearanceLight, "Рассеянный свет"),
    (
        Key::AppearanceLightCaption,
        "Цветной свет и блики по краям.",
    ),
    (Key::AppearanceGlow, "Свечение"),
    (
        Key::AppearanceGlowCaption,
        "Ореол вокруг активных элементов.",
    ),
    (Key::AppearanceMaterialTitle, "Материал размытия"),
    (
        Key::AppearanceMaterialCaption,
        "Акрил размывает окна, Mica берёт оттенок обоев.",
    ),
    (Key::AppearanceAcrylic, "Акрил"),
    (Key::AppearanceMica, "Mica"),
    (Key::AppearanceOpaque, "Непрозрачный режим"),
    (
        Key::AppearanceOpaqueCaption,
        "Сплошные поверхности вместо стекла.",
    ),
    (Key::AppearanceOpaqueCanvases, "Непрозрачные холсты"),
    (
        Key::AppearanceOpaqueCanvasesCaption,
        "Сквозь предпросмотр не виден рабочий стол.",
    ),
    (Key::AppearancePointerLight, "Свет указателя"),
    (
        Key::AppearancePointerLightCaption,
        "Стекло отражает свет от указателя мыши.",
    ),
    (Key::AppearanceDisplayTitle, "Отображение"),
    (Key::AppearanceScaleTitle, "Масштаб интерфейса"),
    (
        Key::AppearanceScaleCaption,
        "Меняет размер текста и элементов, насколько хватает места в окне.",
    ),
    (Key::AppearanceMotionTitle, "Анимация"),
    (
        Key::AppearanceMotionCaption,
        "«Системная» следует настройке анимации этого компьютера.",
    ),
    (
        Key::AppearanceMotionCaptionUnread,
        "Настройка анимации этого компьютера здесь не считывается.",
    ),
    (Key::AppearanceMotionSystem, "Системная"),
    (Key::AppearanceMotionFull, "Полная"),
    (Key::AppearanceMotionReduced, "Сокращённая"),
    (Key::AppearancePreviewQualityTitle, "Качество предпросмотра"),
    (
        Key::AppearancePreviewQualityCaption,
        "Чем ниже, тем меньше пикселей рисуется в предпросмотре.",
    ),
    (Key::PreviewQualityFull, "Полное"),
    (Key::PreviewQualityBalanced, "Среднее"),
    (Key::PreviewQualityLow, "Низкое"),
    (Key::AppearanceLayoutTitle, "Расположение"),
    (
        Key::AppearanceLayoutCaption,
        "Сразу меняет расположение на вкладке «Студия».",
    ),
    (Key::AppearanceLayoutDefault, "По умолчанию"),
    (Key::AppearanceLayoutPreview, "Упор на предпросмотр"),
    (Key::AppearanceLayoutMixer, "Большой микшер"),
    (
        Key::DisplayReadFailed,
        "Не удалось прочитать настройки отображения, поэтому действуют значения по умолчанию: \
         {error}.",
    ),
    (
        Key::DisplaySaveFailed,
        "Не удалось сохранить настройки отображения: {error}.",
    ),
    (Key::MenuUnavailable, "Недоступно: {reason}"),
    (Key::SelectionTitle, "Холсты и дорожки"),
    (
        Key::SelectionHelp,
        "«Оба» записывает два файла, по одному на холст.",
    ),
    (Key::SelectionReading, "Чтение того, что записывается…"),
    (Key::SelectionCanvas, "Холст"),
    (Key::SelectionPc, "ПК"),
    (Key::SelectionMobile, "Мобильный"),
    (Key::SelectionBoth, "Оба"),
    (Key::SelectionEveryTrack, "Все дорожки"),
    (
        Key::SelectionEveryTrackHelp,
        "В файлы попадают все дорожки, которые записывает маршрутизация звука, включая \
         добавленные позже.",
    ),
    (
        Key::SelectionNoTrack,
        "Не выбрана ни одна дорожка: в файлах не будет звука.",
    ),
    (
        Key::SelectionNoRouting,
        "Маршрутизация звука не загрузилась: записываются все дорожки.",
    ),
    (
        Key::SelectionPcOnly,
        "На этом компьютере запись идёт через программный кодировщик, а он записывает только \
         холст ПК: «Оба» запишет лишь ПК, а «Мобильный» не запустится.",
    ),
    (
        Key::SelectionSaved,
        "Сохранено. Это подействует со следующей записи.",
    ),
    (
        Key::SelectionNotSaved,
        "Не удалось сохранить, что записывается: {reason}.",
    ),
    (Key::TextInputShow, "Показать"),
    (Key::TextInputHide, "Скрыть"),
    (Key::TextInputShowNamed, "Показать: {name}"),
    (Key::TextInputHideNamed, "Скрыть: {name}"),
    (Key::AudioDevicesRefusedTitle, "Что здесь нельзя прослушать"),
    (Key::AudioDevicesMeansOpening, "Открытие…"),
    (Key::AudioDevicesBufferLabel, "Буфер"),
    (Key::AudioDevicesBufferName, "Буфер устройства {name}"),
    (
        Key::AudioDevicesMeansReconnecting,
        "Переподключение: звук прервался.",
    ),
    (
        Key::AudioDevicesMeansGone,
        "Не подключено. Звук вернётся, как только устройство появится.",
    ),
    (
        Key::AudioDevicesMeansClosed,
        "Эта программа не открыта. Звук вернётся, когда она откроется.",
    ),
    (
        Key::AudioDevicesBufferShared,
        "Работает с размером {size}: это устройство уже открыто другим входом Open Record с \
         размером {other}.",
    ),
    (
        Key::AudioDevicesBufferRefused,
        "Размер буфера выбрать нельзя: {reason}.",
    ),
    (Key::AudioDevicesInputNotOpen, "ещё не открыт"),
    (
        Key::AudioDevicesProcessingWithEffects,
        "{processing}, из них эффекты — {effects}",
    ),
    (
        Key::AudioDevicesLatency,
        "Вы слышите его с задержкой {total}: вход — {input}, обработка — {processing}, выход — \
         {output}.",
    ),
    (
        Key::AudioDevicesLatencyAtLeast,
        "Вы слышите его с задержкой не меньше {total}: вход — {input}, обработка — {processing}; \
         устройство прослушивания не сообщает размер буфера.",
    ),
    (
        Key::AudioDevicesInputLate,
        "Его буфер больше задержки звукового движка, поэтому вместо звука слышна тишина.",
    ),
    (
        Key::AudioDevicesFeedbackLoopback,
        "он записывает устройство, через которое вы слушаете, и звук повторялся бы снова и снова",
    ),
    (
        Key::AudioDevicesFeedbackSameDevice,
        "его микрофон находится на устройстве, через которое вы слушаете, и звук зациклился бы",
    ),
    (Key::AudioDevicesAnotherInput, "другой вход"),
    (Key::AudioDevicesKeptOff, "Вы не слышите {name}: {reason}."),
    (
        Key::AudioDevicesSharesOne,
        "{names} — в одном миксе с ним, поэтому и через этот микс вы этого источника не слышите.",
    ),
    (
        Key::AudioDevicesSharesMany,
        "{names} — в одном миксе с ним, поэтому и через этот микс вы этих источников не слышите.",
    ),
    (
        Key::AudioDevicesMonitorBuffer,
        "Воспроизводится с буфером {size}.",
    ),
    (
        Key::AudioDevicesMonitorNoBuffer,
        "Это устройство не сообщает размер буфера.",
    ),
    (
        Key::AudioDevicesMonitorUnusable,
        "Не удаётся использовать устройство прослушивания: {reason}.",
    ),
    (
        Key::AudioDevicesReadFailed,
        "Не удаётся прочитать звуковые устройства: {error}.",
    ),
    (
        Key::AudioDevicesBufferNotChanged,
        "Размер буфера не изменён: {error}.",
    ),
    (Key::ShellTabProduction, "Студия"),
    (Key::ShellTabLibrary, "Библиотека"),
    (Key::ShellTabSettings, "Настройки"),
    (Key::ShellTabMarketplace, "Маркетплейс"),
    (Key::ShellTabs, "Разделы"),
    (
        Key::ShellAppearanceNotSaved,
        "Не удалось сохранить настройки внешнего вида: {error}.",
    ),
    (
        Key::WorkspaceNotSaved,
        "Не удалось сохранить расположение вкладки «Студия»; оно действует, пока Open Record не \
         закроется: {reason}.",
    ),
];
