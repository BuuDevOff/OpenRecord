//! The Portuguese texts of `english_notices.rs`.

use super::Key;

/// The keys of system notifications with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::NoticeCentre, "Notificações"),
    (Key::NoticeCentreOneNew, "Notificações, 1 nova"),
    (Key::NoticeCentreManyNew, "Notificações, {count} novas"),
    (
        Key::NoticeCentreOpens,
        "Abre as notificações do que acontece em segundo plano. {keys}.",
    ),
    (Key::NoticeHide, "Ocultar"),
    (Key::NoticeDismiss, "Dispensar"),
    (Key::NoticeCopyDetails, "Copiar detalhes"),
    (Key::NoticeCopied, "Copiado"),
    (Key::NoticeClearAll, "Limpar tudo"),
    (Key::NoticeCentreClose, "Fechar notificações"),
    (
        Key::NoticeCentreEmpty,
        "Nada de novo. O que acontece em segundo plano aparece aqui.",
    ),
    (Key::SystemNoticeReplaySaved, "Replay salvo"),
    (
        Key::SystemNoticeReplaySavedBody,
        "Está na pasta de gravações.",
    ),
    (Key::SystemNoticeReplayFailed, "Replay não salvo"),
    (
        Key::SystemNoticeReplayFailedBody,
        "O Open Record explica o motivo na janela dele.",
    ),
    (Key::SystemNoticeRemuxDone, "Gravação convertida"),
    (
        Key::SystemNoticeRemuxDoneBody,
        "A cópia convertida está na biblioteca de gravações.",
    ),
    (Key::SystemNoticeRemuxFailed, "Gravação não convertida"),
    (
        Key::SystemNoticeRemuxFailedBody,
        "A gravação foi mantida como estava. Converta-a na Biblioteca para ver o \
         motivo.",
    ),
    (
        Key::SystemNoticeTitleNotSet,
        "Título da transmissão não definido",
    ),
    (
        Key::SystemNoticeTitleNotSetBody,
        "A transmissão continua. Conecte a conta de novo em Configurações > Contas ou \
         defina o título na plataforma.",
    ),
    (
        Key::SystemNoticeTitleNoBroadcastBody,
        "A transmissão continua. A conta não tem exatamente uma transmissão aberta: defina o título na plataforma.",
    ),
    (
        Key::NotifyBroadcastNotOpened,
        "Nenhuma transmissão aberta: {channel} ({platform})",
    ),
    (
        Key::NotifyBroadcastNotOpenedOn,
        "Nenhuma transmissão aberta em {platform}",
    ),
    (
        Key::SystemNoticeBroadcastNotOpened,
        "Nenhuma transmissão aberta",
    ),
    (
        Key::SystemNoticeBroadcastNotOpenedBody,
        "O sinal está sendo enviado, mas talvez o público ainda não o veja: abra uma \
         transmissão na plataforma.",
    ),
    (
        Key::SystemNoticeTitleRefusedBody,
        "A transmissão continua. A plataforma recusou o título ou a categoria: \
         verifique-os em Configurações.",
    ),
    (
        Key::SystemNoticeTitleUnreachableBody,
        "A transmissão continua. A plataforma não respondeu: defina o título na \
         plataforma.",
    ),
    (Key::SystemNoticeChannelDropped, "Um canal ao vivo caiu"),
    (
        Key::SystemNoticeChannelDroppedBody,
        "O Open Record está reconectando ou parou o canal. A notificação dele diz o \
         motivo.",
    ),
    (
        Key::SystemNoticeLowSpace,
        "Gravação parada: o disco está quase cheio",
    ),
    (
        Key::SystemNoticeLowSpaceBody,
        "Libere espaço em disco antes de gravar de novo.",
    ),
    (Key::SystemNoticeRecordingEnded, "A gravação parou sozinha"),
    (
        Key::SystemNoticeRecordingWriteBody,
        "Não foi possível escrever o arquivo. Verifique a pasta das gravações e o \
         disco dela, depois grave de novo.",
    ),
    (
        Key::SystemNoticeRecordingStalledBody,
        "O disco parou de receber dados. A transmissão continua. Grave em um disco \
         mais rápido.",
    ),
    (
        Key::SystemNoticeRecordingPipelineBody,
        "A captura ou o codificador parou. O que foi gravado está salvo. Clique em \
         Gravar para continuar.",
    ),
    (
        Key::SystemNoticeSettingsAside,
        "Não foi possível ler suas configurações",
    ),
    (
        Key::SystemNoticeSettingsAsideBody,
        "Valem os padrões. Escolha de novo a pasta das gravações em Configurações. O arquivo antigo foi guardado.",
    ),
    (
        Key::SystemNoticeChannelsAside,
        "Não foi possível ler seus canais",
    ),
    (
        Key::SystemNoticeChannelsAsideBody,
        "A lista está vazia. Adicione seus canais de novo em Configurações, Destinos. \
         O arquivo antigo foi guardado à parte.",
    ),
    (Key::SystemNoticeInputMissing, "Falta um dispositivo de som"),
    (
        Key::SystemNoticeInputMissingBody,
        "A gravação ou transmissão continua sem ele. Conecte-o de novo ou veja em \
         Configurações, Áudio.",
    ),
    (Key::SystemNoticeInputBack, "Um dispositivo de som voltou"),
    (
        Key::SystemNoticeInputBackBody,
        "Ele voltou a ser gravado ou transmitido. O trecho que faltou fica sem som.",
    ),
    (Key::SystemNoticeNoSound, "Gravando ou transmitindo sem som"),
    (
        Key::SystemNoticeNoSoundBody,
        "Só a imagem continua. Pare, veja em Configurações, Áudio, e inicie de novo.",
    ),
    (Key::SystemNoticeNothingHeard, "Nenhum som até agora"),
    (Key::SystemNoticeNothingHeardBody, "A gravação ou transmissão está em silêncio. Se deveria ter som, veja em Configurações, Áudio."),
    (Key::NotifyInputMissing, "Sem som de {input}"),
    (Key::NotifyInputBack, "O som de {input} voltou"),
    (
        Key::SystemNoticeAudioAside,
        "Não foi possível ler suas configurações de áudio",
    ),
    (
        Key::SystemNoticeAudioAsideBody,
        "Valem as faixas e entradas padrão. Refaça as suas em Configurações, Áudio. O arquivo antigo foi guardado.",
    ),
    (
        Key::SettingsNewsNewer,
        "Suas configurações são de uma versão mais nova",
    ),
    (
        Key::SettingsNewsNewerBody,
        "O que você mudar agora se perde ao sair. Atualize o Open Record para \
         recuperar suas configurações.",
    ),
    (
        Key::SettingsNewsNotOpened,
        "Não foi possível abrir suas configurações",
    ),
    (
        Key::SettingsNewsNotOpenedBody,
        "O que você mudar agora se perde ao sair. Saia, espere um pouco e inicie o \
         Open Record de novo.",
    ),
    (Key::SettingsNewsScenes, "Não foi possível abrir suas cenas"),
    (
        Key::SettingsNewsScenesBody,
        "Elas continuam no menu de coleções. Se um Open Record mais novo as salvou, atualize para recuperá-las.",
    ),
    (Key::SettingsNewsImported, "Configurações importadas"),
    (
        Key::SettingsNewsImportedBody,
        "Verifique as pastas, os dispositivos e as chaves de transmissão. Os arquivos \
         substituídos foram guardados.",
    ),
    (Key::SettingsNewsReset, "Configurações redefinidas"),
    (
        Key::SettingsNewsResetBody,
        "Os padrões voltaram a valer. Os arquivos substituídos foram guardados.",
    ),
    (
        Key::SettingsNewsKeysLeftBody,
        "Algumas chaves de transmissão não puderam ser excluídas. Exclua-as no cofre \
         de credenciais do sistema.",
    ),
    (Key::SettingsNewsUnchanged, "Suas configurações não mudaram"),
    (
        Key::SettingsNewsUnreadableBody,
        "A importação ou redefinição pendente está danificada. Faça de novo em \
         Configurações, Avançado.",
    ),
    (
        Key::SettingsNewsPreparedNewerBody,
        "Uma versão mais nova preparou a importação ou redefinição pendente. Atualize \
         o Open Record para aplicá-la.",
    ),
    (
        Key::SettingsNewsWaitsBody,
        "Não foi possível aplicar a importação ou redefinição. O Open Record tenta de \
         novo na próxima inicialização.",
    ),
    (
        Key::HotkeyOpensNotifications,
        "{keys} abre e fecha as notificações. Escolha outras teclas.",
    ),
    (Key::SystemNoticeDelayClip, "Conteúdo não visto salvo"),
    (
        Key::SystemNoticeDelayClipBody,
        "O que os espectadores da transmissão com atraso não viram está na pasta das \
         gravações.",
    ),
    (
        Key::SystemNoticeDelayClipFailed,
        "Conteúdo não visto não foi salvo",
    ),
    (
        Key::SystemNoticeDelayClipFailedBody,
        "Não foi possível escrever o arquivo. Verifique a pasta das gravações e o \
         espaço livre em disco.",
    ),
    (
        Key::SystemNoticeClipsNear,
        "Os clipes estão perto do limite",
    ),
    (
        Key::SystemNoticeClipsNearBody,
        "Os próximos vão mandar os mais antigos para a Lixeira, menos os favoritos. O \
         limite fica em Configurações.",
    ),
    (Key::SystemNoticeClipsRemoved, "Clipes mais antigos movidos"),
    (
        Key::SystemNoticeClipsRemovedBody,
        "Os clipes passaram do limite. Os mais antigos estão na Lixeira.",
    ),
    (
        Key::SystemNoticeClipsNotRemoved,
        "Os clipes passaram do limite",
    ),
    (
        Key::SystemNoticeClipsNotRemovedBody,
        "Nenhum pôde ir para a Lixeira. Exclua alguns na Biblioteca ou mude o limite.",
    ),
    (
        Key::NotifyTitleNotSet,
        "Título não definido: {channel} ({platform})",
    ),
    (
        Key::NotifyTitleNotSetOn,
        "Título não definido em {platform}",
    ),
    (Key::GeneralNotifications, "Notificações"),
    (Key::GeneralSystemNotices, "Mostrar notificações do sistema"),
    (
        Key::GeneralSystemNoticesName,
        "Mostrar notificações do sistema quando o Open Record não estiver em primeiro \
         plano",
    ),
    (
        Key::GeneralSystemNoticesHelp,
        "Um replay salvo, um canal que caiu, um dispositivo ausente ou uma gravação \
         que parou, enquanto o Open Record está em segundo plano.",
    ),
    (
        Key::GeneralSystemNoticesUnavailable,
        "Esta cópia não pode mostrar notificações do sistema: ela não foi instalada \
         com o instalador do Open Record, ou as notificações estão desativadas nas \
         configurações do sistema. Elas aparecem só na janela.",
    ),
    (
        Key::GeneralSystemNoticesNotSaved,
        "Não foi possível salvar a configuração de notificações: {reason}",
    ),
    (
        Key::GeneralSystemNoticesRefused,
        "As notificações do Open Record estão desativadas nas configurações do \
         sistema: elas aparecem só na janela.",
    ),
    (
        Key::GeneralSystemNoticesOpen,
        "Abrir configurações do sistema",
    ),
];
