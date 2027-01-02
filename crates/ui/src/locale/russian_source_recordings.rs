//! The Russian texts of `english_source_recordings.rs`.

use super::Key;

/// The keys of the recordings of sources with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SourceRecTitle, "Записи источников"),
    (
        Key::SourceRecHelp,
        "Каждая записывает один источник, группу, сцену или холст в отдельный файл, параллельно с \
         основной записью.",
    ),
    (
        Key::SourceRecNone,
        "Пока нет. Добавьте запись, чтобы записывать источник отдельно.",
    ),
    (
        Key::SourceRecNothingToRecord,
        "Сначала добавьте источник в сцену.",
    ),
    (Key::SourceRecAdd, "Добавить запись"),
    (Key::SourceRecStartAll, "Начать все"),
    (Key::SourceRecStopAll, "Остановить все"),
    (Key::SourceRecStart, "Начать"),
    (Key::SourceRecStartName, "Начать {name}"),
    (Key::SourceRecStop, "Остановить"),
    (Key::SourceRecStopName, "Остановить {name}"),
    (Key::SourceRecEdit, "Настройки"),
    (Key::SourceRecEditName, "Настройки {name}"),
    (Key::SourceRecRemove, "Удалить"),
    (
        Key::SourceRecRemoveName,
        "Удалить {name}, её файлы останутся",
    ),
    (Key::SourceRecReady, "Готова"),
    (Key::SourceRecStarting, "Запуск…"),
    (Key::SourceRecRunning, "{time}, {size}"),
    (Key::SourceRecStopping, "Завершение файла…"),
    (Key::SourceRecLast, "Последний файл: {file}, {time}"),
    (Key::SourceRecName, "Имя"),
    (Key::SourceRecNameWrong, "Введите имя от 1 до 100 символов."),
    (Key::SourceRecTarget, "Что записывает"),
    (
        Key::SourceRecTargetGone,
        "Того, что она записывала, нет в этих сценах",
    ),
    (Key::SourceRecTargetCanvas, "Холст: {name}"),
    (Key::SourceRecTargetScene, "Сцена: {name}"),
    (Key::SourceRecTargetGroup, "Группа: {name}, из {scene}"),
    (Key::SourceRecTargetGroupUnnamed, "Группа из {scene}"),
    (Key::SourceRecTargetSource, "Источник: {name}"),
    (
        Key::SourceRecTargetFiltered,
        "Источник: {name}, с фильтрами из {scene}",
    ),
    (
        Key::SourceRecTargetHelp,
        "Экран, окно, игру или камеру можно записывать, когда они стали источником сцены, в эфире \
         или нет.",
    ),
    (Key::SourceRecSize, "Размер"),
    (Key::SourceRecFrameRate, "Кадров в секунду"),
    (Key::SourceRecCodec, "Кодек"),
    (Key::SourceRecEncoder, "Кодировщик"),
    (Key::SourceRecEncoderAutomatic, "Автоматически"),
    (Key::SourceRecEncoderProcessor, "Процессор"),
    (
        Key::SourceRecEncoderHelp,
        "Процессор оставляет кодировщики видеокарты другим выводам. Для HEVC нужна видеокарта, а \
         AV1 на процессоре записывается в меньшем размере.",
    ),
    (Key::SourceRecBitrate, "Битрейт"),
    (Key::SourceRecBitrateQuality, "По качеству"),
    (Key::SourceRecBitrateMbps, "{count}\u{a0}Мбит/с"),
    (Key::SourceRecContainer, "Формат"),
    (Key::SourceRecSound, "Звук"),
    (Key::SourceRecSoundAll, "Все дорожки"),
    (Key::SourceRecSoundNone, "Нет"),
    (Key::SourceRecSoundSome, "Некоторые дорожки"),
    (Key::SourceRecFolder, "Папка"),
    (Key::SourceRecFolderMain, "Папка записей"),
    (Key::SourceRecFolderReset, "Использовать папку записей"),
    (Key::SourceRecFileName, "Имя файла"),
    (
        Key::SourceRecFileNameHelp,
        "{date}, {time}, {scene} и {counter} подставляются при создании файла.",
    ),
    (Key::SourceRecShortcut, "Горячая клавиша"),
    (Key::SourceRecShortcutNone, "Нет"),
    (Key::SourceRecShortcutSet, "Выбрать клавиши"),
    (Key::SourceRecShortcutPress, "Нажмите клавиши…"),
    (Key::SourceRecShortcutClear, "Без горячей клавиши"),
    (
        Key::SourceRecKeysHeld,
        "{keys} уже начинает и останавливает вашу запись {name}.",
    ),
    (
        Key::SourceRecShortcutHelp,
        "Начинает и останавливает эту запись, в том числе когда Open Record в фоне, если клавиши \
         это позволяют.",
    ),
    (
        Key::SourceRecWithMain,
        "Начинать и останавливать вместе с основной записью",
    ),
    (Key::SourceRecCancel, "Отмена"),
    (Key::ServiceThisRecordingWasRemoved, "Эта запись удалена."),
    (
        Key::ServiceStopThisRecordingFirst,
        "Сначала остановите эту запись.",
    ),
    (
        Key::ServiceThereAreAlreadyRecordingsOfSources,
        "Записей источников уже {count}.",
    ),
    (
        Key::ServiceTheseSettingsDoNotGoTogether,
        "Эти настройки несовместимы.",
    ),
    (
        Key::ServiceRecordingsOfSourcesNotSaved,
        "Не удалось сохранить записи источников: {reason}",
    ),
    (Key::ServiceOpenRecordIsClosing, "Open Record закрывается."),
    (
        Key::ServiceCannotComposeASource,
        "Этот компьютер не может собрать изображение источника.",
    ),
    (
        Key::ServiceWhatItRecordsIsGone,
        "Того, что она записывает, больше нет в сценах.",
    ),
    (Key::ServiceItsCanvasIsOff, "Её холст выключен или удалён."),
    (
        Key::ServiceNoSceneOnItsCanvas,
        "На её холсте нет сцены в эфире.",
    ),
    (
        Key::ServiceCardOpenedNoEncoder,
        "Видеокарта не открыла для неё кодировщик: остановите другой вывод или кодируйте на \
         процессоре.",
    ),
    (
        Key::ServiceProcessorOpenedNoEncoder,
        "Кодировщик процессора не открылся.",
    ),
    (
        Key::ServiceNoEncoderForItsCodec,
        "На этом компьютере нет кодировщика для её кодека: выберите другой.",
    ),
    (
        Key::ServiceAv1OnTheProcessorIsSmaller,
        "AV1 на процессоре записывается в меньшем размере, не больше 30\u{a0}кадр/с.",
    ),
    (
        Key::ServiceOpenItsSceneCollection,
        "Откройте коллекцию сцен, в которой она настроена.",
    ),
    (
        Key::ServiceItsDiskStoppedTakingData,
        "Её диск перестал принимать данные, поэтому она остановлена, чтобы остальные \
         продолжались; записанное сохранено.",
    ),
];
