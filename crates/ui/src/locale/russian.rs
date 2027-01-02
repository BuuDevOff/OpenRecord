//! The Russian table of the catalog: "вы" in lower case, an infinitive on a
//! button, « » without a space inside, no space before `:`, `;`, `?` and `!`,
//! and a no-break space between a number and its unit. A count takes one of
//! three forms, written in the text as `{count:one|few|many}`.

use super::Key;

/// The tables of the language, one per area.
pub(super) const TABLES: &[&[(Key, &str)]] = &[
    TABLE,
    super::russian_settings::TABLE,
    super::russian_shell::TABLE,
    super::russian_production::TABLE,
    super::russian_audio::TABLE,
    super::russian_search::TABLE,
    super::russian_projectors::TABLE,
    super::russian_recovery::TABLE,
    super::russian_library::TABLE,
    super::russian_marketplace::TABLE,
    super::russian_indicators::TABLE,
    super::russian_scenes::TABLE,
    super::russian_inspector::TABLE,
    super::russian_transform::TABLE,
    super::russian_browser::TABLE,
    super::russian_chat::TABLE,
    super::russian_delay::TABLE,
    super::russian_delay_control::TABLE,
    super::russian_stats::TABLE,
    super::russian_studio::TABLE,
    super::russian_widgets::TABLE,
    super::russian_motion::TABLE,
    super::russian_notices::TABLE,
    super::russian_output::TABLE,
    super::russian_plugins::TABLE,
    super::russian_plugin_actions::TABLE,
    super::russian_startup::TABLE,
    super::russian_upkeep::TABLE,
    super::russian_adaptive::TABLE,
    super::russian_processing::TABLE,
    super::russian_rail::TABLE,
    super::russian_keys::TABLE,
    super::russian_hotkeys::TABLE,
    super::russian_causes::TABLE,
    super::russian_destinations::TABLE,
    super::russian_platforms::TABLE,
    super::russian_backup::TABLE,
    super::russian_other_programs::TABLE,
    super::russian_import_report::TABLE,
    super::russian_setting_controls::TABLE,
    super::russian_card_effects::TABLE,
    super::russian_controls::TABLE,
    super::russian_effects::TABLE,
    super::russian_inspect::TABLE,
    super::russian_service::TABLE,
    super::russian_software_encoding::TABLE,
    super::russian_refusals::TABLE,
    super::russian_transports::TABLE,
    super::russian_panels::TABLE,
    super::russian_inputs::TABLE,
    super::russian_upload::TABLE,
    super::russian_setup::TABLE,
    super::russian_welcome::TABLE,
    super::russian_source_recordings::TABLE,
    super::russian_automation::TABLE,
    super::russian_layers::TABLE,
];

/// The keys whose Russian text is the English one: names and words
/// Russian spells the same way. The catalog's tests check that every
/// other key differs from its English text.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::PageVersion,
    Key::AccountsKind,
    Key::VideoRec709,
    Key::VideoRec601,
    Key::SystemNoticeLine,
    Key::AppearanceMica,
    Key::StreamNoteJoin,
    Key::ChannelDetail,
    Key::RecoveryActionName,
    Key::IndicatorSpoken,
    Key::IndicatorJoin,
    Key::MediaSoundOfFile,
    Key::TransformX,
    Key::TransformY,
    Key::ChatBadgeVip,
    Key::ChatCount,
    Key::ChatOutcome,
    Key::ChatTimeUtc,
    Key::DelayQuickSentence,
    Key::StudioSettingsLine,
    Key::PairLine,
    Key::HotkeysPluginAction,
    Key::RailStatusLine,
    Key::KeyNameCtrl,
    Key::KeyNameCmd,
    Key::KeyNameCommand,
    Key::KeyNameShift,
    Key::KeyNameAlt,
    Key::KeyNameOption,
    Key::KeyNameEsc,
    Key::KeyNameEnter,
    Key::KeyNameReturn,
    Key::KeyNameBackspace,
    Key::KeyNameDel,
    Key::KeyNameDelete,
    Key::KeyNameForwardDelete,
    Key::HotkeysSpoken,
    Key::OtherChange,
    Key::ImportReportCount,
    Key::ImportReportRow,
    Key::SettingPartOf,
    Key::PanelNotDrawnOne,
    Key::FxEq,
    Key::FxQ,
    Key::FxOption,
    Key::FxRms,
    Key::SourceRecRunning,
    Key::AutomationRunLine,
];

/// The keys of the first areas with their Russian text: the Language section
/// and the Recording page.
const TABLE: &[(Key, &str)] = &[
    (Key::CommonSave, "Сохранить"),
    (Key::CommonUseDefault, "По умолчанию"),
    (Key::LanguageSection, "Язык"),
    (Key::LanguageTitle, "Язык интерфейса"),
    (Key::LanguageSystem, "Системный"),
    (
        Key::LanguageFollowsSystem,
        "«Системный» следует языку интерфейса этого компьютера: {language}.",
    ),
    (
        Key::LanguageSystemUnsupported,
        "Языка интерфейса этого компьютера пока нет в Open Record, поэтому «Системный» означает \
         английский.",
    ),
    (
        Key::LanguageSystemUnread,
        "Не удалось узнать язык интерфейса этого компьютера, поэтому «Системный» означает \
         английский.",
    ),
    (
        Key::LanguageNotSaved,
        "Не удалось сохранить язык: {reason}.",
    ),
    (Key::RecordingTitle, "Запись"),
    (
        Key::RecordingNoteMemory,
        "Куда сохраняются записи. Выбор сбросится, когда Open Record закроется.",
    ),
    (
        Key::RecordingFactCapture,
        "В Windows записывается сцена, которая в эфире; если сцены нет, записывается основной \
         экран.",
    ),
    (
        Key::RecordingFactScene,
        "Записывается сцена, которая в эфире; если сцены нет — основной экран.",
    ),
    (
        Key::RecordingFactDisplay,
        "На этом компьютере запись идёт через программный кодировщик: захватывается основной \
         экран, что бы ни было в сцене.",
    ),
    (Key::FolderSection, "Папка"),
    (Key::FolderLabel, "Папка записей"),
    (Key::FolderReading, "Чтение настройки папки…"),
    (Key::FolderNone, "Нет папки"),
    (
        Key::FolderDialogFailed,
        "Не удалось выбрать папку: окно выбора не открылось.",
    ),
    (
        Key::FolderDefaultNotMade,
        "Эта папка будет создана при первой записи.",
    ),
    (
        Key::FolderChosenMissing,
        "Эта папка не найдена. Если она на другом диске, подключите его.",
    ),
    (Key::FolderChoose, "Выбрать…"),
    (
        Key::FolderChooseDescription,
        "Выбрать папку, куда сохраняются записи.",
    ),
    (
        Key::FolderResetDescription,
        if cfg!(target_os = "macos") {
            "Снова записывать в папку Open Record внутри папки «Фильмы»."
        } else {
            "Снова записывать в папку Open Record внутри папки «Видео»."
        },
    ),
    (Key::FolderOpen, "Открыть папку"),
    (Key::FolderOpenDescription, "Открыть папку записей."),
    (Key::FolderPrompt, "Выбрать"),
    (
        Key::FolderOriginOverride,
        "Задано для этого сеанса через OPENRECORD_RECORDINGS_DIR (отладочная сборка); ваш выбор \
         начнёт действовать, когда переменная будет удалена.",
    ),
    (Key::FolderOriginChosen, "Выбрано вами."),
    (
        Key::FolderOriginDefault,
        if cfg!(target_os = "macos") {
            "По умолчанию: Open Record в вашей папке «Фильмы»."
        } else {
            "По умолчанию: Open Record в вашей папке «Видео»."
        },
    ),
    (
        Key::FolderOriginNoVideos,
        if cfg!(target_os = "macos") {
            "В этой системе не указана папка «Фильмы». Выберите папку."
        } else {
            "В этой системе не указана папка «Видео». Выберите папку."
        },
    ),
    (
        Key::FolderOriginUnreadable,
        "Выберите папку или вернитесь к папке по умолчанию, чтобы снова сохранить настройку.",
    ),
    (
        Key::FolderRefused,
        "Не удалось использовать эту папку. {problem}",
    ),
    (
        Key::FolderNotSavedDefault,
        "Не удалось сохранить папку по умолчанию: {reason}.",
    ),
    (
        Key::FolderNotSavedChosen,
        "Не удалось сохранить эту папку: {reason}.",
    ),
    (
        Key::FolderUnavailable,
        "Выбор папки записей недоступен в этой сборке.",
    ),
    (
        Key::FolderProblemNoFolder,
        if cfg!(target_os = "macos") {
            "Папки «Фильмы» нет."
        } else {
            "Папки «Видео» нет."
        },
    ),
    (
        Key::FolderProblemSettingUnreadable,
        "Не удаётся прочитать настройку папки.",
    ),
    (Key::FolderProblemUnavailable, "Папка недоступна."),
    (Key::FolderProblemNotAFolder, "Имя папки уже занято файлом."),
    (Key::FolderProblemDenied, "Нет прав на доступ к папке."),
    (
        Key::FolderProblemProtected,
        "Windows защищает эту папку. Разрешите Open Record в разделе «Безопасность Windows», \
         «Контролируемый доступ к папкам», или выберите другую папку.",
    ),
    (
        Key::FolderProblemReadOnly,
        "Папка доступна только для чтения.",
    ),
    (Key::FolderProblemFull, "Диск заполнен."),
    (Key::FolderProblemNotMade, "Не удалось создать папку."),
    (
        Key::FolderProblemNotWritable,
        "В эту папку нельзя записывать.",
    ),
    (Key::NamesSection, "Имена файлов"),
    (Key::NamesField, "Шаблон имени файла"),
    (
        Key::NamesHelp,
        "Используйте {date}, {time}, {canvas}, {scene} и {counter}. Если имя занято, добавляется \
         номер; файлы не перезаписываются.",
    ),
    (Key::NamesReading, "Чтение шаблона имени файла…"),
    (
        Key::NamesSaved,
        "Сохранено. Следующая запись получит имя по этому шаблону.",
    ),
    (Key::NamesExample, "Например: {name}"),
    (Key::NamesExampleCanvas, "ПК"),
    (Key::NamesExampleScene, "Игра"),
    (Key::NamesNotSaved, "Не удалось сохранить шаблон: {reason}."),
    (
        Key::NamesUnavailable,
        "Шаблоны имён файлов нельзя сохранить в этой сборке.",
    ),
    (Key::TemplateEmpty, "Введите шаблон имени файла."),
    (Key::TemplateTooLong, "Не больше 100 символов."),
    (
        Key::TemplateForbiddenCharacter,
        "Уберите / \\ : * ? \" < > |.",
    ),
    (
        Key::TemplateControlCharacter,
        "Уберите управляющие символы.",
    ),
    (
        Key::TemplateUnmatchedBrace,
        "Закройте каждую скобку или напишите {{ либо }}.",
    ),
    (
        Key::TemplateUnknownToken,
        "Используйте только {date}, {time}, {canvas}, {scene} и {counter}.",
    ),
    (Key::SpaceSection, "Место на диске"),
    (Key::SpaceWarnLabel, "Предупреждать, если меньше"),
    (Key::SpaceStopLabel, "Остановить, если меньше"),
    (
        Key::SpaceWarnHelp,
        "Запись предупредит, когда свободного места станет меньше этого значения, в ГБ.",
    ),
    (
        Key::SpaceStopHelp,
        "Запись остановится и не начнётся, если свободного места меньше этого значения, в ГБ. При \
         быстрой записи она может остановиться раньше.",
    ),
    (Key::SpaceReading, "Чтение порогов места на диске…"),
    (
        Key::SpaceSaved,
        "Сохранено. Следующая запись использует эти пороги.",
    ),
    (Key::SpaceNotANumber, "Введите целое число ГБ."),
    (
        Key::SpaceStopTooLow,
        "Порог остановки — не меньше 1\u{a0}ГБ.",
    ),
    (
        Key::SpaceWarnNotAbove,
        "Порог предупреждения должен быть выше порога остановки, чтобы предупреждение появилось \
         первым.",
    ),
    (Key::SpaceTooHigh, "Не больше 1024\u{a0}ГБ."),
    (
        Key::SpaceStopTooHigh,
        "Порог остановки должен быть ниже 1024\u{a0}ГБ, чтобы предупреждение успело появиться \
         первым.",
    ),
    (Key::SpaceUseDefaults, "По умолчанию"),
    (Key::SpaceNotSaved, "Не удалось сохранить пороги: {reason}."),
    (Key::OutputSection, "Вывод"),
    (Key::OutputReading, "Чтение настроек вывода…"),
    (Key::OutputContainerLabel, "Формат записи"),
    (
        Key::OutputContainerHelp,
        "Обычный MP4 и MOV завершаются при остановке записи. Файлы остальных форматов уцелеют и \
         при сбое.",
    ),
    (
        Key::OutputWebmHelp,
        "WebM требует видео AV1 или VP9 и звук Opus.",
    ),
    (Key::OutputSaved, "Сохранено."),
    (Key::OutputNotSaved, "Не удалось сохранить выбор: {reason}."),
    (Key::ReplaySection, "Буфер повтора"),
    (Key::ReplaySecondsLabel, "Длина повтора, в секундах"),
    (
        Key::ReplaySecondsHelp,
        "Сколько секунд попадает в сохранённый повтор, от 1 до 1200.",
    ),
    (Key::ReplayMemoryLabel, "Память повтора, в МБ"),
    (
        Key::ReplayMemoryHelp,
        "Сколько памяти повтор занимает самое большее, от 1 до 4096\u{a0}МБ. В 64\u{a0}МБ \
         помещается 15\u{a0}секунд при битрейте примерно до 30\u{a0}Мбит/с.",
    ),
    (
        Key::ReplayStreamOnly,
        "На этом компьютере в повтор попадает то, что идёт в трансляцию: одна только запись его \
         не наполняет.",
    ),
    (Key::ClipsSection, "Сохранённые клипы"),
    (Key::ClipLengths, "Клипы покороче"),
    (
        Key::ClipLengthsHelp,
        "По одной длине на сочетание клавиш. Клавиши меняются в разделе «Горячие клавиши».",
    ),
    (
        Key::ClipLengthLabel,
        "{shortcut} сохраняет последние (секунды)",
    ),
    (
        Key::ClipLengthHelp,
        "От 1 до 1200\u{a0}секунд. Клип начинается с ключевого кадра, поэтому может быть до двух \
         секунд длиннее.",
    ),
    (Key::ClipTracks, "Звуковые дорожки клипов"),
    (Key::ClipEveryTrack, "Все записываемые дорожки"),
    (
        Key::ClipTracksHelp,
        "Звук, который сохраняется в каждом клипе. Что попадает на дорожку, выбирается в микшере.",
    ),
    (
        Key::ClipNoTrack,
        "В клипах нет звука: не выбрана ни одна дорожка.",
    ),
    (Key::ClipGame, "Показывать полноэкранную игру"),
    (
        Key::ClipGameHelp,
        "В клипы попадает игра или приложение, занимающее весь экран. Во время записи или \
         трансляции в них видна ваша сцена.",
    ),
    (Key::ClipNotice, "Показывать уведомление поверх игры"),
    (
        Key::ClipNoticeHelp,
        "Скрыто во время записи или трансляции. Игра в исключительном полноэкранном режиме может \
         его закрыть.",
    ),
    (Key::ClipSound, "Звуковой сигнал"),
    (
        Key::ClipSoundHelp,
        "Без звука во время записи или трансляции. Клип, сохранённый сразу после, может его \
         содержать.",
    ),
    (Key::ClipGames, "Игры"),
    (
        Key::ClipWithGames,
        "Держать клипы наготове, пока открыта игра",
    ),
    (
        Key::ClipWithGamesHelp,
        "Клипы включаются, когда игра занимает весь экран, и выключаются, когда она закрывается. \
         Если выключить их на вкладке «Пульт», они останутся выключенными, пока эта игра не \
         закроется.",
    ),
    (Key::ClipGameFolders, "Папка для каждой игры"),
    (
        Key::ClipGameFoldersHelp,
        "Клипы называются по имени игры. Этот параметр ещё и раскладывает их по папкам с тем же \
         именем.",
    ),
    (Key::ClipPrograms, "Приложения, замеченные на весь экран"),
    (
        Key::ClipProgramsHelp,
        "Исправьте имя или отключите то, что не является игрой. Список остаётся на этом \
         компьютере.",
    ),
    (
        Key::ClipProgramsNone,
        "Пока нет. Они появятся здесь, когда клипы будут включены.",
    ),
    (Key::ClipProgramName, "Имя {program}"),
    (Key::ClipProgramGame, "{program} — это игра"),
    (Key::ClipProgramForget, "Забыть"),
    (Key::ClipProgramForgetName, "Забыть {program}"),
    (Key::ClipProgramsNotKept, "Не удалось сохранить список."),
    (Key::ClipLimit, "Ограничить место под клипы"),
    (Key::ClipOnDisk, "Хранить длинные клипы на диске"),
    (
        Key::ClipOnDiskHelp,
        "Последние моменты ждут в файле в папке мгновенной задержки, а не в памяти, поэтому \
         отрезок в несколько минут сохраняется целиком. Пока клипы включены, на диск постоянно \
         идёт запись. Файл удаляется при выходе из Open Record.",
    ),
    (Key::ClipOnDiskNow, "Сейчас файл занимает {size}\u{a0}ГБ."),
    (
        Key::ClipLimitHelp,
        "После предупреждения самые старые клипы отправляются в корзину и занимают место на \
         диске, пока вы её не очистите. Избранные остаются и не учитываются.",
    ),
    (Key::ClipLimitField, "Место для клипов, в ГБ"),
    (
        Key::ClipLimitFieldHelp,
        "Клипы, сохранённые до этой версии, не учитываются.",
    ),
    (
        Key::ClipLimitRange,
        "Введите целое число от 1 до 100\u{a0}000.",
    ),
    (Key::ClipCanvases, "Холст для клипов"),
    (
        Key::ClipCanvasesHelp,
        "Если выбраны оба, клип состоит из двух файлов, а клипам нужно вдвое больше памяти и \
         второй кодировщик. На мобильном холсте видна его сцена, но никогда не полноэкранная \
         игра.",
    ),
    (
        Key::ClipInBackground,
        "Продолжать клипы после закрытия окна",
    ),
    (
        Key::ClipInBackgroundHelp,
        "Пока клипы наготове, закрытие окна лишь скрывает его, если не идёт запись или \
         трансляция. Значок возле часов возвращает окно или завершает работу.",
    ),
    (Key::ClipWithSystem, "Запускать вместе с Windows"),
    (
        Key::ClipWithSystemHelp,
        "Окно остаётся скрытым, если клипы работают без него.",
    ),
    (
        Key::ClipWithSystemRefused,
        "Отключено в Windows. Включите снова в разделе «Параметры > Приложения > Автозагрузка».",
    ),
    (
        Key::ClipWithSystemFailed,
        "Windows не разрешила это изменение.",
    ),
    (Key::ClipsLabel, "Держать клипы наготове"),
    (Key::ClipsOff, "Во время записи или эфира"),
    (Key::ClipsOn, "Всегда"),
    (
        Key::ClipsHelp,
        "Хранит последние моменты в памяти без записи. Нажмите {shortcut}, чтобы сохранить их.",
    ),
    (Key::ReplayNotANumber, "Введите целое число."),
    (Key::ReplaySecondsOutOfRange, "От 1 до 1200\u{a0}секунд."),
    (Key::ReplayMemoryOutOfRange, "От 1 до 4096\u{a0}МБ."),
    (Key::RemuxLabel, "Преобразовывать готовые записи"),
    (
        Key::RemuxHelp,
        "«Обычный MP4» копирует каждую готовую запись в обычный MP4 рядом с ней, если на диске \
         хватает места. Сама запись сохраняется.",
    ),
    (Key::RemuxOff, "Нет"),
    (Key::RemuxClassicMp4, "Обычный MP4"),
    (Key::SplitSection, "Разбивка на файлы"),
    (
        Key::SplitHelp,
        "Начинает новый файл при достижении любого из пределов. Оставьте оба поля пустыми, чтобы \
         записывать в один файл.",
    ),
    (Key::SplitMinutesLabel, "Новый файл через (минуты)"),
    (
        Key::SplitMinutesHelp,
        "Пусто — без ограничения времени, или от 1 до 1440\u{a0}минут без учёта пауз.",
    ),
    (Key::SplitSizeLabel, "Новый файл через (МБ)"),
    (
        Key::SplitSizeHelp,
        "Пусто — без ограничения размера, или от 100 до 1048576\u{a0}МБ. Файл чуть превышает этот \
         размер.",
    ),
    (Key::SplitReading, "Чтение настроек разбивки на файлы…"),
    (
        Key::SplitNotANumber,
        "Введите целое число или оставьте поле пустым.",
    ),
    (Key::SplitMinutesOutOfRange, "От 1 до 1440\u{a0}минут."),
    (Key::SplitSizeOutOfRange, "От 100 до 1048576\u{a0}МБ."),
    (Key::SplitTurnOff, "Отключить"),
    (Key::SplitSaved, "Сохранено."),
    (
        Key::SplitNotSaved,
        "Не удалось сохранить разбивку на файлы: {reason}.",
    ),
];
