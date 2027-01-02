//! The Portuguese texts of `english_backup.rs`.

use super::Key;

/// The keys of the settings backup with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::BackupTitle, "Backup das configurações"),
    (
        Key::BackupIntro,
        "Exportar salva suas configurações em um único arquivo, que você pode importar \
         aqui ou em outro computador. A importação e a redefinição valem a partir da \
         próxima vez que o Open Record iniciar, e cada arquivo substituído fica \
         guardado ao lado como cópia.",
    ),
    (
        Key::BackupImportQuestion,
        "Importar estas configurações? Elas passam a valer na próxima vez que o Open \
         Record iniciar.",
    ),
    (
        Key::BackupResetQuestion,
        "Redefinir todas as configurações para o padrão na próxima vez que o Open \
         Record iniciar? Cada arquivo de configurações fica guardado ao lado como \
         cópia, e as chaves de transmissão dos seus destinos são excluídas do cofre de \
         credenciais.",
    ),
    (
        Key::BackupExportFailed,
        "Não foi possível exportar as configurações. {why}",
    ),
    (
        Key::BackupImportFailed,
        "Não foi possível importar as configurações. {why}",
    ),
    (
        Key::BackupResetFailed,
        "Não foi possível redefinir as configurações. {why}",
    ),
    (
        Key::BackupCancelFailed,
        "Não foi possível cancelar a alteração que aguarda a próxima inicialização. \
         {why}",
    ),
    (
        Key::BackupNoDialog,
        "A janela de seleção de arquivos não abriu.",
    ),
    (Key::BackupListLast, "{first} e {last}"),
    (Key::BackupPreferences, "preferências"),
    (Key::BackupWorkspace, "layout de Produção"),
    (Key::BackupScenes, "cenas"),
    (Key::BackupCollections, "coleções de cenas"),
    (Key::BackupAudio, "roteamento de áudio"),
    (Key::BackupDestinations, "destinos"),
    (
        Key::BackupSecrets,
        "Chaves de transmissão, tokens de login e frases secretas SRT nunca são \
         incluídos: ficam no cofre de credenciais deste computador. Os plugins e os \
         registros de login que você adicionou também não são incluídos. Os endereços \
         de fontes de navegador, transmissões de rede e sons de rede são incluídos \
         como foram digitados, com qualquer token privado que contenham: tenha cuidado \
         ao compartilhar o arquivo.",
    ),
    (Key::BackupExported, "Configurações exportadas: {files}."),
    (
        Key::BackupExportedNoKeys,
        "Os destinos estão nele sem as chaves de transmissão.",
    ),
    (
        Key::BackupLeftOut,
        "Deixados de fora porque esta versão não consegue lê-los: {files}.",
    ),
    (
        Key::BackupReplaces,
        "Substitui: {files}; os arquivos atuais são guardados como cópias.",
    ),
    (Key::BackupAdds, "Adiciona: {files}."),
    (Key::BackupLeaves, "Mantém sem alteração: {files}."),
    (
        Key::BackupOneKeyless,
        "1 destino vem sem a chave de transmissão: no computador de onde foi \
         exportado, a chave é encontrada de novo, a menos que o destino tenha mudado \
         desde então; em outro computador, adicione-a de novo.",
    ),
    (
        Key::BackupManyKeyless,
        "{count} destinos vêm sem as chaves de transmissão: no computador de onde \
         foram exportados, as chaves dos que não mudaram desde então são encontradas \
         de novo; em outro computador, adicione cada chave de novo.",
    ),
    (
        Key::BackupOneKeyDeleted,
        "1 dos seus destinos está diferente ou ausente neste arquivo: a chave de \
         transmissão e o login salvos dele são excluídos deste computador.",
    ),
    (
        Key::BackupManyKeysDeleted,
        "{count} dos seus destinos estão diferentes ou ausentes neste arquivo: as \
         chaves de transmissão e os logins salvos deles são excluídos deste computador.",
    ),
    (
        Key::BackupImportWaiting,
        "Uma importação está aguardando ({files}): ela passa a valer na próxima vez \
         que o Open Record iniciar.",
    ),
    (
        Key::BackupResetWaiting,
        "Uma redefinição está aguardando: as configurações voltam ao padrão na próxima \
         vez que o Open Record iniciar.",
    ),
    (
        Key::BackupCancelled,
        "Cancelado: nada muda na próxima inicialização.",
    ),
    (Key::BackupImport, "Importar"),
    (Key::BackupExporting, "Exportando…"),
    (Key::BackupExport, "Exportar configurações…"),
    (Key::BackupChecking, "Verificando…"),
    (Key::BackupImportSettings, "Importar configurações…"),
    (Key::BackupResetting, "Redefinindo…"),
    (Key::BackupResetAsk, "Redefinir para o padrão…"),
    (Key::BackupCancelImport, "Cancelar a importação"),
    (Key::BackupCancelReset, "Cancelar a redefinição"),
    (Key::BackupReset, "Redefinir"),
    (Key::BackupCancel, "Cancelar"),
    (
        Key::BackupWhyUnavailable,
        "O backup das configurações não está disponível nesta versão.",
    ),
    (Key::BackupWhyUnreadable, "Não foi possível ler o arquivo."),
    (
        Key::BackupWhyNotArchive,
        "Este arquivo não é um pacote de configurações do Open Record.",
    ),
    (
        Key::BackupWhyTooLarge,
        "Este arquivo tem mais de {max} MiB, portanto não é um pacote de configurações \
         que esta versão consiga ler.",
    ),
    (
        Key::BackupWhyNewer,
        "Este pacote foi criado por um Open Record mais recente (formato {found}; esta \
         versão lê o formato {supported}). Atualize o Open Record para importá-lo.",
    ),
    (
        Key::BackupWhyDamaged,
        "Este pacote de configurações está danificado.",
    ),
    (
        Key::BackupWhyEmpty,
        "Este pacote não contém nenhuma configuração.",
    ),
    (
        Key::BackupWhyNewerFile,
        "Parte deste pacote foi salva por um Open Record mais recente: {file}. \
         Atualize o Open Record para importá-lo.",
    ),
    (
        Key::BackupWhyUnsupportedFile,
        "Parte deste pacote está em um formato que esta versão não lê: {file}.",
    ),
    (
        Key::BackupWhyDamagedFile,
        "Parte deste pacote está danificada: {file}.",
    ),
    (
        Key::BackupWhyNothing,
        "Ainda não há configurações salvas para exportar.",
    ),
    (
        Key::BackupWhySettings,
        "Não foi possível ler a pasta de configurações.",
    ),
    (
        Key::BackupWhyInside,
        "Escolha para o pacote uma pasta fora da pasta de configurações.",
    ),
    (
        Key::BackupWhyUnwritable,
        "Não foi possível gravar o arquivo.",
    ),
];
