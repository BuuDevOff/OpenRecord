//! The Russian texts of `english_scenes.rs`.

use super::Key;

/// The keys of the scenes rail with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::CollectionBusy,
        "Дождитесь завершения последнего изменения",
    ),
    (
        Key::CollectionNameTaken,
        "Такое имя уже есть у другой коллекции.",
    ),
    (
        Key::CollectionDeleteOpen,
        "Откройте другую коллекцию, прежде чем удалять эту.",
    ),
    (
        Key::CollectionUnknown,
        "Этой коллекции больше нет. Список обновлён.",
    ),
    (
        Key::CollectionNotChanged,
        "Не удалось изменить коллекции: {reason}.",
    ),
    (Key::CollectionSection, "Коллекции"),
    (Key::CollectionListingOthers, "{name} (чтение остальных…)"),
    (Key::CollectionOpenHint, "Открыта"),
    (Key::CollectionNew, "Новая коллекция"),
    (Key::CollectionDuplicate, "Дублировать коллекцию"),
    (Key::CollectionRename, "Переименовать коллекцию…"),
    (Key::CollectionListing, "Чтение списка коллекций"),
    (
        Key::CollectionAddAnother,
        "Сначала добавьте другую коллекцию",
    ),
    (Key::CollectionRemove, "Удалить коллекцию…"),
    (Key::CollectionImport, "Импортировать коллекцию…"),
    (Key::CollectionExport, "Экспортировать коллекцию…"),
    (Key::CollectionUnreadable, "Не открывается"),
    (
        Key::CollectionRemoveUnreadable,
        "Удалить нечитаемую коллекцию {number}…",
    ),
    (
        Key::CollectionRemoveUnreadableQuestion,
        "Удалить эту коллекцию? Она не открывается и исчезнет из списка. Её файл сохранится \
         отдельно.",
    ),
    (
        Key::CollectionRemoveOpenQuestionOne,
        "Удалить коллекцию «{name}» и её 1 сцену? Вместо неё откроется «{next}». Её файл \
         сохранится отдельно.",
    ),
    (
        Key::CollectionRemoveOpenQuestionMany,
        "Удалить коллекцию «{name}» и её {count} {count:сцену|сцены|сцен}? Вместо неё откроется \
         «{next}». Её файл сохранится отдельно.",
    ),
    (
        Key::CollectionRemoveQuestion,
        "Удалить коллекцию «{name}»? Её файл сохранится отдельно.",
    ),
    (
        Key::CollectionNotListed,
        "Не удалось получить список коллекций: {reason}.",
    ),
    (Key::CollectionNoScenes, "Нет сцен для экспорта"),
    (Key::CollectionNotOpened, "Коллекция не открыта. {reason}"),
    (
        Key::CollectionMadeNotOpened,
        "Коллекция создана, но не открыта. {reason}",
    ),
    (
        Key::CollectionCopyNotOpened,
        "Копия создана, но не открыта. {reason}",
    ),
    (Key::CollectionNotRemoved, "Коллекция не удалена. {reason}"),
    (Key::CollectionImportPrompt, "Импортировать"),
    (
        Key::CollectionImportNoDialog,
        "Не удалось импортировать коллекцию: окно выбора файла не открылось.",
    ),
    (
        Key::CollectionImportFailed,
        "Не удалось импортировать коллекцию: {reason}.",
    ),
    (
        Key::CollectionNotImported,
        "Коллекция не импортирована. {reason}",
    ),
    (
        Key::CollectionImportedNotOpened,
        "Коллекция импортирована, но не открыта. {reason}",
    ),
    (Key::CollectionNameNotChanged, "Имя не изменено. {reason}"),
    (Key::CollectionButtonName, "Коллекция сцен: {name}"),
    (
        Key::ScenesImportNoDialog,
        "Не удалось импортировать сцены: окно выбора файла не открылось.",
    ),
    (
        Key::ScenesExportNoDialog,
        "Не удалось экспортировать сцены: окно выбора файла не открылось.",
    ),
    (
        Key::ScenesImportFailed,
        "Не удалось импортировать сцены: {reason}.",
    ),
    (
        Key::ScenesExportFailed,
        "Не удалось экспортировать сцены: {reason}.",
    ),
    (Key::ScenesImportedOne, "Импортирована 1 сцена."),
    (
        Key::ScenesImportedMany,
        "{count:Импортирована|Импортированы|Импортировано} {count} {count:сцена|сцены|сцен}.",
    ),
    (Key::ScenesExported, "Экспортировано в {file}."),
    (
        Key::ScenesFilesMissing,
        "Некоторых файлов нет на этом компьютере. Выберите их заново в меню каждого источника: \
         {names}.",
    ),
    (
        Key::ScenesFilesMissingMore,
        "Некоторых файлов нет на этом компьютере. Выберите их заново в меню каждого источника: \
         {names} и ещё {count}.",
    ),
    (
        Key::ScenesImportTarget,
        "Не найдено здесь, выберите, что захватывать: {names}.",
    ),
    (
        Key::ScenesImportContent,
        "Задайте заново файл, адрес или текст: {names}.",
    ),
    (
        Key::ScenesImportSound,
        "Звуки настраиваются в микшере, поэтому пропущено: {names}.",
    ),
    (
        Key::ScenesImportUnknown,
        "В Open Record нет таких источников, поэтому пропущено: {names}.",
    ),
    (
        Key::ScenesImportFilters,
        "Пропущены некоторые фильтры: {names}.",
    ),
    (Key::ScenesImportLook, "Могут выглядеть иначе: {names}."),
    (Key::ScenesImportMore, "{names} и ещё {count}"),
    (Key::SourceKindDisplay, "Экран"),
    (Key::SourceKindWindow, "Окно"),
    (Key::SourceFullScreenGame, "Полноэкранная игра"),
    (Key::SourceKindVideoDevice, "Видеоустройство"),
    (Key::SourceKindImage, "Изображение"),
    (Key::SourceKindColor, "Цвет"),
    (Key::SourceKindText, "Текст"),
    (Key::SourceKindSlideshow, "Слайд-шоу"),
    (Key::SourceKindVideoFile, "Видеофайл"),
    (Key::SourceKindMediaPlaylist, "Плейлист медиа"),
    (Key::SourceKindAudioFile, "Звуковой файл"),
    (Key::SourceKindPlugin, "Плагин"),
    (Key::PluginSourceLoading, "Поиск плагинов…"),
    (
        Key::PluginSourceNone,
        "Ни один установленный плагин не даёт изображения. Установите подходящий в разделе \
         «Настройки > Плагины».",
    ),
    (Key::PluginSourceMissing, "Выбранный плагин не установлен."),
    (
        Key::PluginSourceUnreadable,
        "Не удалось прочитать установленные плагины.",
    ),
    (Key::PluginSettingNoPicture, "Убрать это изображение"),
    (
        Key::PluginPictureNotFound,
        "Это изображение не найдено или не читается.",
    ),
    (
        Key::PluginPictureNotOne,
        "Этот файл — не изображение PNG, JPEG, WebP, GIF или BMP.",
    ),
    (
        Key::PluginPictureTooLarge,
        "Это изображение слишком большое: максимум 16\u{a0}МБ.",
    ),
    (Key::PluginSourceNotChosen, "Выберите плагин."),
    (
        Key::PluginSourceNotInThisBuild,
        "Плагины недоступны в этой сборке.",
    ),
    (
        Key::PluginSourceNotRunning,
        "Этот плагин не запущен. Включите его в разделе «Настройки > Плагины».",
    ),
    (
        Key::PluginSourceTextNotDrawn,
        "Не удалось нарисовать текст плагина.",
    ),
    (Key::ScenesMissing, "Нет на месте"),
    (Key::ScenesGroup, "Группа"),
    (Key::ScenesNestedScene, "Вложенная сцена"),
    (Key::ScenesGroupEmpty, "Группа · пусто"),
    (Key::ScenesGroupOne, "Группа · {count} элемент"),
    (
        Key::ScenesGroupMany,
        "Группа · {count} {count:элемент|элемента|элементов}",
    ),
    (Key::ScenesNotChosen, "не выбрано"),
    (Key::ScenesTextEmpty, "пусто"),
    (Key::ScenesContainsThis, "Содержит эту сцену"),
    (Key::ScenesTooDeep, "Слишком глубокая вложенность"),
    (Key::ScenesCannotPlace, "Сюда поместить нельзя"),
    (
        Key::ScenesRemoveScene,
        "Удалить «{name}»? Это можно отменить.",
    ),
    (
        Key::ScenesRemoveSceneHostedOne,
        "Удалить «{name}»? Она исчезнет ещё из {count} сцены. Это можно отменить.",
    ),
    (
        Key::ScenesRemoveSceneHostedMany,
        "Удалить «{name}»? Она исчезнет ещё из {count} {count:сцены|сцен|сцен}. Это можно \
         отменить.",
    ),
    (
        Key::ScenesRemoveItem,
        "Удалить «{name}»? Источники, которые больше нигде не используются, тоже удалятся. Это \
         можно отменить.",
    ),
    (
        Key::ScenesRemoveInstanceOne,
        "Удалить «{name}»? Источник останется ещё в {count} месте. Это можно отменить.",
    ),
    (
        Key::ScenesRemoveInstanceMany,
        "Удалить «{name}»? Источник останется ещё в {count} {count:месте|местах|местах}. Это \
         можно отменить.",
    ),
    (
        Key::ScenesRemoveGroupOne,
        "Удалить «{name}» и элемент внутри? Источники, которые больше нигде не используются, тоже \
         удалятся. Это можно отменить.",
    ),
    (
        Key::ScenesRemoveGroupMany,
        "Удалить «{name}» и {inside} {inside:элемент|элемента|элементов} внутри? Источники, \
         которые больше нигде не используются, тоже удалятся. Это можно отменить.",
    ),
    (
        Key::ScenesRemoveItems,
        "Удалить {count} {count:элемент|элемента|элементов}? Источники, которые больше нигде не \
         используются, тоже удалятся. Это можно отменить.",
    ),
    (
        Key::ScenesRemoveItemsGroupedOne,
        "Удалить {count} {count:элемент|элемента|элементов} и {inside} элемент из групп? \
         Источники, которые больше нигде не используются, тоже удалятся. Это можно отменить.",
    ),
    (
        Key::ScenesRemoveItemsGroupedMany,
        "Удалить {count} {count:элемент|элемента|элементов} и {inside} \
         {inside:элемент|элемента|элементов} из групп? Источники, которые больше нигде не \
         используются, тоже удалятся. Это можно отменить.",
    ),
    (Key::ScenesNameTaken, "Такое имя уже есть у другой сцены."),
    (Key::ScenesNameEmpty, "Введите имя."),
    (
        Key::ScenesNameTooLong,
        "Не больше {max} {max:символа|символов|символов}.",
    ),
    (Key::ScenesNameControl, "Уберите управляющие символы."),
    (Key::ScenesCycle, "Сцена не может содержать саму себя."),
    (
        Key::ScenesNestTooDeep,
        "Вложенность сцен — не больше {max} {max:уровня|уровней|уровней}.",
    ),
    (Key::ScenesGroupInGroup, "Группу нельзя поместить в группу."),
    (
        Key::ScenesGroupNotUniform,
        "Элементы нельзя перемещать в неравномерно растянутую группу или из неё.",
    ),
    (Key::ScenesLocked, "Этот элемент заблокирован."),
    (Key::DeviceLooking, "Поиск камер и карт захвата…"),
    (Key::DeviceNoneFound, "Камеры и карты захвата не найдены."),
    (
        Key::DeviceChosenMissing,
        "Выбранное устройство не подключено.",
    ),
    (
        Key::DeviceUnsupported,
        "Камеры и карты захвата пока не поддерживаются в этой системе.",
    ),
    (Key::DeviceNotConnected, "Устройство не подключено."),
    (
        Key::DeviceAccessDenied,
        "Доступ к камере выключен в настройках конфиденциальности системы.",
    ),
    (Key::DeviceBusy, "Устройство занято другой программой."),
    (
        Key::DeviceUnreadable,
        "Не удалось получить данные с устройства.",
    ),
    (Key::DeviceFormat, "Формат"),
    (Key::DeviceReadingFormats, "Чтение форматов устройства…"),
    (Key::DeviceAutomatic, "Автоматически"),
    (Key::DeviceMoreNotListed, "Ещё не показано: {count}."),
    (
        Key::DeviceClosestFormat,
        "Выбранный формат не поддерживается: используется ближайший.",
    ),
    (Key::DeviceRunsIn, "Работает в {mode}, {format}."),
    (Key::DeviceReadFormats, "Прочитать форматы снова"),
    (Key::DeviceOtherFormat, "Другой формат"),
    (
        Key::DeviceOtherFormatSentence,
        "Open Record уже использует это устройство в {mode}. Пока этот источник показывает то же \
         изображение.",
    ),
    (Key::SlideshowNoImage, "Изображения не выбраны."),
    (Key::SlideshowOneImage, "{count} изображение"),
    (
        Key::SlideshowImages,
        "{count} {count:изображение|изображения|изображений}",
    ),
    (Key::PlaylistOneVideo, "{count} видео"),
    (Key::PlaylistVideos, "{count} видео"),
    (Key::SlideshowAFolder, "Папка"),
    (Key::SlideshowFolder, "Папка: {name}"),
    (Key::SlideshowChooseImages, "Выбрать изображения…"),
    (Key::SlideshowChooseFolder, "Выбрать папку…"),
    (Key::SlideshowDuration, "Длительность"),
    (Key::SlideshowOther, "Другая"),
    (Key::SlideshowTransition, "Переход"),
    (Key::SlideshowCut, "Склейка"),
    (Key::SlideshowFade, "Затухание"),
    (Key::SlideshowAtTheEnd, "В конце"),
    (Key::SlideshowLoop, "Повторять"),
    (Key::SlideshowStop, "Остановить"),
    (Key::SlideshowShuffle, "Вперемешку"),
    (Key::SlideshowOn, "Да"),
    (Key::SlideshowOff, "Нет"),
    (
        Key::SlideshowTooMany,
        "Слайд-шоу показывает не больше {max} {max:изображения|изображений|изображений}: выберите \
         меньше или их папку.",
    ),
    (
        Key::SlideshowBadPath,
        "Путь к этому файлу использовать нельзя.",
    ),
    (Key::SlideshowChoosePrompt, "Выбрать"),
    (
        Key::SlideshowNoDialog,
        "Системное окно выбора файла не открылось.",
    ),
    (Key::MediaAddVideosFirst, "Сначала добавьте видео"),
    (Key::MediaAddVideos, "Добавить видео…"),
    (Key::MediaAddPrompt, "Добавить"),
    (Key::MediaPlay, "Пуск"),
    (Key::MediaPause, "Пауза"),
    (Key::MediaPlaying, "Воспроизводится"),
    (Key::MediaPaused, "На паузе"),
    (Key::MediaPrevious, "Предыдущее"),
    (Key::MediaNext, "Следующее"),
    (Key::MediaOrder, "Порядок"),
    (Key::MediaInOrder, "По порядку"),
    (Key::MediaShuffled, "Вперемешку"),
    (Key::MediaWhenShown, "При показе"),
    (Key::MediaRestart, "Начать сначала"),
    (Key::MediaResume, "Продолжить"),
    (Key::MediaPlayOn, "Играть дальше"),
    (Key::MediaNoVideo, "Видео не выбраны."),
    (Key::MediaVideos, "Видео"),
    (Key::MediaMoreVideos, "И ещё {count}."),
    (Key::MediaOneVideo, "В списке одно видео"),
    (Key::MediaPlayingEarlier, "Передвинуть текущее видео выше"),
    (Key::MediaPlayingLater, "Передвинуть текущее видео ниже"),
    (Key::MediaRemovePlaying, "Убрать текущее видео"),
    (
        Key::MediaPlayingFile,
        "Воспроизводится {number} из {count}: {name}",
    ),
    (
        Key::MediaNotPlaying,
        "Не воспроизводится: плейлист играет, пока показана его сцена.",
    ),
    (
        Key::MediaVideoBadPath,
        "Путь к одному из файлов использовать нельзя.",
    ),
    (Key::MediaPlaylistFull, "В плейлисте уже максимум видео."),
    (Key::MediaNoAudio, "Звуковой файл не выбран."),
    (
        Key::MediaAudioHeard,
        "Слышен через микшер, пока показана его сцена. Файлы WAV, MP3, AAC, FLAC и WMA.",
    ),
    (Key::MediaChooseAudio, "Выбрать звуковой файл…"),
    (Key::SourceKindNetwork, "Сетевой поток"),
    (Key::NetworkNoAddress, "Адрес не введён."),
    (
        Key::NetworkHow,
        "Изображение с адреса http или https, без звука.",
    ),
    (Key::NetworkType, "Ввести адрес…"),
    (Key::NetworkField, "Адрес потока"),
    (
        Key::NetworkRefused,
        "Введите адрес, который начинается с http:// или https://, без имени и пароля.",
    ),
    (Key::MediaSoundNone, "В этом файле нет звука."),
    (
        Key::MediaSoundFormat,
        "Не слышно: на этом компьютере нет декодера для звука этого файла.",
    ),
    (Key::MediaSoundMissing, "Не слышно: файл не найден."),
    (
        Key::MediaSoundUnreadable,
        "Не слышно: не удалось прочитать звук этого файла.",
    ),
    (Key::MediaSoundOfFile, "{name}: {problem}"),
    (
        Key::MediaSoundNoRoom,
        "Не слышно: в микшере нет места для ещё одного источника. Удалите один в его патч-панели, \
         затем переключите сцену.",
    ),
];
