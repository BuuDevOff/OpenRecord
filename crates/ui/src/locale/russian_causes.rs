//! The Russian texts of `english_causes.rs`.

use super::Key;

/// The keys of the reasons a service gives for a failure with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CauseDiskFull, "диск заполнен"),
    (Key::CauseAccessDenied, "система отказала в доступе"),
    (Key::CauseReadOnly, "диск доступен только для чтения"),
    (Key::CauseInUse, "файл занят другим приложением"),
    (Key::CauseMissing, "файл или папка больше не существует"),
    (
        Key::CauseCredentialsLocked,
        "системное хранилище учётных данных заблокировано",
    ),
    (
        Key::CauseCredentialsUnavailable,
        "системное хранилище учётных данных не ответило",
    ),
    (
        Key::CauseSecretUnreadable,
        "не удаётся прочитать сохранённый секрет",
    ),
    (
        Key::CauseSecretTooLong,
        "секрет длиннее, чем принимает хранилище учётных данных",
    ),
    (
        Key::CauseNewerVersion,
        "файл сохранён более новой версией Open Record",
    ),
    (Key::CauseUnreadable, "файл повреждён или это не тот файл"),
    (Key::CauseTooLarge, "файл слишком большой"),
    (Key::CauseNotValid, "недопустимое значение"),
    (Key::CauseOffline, "сеть не ответила"),
    (Key::CauseCancelled, "операция отменена"),
    (Key::CauseNotAvailable, "эта сборка так не умеет"),
    (Key::CauseOther, "система или файл не дали это сделать"),
];
