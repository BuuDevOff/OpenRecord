//! The Russian texts of `english_other_programs.rs`.

use super::Key;

/// The keys with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::OtherTitle, "Из другой программы"),
    (
        Key::OtherIntro,
        "Open Record только читает файлы других программ. Ключи потока никогда не читаются.",
    ),
    (Key::OtherLooking, "Поиск файлов других программ…"),
    (
        Key::OtherNothing,
        "На этом компьютере не найдено ни коллекций сцен, ни профилей OBS Studio.",
    ),
    (
        Key::OtherMore,
        "Здесь не показано ещё {count}. Команда «Импортировать коллекцию» на панели сцен \
         открывает любой файл.",
    ),
    (
        Key::OtherCollectionAbout,
        "Коллекция сцен из {program}. Добавляется как новая коллекция.",
    ),
    (
        Key::OtherCollectionAdded,
        "Коллекция добавлена и сейчас открыта.",
    ),
    (
        Key::OtherNoLibrary,
        "Коллекции сцен недоступны в этом сеансе.",
    ),
    (
        Key::OtherProfileAbout,
        "Настройки записи и видео из профиля OBS Studio. Сначала вы увидите изменения.",
    ),
    (Key::OtherImport, "Импортировать"),
    (Key::OtherImporting, "Импорт…"),
    (Key::OtherSee, "Посмотреть изменения"),
    (Key::OtherReading, "Чтение…"),
    (Key::OtherChange, "{setting}: {before} → {after}"),
    (Key::OtherContainer, "Формат записи"),
    (Key::OtherBitrate, "Битрейт видео"),
    (Key::OtherSize, "Размер холста ПК"),
    (Key::OtherRate, "Частота кадров холста ПК"),
    (Key::OtherClips, "Длина клипа"),
    (Key::OtherDelay, "Мгновенная задержка"),
    (Key::OtherKbps, "{count}\u{a0}кбит/с"),
    (Key::OtherFps, "{rate}\u{a0}кадр/с"),
    (Key::OtherSeconds, "{count}\u{a0}с"),
    (
        Key::OtherProfileQuestion,
        "Заменить эти настройки настройками профиля «{name}»?",
    ),
    (Key::OtherApply, "Изменить настройки"),
    (Key::OtherCancel, "Отмена"),
    (Key::OtherProfileDone, "Настройки изменены."),
    (
        Key::OtherProfileSame,
        "Менять нечего: настройки этого профиля, которые есть и в Open Record, здесь такие же, \
         или в профиле их нет.",
    ),
    (
        Key::OtherProfileFailed,
        "Изменены не все настройки ({saved} из {count}): {reason}",
    ),
    (Key::OtherLeftOut, "Не импортировано: {names}."),
    (Key::OtherLeftContainer, "формат записи"),
    (Key::OtherLeftQuality, "качество записи"),
    (Key::OtherLeftBitrate, "битрейт видео"),
    (Key::OtherLeftSize, "размер изображения"),
    (Key::OtherLeftRate, "частота кадров"),
    (Key::OtherLeftClips, "длина повтора"),
    (Key::OtherLeftDelay, "задержка трансляции"),
    (Key::OtherLeftSound, "битрейт звука"),
    (Key::OtherLeftSplit, "разбивка на файлы"),
    (Key::OtherLeftReconnect, "переподключение"),
    (
        Key::OtherWhyProfileUnreadable,
        "Не удалось прочитать настройки этого профиля.",
    ),
    (
        Key::OtherWhyProfileLarge,
        "Файл настроек этого профиля слишком большой.",
    ),
    (
        Key::OtherWhyProfileNone,
        "В этом файле нет настроек профиля.",
    ),
    (Key::OtherMedal, "Клипы из Medal"),
    (
        Key::OtherMedalFound,
        "Папка Medal найдена на этом компьютере. Клипы копируются и никогда не перемещаются.",
    ),
    (
        Key::OtherMedalChoose,
        "Выберите папку, где Medal хранит клипы. Они копируются и никогда не перемещаются.",
    ),
    (Key::OtherMedalLook, "Найти клипы"),
    (Key::OtherMedalPick, "Выбрать папку"),
    (
        Key::OtherMedalQuestionOne,
        "Скопировать 1 клип ({size}) в папку записей?",
    ),
    (
        Key::OtherMedalQuestion,
        "Скопировать {count} {count:клип|клипа|клипов} ({size}) в папку записей?",
    ),
    (Key::OtherMedalAlready, "Уже скопировано: {count}."),
    (
        Key::OtherMedalMore,
        "В этой папке больше клипов, чем помещается в один импорт. Импортируйте ещё раз, чтобы \
         получить остальные.",
    ),
    (Key::OtherMedalCopy, "Скопировать клипы"),
    (
        Key::OtherMedalCopying,
        "Копирование клипов: {percent}\u{a0}%",
    ),
    (Key::OtherMedalNone, "В этой папке нет клипов."),
    (
        Key::OtherMedalNoNew,
        "Все клипы из этой папки уже скопированы.",
    ),
    (
        Key::OtherMedalDone,
        "Скопировано клипов: {count}. Они в Библиотеке, в разделе «Клипы».",
    ),
    (
        Key::OtherMedalFailed,
        "Не удалось скопировать клипов: {count}. Импортируйте снова, чтобы повторить.",
    ),
    (Key::OtherNoDialog, "Не удалось открыть окно выбора файла."),
    (Key::OtherWhyFolder, "Не удалось прочитать эту папку."),
    (
        Key::OtherWhyOwnFolder,
        "В этой папке или внутри неё Open Record хранит собственные клипы. Выберите папку Medal.",
    ),
    (
        Key::OtherWhyNoRecordings,
        "Папку записей нельзя использовать. Проверьте её в разделе «Настройки», «Запись».",
    ),
    (
        Key::OtherWhyNoSpace,
        "На диске папки записей недостаточно свободного места.",
    ),
    (Key::OtherWhyCancelled, "Копирование отменено."),
    (Key::OtherWhyClip, "Не удалось прочитать клип."),
    (Key::OtherWhyWrite, "Не удалось записать копию."),
];
