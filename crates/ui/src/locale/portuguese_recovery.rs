//! The Portuguese texts of `english_recovery.rs`.

use super::Key;

/// The keys of the recovery notice and report with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::RecoveryRefused, "Nada foi feito: {error}."),
    (
        Key::RecoveryScanFailed,
        "Não foi possível verificar as gravações anteriores: {reason}.",
    ),
    (
        Key::RecoveryDoneCopies,
        "A recuperação terminou. As cópias reparadas foram mantidas.",
    ),
    (
        Key::RecoveryDoneKept,
        "A recuperação terminou. As gravações foram mantidas como estão.",
    ),
    (
        Key::RecoveryDoneDismissed,
        "A recuperação terminou. As gravações dispensadas não aparecem mais na lista.",
    ),
    (
        Key::RecoveryNeedsOne,
        "{count} gravação anterior precisa de atenção.",
    ),
    (
        Key::RecoveryNeedsMany,
        "{count} gravações anteriores precisam de atenção.",
    ),
    (Key::RecoveryReview, "Revisar"),
    (Key::RecoveryReviewName, "Revisar gravações anteriores"),
    (Key::RecoveryChecking, "Verificando…"),
    (Key::RecoveryCheckAgain, "Verificar de novo"),
    (
        Key::RecoveryRescanName,
        "Verificar de novo a pasta de gravações",
    ),
    (Key::RecoveryHide, "Ocultar"),
    (
        Key::RecoveryHideName,
        "Ocultar até o Open Record iniciar de novo",
    ),
    (Key::RecoveryTitle, "Gravações anteriores"),
    (Key::RecoveryNothingLeft, "Nada mais a fazer"),
    (Key::RecoveryToReview, "{count} para revisar"),
    (
        Key::RecoveryExplain,
        "Um reparo grava uma nova cópia, ao lado da gravação ou na pasta escolhida nas \
         Configurações, e a verifica. O original fica até você removê-lo. Uma gravação \
         completa também pode ser mantida como está, e uma da qual nada pode ser \
         recuperado pode ser dispensada: ela continua no disco, fora da lista.",
    ),
    (
        Key::RecoveryOneStep,
        "Uma etapa por vez: os outros botões esperam esta terminar.",
    ),
    (
        Key::RecoveryFoundWhole,
        "Completa, mas não foi encerrada corretamente.",
    ),
    (
        Key::RecoveryFoundRecoverable,
        "Interrompida. A parte completa pode ser copiada para um novo arquivo.",
    ),
    (
        Key::RecoveryFoundUnrecoverable,
        "Nada pode ser recuperado: {reason}.",
    ),
    (
        Key::RecoveryFoundUnreadable,
        "Não foi possível lê-la, então ainda não se sabe o que ela contém. Feche os \
         programas que a estão usando e verifique de novo.",
    ),
    (
        Key::RecoveryFoundNewer,
        "Gravada por uma versão mais nova do Open Record; por isso, não será alterada.",
    ),
    (
        Key::RecoveryRepairingConfirmed,
        "Copiando para um novo arquivo a parte confirmada como salva no disco e \
         verificando…",
    ),
    (
        Key::RecoveryRepairingComplete,
        "Copiando a parte completa para um novo arquivo e verificando…",
    ),
    (
        Key::RecoveryRepairFailed,
        "Não foi possível reparar: {reason}. O original foi mantido.",
    ),
    (Key::RecoveryRemovingOriginal, "Removendo o original…"),
    (
        Key::RecoveryRemoveFailed,
        "Não foi possível remover o original: {reason}. A cópia “{copy}” foi mantida.",
    ),
    (
        Key::RecoveryRemoved,
        "O original foi removido. A cópia “{copy}” foi mantida.",
    ),
    (
        Key::RecoveryKeepingCheck,
        "Verificando se está completa, para mantê-la como está…",
    ),
    (
        Key::RecoveryKeepFailed,
        "Não foi possível mantê-la como está: {reason}. Nada foi alterado.",
    ),
    (
        Key::RecoveryKept,
        "Mantida como está. Agora é uma gravação concluída.",
    ),
    (
        Key::RecoveryDismissingNote,
        "Registrando que foi dispensada…",
    ),
    (
        Key::RecoveryDismissFailed,
        "Não foi possível dispensá-la: {reason}. Ela continua na lista.",
    ),
    (
        Key::RecoveryDismissed,
        "Dispensada. Continua no disco como está e não aparece mais na lista.",
    ),
    (
        Key::RecoveryRepairedWhole,
        "Reparada. A cópia “{copy}” contém tudo: {kept}.",
    ),
    (
        Key::RecoveryRepairedPartial,
        "Reparada. A cópia “{copy}” é parcial, mais curta que a gravação: ela mantém \
         {kept}, e falta {missing}.",
    ),
    (Key::RecoveryCutEnd, "o final cortado"),
    (Key::RecoveryAtLeastEnd, "pelo menos {duration} no final"),
    (Key::RecoveryRepair, "Reparar em uma cópia"),
    (Key::RecoveryTryAgain, "Tentar de novo"),
    (Key::RecoveryRepairing, "Reparando…"),
    (Key::RecoveryRemoving, "Removendo…"),
    (Key::RecoveryKeeping, "Mantendo…"),
    (Key::RecoveryDismissing, "Dispensando…"),
    (Key::RecoveryActionName, "{action}: {name}"),
    (Key::RecoveryRemoveOriginalAsk, "Remover o original…"),
    (Key::RecoveryRemoveOriginalName, "Remover o original {name}"),
    (Key::RecoveryKeepAsIs, "Manter como está"),
    (Key::RecoveryKeepAsIsName, "Manter {name} como está"),
    (Key::RecoveryCopyConfirmed, "Copiar a parte confirmada"),
    (
        Key::RecoveryCopyConfirmedName,
        "Copiar só a parte de {name} confirmada como salva no disco",
    ),
    (Key::RecoveryDismissAsk, "Dispensar…"),
    (Key::RecoveryDismissName, "Dispensar {name}"),
    (
        Key::RecoveryRemoveQuestionWhole,
        "Remover o original “{name}”? A cópia “{copy}” contém tudo. Esta ação não pode \
         ser desfeita.",
    ),
    (
        Key::RecoveryRemoveQuestionPartial,
        "Remover o original “{name}”? A cópia “{copy}” é parcial, mais curta que a \
         gravação: ela mantém {kept}, e {missing} se perde com o original. Esta ação \
         não pode ser desfeita.",
    ),
    (
        Key::RecoveryDismissQuestion,
        "Dispensar “{name}”? Nada pode ser recuperado dessa gravação. Nada é excluído: \
         ela continua no disco como está e só volta à lista se mudar.",
    ),
    (
        Key::RecoveryDismissUnreadQuestion,
        "Dispensar “{name}”? Não foi possível ler esse arquivo, então ele ainda pode \
         conter uma gravação. Nada é excluído: ele continua no disco como está e volta \
         à lista quando puder ser lido.",
    ),
    (Key::RecoveryKeep, "Manter"),
    (Key::RecoveryKeepListed, "Manter na lista"),
    (Key::RecoveryRemoveOriginal, "Remover original"),
    (Key::RecoveryDismiss, "Dispensar"),
];
