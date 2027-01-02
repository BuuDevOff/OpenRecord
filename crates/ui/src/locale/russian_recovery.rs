//! The Russian texts of `english_recovery.rs`.

use super::Key;

/// The keys of the recovery notice and report with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::RecoveryRefused, "Ничего не сделано: {error}."),
    (
        Key::RecoveryScanFailed,
        "Не удалось проверить прошлые записи: {reason}.",
    ),
    (
        Key::RecoveryDoneCopies,
        "Восстановление завершено. Восстановленные копии сохранены.",
    ),
    (
        Key::RecoveryDoneKept,
        "Восстановление завершено. Записи оставлены как есть.",
    ),
    (
        Key::RecoveryDoneDismissed,
        "Восстановление завершено. Отклонённые записи больше не показываются.",
    ),
    (
        Key::RecoveryNeedsOne,
        "{count} прошлая запись требует внимания.",
    ),
    (
        Key::RecoveryNeedsMany,
        "{count} {count:прошлая запись требует|прошлые записи требуют|прошлых записей требуют} \
         внимания.",
    ),
    (Key::RecoveryReview, "Посмотреть"),
    (Key::RecoveryReviewName, "Посмотреть прошлые записи"),
    (Key::RecoveryChecking, "Проверка…"),
    (Key::RecoveryCheckAgain, "Проверить снова"),
    (Key::RecoveryRescanName, "Снова проверить папку записей"),
    (Key::RecoveryHide, "Скрыть"),
    (
        Key::RecoveryHideName,
        "Скрыть до следующего запуска Open Record",
    ),
    (Key::RecoveryTitle, "Прошлые записи"),
    (Key::RecoveryNothingLeft, "Больше делать нечего"),
    (Key::RecoveryToReview, "Осталось проверить: {count}"),
    (
        Key::RecoveryExplain,
        "Восстановление создаёт новую копию рядом с записью или в папке, выбранной в настройках, \
         и проверяет её. Оригинал остаётся, пока вы его не удалите. Полную запись можно и \
         оставить как есть, а ту, из которой ничего нельзя восстановить, — отклонить: она \
         останется на диске, но не в списке.",
    ),
    (
        Key::RecoveryOneStep,
        "По одному действию за раз: другие кнопки ждут, пока это закончится.",
    ),
    (
        Key::RecoveryFoundWhole,
        "Запись полная, но остановлена некорректно.",
    ),
    (
        Key::RecoveryFoundRecoverable,
        "Прервана. Целую часть можно скопировать в новый файл.",
    ),
    (
        Key::RecoveryFoundUnrecoverable,
        "Ничего нельзя восстановить: {reason}.",
    ),
    (
        Key::RecoveryFoundUnreadable,
        "Не удалось прочитать, поэтому содержимое пока неизвестно. Закройте программы, в которых \
         она открыта, и проверьте снова.",
    ),
    (
        Key::RecoveryFoundNewer,
        "Записана более новой версией Open Record, поэтому её не трогаем.",
    ),
    (
        Key::RecoveryRepairingConfirmed,
        "Копирование части, подтверждённой как сохранённая на диск, в новый файл и его проверка…",
    ),
    (
        Key::RecoveryRepairingComplete,
        "Копирование целой части в новый файл и его проверка…",
    ),
    (
        Key::RecoveryRepairFailed,
        "Не удалось восстановить: {reason}. Оригинал сохранён.",
    ),
    (Key::RecoveryRemovingOriginal, "Удаление оригинала…"),
    (
        Key::RecoveryRemoveFailed,
        "Не удалось удалить оригинал: {reason}. Копия «{copy}» сохранена.",
    ),
    (
        Key::RecoveryRemoved,
        "Оригинал удалён. Копия «{copy}» сохранена.",
    ),
    (
        Key::RecoveryKeepingCheck,
        "Проверка, что запись полная; затем она останется как есть…",
    ),
    (
        Key::RecoveryKeepFailed,
        "Не удалось оставить как есть: {reason}. Ничего не изменено.",
    ),
    (
        Key::RecoveryKept,
        "Оставлена как есть. Теперь это готовая запись.",
    ),
    (
        Key::RecoveryDismissingNote,
        "Запись отмечается как отклонённая…",
    ),
    (
        Key::RecoveryDismissFailed,
        "Не удалось отклонить: {reason}. Она всё ещё в списке.",
    ),
    (
        Key::RecoveryDismissed,
        "Отклонена. Остаётся на диске без изменений и больше не показывается.",
    ),
    (
        Key::RecoveryRepairedWhole,
        "Восстановлена. Копия «{copy}» содержит её целиком: {kept}.",
    ),
    (
        Key::RecoveryRepairedPartial,
        "Восстановлена. Копия «{copy}» неполная, короче записи: сохранено {kept}, не хватает: \
         {missing}.",
    ),
    (Key::RecoveryCutEnd, "обрезанный конец"),
    (Key::RecoveryAtLeastEnd, "не меньше {duration} в конце"),
    (Key::RecoveryRepair, "Восстановить в копию"),
    (Key::RecoveryTryAgain, "Повторить"),
    (Key::RecoveryRepairing, "Восстановление…"),
    (Key::RecoveryRemoving, "Удаление…"),
    (Key::RecoveryKeeping, "Сохранение…"),
    (Key::RecoveryDismissing, "Отклонение…"),
    (Key::RecoveryActionName, "{action}: {name}"),
    (Key::RecoveryRemoveOriginalAsk, "Удалить оригинал…"),
    (Key::RecoveryRemoveOriginalName, "Удалить оригинал {name}"),
    (Key::RecoveryKeepAsIs, "Оставить как есть"),
    (Key::RecoveryKeepAsIsName, "Оставить {name} как есть"),
    (
        Key::RecoveryCopyConfirmed,
        "Копировать подтверждённую часть",
    ),
    (
        Key::RecoveryCopyConfirmedName,
        "Копировать только часть {name}, подтверждённую как сохранённая на диск",
    ),
    (Key::RecoveryDismissAsk, "Отклонить…"),
    (Key::RecoveryDismissName, "Отклонить {name}"),
    (
        Key::RecoveryRemoveQuestionWhole,
        "Удалить оригинал «{name}»? Копия «{copy}» содержит его целиком. Отменить это нельзя.",
    ),
    (
        Key::RecoveryRemoveQuestionPartial,
        "Удалить оригинал «{name}»? Копия «{copy}» неполная, короче записи: сохранено {kept}, а \
         вместе с оригиналом пропадёт: {missing}. Отменить это нельзя.",
    ),
    (
        Key::RecoveryDismissQuestion,
        "Отклонить «{name}»? Из неё ничего нельзя восстановить. Ничего не удаляется: она остаётся \
         на диске без изменений и снова появится в списке, только если изменится.",
    ),
    (
        Key::RecoveryDismissUnreadQuestion,
        "Отклонить «{name}»? Её не удалось прочитать, поэтому в ней может быть запись. Ничего не \
         удаляется: она остаётся на диске без изменений и снова появится в списке, когда её \
         удастся прочитать.",
    ),
    (Key::RecoveryKeep, "Оставить"),
    (Key::RecoveryKeepListed, "Оставить в списке"),
    (Key::RecoveryRemoveOriginal, "Удалить оригинал"),
    (Key::RecoveryDismiss, "Отклонить"),
];
