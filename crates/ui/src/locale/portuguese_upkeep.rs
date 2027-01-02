//! The Portuguese texts of `english_upkeep.rs`.

use super::Key;

/// The keys of these sections with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CopiesSection, "Pasta das cópias reparadas"),
    (
        Key::CopiesHelp,
        "Os reparos gravam a cópia aqui. O original nunca é alterado.",
    ),
    (Key::CopiesReading, "Lendo a pasta."),
    (Key::CopiesBeside, "As cópias ficam ao lado da gravação."),
    (
        Key::CopiesGone,
        "Pasta inacessível: as cópias ficam ao lado da gravação.",
    ),
    (Key::CopiesChoose, "Escolher pasta"),
    (Key::CopiesReset, "Ao lado de cada gravação"),
    (
        Key::CopiesNotSaved,
        "Não foi possível salvar a escolha: {reason}.",
    ),
    (
        Key::CopiesNotRead,
        "Não foi possível ler a pasta: {reason}.",
    ),
    (
        Key::CopiesUnavailable,
        "Escolher uma pasta para as cópias reparadas não está disponível nesta versão.",
    ),
    (Key::ReserveSection, "Reserva de emergência"),
    (Key::ReserveLabel, "Tamanho, em MiB"),
    (
        Key::ReserveHelp,
        "De {min} a {max}. Espaço mantido livre durante a gravação, para que dê para \
         finalizar o arquivo mesmo com o disco cheio.",
    ),
    (
        Key::ReserveSaved,
        "Salvo. A próxima gravação já usa este valor.",
    ),
    (
        Key::ReserveNotSaved,
        "Não foi possível salvar o tamanho: {reason}.",
    ),
    (Key::NumberWhole, "Digite um número inteiro."),
    (Key::NumberBounds, "Escolha um número de {min} a {max}."),
    (Key::CrashSection, "Registros de falhas"),
    (
        Key::CrashHelp,
        "Guardados neste computador. Você pode lê-los ou excluí-los.",
    ),
    (Key::CrashNone, "Nenhum registro de falha guardado."),
    (
        Key::CrashCount,
        "Registros de falhas guardados: {count} ({size}).",
    ),
    (Key::CrashOpen, "Abrir pasta"),
    (Key::CrashDelete, "Excluir…"),
    (
        Key::CrashQuestion,
        "Excluir todos os registros de falhas? Não será possível recuperá-los.",
    ),
    (Key::CrashConfirm, "Excluir registros de falhas"),
    (Key::CrashDeleted, "Registros de falhas excluídos: {count}."),
    (Key::KeepSection, "Por quanto tempo guardar os arquivos"),
    (
        Key::KeepWhat,
        "Remove registros de falhas e instaladores de atualização antigos. Suas \
         gravações, clipes e configurações ficam.",
    ),
    (Key::KeepOff, "Desativado: nada é removido por idade."),
    (
        Key::KeepOn,
        "Ativado: removidos ao fechar o Open Record, quando tiverem mais de {days} \
         dias.",
    ),
    (Key::KeepLabel, "Dias para guardar"),
    (Key::KeepHelp, "De {min} a {max}."),
    (Key::KeepTurnOn, "Ativar…"),
    (Key::KeepChange, "Mudar…"),
    (Key::KeepTurnOff, "Desativar"),
    (
        Key::KeepQuestion,
        "Remover os arquivos com mais dias do que este número, agora e sempre que o \
         Open Record fechar: {days}?",
    ),
    (
        Key::KeepCrashNow,
        "Registros de falhas removidos agora: {count} ({size}).",
    ),
    (
        Key::KeepInstallersNow,
        "Instaladores de atualização removidos agora: {count} ({size}).",
    ),
    (Key::KeepNever, "Nenhuma gravação é removida, nunca."),
    (Key::KeepConfirm, "Remover arquivos antigos"),
    (Key::KeepSaved, "Salvo. Arquivos removidos: {count}."),
    (
        Key::KeepStopped,
        "Desativado. Os arquivos ficam até você excluí-los.",
    ),
    (Key::OwnFilesCancel, "Cancelar"),
    (
        Key::OwnFilesNotRead,
        "Não foi possível ler os arquivos: {reason}.",
    ),
    (
        Key::OwnFilesNotDeleted,
        "Arquivos que não puderam ser excluídos, talvez abertos em outro programa: \
         {count}.",
    ),
    (
        Key::OwnFilesNotSaved,
        "Não foi possível salvar a escolha: {reason}.",
    ),
    (
        Key::RecoveryCopyChosen,
        "Ela está na pasta das cópias reparadas.",
    ),
    (
        Key::RecoveryCopyMissing,
        "A pasta das cópias reparadas não foi encontrada, então a cópia está ao lado \
         da gravação.",
    ),
    (
        Key::RecoveryCopyFull,
        "A pasta das cópias reparadas tem pouco espaço, então a cópia está ao lado da \
         gravação.",
    ),
    (
        Key::RecoveryCopyUnusable,
        "Não foi possível gravar na pasta das cópias reparadas, então a cópia está ao \
         lado da gravação.",
    ),
    (
        Key::SearchWordsCopies,
        "Reparo, reparar, cópia, recuperação, destino",
    ),
    (Key::SearchWordsReserve, "Disco cheio, espaço, segurança"),
    (
        Key::SearchWordsCrash,
        "Relatórios de falhas, arquivos de log, travamentos, bugs",
    ),
    (
        Key::SearchWordsKeep,
        "Retenção, limpeza, arquivos antigos, dias",
    ),
];
