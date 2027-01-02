//! The Russian texts of `english_upkeep.rs`.

use super::Key;

/// The keys of these sections with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CopiesSection, "Папка для восстановленных копий"),
    (
        Key::CopiesHelp,
        "Туда записываются восстановленные копии. Оригинал никогда не меняется.",
    ),
    (Key::CopiesReading, "Чтение папки."),
    (Key::CopiesBeside, "Копии сохраняются рядом с записью."),
    (
        Key::CopiesGone,
        "Папка недоступна: копии сохраняются рядом с записью.",
    ),
    (Key::CopiesChoose, "Выбрать папку"),
    (Key::CopiesReset, "Рядом с каждой записью"),
    (Key::CopiesNotSaved, "Не удалось сохранить выбор: {reason}."),
    (Key::CopiesNotRead, "Не удалось прочитать папку: {reason}."),
    (
        Key::CopiesUnavailable,
        "Выбор папки для восстановленных копий недоступен в этой сборке.",
    ),
    (Key::ReserveSection, "Аварийный резерв"),
    (Key::ReserveLabel, "Размер, в МиБ"),
    (
        Key::ReserveHelp,
        "От {min} до {max}. Остаётся свободным во время записи, чтобы на заполненном диске \
         хватило места завершить файл.",
    ),
    (
        Key::ReserveSaved,
        "Сохранено. Действует со следующей записи.",
    ),
    (
        Key::ReserveNotSaved,
        "Не удалось сохранить размер: {reason}.",
    ),
    (Key::NumberWhole, "Введите целое число."),
    (Key::NumberBounds, "Выберите число от {min} до {max}."),
    (Key::CrashSection, "Журналы сбоев"),
    (
        Key::CrashHelp,
        "Хранятся на этом компьютере. Их можно прочитать или удалить.",
    ),
    (Key::CrashNone, "Журналов сбоев нет."),
    (Key::CrashCount, "Журналов сбоев: {count} ({size})."),
    (Key::CrashOpen, "Открыть папку"),
    (Key::CrashDelete, "Удалить…"),
    (
        Key::CrashQuestion,
        "Удалить все журналы сбоев? Вернуть их будет нельзя.",
    ),
    (Key::CrashConfirm, "Удалить журналы"),
    (Key::CrashDeleted, "Удалено журналов сбоев: {count}."),
    (Key::KeepSection, "Срок хранения файлов"),
    (
        Key::KeepWhat,
        "Удаляет старые журналы сбоев и установщики обновлений. Ваши записи, клипы и настройки \
         остаются.",
    ),
    (Key::KeepOff, "Выключено: по сроку ничего не удаляется."),
    (
        Key::KeepOn,
        "Включено: файлы старше {days} {days:дня|дней|дней} удаляются при закрытии Open Record.",
    ),
    (Key::KeepLabel, "Сколько дней хранить"),
    (Key::KeepHelp, "От {min} до {max}."),
    (Key::KeepTurnOn, "Включить…"),
    (Key::KeepChange, "Изменить…"),
    (Key::KeepTurnOff, "Выключить"),
    (
        Key::KeepQuestion,
        "Удалять файлы старше этого числа дней сейчас и при каждом закрытии Open Record: {days}?",
    ),
    (
        Key::KeepCrashNow,
        "Журналов сбоев будет удалено сейчас: {count} ({size}).",
    ),
    (
        Key::KeepInstallersNow,
        "Установщиков обновлений будет удалено сейчас: {count} ({size}).",
    ),
    (Key::KeepNever, "Записи никогда не удаляются."),
    (Key::KeepConfirm, "Удалить старые файлы"),
    (Key::KeepSaved, "Сохранено. Удалено файлов: {count}."),
    (
        Key::KeepStopped,
        "Выключено. Файлы остаются, пока вы их не удалите.",
    ),
    (Key::OwnFilesCancel, "Отмена"),
    (
        Key::OwnFilesNotRead,
        "Не удалось прочитать файлы: {reason}.",
    ),
    (
        Key::OwnFilesNotDeleted,
        "Не удалось удалить файлов: {count}. Возможно, они открыты в другом приложении.",
    ),
    (
        Key::OwnFilesNotSaved,
        "Не удалось сохранить выбор: {reason}.",
    ),
    (
        Key::RecoveryCopyChosen,
        "Она в папке для восстановленных копий.",
    ),
    (
        Key::RecoveryCopyMissing,
        "Папка для восстановленных копий не найдена, поэтому копия лежит рядом с записью.",
    ),
    (
        Key::RecoveryCopyFull,
        "В папке для восстановленных копий слишком мало места, поэтому копия лежит рядом с \
         записью.",
    ),
    (
        Key::RecoveryCopyUnusable,
        "В папку для восстановленных копий не удалось записать, поэтому копия лежит рядом с \
         записью.",
    ),
    (
        Key::SearchWordsCopies,
        "Восстановление, починка, копия, место сохранения",
    ),
    (
        Key::SearchWordsReserve,
        "Диск заполнен, место, безопасность",
    ),
    (
        Key::SearchWordsCrash,
        "Отчёты о сбоях, файлы журнала, неполадки",
    ),
    (
        Key::SearchWordsKeep,
        "Срок хранения, очистка, старые файлы, дни",
    ),
];
