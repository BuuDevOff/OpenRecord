//! The Portuguese texts of `english_plugins.rs`.

use super::Key;

/// The keys of the Plugins page with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CategoryPlugins, "Plugins"),
    (
        Key::CategoryPluginsSummary,
        "Os plugins instalados, o que eles podem fazer e se estão em execução.",
    ),
    (
        Key::PluginsUnavailable,
        "Não é possível usar plugins: a pasta data, na sua pasta de configurações, não \
         pôde ser aberta ou lida. O Open Record tenta de novo na próxima vez que \
         iniciar.",
    ),
    (Key::PluginsInstalled, "Plugins instalados"),
    (Key::PluginsReading, "Lendo os plugins instalados…"),
    (Key::PluginsNone, "Nenhum plugin instalado."),
    (
        Key::PluginsNotRead,
        "Não foi possível ler os plugins instalados na pasta de plugins.",
    ),
    (Key::PluginsBy, "Por {publisher}, versão {version}"),
    (
        Key::PluginsRunsAsProgram,
        "É executado como um programa neste computador, com as suas permissões.",
    ),
    (
        Key::PluginsRunsSandboxed,
        "É executado em uma sandbox dentro do Open Record.",
    ),
    (
        Key::PluginsRunsAsScript,
        "Um script. É executado em uma sandbox, só com as permissões abaixo.",
    ),
    (
        Key::PluginsRunsOnTheCard,
        "É executado na sua placa de vídeo, verificado pelo Open Record",
    ),
    (
        Key::PluginsRollback,
        "A versão {version} fica guardada caso você queira voltar.",
    ),
    (Key::PluginsPermissions, "Permissões"),
    (Key::PluginsNoPermissions, "Nenhuma permissão."),
    (Key::PluginsStateOff, "Desativado"),
    (
        Key::PluginsStateNotStarted,
        "Ativado, inicia na próxima abertura normal",
    ),
    (Key::PluginsStateStarting, "Iniciando"),
    (Key::PluginsStateRunning, "Em execução"),
    (
        Key::PluginsStateFaulted,
        "Parado, reinicia em breve ({faults} paradas em 10 minutos)",
    ),
    (
        Key::PluginsStateQuarantined,
        "Desativado depois de parar 4 vezes em 10 minutos",
    ),
    (Key::PluginsSizeBytes, "{count} bytes"),
    (Key::PluginsSizeKib, "{count} KiB"),
    (Key::PluginsSizeMib, "{count} MiB"),
    (Key::PluginsSizeGib, "{count} GiB"),
    (
        Key::PluginsConsentReadScenes,
        "Ver suas cenas e qual delas está no ar",
    ),
    (
        Key::PluginsConsentSwitchScenes,
        "Trocar a cena que está no ar",
    ),
    (
        Key::PluginsConsentReadOutputState,
        "Ver se você está gravando ou transmitindo, e as estatísticas",
    ),
    (
        Key::PluginsConsentControlOutputs,
        "Iniciar e parar suas gravações e transmissões",
    ),
    (Key::PluginsConsentReadChat, "Ler as mensagens do seu chat"),
    (
        Key::PluginsConsentSendChat,
        "Enviar mensagens no chat em seu nome",
    ),
    (Key::PluginsConsentNotify, "Mostrar notificações"),
    (
        Key::PluginsConsentStorage,
        "Guardar até {size} de dados próprios",
    ),
    (
        Key::PluginsConsentVideoSource,
        "Fornecer uma fonte de vídeo",
    ),
    (
        Key::PluginsConsentAudioSource,
        "Fornecer uma fonte de áudio",
    ),
    (
        Key::PluginsConsentAudioEffect,
        "Processar o som de uma faixa de áudio",
    ),
    (
        Key::PluginsConsentVideoFilter,
        "Processar o vídeo de uma fonte",
    ),
    (
        Key::PluginsConsentStreamOutput,
        "Receber sua transmissão ao vivo, imagem e som, e enviá-la para outro lugar",
    ),
    (
        Key::PluginsConsentReadViewers,
        "Ver quantas pessoas assistem às suas transmissões",
    ),
    (
        Key::PluginsConsentGpuFilter,
        "Alterar a imagem de uma fonte na sua placa de vídeo, sem vê-la",
    ),
    (
        Key::PluginsConsentAudioAnalysis,
        "Conhecer o nível, as frequências e a forma de onda dos seus sons, até 60 \
         vezes por segundo. Isso indica quando alguém fala, e um plugin que guardasse \
         tudo poderia reconstruir uma cópia aproximada do som.",
    ),
    (
        Key::PluginsConsentRunsAsProgram,
        "Este plugin é executado como um programa neste computador, com as suas \
         permissões. Ele pode ler e alterar seus arquivos e usar a rede. Instale só se \
         você confia em quem o publicou.",
    ),
    (
        Key::PluginsConsentRunsSandboxed,
        "Este plugin é executado em uma sandbox: ele só pode fazer o que está listado \
         acima. Não pode ler seus arquivos nem usar a rede.",
    ),
    (Key::PluginsConsentCheckBox, "Entendo e quero permitir"),
    (Key::PluginsTurnOn, "Ativar…"),
    (Key::PluginsTurnOff, "Desativar"),
    (Key::PluginsTurningOn, "Ativando…"),
    (Key::PluginsTurningOff, "Desativando…"),
    (
        Key::PluginsConsentTitle,
        "Permitir que {name} seja executado?",
    ),
    (Key::PluginsConsentIntro, "{name}, de {publisher}, poderá:"),
    (Key::PluginsConsentNothing, "Não pede nenhuma permissão."),
    (Key::PluginsConsentAllow, "Permitir e ativar"),
    (Key::PluginsConsentCancel, "Cancelar"),
    (
        Key::PluginsNotTurnedOn,
        "Não foi possível ativar {name}: {reason}",
    ),
    (
        Key::PluginsNotTurnedOff,
        "Não foi possível desativar {name}: {reason}",
    ),
    (
        Key::PluginsWhyUntrusted,
        "o pacote não foi assinado por uma chave em que você confia.",
    ),
    (
        Key::PluginsWhyDamaged,
        "os arquivos foram alterados desde a instalação.",
    ),
    (
        Key::PluginsWhyInvalid,
        "não é um plugin válido do Open Record.",
    ),
    (
        Key::PluginsWhyIncompatible,
        "ele precisa de outra versão do Open Record.",
    ),
    (
        Key::PluginsWhyWrongSystem,
        "ele não funciona neste sistema.",
    ),
    (
        Key::PluginsWhyNotGranted,
        "ele precisa de permissões que você não concedeu para esta versão. Instale-o \
         de novo a partir do arquivo para concedê-las.",
    ),
    (Key::PluginsWhyNotInstalled, "ele não está mais instalado."),
    (
        Key::PluginsWhyStorage,
        "não foi possível ler ou gravar na pasta de plugins.",
    ),
    (
        Key::PluginsWhyNoScriptHost,
        "o programa que executa scripts está faltando. Instale o Open Record de novo.",
    ),
    (Key::PluginsNoticeStopped, "{name} parou inesperadamente"),
    (
        Key::PluginsNoticeStoppedBody,
        "O Open Record vai reiniciá-lo em instantes.",
    ),
    (
        Key::PluginsNoticeStoppedWhy,
        "O plugin informou este erro: {reason}\nO Open Record vai reiniciá-lo em \
         instantes.",
    ),
    (Key::PluginsNoticeTurnedOff, "{name} foi desativado"),
    (
        Key::PluginsNoticeTurnedOffBody,
        "Ele parou 4 vezes em 10 minutos. Ative-o de novo em Configurações > Plugins.",
    ),
    (
        Key::PluginsNoticeTurnedOffWhy,
        "Ele parou 4 vezes em 10 minutos com este erro: {reason}\nAtive-o de novo em \
         Configurações > Plugins.",
    ),
    (
        Key::PluginsNoticeNotStarted,
        "Não foi possível iniciar {name}",
    ),
    (
        Key::PluginsNoticeNotStartedBody,
        "Ele foi desativado: {reason}",
    ),
    (
        Key::PluginsWhyUnsigned,
        "ele não é assinado, então ninguém garante os arquivos dele.",
    ),
    (Key::PluginsWhyRevoked, "o registro retirou esta versão."),
    (
        Key::PluginsWhyNewerFormat,
        "o pacote está em um formato mais novo, que precisa de uma versão mais nova do \
         Open Record.",
    ),
    (Key::PluginsInstallTitle, "Instalar um plugin"),
    (
        Key::PluginsInstallBody,
        "Escolha um arquivo .orplugin, ou openrecord-plugin.json na pasta do plugin. \
         Você vê o que ele pede antes da instalação.",
    ),
    (
        Key::PluginsInstallNoTrust,
        "Você ainda não confia em nenhum desenvolvedor: um aviso aparece antes de \
         instalar qualquer plugin. Para confiar em um, adicione a chave dele a \
         plugin-trust.json na sua pasta de plugins e reinicie.",
    ),
    (
        Key::PluginsTrustUnreadable,
        "Não foi possível ler o arquivo plugin-trust.json, na sua pasta de plugins; \
         por isso, ninguém é confiável e todos os plugins são recusados. Corrija o \
         arquivo e inicie o Open Record de novo. Cada chave tem 64 dígitos \
         hexadecimais minúsculos e aparece uma única vez.",
    ),
    (
        Key::MarketplaceTrustUnreadable,
        "Não foi possível ler a lista de quem você confia",
    ),
    (Key::PluginsInstallButton, "Instalar de um arquivo…"),
    (Key::PluginsOpenFolder, "Abrir pasta de plugins"),
    (Key::PluginsInstallPick, "Verificar"),
    (Key::PluginsInstallChecking, "Verificando o plugin…"),
    (Key::PluginsInstalling, "Instalando…"),
    (
        Key::PluginsInstallNoDialog,
        "Nada foi instalado: a janela de seleção de arquivos não abriu.",
    ),
    (Key::PluginsReviewNew, "Instalar {name}?"),
    (
        Key::PluginsReviewUpdate,
        "Atualizar {name} da versão {from} para a {version}?",
    ),
    (
        Key::PluginsReviewRepair,
        "Instalar {name} {version} de novo?",
    ),
    (
        Key::PluginsReviewOlder,
        "Substituir {name} {from} pela versão {version}, mais antiga?",
    ),
    (Key::PluginsReviewIdentifier, "Identificador: {id}"),
    (
        Key::PluginsReviewSignedByPublisher,
        "Assinado com uma chave em que você confia, listada como {signer}.",
    ),
    (
        Key::PluginsReviewSignedRegistry,
        "Assinado e listado pelo registro.",
    ),
    (
        Key::PluginsReviewUnsigned,
        "Não assinado: ninguém se responsabiliza por ele.",
    ),
    (
        Key::PluginsReviewUnknownKey,
        "Assinado por uma chave desconhecida: ninguém se responsabiliza por ele.",
    ),
    (
        Key::PluginsReviewUnvouched,
        "Ninguém verificou este plugin, e ele pode ser perigoso. Instale só se você \
         souber de onde ele vem.",
    ),
    (
        Key::PluginsReviewUnvouchedBox,
        "Entendo o risco e quero instalar",
    ),
    (Key::PluginsReviewAdded, "{permission} (nova)"),
    (
        Key::PluginsReviewStaysOff,
        "Ele é instalado desativado. Você o ativa na lista abaixo.",
    ),
    (
        Key::PluginsStoppedFirst,
        "Ele está ativado: primeiro é parado e depois iniciado de novo.",
    ),
    (Key::PluginsReviewAllow, "Permitir e instalar"),
    (Key::PluginsDoneInstalled, "{name} {version} foi instalado."),
    (
        Key::PluginsDoneInstalledOn,
        "{name} {version} foi instalado e está reiniciando.",
    ),
    (Key::PluginsNotInstalled, "Nada foi instalado: {reason}"),
    (
        Key::PluginsNotInstalledOther,
        "Nada foi instalado: este arquivo é de {other}, não de {name}.",
    ),
    (
        Key::PluginsWhyPackageUntrusted,
        "a assinatura não corresponde aos arquivos, ou o registro atribui o \
         identificador a outro desenvolvedor.",
    ),
    (
        Key::PluginsWhyPackageDamaged,
        "um arquivo do pacote está faltando, foi adicionado ou foi alterado depois da \
         assinatura.",
    ),
    (
        Key::PluginsWhyPackageInvalid,
        "isto não é um plugin do Open Record. Escolha um arquivo cujo nome termine em \
         .orplugin, ou openrecord-plugin.json na pasta do plugin.",
    ),
    (Key::PluginsUpdateButton, "Atualizar de um arquivo…"),
    (Key::PluginsRollBackButton, "Voltar para {version}…"),
    (Key::PluginsRollBackTitle, "Voltar para {name} {version}?"),
    (
        Key::PluginsRollBackBody,
        "A versão {current} é removida. Se a versão {version} precisar de uma \
         permissão que a {current} não pedia, o plugin fica desativado.",
    ),
    (Key::PluginsRollBackConfirm, "Voltar"),
    (Key::PluginsRollingBack, "Voltando…"),
    (
        Key::PluginsDoneRolledBack,
        "{name} voltou para a versão {version}.",
    ),
    (
        Key::PluginsRolledBackOff,
        "{name} voltou para a versão anterior e continua desativado: ele precisa de \
         uma permissão que a versão removida não pedia. Instale-o a partir do arquivo \
         para permitir.",
    ),
    (
        Key::PluginsNotRolledBack,
        "Não foi possível voltar a versão de {name}: {reason}",
    ),
    (
        Key::PluginsFilesUnreadable,
        "{id} está instalado, mas não é possível ler os arquivos dele. Instale-o de \
         novo a partir do arquivo ou desinstale-o.",
    ),
    (Key::PluginsUninstallButton, "Desinstalar…"),
    (Key::PluginsUninstallTitle, "Desinstalar {name}?"),
    (
        Key::PluginsUninstallBody,
        "Os arquivos dele são removidos da pasta de plugins. A pasta de onde você o \
         instalou não é alterada.",
    ),
    (
        Key::PluginsUninstallStops,
        "Ele está ativado: primeiro é parado.",
    ),
    (
        Key::PluginsUninstallData,
        "Excluir também os dados que ele salvou",
    ),
    (Key::PluginsUninstallConfirm, "Desinstalar"),
    (Key::PluginsUninstalling, "Desinstalando…"),
    (
        Key::PluginsDoneUninstalled,
        "{name} foi desinstalado. Os dados que ele salvou foram mantidos.",
    ),
    (
        Key::PluginsDoneUninstalledData,
        "{name} foi desinstalado e os dados que ele salvou foram excluídos.",
    ),
    (
        Key::PluginsNotUninstalled,
        "Não foi possível remover {name} por completo: {reason}",
    ),
    (Key::PluginsNewsTitle, "Novidades do seu registro"),
    (
        Key::PluginsNewsNone,
        "A última lista lida não traz atualizações para os seus plugins e não retira \
         nenhum deles.",
    ),
    (
        Key::PluginsNewsUpdate,
        "{name} {version} está disponível. Você tem a versão {from}.",
    ),
    (
        Key::PluginsNewsWithdrawn,
        "O registro retirou {name} {version}. O Open Record desativou o plugin, e esta \
         versão não pode ser ativada de novo.",
    ),
    (Key::PluginsNewsCheck, "Verificar atualizações"),
    (
        Key::SearchWordsPlugins,
        "Extensões, complementos, permissões, desenvolvedor, instalar, atualizar, \
         voltar versão, desinstalar",
    ),
];
