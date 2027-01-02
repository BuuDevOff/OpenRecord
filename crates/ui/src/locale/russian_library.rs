//! The Russian texts of `english_library.rs`.

use super::Key;

/// The keys of the recordings library with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::LibraryUnavailable,
        "Библиотека записей недоступна в этой сборке.",
    ),
    (Key::LibraryReading, "Чтение папки записей…"),
    (
        Key::LibraryNoFolder,
        "Папка записей не задана. Выберите её в разделе «Настройки», «Запись».",
    ),
    (
        Key::LibraryNoFolderYet,
        "Папки записей пока нет, открывать нечего.",
    ),
    (
        Key::LibraryEmpty,
        "В этой папке пока нет записей. Нажмите «Запись», и файл появится здесь.",
    ),
    (
        Key::LibraryConvertUnavailable,
        "Преобразование записей недоступно в этой сборке.",
    ),
    (
        Key::LibraryDeleteUnavailable,
        "Удаление записей недоступно в этой сборке.",
    ),
    (
        Key::LibraryDeleteRecording,
        "В этот файл сейчас идёт запись.",
    ),
    (
        Key::LibraryBusy,
        "Другой файл преобразуется, экспортируется или удаляется.",
    ),
    (
        Key::LibraryStemsUnavailable,
        "Экспорт дорожек недоступен в этой сборке.",
    ),
    (Key::LibraryDateUnknown, "Дата неизвестна"),
    (Key::LibraryJustNow, "Только что"),
    (Key::LibraryMinutesAgo, "{count}\u{a0}мин назад"),
    (Key::LibraryHoursAgo, "{count}\u{a0}ч назад"),
    (Key::LibraryYesterday, "Вчера"),
    (Key::LibraryDaysAgo, "{count} {count:день|дня|дней} назад"),
    (Key::LibraryFragmentedMp4, "Фрагментированный MP4"),
    (
        Key::LibraryInterrupted,
        "Прервано: можно восстановить через отчёт о восстановлении",
    ),
    (Key::LibraryUnreadable, "Не читается"),
    (Key::LibraryBeingRecorded, "Идёт запись"),
    (Key::LibraryNewerVersion, "Создано более новой версией"),
    (Key::LibraryRepairedCopy, "Восстановленная копия"),
    (Key::LibraryBrought, "Из другой программы"),
    (Key::LibraryRefresh, "Обновить"),
    (Key::LibraryRefreshName, "Обновить список записей"),
    (Key::LibraryRefreshHint, "Заново читает папку записей."),
    (Key::LibraryOpenFolder, "Открыть папку"),
    (Key::LibraryOpenFolderName, "Открыть папку записей"),
    (
        Key::LibraryOpenFolderHint,
        "Открывает папку записей в файловом менеджере.",
    ),
    (Key::LibraryShowInFolder, "Показать в папке"),
    (
        Key::LibraryShowInFolderHint,
        "Открывает папку файла и выделяет его.",
    ),
    (Key::LibraryConvert, "Преобразовать в MP4"),
    (
        Key::LibraryConvertHint,
        "Копирует запись в обычный MP4 рядом с ней; сама запись остаётся.",
    ),
    (Key::LibraryCancel, "Отмена"),
    (Key::LibraryCancelName, "Отменить преобразование"),
    (Key::LibraryDelete, "Удалить"),
    (
        Key::LibraryDeleteHint,
        "Спрашивает, прежде чем переместить файл в корзину.",
    ),
    (Key::LibraryDeleteName, "Удалить {name}"),
    (
        Key::LibraryDeleteQuestion,
        "Переместить {name} в корзину? Оттуда его можно восстановить. Преобразованные копии и \
         экспортированные дорожки останутся.",
    ),
    (Key::LibraryKeep, "Оставить"),
    (Key::LibraryRecordings, "Записи"),
    (Key::LibraryStems, "Экспорт дорожек"),
    (Key::LibraryCopyName, "Копировать имя"),
    (Key::LibraryCopyNameName, "Копировать имя папки записей"),
    (
        Key::LibraryCopyNameHint,
        "Помещает имя папки записей в буфер обмена.",
    ),
    (
        Key::LibraryConvertedBody,
        "Копия MP4 лежит рядом с записью, которая осталась без изменений.",
    ),
    (
        Key::LibraryNotConvertedBody,
        "Запись осталась без изменений.",
    ),
    (
        Key::LibraryStemsHint,
        "Сохраняет каждую звуковую дорожку AAC или PCM в файл WAV с именем дорожки, в папку рядом \
         с записью; сама запись остаётся. Дорожки Opus и FLAC пропускаются: Open Record пока не \
         умеет их декодировать.",
    ),
    (Key::LibraryStemsCancelName, "Отменить экспорт дорожек"),
    (
        Key::LibraryStemsProgress,
        "Экспорт дорожек… {percent}\u{a0}%",
    ),
    (Key::LibraryConverted, "Преобразовано в {name}."),
    (
        Key::LibraryCancelled,
        "Преобразование отменено; лишних файлов не осталось.",
    ),
    (
        Key::LibraryNotConverted,
        "Не удалось преобразовать {name}: {reason}",
    ),
    (Key::LibraryDeleted, "{name} перемещено в корзину."),
    (
        Key::LibraryNotDeleted,
        "Не удалось удалить {name}: {reason}",
    ),
    (
        Key::LibraryStemsExportedOne,
        "Экспортирована {count} дорожка в {folder}.",
    ),
    (
        Key::LibraryStemsExportedMany,
        "{count:Экспортирована|Экспортированы|Экспортировано} {count} \
         {count:дорожка|дорожки|дорожек} в {folder}.",
    ),
    (Key::LibraryStemSkipped, "Пропущено, {track}: {reason}"),
    (
        Key::LibraryStemsCancelled,
        "Экспорт отменён; лишних файлов не осталось.",
    ),
    (
        Key::LibraryStemsNotExported,
        "Не удалось экспортировать дорожки {name}: {reason}",
    ),
    (Key::LibraryMissing, "{name} больше нет в его папке."),
    (
        Key::LibraryNoMatch,
        "Ни одна запись здесь не подходит под фильтр.",
    ),
    (
        Key::LibraryNoRecordings,
        "Open Record ещё не сохранил в эту папку ни одной записи. Нажмите «Запись» на вкладке \
         «Студия», и она появится здесь.",
    ),
    (
        Key::LibraryNoReplays,
        "В этой папке пока нет повторов. Сохраните повтор кнопкой «Повтор» на вкладке «Студия», и \
         он появится здесь.",
    ),
    (
        Key::LibraryNoScreenshots,
        "В этой папке пока нет снимков экрана. Сделайте снимок кнопкой «Снимок экрана» на вкладке \
         «Студия», и он появится здесь.",
    ),
    (Key::LibraryReplays, "Повторы"),
    (Key::LibraryScreenshots, "Снимки экрана"),
    (Key::LibraryKinds, "Что показывает библиотека"),
    (Key::LibraryPlace, "{index} из {count}"),
    (Key::LibraryPrevious, "Назад"),
    (Key::LibraryNext, "Вперёд"),
    (
        Key::LibraryNoResult,
        "Под поиск и фильтры ничего не подходит.",
    ),
    (Key::LibrarySearch, "Поиск по имени"),
    (Key::LibrarySort, "Сортировка"),
    (Key::LibraryShow, "Показать"),
    (Key::LibraryPeriod, "Создано"),
    (Key::LibraryPeriodAny, "За всё время"),
    (Key::LibraryPeriodDay, "Последние 24 часа"),
    (Key::LibraryPeriodWeek, "Последние 7 дней"),
    (Key::LibraryPeriodMonth, "Последние 30 дней"),
    (Key::LibraryShelf, "Игра"),
    (Key::LibraryShelfEvery, "Все игры"),
    (Key::LibraryShelfFavourites, "Избранное"),
    (Key::LibraryShelfNoGame, "Без игры"),
    (Key::LibraryMark, "Добавить в избранное"),
    (Key::LibraryUnmark, "Убрать из избранного"),
    (
        Key::LibraryMarkHint,
        "Избранное никогда не удаляется ради места.",
    ),
    (Key::LibraryFavouriteName, "{name}, избранное"),
    (
        Key::LibraryNotMarked,
        "Не удалось сохранить избранное для {name}.",
    ),
    (Key::LibraryTrimStart, "Начало здесь"),
    (Key::LibraryTrimEnd, "Конец здесь"),
    (Key::LibraryTrimPart, "С {start} до {end}"),
    (Key::LibraryTrimSave, "Сохранить этот фрагмент"),
    (
        Key::LibraryTrimSaveHint,
        "Создаёт новый файл и сохраняет этот. Без перекодирования фрагмент может начаться на \
         несколько секунд раньше.",
    ),
    (
        Key::LibraryTrimNothing,
        "Сначала выберите, где фрагмент начинается или заканчивается.",
    ),
    (Key::LibraryTrimBackwards, "Конец должен быть позже начала."),
    (Key::LibraryTrimSaved, "Фрагмент сохранён: {name}."),
    (Key::LibraryTrimCancelled, "Фрагмент не сохранён: отменено."),
    (
        Key::LibraryTrimNotSaved,
        "Фрагмент {name} не сохранён. {reason}",
    ),
    (Key::LibraryTrimExact, "Сохранить точный фрагмент"),
    (
        Key::LibraryTrimExactHint,
        "Создаёт новый файл, который начинается и заканчивается точно на выбранных кадрах. \
         Перекодируются только несколько кадров у границ.",
    ),
    (
        Key::LibraryEditsUnavailable,
        "В этой системе Open Record пока не умеет перекодировать кадры видео.",
    ),
    (
        Key::LibraryTrimOffer,
        "Не удалось сохранить точный фрагмент. Он может начаться чуть раньше, без перекодирования.",
    ),
    (Key::LibraryTrimOfferSave, "Сохранить чуть раньше"),
    (Key::LibraryTall, "Вертикальная версия"),
    (
        Key::LibraryTallHint,
        "Создаёт копию 9:16 для телефонов. Вы выбираете, какую часть изображения показать.",
    ),
    (
        Key::LibraryTallNoPicture,
        "Сначала видео должно показать изображение.",
    ),
    (Key::LibraryTallAlready, "Это видео уже вертикальное."),
    (Key::LibraryTallFrame, "Вертикальная рамка"),
    (Key::LibraryTallWhere, "{percent}\u{a0}% слева направо"),
    (
        Key::LibraryTallMove,
        "Перетащите рамку или двигайте её стрелками.",
    ),
    (Key::LibraryTallSave, "Сохранить вертикальную версию"),
    (
        Key::LibraryTallSaveHint,
        "Создаёт новый файл и сохраняет этот. Каждый кадр кодируется заново, поэтому длинное \
         видео займёт время.",
    ),
    (
        Key::LibraryTallCancelHint,
        "Возвращает назад, ничего не сохраняя.",
    ),
    (
        Key::LibraryTallSaved,
        "Вертикальная версия сохранена: {name}.",
    ),
    (
        Key::LibraryTallCancelled,
        "Вертикальная версия не сохранена: отменено.",
    ),
    (
        Key::LibraryTallNotSaved,
        "Вертикальная версия {name} не сохранена. {reason}",
    ),
    (Key::LibraryTrimSaving, "Сохранение…"),
    (Key::LibraryCloseFile, "Закрыть"),
    (
        Key::LibraryPlayLater,
        "В этот файл сейчас идёт запись. Его можно будет воспроизвести, когда она закончится.",
    ),
    (Key::LibraryPlayer, "Видеоплеер"),
    (
        Key::LibraryPlayerUnavailable,
        "В этой системе Open Record пока не воспроизводит видео. «Показать в папке» позволит \
         открыть его в другой программе.",
    ),
    (Key::LibraryOpening, "Открытие видео…"),
    (Key::LibraryPlay, "Пуск"),
    (Key::LibraryPause, "Пауза"),
    (Key::LibraryPosition, "Положение в видео"),
    (Key::LibraryMute, "Выключить звук плеера"),
    (Key::LibraryUnmute, "Включить звук плеера"),
    (Key::LibraryVolume, "Громкость плеера"),
    (Key::LibraryPhoto, "Снимок экрана"),
    (
        Key::LibraryPhotoUnavailable,
        "Эта сборка не может показывать изображения.",
    ),
    (Key::LibraryZoom, "Масштаб"),
    (Key::LibraryZoomFit, "Целиком"),
    (
        Key::LibraryTrashUnavailable,
        "Удаление перемещает файлы в корзину, а она в этой системе пока недоступна для Open \
         Record.",
    ),
    (Key::LibraryOrderName, "Сортировка: {order}"),
    (Key::LibraryOrderHint, "Меняет порядок списка."),
    (Key::LibraryOrderNewest, "Сначала новые"),
    (Key::LibraryOrderOldest, "Сначала старые"),
    (Key::LibraryOrderByName, "По имени"),
    (Key::LibraryOrderLargest, "Сначала большие"),
    (Key::LibraryOrderLongest, "Сначала длинные"),
    (Key::LibraryFilterName, "Показать: {filter}"),
    (
        Key::LibraryFilterHint,
        "Меняет, какие файлы видны в списке.",
    ),
    (Key::LibraryFilterAll, "Все файлы"),
    (Key::LibraryFilterFinished, "Готовые"),
    (Key::LibraryFilterRepaired, "Восстановленные копии"),
    (Key::LibraryFilterAttention, "Требуют внимания"),
    (Key::LibraryFilterInProgress, "Идёт запись"),
    (
        Key::LibraryFolderMissing,
        "Папки записей нет на месте. Она будет создана при следующей записи; если папка на другом \
         диске, подключите его.",
    ),
    (
        Key::LibraryUnreadFolder,
        "Не удалось открыть {count} подпапку: проверьте права доступа. Записи из неё не показаны.",
    ),
    (
        Key::LibraryUnreadFolders,
        "Не удалось открыть {count} {count:подпапку|подпапки|подпапок}: проверьте права доступа. \
         Записи из них не показаны.",
    ),
    (Key::LibraryConverting, "Преобразование в MP4…"),
    (
        Key::LibraryStemsExportedBody,
        "Папка с дорожками лежит рядом с записью, которая осталась без изменений.",
    ),
    (
        Key::ServiceLibraryFolderMissing,
        "Папки записей больше нет: её переместили, переименовали или удалили. Выберите её заново \
         в разделе «Настройки», «Запись»; иначе следующая запись создаст её снова, пустой.",
    ),
    (
        Key::ServiceLibraryFolderUnreachable,
        "Папка записей недоступна. Подключите её диск или сеть, затем нажмите «Обновить».",
    ),
    (
        Key::ServiceLibraryFolderDenied,
        "У вас нет прав на чтение папки записей. Измените права или выберите другую папку в \
         разделе «Настройки», «Запись».",
    ),
];
