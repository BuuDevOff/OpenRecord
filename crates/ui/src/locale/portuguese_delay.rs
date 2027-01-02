//! The Portuguese texts of `english_delay.rs`.

use super::Key;

/// The keys of the Instant Delay page with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CategoryInstantDelay, "Atraso instantâneo"),
    (
        Key::CategoryInstantDelaySummary,
        "Atraso da transmissão, suas predefinições e a confirmação antes de uma \
         redução.",
    ),
    (
        Key::SearchWordsInstantDelay,
        "Atraso da transmissão, delay, stream sniping, latência, proteção",
    ),
    (
        Key::SearchWordsDelayPerformance,
        "Cache, disco, gravação, escrita, leitura, velocidade, memória",
    ),
    (
        Key::DelayNotRunning,
        "Estas configurações ficam guardadas para o Atraso instantâneo; esta versão \
         ainda não atrasa a transmissão.",
    ),
    (
        Key::DelayAppliesAtGoLive,
        "Os atrasos salvos aqui valem a partir da próxima vez que você entrar ao vivo. \
         Durante a transmissão, mude o atraso ao lado de Entrar ao vivo.",
    ),
    (Key::DelayReading, "Lendo o atraso salvo…"),
    (Key::DelaySection, "Atraso"),
    (Key::DelayUnitTitle, "Mostrar atrasos em"),
    (Key::DelayUnitSeconds, "Segundos"),
    (Key::DelayUnitMinutes, "Minutos e segundos"),
    (Key::DelaySecondsLabel, "Atraso em segundos"),
    (Key::DelaySecondsHelp, "Segundos inteiros, de 0 a 1200."),
    (Key::DelayMinutesLabel, "Atraso em MM:SS"),
    (
        Key::DelayMinutesHelp,
        "Minutos e segundos, de 00:00 a 20:00.",
    ),
    (Key::DelaySecondsValue, "{seconds} s"),
    (Key::DelaySliderName, "Atraso, segundo a segundo"),
    (Key::DelayLess, "Um segundo a menos"),
    (Key::DelayMore, "Um segundo a mais"),
    (Key::DelayRevert, "Reverter"),
    (Key::DelaySaved, "Salvo."),
    (
        Key::DelayNotSaved,
        "Não foi possível salvar as configurações de atraso: {reason}.",
    ),
    (Key::DelayErrorEmpty, "Digite um atraso."),
    (Key::DelayErrorNegative, "O atraso não pode ser negativo."),
    (
        Key::DelayErrorFraction,
        "O atraso é um número inteiro de segundos.",
    ),
    (
        Key::DelayErrorAboveMaximum,
        "O atraso é de no máximo 1200 segundos (20:00).",
    ),
    (
        Key::DelayErrorSecondsField,
        "Os segundos de MM:SS vão de 00 a 59.",
    ),
    (Key::DelayErrorInvalid, "Digite segundos inteiros ou MM:SS."),
    (
        Key::DelayDropQuestion,
        "Reduzir o atraso de {from} para {to}? A transmissão ficará retida por menos \
         tempo.",
    ),
    (Key::DelayDropKeep, "Manter {from}"),
    (Key::DelayDropConfirm, "Reduzir para {to}"),
    (Key::DelayDropSection, "Redução do atraso"),
    (Key::DelayDropAsk, "Perguntar antes de uma redução grande"),
    (
        Key::DelayDropAskHelp,
        "Uma redução de 10 segundos ou mais que corta o atraso pela metade, ou que \
         tira 5 minutos ou mais.",
    ),
    (Key::DelayPresetsSection, "Suas predefinições"),
    (
        Key::DelayPresetsNone,
        "Nenhuma predefinição ainda. Dê um nome ao atraso acima para guardá-lo como \
         uma.",
    ),
    (Key::DelayPresetNameLabel, "Nome da predefinição"),
    (
        Key::DelayPresetNameHelp,
        "Guarda o atraso acima com este nome, de no máximo 32 caracteres.",
    ),
    (Key::DelayPresetAdd, "Adicionar predefinição"),
    (Key::DelayPresetUse, "Usar"),
    (Key::DelayPresetUseName, "Usar {name}, {delay}"),
    (Key::DelayPresetRename, "Renomear"),
    (Key::DelayPresetRenameName, "Renomear {name}"),
    (Key::DelayPresetRenameLabel, "Novo nome"),
    (Key::DelayPresetRenameCancel, "Cancelar"),
    (Key::DelayPresetDelete, "Excluir"),
    (Key::DelayPresetDeleteName, "Excluir {name}"),
    (Key::DelayPresetNameEmpty, "Dê um nome à predefinição."),
    (
        Key::DelayPresetNameTooLong,
        "O nome de uma predefinição tem no máximo 32 caracteres.",
    ),
    (
        Key::DelayPresetNameControl,
        "O nome de uma predefinição é uma única linha de texto.",
    ),
    (
        Key::DelayPresetNameTaken,
        "Outra predefinição já tem este nome.",
    ),
    (
        Key::DelayPresetFull,
        "Você tem 16 predefinições, o máximo permitido. Exclua uma para adicionar \
         outra.",
    ),
    (
        Key::DelayPresetMissing,
        "Essa predefinição não existe mais.",
    ),
    (Key::DelayPresetKeysSet, "Definir atalho"),
    (Key::DelayPresetKeysSetName, "Definir o atalho de {name}"),
    (Key::DelayPresetKeysChange, "Mudar atalho"),
    (
        Key::DelayPresetKeysChangeName,
        "Mudar o atalho de {name}, agora {keys}",
    ),
    (Key::DelayPresetKeysCancel, "Cancelar"),
    (
        Key::DelayPresetKeysCancelName,
        "Parar de registrar as teclas de {name}",
    ),
    (Key::DelayPresetKeysRemove, "Remover atalho"),
    (Key::DelayPresetKeysRemoveName, "Remover o atalho de {name}"),
    (Key::DelayPresetKeysPress, "Pressione as teclas"),
    (
        Key::DelayPresetKeysPressName,
        "Pressione as teclas que aplicam {name} na aba Produção. Esc cancela.",
    ),
    (
        Key::DelayPresetKeysHeld,
        "{keys} já é usado por outro atalho da aba Produção: veja a página Atalhos.",
    ),
    (
        Key::DelayPresetKeysHeldBy,
        "{keys} já aplica sua predefinição {name}.",
    ),
    (
        Key::DelayPresetKeysRefused,
        "{keys} não pode ser um atalho: segure uma tecla modificadora com uma letra ou \
         um número, ou use uma tecla de função.",
    ),
    (
        Key::DelayPresetKeysIdle,
        "Este atalho não faz nada: outro usa as teclas dele agora. Defina outras \
         teclas.",
    ),
    (
        Key::DelayPresetKeysInvalid,
        "Estas teclas não podem ser guardadas como atalho.",
    ),
    (
        Key::DelayPresetKeysTaken,
        "Outra predefinição já tem este atalho.",
    ),
    (Key::DelayFolderSection, "Pasta do arquivo de atraso"),
    (
        Key::DelayFolderHelp,
        "Guarda a transmissão atrasada. O arquivo é excluído quando o atraso para.",
    ),
    (Key::DelayFolderReading, "Lendo a pasta…"),
    (
        Key::DelayFolderOriginDefault,
        "O padrão: a pasta de cache do Open Record.",
    ),
    (
        Key::DelayFolderNone,
        "Este sistema não indica nenhuma pasta de cache. Escolha uma.",
    ),
    (
        Key::DelayFolderFree,
        "{free} GB livres de {total} GB nesta unidade.",
    ),
    (
        Key::DelayFolderFreeUnknown,
        "Não foi possível ler o espaço livre desta unidade.",
    ),
    (Key::DelayFolderChoose, "Escolher pasta"),
    (Key::DelayFolderUseDefault, "Usar padrão"),
    (
        Key::DelayFolderUnavailable,
        "Escolher uma pasta para o atraso não está disponível nesta versão.",
    ),
    (Key::DelayStorageSection, "Armazenamento"),
    (Key::DelayProfileTitle, "Perfil"),
    (Key::DelayProfileCompetitive, "Competitivo"),
    (Key::DelayProfileBalanced, "Equilibrado"),
    (
        Key::DelayProfileCompetitiveHelp,
        "O mínimo de trabalho enquanto você joga: a transmissão atrasada espera no \
         disco, com poucos MB de memória.",
    ),
    (
        Key::DelayProfileBalancedHelp,
        "Você escolhe onde a transmissão atrasada espera.",
    ),
    (Key::DelayStorageTitle, "Guardar a transmissão atrasada"),
    (Key::DelayStorageDisk, "No disco"),
    (Key::DelayStorageHybrid, "No disco e na memória"),
    (Key::DelayStorageMemory, "Só na memória"),
    (
        Key::DelayStorageDiskHelp,
        "Qualquer atraso, com poucos MB de memória.",
    ),
    (Key::DelayPerformance, "Modo desempenho"),
    (
        Key::DelayPerformanceOnHelp,
        "Grava direto no disco e deixa o cache livre.",
    ),
    (
        Key::DelayPerformanceOffHelp,
        "Passa pelo cache do sistema: mais rápido, mas ele pode crescer.",
    ),
    (
        Key::DelayPerformanceWhere,
        "Usado pelo próximo atraso e pelos clipes guardados no disco. Uma unidade que \
         recusa a gravação direta usa o cache. As gravações não mudam.",
    ),
    (
        Key::DelayStorageHybridHelp,
        "Lê a parte mais recente da memória. Tudo continua sendo gravado no disco.",
    ),
    (
        Key::DelayStorageMemoryHelp,
        "Para atrasos curtos: nada é gravado no disco.",
    ),
    (Key::DelayMemoryLimitLabel, "Limite de memória em MB"),
    (
        Key::DelayMemoryLimitHelp,
        "MB inteiros, de {least} a {most}.",
    ),
    (
        Key::DelayMemoryLimitRefused,
        "O limite de memória é um número inteiro de {least} a {most}.",
    ),
    (Key::DelayDiskLimitLabel, "Limite de disco em GB"),
    (
        Key::DelayDiskLimitHelp,
        "GB inteiros, até {disk}. Com 0, o único limite é o espaço livre.",
    ),
    (
        Key::DelayDiskLimitRefused,
        "O limite de disco é um número inteiro de 0 a {disk}.",
    ),
    (
        Key::DelayEstimateDisk,
        "{delay} a até {rate} Mbit/s ocupa no máximo {disk} GB no disco e {memory} MB \
         de memória.",
    ),
    (
        Key::DelayEstimateMemory,
        "{delay} a até {rate} Mbit/s ocupa no máximo {memory} MB de memória. Nada é \
         gravado no disco.",
    ),
    (
        Key::DelayEstimateWrites,
        "Grava até {second} MB por segundo, {hour} GB por hora de transmissão.",
    ),
    (
        Key::DelayEstimateOver,
        "Este atraso não cabe nestes limites: não será possível entrar ao vivo com ele.",
    ),
    (
        Key::DelayPolicyNotRead,
        "Não foi possível ler as configurações de armazenamento: {reason}.",
    ),
    (
        Key::DelayPolicyNotSaved,
        "Não foi possível salvar as configurações de armazenamento: {reason}.",
    ),
    (
        Key::DelayEffectsSection,
        "Enquanto o atraso se forma e quando ele diminui",
    ),
    (
        Key::DelayEffectsCompetitive,
        "Repete os últimos momentos que seus espectadores viram. Equilibrado \
         acrescenta uma imagem, um vídeo ou uma cena; Cinematográfico acrescenta \
         câmera lenta.",
    ),
    (
        Key::DelayEffectsBalanced,
        "Cinematográfico acrescenta câmera lenta, o selo REPLAY e uma recuperação mais \
         rápida.",
    ),
    (Key::DelayProfileCinematic, "Cinematográfico"),
    (
        Key::DelayProfileCinematicHelp,
        "Replays e recuperações são codificados de novo enquanto você joga, o que usa \
         uma segunda sessão do codificador.",
    ),
    (Key::DelayFiller, "Enquanto um atraso se forma, mostrar"),
    (Key::DelayFillerReplay, "Últimos momentos"),
    (Key::DelayFillerMedia, "Imagem ou vídeo"),
    (Key::DelayFillerScene, "Cena"),
    (
        Key::DelayFillerReplayHelp,
        "Momentos que seus espectadores já viram, ou uma imagem de pausa quando não \
         houver nenhum.",
    ),
    (
        Key::DelayFillerMediaHelp,
        "Os primeiros 30 segundos do arquivo, em loop. Vai ao ar sem atraso: não \
         escolha nada privado.",
    ),
    (
        Key::DelayFillerSceneHelp,
        "10 segundos da cena em loop, sem som, capturas, janelas nem câmeras: vai ao \
         ar sem atraso.",
    ),
    (Key::DelayFillerChooseFile, "Escolher arquivo…"),
    (Key::DelayFillerPrompt, "Escolher"),
    (Key::DelayFillerNoScene, "Você ainda não tem nenhuma cena."),
    (
        Key::DelayFillerSceneGone,
        "A cena escolhida não está na coleção de cenas aberta: os últimos momentos são \
         exibidos no lugar.",
    ),
    (Key::DelayReplays, "Repetir um momento no máximo"),
    (Key::DelayReplaysNever, "Nunca"),
    (
        Key::DelayReplaysHelp,
        "Quantas vezes o mesmo momento pode voltar em uma transmissão. Momentos \
         marcados como Nunca repetir não voltam.",
    ),
    (
        Key::DelayReplayBroadcastOnly,
        "Só o que seus espectadores viram",
    ),
    (
        Key::DelayReplayBroadcastOnlyHelp,
        "Desativado, um replay pode mostrar conteúdo que um salto pulou, quando já for \
         antigo o bastante para o atraso.",
    ),
    (Key::DelayReplaySign, "Selo REPLAY nos replays"),
    (
        Key::DelayReplaySignHelp,
        "Escrito no canto superior esquerdo da imagem. Exige uma transmissão em H.264.",
    ),
    (Key::DelaySlowMotion, "Reproduzir replays a"),
    (
        Key::DelaySlowMotionHelp,
        "Mantém o tom original do som. Exige uma transmissão em H.264.",
    ),
    (Key::DelayOwnSpeed, "Velocidade original"),
    (Key::DelayCatchUp, "Reduzir o atraso aos poucos"),
    (
        Key::DelayCatchUpHelp,
        "Descartar quadros não custa nada. Reproduzir mais rápido é mais suave.",
    ),
    (Key::DelayCatchUpDrops, "Descartando quadros"),
    (Key::DelaySkipMarked, "Pular o que você marcou"),
    (
        Key::DelaySkipMarkedHelp,
        "Pula primeiro os menus, filas e telas de carregamento que você marcou.",
    ),
    (Key::DelayMarksSection, "Marcar o que você joga agora"),
    (Key::DelayMarkMenu, "Menu"),
    (Key::DelayMarkMatchmaking, "Buscando partida"),
    (Key::DelayMarkLoading, "Carregando"),
    (Key::DelayMarkBrb, "Ausente"),
    (Key::DelayMarkNeverReplay, "Nunca repetir"),
    (Key::DelayLiveSection, "Fontes mantidas ao vivo"),
    (
        Key::DelayLiveHelp,
        "Ouvidas na hora, enquanto o resto da transmissão é atrasado. Nada protege \
         esse som.",
    ),
    (
        Key::DelayLiveCompetitive,
        "O perfil Competitivo atrasa todas as fontes. Escolha Equilibrado acima para \
         manter uma ao vivo.",
    ),
    (Key::DelayLiveMicrophone, "{name} (microfone)"),
    (Key::DelayLiveBus, "Tudo de {name}"),
    (Key::DelayLiveKeep, "Manter {name} ao vivo"),
    (Key::DelayLiveChannels, "Ouvidas ao vivo em"),
    (
        Key::DelayLiveChannel,
        "Ouvir ao vivo em {name} as fontes mantidas",
    ),
    (
        Key::DelayLiveQuestion,
        "Ouvidas sem o atraso: {inputs}. Os espectadores ouvem na hora, com tudo o que \
         isso revela sobre seu jogo ou sua equipe.",
    ),
    (Key::DelayLiveKeepDelayed, "Manter atrasadas"),
    (Key::DelayLiveKeepLive, "Manter ao vivo"),
    (
        Key::DelayLiveOutdated,
        "O roteamento de áudio mudou desde que você aceitou: todas as fontes ficam \
         atrasadas até você responder de novo.",
    ),
    (Key::DelayLiveAskAgain, "Ver o que ficaria ao vivo"),
    (
        Key::DelayLiveNotRead,
        "Não foi possível ler as fontes mantidas ao vivo: {reason}.",
    ),
    (
        Key::DelayLiveNotSaved,
        "Não foi possível salvar as fontes mantidas ao vivo: {reason}.",
    ),
    (
        Key::DelayLowerGradual,
        "Chegar a um atraso menor aos poucos, em vez de pular para a frente",
    ),
    (
        Key::DelayLowerSave,
        "Salvar o que um salto pula como clipe na pasta de gravações",
    ),
    (
        Key::DelayFailureSection,
        "Quando a transmissão atrasada não pode ser usada",
    ),
    (
        Key::DelayFailureTitle,
        "Após uma parte perdida ou danificada, um disco cheio ou uma nova sessão do \
         codificador",
    ),
    (Key::DelayFailureFill, "Preencher e continuar"),
    (Key::DelayFailureStop, "Parar o canal"),
    (
        Key::DelayFailureFillHelp,
        "Mostra o que os espectadores já viram, ou uma imagem de pausa. O canal nunca \
         passa a transmitir sem atraso.",
    ),
    (
        Key::DelayFailureStopHelp,
        "O canal não recebe mais nada até a transmissão terminar. Ele nunca passa a \
         transmitir sem atraso.",
    ),
    (Key::DelayPlanSection, "Canais"),
    (
        Key::DelayPlanHelp,
        "Mantém os canais de todas as plataformas com pelo menos este atraso. \
         Servidores personalizados ficam de fora.",
    ),
    (Key::DelayPlanModeTitle, "Atraso dos canais"),
    (Key::DelayPlanModeAll, "Um atraso para todos"),
    (Key::DelayPlanModeEach, "Um atraso para cada"),
    (
        Key::DelayPlanMinimumLabel,
        "Mínimo da Proteção competitiva em segundos",
    ),
    (
        Key::DelayPlanMinimumHelp,
        "Segundos inteiros, de 0 a 1200. 0 desativa.",
    ),
    (
        Key::DelayPlanPublic,
        "Público: a Proteção competitiva se aplica.",
    ),
    (
        Key::DelayPlanExempt,
        "Servidor personalizado: pode ficar em 0.",
    ),
    (
        Key::DelayPlanCovered,
        "Coberto por escolha sua: a Proteção competitiva se aplica.",
    ),
    (
        Key::DelayPlanLeftOut,
        "Fora por escolha sua: pode ficar em 0.",
    ),
    (
        Key::DelayPlanCover,
        "Cobrir {name} com a Proteção competitiva",
    ),
    (Key::DelayPlanCoverShort, "Proteção competitiva"),
    (Key::DelayPlanChannelLabel, "Atraso de {name} em segundos"),
    (Key::DelayPlanAllowBelow, "Permitir {name} abaixo do mínimo"),
    (Key::DelayPlanAllowBelowShort, "Permitir abaixo do mínimo"),
    (
        Key::DelayPlanBelowMinimum,
        "Atenção: {name} transmite com {seconds} s, abaixo do mínimo da Proteção \
         competitiva de {minimum} s.",
    ),
    (
        Key::DelayPlanRaised,
        "{name} transmite com {minimum} s: a Proteção competitiva aumentou o atraso \
         até o mínimo.",
    ),
    (
        Key::DelayPlanOtherCanvas,
        "Com atraso, {name} transmite a tela {program} em vez de {canvas}. Para manter \
         {canvas}, coloque todos os atrasos em 0.",
    ),
    (
        Key::DelayPlanNoChannels,
        "Nenhum canal ainda. Adicione um em Configurações, Destinos, para dar a ele um \
         atraso próprio.",
    ),
    (
        Key::DelayPlanNotRead,
        "Não foi possível ler o atraso de cada canal: {reason}.",
    ),
    (
        Key::DelayPlanNotSaved,
        "Não foi possível salvar o atraso de cada canal: {reason}.",
    ),
    (
        Key::DelayPlanTooMany,
        "São guardados os atrasos de no máximo 64 canais.",
    ),
    (
        Key::DelayPlanQuestion,
        "Salvar esta mudança? {name} transmitiria com {seconds} s, uma grande queda na \
         proteção.",
    ),
];
