//! The Spanish texts of `english_recovery.rs`.

use super::Key;

/// The keys of the recovery notice and report with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::RecoveryRefused, "No se hizo nada: {error}."),
    (Key::RecoveryScanFailed, "No se pudieron comprobar las grabaciones anteriores: {reason}."),
    (Key::RecoveryDoneCopies, "La recuperación terminó. Las copias reparadas se conservan."),
    (Key::RecoveryDoneKept, "La recuperación terminó. Las grabaciones se conservan como están."),
    (
        Key::RecoveryDoneDismissed,
        "La recuperación terminó. Las grabaciones descartadas ya no aparecen en la lista.",
    ),
    (Key::RecoveryNeedsOne, "{count}\u{a0}grabación anterior necesita tu atención."),
    (Key::RecoveryNeedsMany, "{count}\u{a0}grabaciones anteriores necesitan tu atención."),
    (Key::RecoveryReview, "Revisar"),
    (Key::RecoveryReviewName, "Revisar las grabaciones anteriores"),
    (Key::RecoveryChecking, "Comprobando…"),
    (Key::RecoveryCheckAgain, "Comprobar de nuevo"),
    (Key::RecoveryRescanName, "Comprobar de nuevo la carpeta de grabaciones"),
    (Key::RecoveryHide, "Ocultar"),
    (Key::RecoveryHideName, "Ocultar hasta que Open Record vuelva a iniciarse"),
    (Key::RecoveryTitle, "Grabaciones anteriores"),
    (Key::RecoveryNothingLeft, "No queda nada por hacer"),
    (Key::RecoveryToReview, "{count} por revisar"),
    (
        Key::RecoveryExplain,
        "Una reparación escribe una copia nueva, junto a la grabación o en la carpeta elegida en \
         Ajustes, y la comprueba. El original se queda hasta que lo elimines. Una grabación \
         completa también se puede conservar como está, y una de la que no se puede recuperar nada \
         se puede descartar: se queda en el disco, fuera de la lista.",
    ),
    (Key::RecoveryOneStep, "Un paso a la vez: los demás botones esperan a que este termine."),
    (Key::RecoveryFoundWhole, "Completa, pero no se detuvo correctamente."),
    (
        Key::RecoveryFoundRecoverable,
        "Interrumpida. Su parte completa se puede copiar a un archivo nuevo.",
    ),
    (Key::RecoveryFoundUnrecoverable, "No se puede recuperar nada: {reason}."),
    (
        Key::RecoveryFoundUnreadable,
        "No se pudo leer, así que aún no se sabe qué contiene. Cierra los programas que la tengan \
         abierta y comprueba de nuevo.",
    ),
    (
        Key::RecoveryFoundNewer,
        "La grabó una versión más reciente de Open Record, así que no se toca.",
    ),
    (
        Key::RecoveryRepairingConfirmed,
        "Copiando a un archivo nuevo la parte confirmada en el disco y comprobándola…",
    ),
    (
        Key::RecoveryRepairingComplete,
        "Copiando la parte completa a un archivo nuevo y comprobándola…",
    ),
    (Key::RecoveryRepairFailed, "No se pudo reparar: {reason}. El original se conserva."),
    (Key::RecoveryRemovingOriginal, "Eliminando el original…"),
    (
        Key::RecoveryRemoveFailed,
        "No se pudo eliminar el original: {reason}. Su copia «{copy}» se conserva.",
    ),
    (Key::RecoveryRemoved, "El original se eliminó. Su copia «{copy}» se conserva."),
    (Key::RecoveryKeepingCheck, "Comprobando que está completa para conservarla como está…"),
    (Key::RecoveryKeepFailed, "No se pudo conservar como está: {reason}. No se cambió nada."),
    (Key::RecoveryKept, "Se conserva como está. Ahora es una grabación terminada."),
    (Key::RecoveryDismissingNote, "Descartando la grabación…"),
    (Key::RecoveryDismissFailed, "No se pudo descartar: {reason}. Sigue en la lista."),
    (
        Key::RecoveryDismissed,
        "Descartada. Se queda en el disco como está y ya no aparece en la lista.",
    ),
    (Key::RecoveryRepairedWhole, "Reparada. Su copia «{copy}» la contiene entera: {kept}."),
    (
        Key::RecoveryRepairedPartial,
        "Reparada. Su copia «{copy}» es parcial, más corta que la grabación: conserva {kept}, y \
         falta {missing}.",
    ),
    (Key::RecoveryCutEnd, "el final cortado"),
    (Key::RecoveryAtLeastEnd, "al menos {duration} al final"),
    (Key::RecoveryRepair, "Reparar en una copia"),
    (Key::RecoveryTryAgain, "Reintentar"),
    (Key::RecoveryRepairing, "Reparando…"),
    (Key::RecoveryRemoving, "Eliminando…"),
    (Key::RecoveryKeeping, "Conservando…"),
    (Key::RecoveryDismissing, "Descartando…"),
    (Key::RecoveryActionName, "{action}: {name}"),
    (Key::RecoveryRemoveOriginalAsk, "Eliminar el original…"),
    (Key::RecoveryRemoveOriginalName, "Eliminar el original {name}"),
    (Key::RecoveryKeepAsIs, "Conservar como está"),
    (Key::RecoveryKeepAsIsName, "Conservar {name} como está"),
    (Key::RecoveryCopyConfirmed, "Copiar la parte confirmada"),
    (Key::RecoveryCopyConfirmedName, "Copiar solo la parte de {name} confirmada en el disco"),
    (Key::RecoveryDismissAsk, "Descartar…"),
    (Key::RecoveryDismissName, "Descartar {name}"),
    (
        Key::RecoveryRemoveQuestionWhole,
        "¿Eliminar el original «{name}»? Su copia «{copy}» lo contiene entero. Esto no se puede \
         deshacer.",
    ),
    (
        Key::RecoveryRemoveQuestionPartial,
        "¿Eliminar el original «{name}»? Su copia «{copy}» es parcial, más corta que la grabación: \
         conserva {kept}, y se pierde {missing} con el original. Esto no se puede deshacer.",
    ),
    (
        Key::RecoveryDismissQuestion,
        "¿Descartar «{name}»? No se puede recuperar nada. No se elimina nada: se queda en el disco \
         como está y no vuelve a la lista salvo si cambia.",
    ),
    (
        Key::RecoveryDismissUnreadQuestion,
        "¿Descartar «{name}»? No se pudo leer, así que aún puede contener una grabación. No se \
         elimina nada: se queda en el disco como está y vuelve a la lista cuando se pueda leer.",
    ),
    (Key::RecoveryKeep, "Conservar"),
    (Key::RecoveryKeepListed, "Dejar en la lista"),
    (Key::RecoveryRemoveOriginal, "Eliminar original"),
    (Key::RecoveryDismiss, "Descartar"),
];
