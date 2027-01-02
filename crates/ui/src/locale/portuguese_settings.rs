//! The Portuguese texts of `english_settings.rs`.

use super::Key;

/// The keys of the other Settings pages with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SettingsRail, "Categorias das configurações"),
    (Key::CategoryGeneral, "Geral"),
    (
        Key::CategoryGeneralSummary,
        "Idioma, inicialização e notificações.",
    ),
    (Key::CategoryAppearance, "Aparência"),
    (
        Key::CategoryAppearanceSummary,
        "Tema, efeito de vidro e telas da prévia.",
    ),
    (Key::CategoryAccounts, "Contas"),
    (
        Key::CategoryAccountsSummary,
        "As contas de plataformas em que você entra.",
    ),
    (Key::CategoryDestinations, "Destinos"),
    (
        Key::CategoryDestinationsSummary,
        "Onde você transmite, com servidores e chaves.",
    ),
    (Key::CategoryOutput, "Saída"),
    (
        Key::CategoryOutputSummary,
        "Codificadores, taxa de bits e quadros-chave.",
    ),
    (
        Key::CategoryRecordingSummary,
        "Formatos, nomes de arquivos, pastas e divisão.",
    ),
    (Key::CategoryRecovery, "Recuperação"),
    (
        Key::CategoryRecoverySummary,
        "Gravações inacabadas e como as gravações ficam protegidas.",
    ),
    (Key::CategoryVideo, "Vídeo"),
    (
        Key::CategoryVideoSummary,
        "Telas, resoluções e taxas de quadros.",
    ),
    (Key::CategoryAudio, "Áudio"),
    (
        Key::CategoryAudioSummary,
        "Dispositivos, escuta, faixas e roteamento.",
    ),
    (Key::CategoryVirtualCamera, "Câmera virtual"),
    (
        Key::CategoryVirtualCameraSummary,
        "A webcam que outros aplicativos podem usar, e o nome dela.",
    ),
    (Key::CategoryHotkeys, "Atalhos"),
    (
        Key::CategoryHotkeysSummary,
        "Atalhos globais e dentro do aplicativo.",
    ),
    (Key::CategoryAdvanced, "Avançado"),
    (
        Key::CategoryAdvancedSummary,
        "Este computador, backup das configurações e recursos adaptativos.",
    ),
    (Key::CategoryPrivacy, "Privacidade"),
    (
        Key::CategoryPrivacySummary,
        "Relatórios, estatísticas e registros de falhas.",
    ),
    (Key::CategoryUpdates, "Atualizações"),
    (
        Key::CategoryUpdatesSummary,
        "A busca por uma versão mais nova do Open Record.",
    ),
    (Key::PageThisComputer, "Este computador"),
    (Key::PageVersion, "Open Record {version}"),
    (Key::GeneralAtStartup, "Na inicialização"),
    (
        Key::PrivacyNoLogFile,
        "Os registros vão só para a saída padrão: o Open Record não grava nenhum \
         arquivo de log.",
    ),
    (
        Key::UpdatesNeverChecks,
        "Esta versão não procura atualizações: é uma versão de desenvolvimento, ou o \
         número dela não é de uma versão publicada.",
    ),
    (
        Key::UpdatesNotSaved,
        "Não foi possível salvar a configuração de atualizações: {reason}.",
    ),
    (
        Key::UpdatesAtStartup,
        "Procurar atualizações quando o Open Record iniciar",
    ),
    (
        Key::UpdatesAtStartupName,
        "Procurar uma versão mais nova quando o Open Record iniciar",
    ),
    (
        Key::UpdatesAtStartupHelp,
        "O Open Record pergunta antes de instalar qualquer coisa.",
    ),
    (Key::UpdatesCheckNow, "Verificar agora"),
    (
        Key::UpdatesCheckNowName,
        "Procurar uma versão mais nova agora",
    ),
    (Key::UpdatesUpdate, "Atualizar"),
    (Key::UpdatesDownload, "Baixar"),
    (
        Key::UpdatesUpdateName,
        "Atualizar para o Open Record {version}",
    ),
    (Key::UpdatesDownloadName, "Baixar o Open Record {version}"),
    (Key::AccountsPlatforms, "Plataformas com login"),
    (Key::AccountsNone, "Nenhuma plataforma oferece login ainda."),
    (
        Key::AccountsUnavailable,
        "O login ainda não está disponível.",
    ),
    (
        Key::AccountsNoneSetUp,
        "Nenhuma plataforma está configurada para login: é preciso ter um aplicativo \
         seu na plataforma, indicado em oauth-providers.json, na sua pasta de \
         configurações.",
    ),
    (Key::AccountsConnect, "Conectar"),
    (Key::AccountsConnectName, "Conectar {platform}"),
    (Key::AccountsConnected, "Conectada"),
    (Key::AccountsConnectedName, "Conta {platform} conectada"),
    (Key::AccountsNotYet, "Login ainda não disponível"),
    (Key::AccountsUseKeyButton, "Usar uma chave de transmissão"),
    (
        Key::AccountsUseKeyName,
        "Adicionar {platform} com uma chave de transmissão",
    ),
    (Key::AccountsSignInOnly, "Somente login"),
    (Key::AccountsKind, "{category} · {auth}"),
    (
        Key::AccountsBrowserNote,
        "Você entra na conta pelo navegador. O login fica guardado no cofre de \
         credenciais do sistema.",
    ),
    (
        Key::AccountsNotSetUp,
        "O login não está configurado para esta plataforma",
    ),
    (
        Key::AccountsNoDestination,
        "Adicione um destino nesta plataforma para conectar uma conta a ele.",
    ),
    (Key::AccountsWorking, "Verificando…"),
    (
        Key::AccountsReadFailed,
        "Não foi possível ler os destinos: {error}",
    ),
    (Key::AccountsLinked, "Conta conectada"),
    (
        Key::AccountsLinkedScope,
        "Conta conectada, com acesso a {scope}",
    ),
    (Key::AccountsNotLinked, "Nenhuma conta conectada"),
    (
        Key::AccountsWaiting,
        "Aguardando o navegador: conclua o login por lá.",
    ),
    (Key::AccountsCancelSignIn, "Cancelar"),
    (Key::AccountsCancelName, "Cancelar o login de {channel}"),
    (
        Key::AccountsConnectChannel,
        "Conectar uma conta a {channel} em {platform}",
    ),
    (Key::AccountsRefresh, "Renovar"),
    (Key::AccountsRefreshName, "Renovar o login de {channel}"),
    (Key::AccountsDisconnect, "Desconectar"),
    (
        Key::AccountsDisconnectName,
        "Desconectar a conta de {channel} em {platform}",
    ),
    (
        Key::AccountsRefreshed,
        "A plataforma ainda aceita este login.",
    ),
    (
        Key::AccountsNotRenewable,
        "A plataforma não deu um meio de renovar este login: a conta continua \
         conectada até ele expirar ou o Open Record fechar.",
    ),
    (
        Key::AccountsRelink,
        "O login expirou ou foi revogado: conecte de novo.",
    ),
    (
        Key::AccountsRevoked,
        "Desconectada: a plataforma revogou o acesso do Open Record.",
    ),
    (
        Key::AccountsForgottenHere,
        "Desconectada aqui. Remova também o acesso do Open Record na página de \
         {platform}.",
    ),
    (
        Key::AccountsSignInFailed,
        "O login não foi concluído: {error}",
    ),
    (
        Key::AccountsRefreshFailed,
        "Não foi possível renovar o login: {error}",
    ),
    (
        Key::AccountsDisconnectFailed,
        "Não foi possível desconectar: {error}",
    ),
    (
        Key::AccountsReadLinkFailed,
        "Não foi possível ler a conta: {error}",
    ),
    (
        Key::AccountsChannelAdded,
        "Tudo pronto com {channel}: entra ao vivo na sua próxima transmissão.",
    ),
    (
        Key::AccountsChannelUpdated,
        "{channel} já estava na lista: a chave de transmissão está atualizada.",
    ),
    (
        Key::AccountsCannotStream,
        "{platform} ainda não deixa esta conta entrar ao vivo. Termine de configurar \
         as transmissões ao vivo em {platform} e conecte de novo.",
    ),
    (
        Key::AccountsNoChannel,
        "Esta conta não tem canal em {platform}. Crie um por lá e conecte de novo.",
    ),
    (Key::AccountsKeyPages, "Plataformas com chave para copiar"),
    (Key::AccountsOpenKeyPage, "Obter a chave"),
    (
        Key::AccountsOpenKeyPageName,
        "Obter a chave de transmissão de {platform} no navegador",
    ),
    (
        Key::AccountsTikTokKey,
        "O TikTok não fornece chave a outros aplicativos. Copie o servidor e a chave \
         no LIVE Center dele, se sua conta puder usar programas de transmissão.",
    ),
    (
        Key::AccountsInstagramKey,
        "O Instagram gera uma chave nova a cada transmissão ao vivo: em instagram.com, \
         escolha Criar e depois Vídeo ao vivo.",
    ),
    (Key::PlatformGaming, "Jogos"),
    (Key::PlatformSocial, "Redes sociais"),
    (Key::PlatformVideo, "Vídeo"),
    (Key::PlatformRegional, "Regional"),
    (Key::PlatformProfessional, "Profissional"),
    (Key::PlatformSelfHosted, "Servidor próprio"),
    (Key::AuthKeyOnly, "Chave de transmissão"),
    (Key::AuthEither, "Login ou chave de transmissão"),
    (Key::AuthOAuth, "Somente login: ainda não disponível"),
    (
        Key::StatusNotWired,
        "O Open Record foi iniciado sem os serviços dele, então nada pode ser lido.",
    ),
    (Key::StatusChosen, "Escolhido para este computador: {setup}"),
    (
        Key::StatusRecordingRuns,
        "Há uma gravação em andamento; a configuração dela aparece aqui quando \
         terminar.",
    ),
    (
        Key::StatusShared,
        "Entrar ao vivo e Gravar compartilham uma captura e um codificador de vídeo \
         para cada tela.",
    ),
    (
        Key::StatusSeparate,
        "Entrar ao vivo e Gravar têm, cada um, sua própria captura e seu próprio \
         codificador de vídeo.",
    ),
    (
        Key::StatusSilent,
        "Sem som até que o tipo de captura exista: {names}.",
    ),
    (Key::StatusReadingRouting, "Lendo o roteamento de áudio."),
    (
        Key::StatusReadingSetup,
        "Lendo com o que este computador pode gravar.",
    ),
    (
        Key::StatusNotScanned,
        "O Open Record ainda não procurou gravações inacabadas.",
    ),
    (Key::StatusScanning, "Procurando gravações inacabadas."),
    (
        Key::StatusScanFailed,
        "A última busca por gravações inacabadas falhou: {reason}.",
    ),
    (Key::StatusNoneFound, "Nenhuma gravação precisa de atenção."),
    (
        Key::StatusOneFound,
        "Uma gravação precisa de atenção; o aviso no topo da janela abre o relatório, \
         a menos que você o tenha ocultado.",
    ),
    (
        Key::StatusManyFound,
        "Gravações que precisam de atenção: {count}; o aviso no topo da janela abre o \
         relatório, a menos que você o tenha ocultado.",
    ),
    (Key::RecoverySettingsScanSection, "Gravações inacabadas"),
    (Key::RecoverySettingsScanNow, "Procurar agora"),
    (
        Key::RecoverySettingsScanNowName,
        "Procurar gravações inacabadas agora",
    ),
    (
        Key::RecoverySettingsLookedNow,
        "Nova busca feita agora mesmo.",
    ),
    (
        Key::RecoverySettingsScanRefused,
        "Não foi possível procurar agora: {reason}.",
    ),
    (
        Key::RecoverySettingsAtStartup,
        "Procurar gravações inacabadas na inicialização",
    ),
    (
        Key::RecoverySettingsAtStartupHelp,
        "Vale a partir da próxima inicialização.",
    ),
    (
        Key::RecoverySettingsNotSaved,
        "Não foi possível salvar a configuração de recuperação: {reason}.",
    ),
    (Key::AudioSeveralTracks, "Várias faixas de áudio"),
    (
        Key::AudioSeveralTracksCaption,
        "Desativado, uma única faixa leva todos os sons. Ativado, cada faixa é gravada \
         ou deixada de fora aqui; adicione faixas no patchbay e ligue-as a Gravação.",
    ),
    (
        Key::AudioSeveralTracksKept,
        "Este roteamento tem várias faixas: os controles delas continuam visíveis.",
    ),
    (
        Key::AudioOutputsRun,
        "Estas configurações não podem mudar durante uma gravação ou transmissão: cada \
         uma mantém as faixas e a mixagem com que começou.",
    ),
    (
        Key::AudioTracksCaption,
        "MP4 e MOV aceitam AAC, MP4 e WebM aceitam Opus, MKV aceita os quatro codecs.",
    ),
    (
        Key::AudioStreamCaption,
        "O que as transmissões levam, a menos que um canal tenha uma mixagem própria. \
         A próxima transmissão já usa.",
    ),
    (
        Key::AudioDefaultCaption,
        "A faixa que um player escolhe primeiro ao abrir uma gravação.",
    ),
    (
        Key::AudioNoStreamMix,
        "Nenhuma mixagem escolhida para as transmissões.",
    ),
    (Key::AudioMono, "Mono"),
    (Key::AudioStereo, "Estéreo"),
    (
        Key::AudioCannotStart,
        "{layout}. Incluída, mas a gravação não pode começar: {codec} não aceita esta \
         disposição de canais. Escolha outro codec ou outra disposição.",
    ),
    (
        Key::AudioRateRefused,
        "{layout}, gravada a {kbps} kbit/s, valor que {codec} não aceita: escolha uma \
         taxa de bits antes de gravar.",
    ),
    (
        Key::AudioLastTrack,
        "{layout}, gravada. As gravações levam pelo menos uma faixa.",
    ),
    (Key::AudioRecorded, "{layout}, gravada."),
    (Key::AudioNotRecorded, "{layout}, não gravada."),
    (
        Key::AudioPending,
        "Ainda não aplicado: o roteamento de áudio tem outra alteração que não é \
         válida ({issue}). Corrija no mixer da aba Produção.",
    ),
    (
        Key::AudioPendingBare,
        "Ainda não aplicado: o roteamento de áudio não é válido.",
    ),
    (
        Key::AudioEditFailed,
        "Não foi possível alterar o roteamento de áudio: {reason}.",
    ),
    (Key::AudioRecordedTracks, "Faixas gravadas"),
    (Key::AudioDefaultTrack, "Faixa padrão"),
    (Key::AudioKbps, "{kbps} kbit/s"),
    (Key::AudioUseKbps, "Usar {kbps} kbit/s"),
    (Key::AudioUseKbpsName, "Usar {kbps} kbit/s para {track}"),
    (Key::AudioRecordName, "Gravar {track}"),
    (Key::AudioBitrateName, "Taxa de bits de {track}"),
    (Key::AudioCodecName, "Codec de {track}"),
    (
        Key::RecordingOpusNote,
        "Gravadas em Opus: {tracks}. MOV não aceita esse codec, e alguns editores e \
         players não o leem em MP4.",
    ),
    (Key::AudioLayoutName, "Canais de {track}"),
    (Key::AudioStreamMix, "Mixagem da transmissão"),
    (Key::AudioStreamsCarry, "As transmissões levam {mix}."),
    (Key::AudioStreamName, "Transmitir {mix}"),
    (Key::AudioRoutingTitle, "Roteamento"),
    (
        Key::AudioMonitorFeedsTrack,
        "O bus de monitoramento {bus} alimenta esta faixa: o solo e o fader do \
         monitoramento mudariam o que ela grava.",
    ),
    (
        Key::AudioMonitorFeedsStream,
        "O bus de monitoramento {bus} alimenta a mixagem da transmissão: o solo e o \
         fader do monitoramento mudariam o que as transmissões levam.",
    ),
    (
        Key::AudioMonitorFeedsVod,
        "O bus de monitoramento {bus} alimenta a faixa de VOD: o solo e o fader do \
         monitoramento mudariam o que ela leva.",
    ),
    (
        Key::AudioMonitorFeedsChannel,
        "O bus de monitoramento {bus} alimenta a mixagem própria de um canal: o solo e \
         o fader do monitoramento mudariam o que esse canal leva.",
    ),
    (
        Key::AudioMonitorFeedsNamedTrack,
        "O bus de monitoramento {bus} alimenta {track}: o solo e o fader do \
         monitoramento mudariam o que a faixa grava.",
    ),
    (Key::MatrixMute, "Silenciar"),
    (Key::MatrixUnmute, "Reativar o som"),
    (Key::MatrixMuteName, "Silenciar o ponto de cruzamento"),
    (
        Key::MatrixUnmuteName,
        "Reativar o som do ponto de cruzamento",
    ),
    (Key::MatrixMuteHint, "M silencia ou reativa o som."),
    (
        Key::UpdateAvailable,
        "O Open Record {version} está disponível.",
    ),
    (
        Key::UpdateInstalling,
        "Baixando e verificando o Open Record {version}. O Open Record fecha quando o \
         instalador iniciar.",
    ),
    (
        Key::UpdateDidNotStart,
        "A atualização não começou: {reason}",
    ),
    (
        Key::UpdateWhileRecording,
        "há uma gravação em andamento. Pare a gravação e depois atualize.",
    ),
    (
        Key::UpdateWhileLive,
        "há uma transmissão em andamento. Encerre a transmissão e depois atualize.",
    ),
    (
        Key::UpdateEndedEarly,
        "o instalador terminou sem substituir o Open Record. O pedido de permissão do \
         Windows pode ter sido recusado.",
    ),
    (
        Key::UpdateUnchecked,
        "Nenhuma verificação desde que o Open Record iniciou.",
    ),
    (Key::UpdateChecking, "Procurando uma versão mais nova."),
    (Key::UpdateUpToDate, "O Open Record está atualizado."),
    (
        Key::UpdateDownloading,
        "Baixando e verificando o Open Record {version}.",
    ),
    (Key::UpdateCheckFailed, "A verificação falhou: {reason}"),
    (
        Key::UpdateInstallName,
        if cfg!(target_os = "macos") {
            "Télécharger et vérifier l’image disque, puis l’ouvrir"
        } else {
            "Télécharger et vérifier le programme d’installation\u{a0}; Open Record se ferme \
         puis se rouvre"
        },
    ),
    (
        Key::UpdatePageName,
        "Abrir a página da versão para baixar a atualização",
    ),
    (Key::UpdateNotesName, "Abrir as notas da versão"),
    (Key::UpdateWhatsNew, "Novidades"),
    (
        Key::UpdateHideName,
        "Ocultar até o Open Record iniciar de novo",
    ),
    (Key::UpdateHide, "Ocultar"),
    (
        Key::UpdateAskTitle,
        "O Open Record {version} está disponível",
    ),
    (
        Key::UpdateAskInstall,
        "Instalar agora? O Open Record fecha e abre de novo sozinho.",
    ),
    (
        Key::UpdateAskDiskImage,
        "Baixar agora? O Open Record fecha e abre a imagem de disco: arraste a nova \
         versão para Aplicativos, no lugar da antiga.",
    ),
    (
        Key::UpdateAskDownload,
        "Esta cópia não consegue se substituir sozinha: Sim abre a página para baixar \
         a nova versão.",
    ),
    (Key::UpdateYesInstall, "Sim, instalar"),
    (Key::UpdateYesDownload, "Sim, abrir a página"),
    (Key::UpdateNo, "Não"),
    (Key::UpdateStepDownload, "Download"),
    (Key::UpdateDownloadTitle, "Baixando o Open Record {version}"),
    (
        Key::UpdateDownloadHelp,
        "Depois, o Open Record fecha e abre de novo sozinho.",
    ),
    (
        Key::UpdateDownloadDiskImageHelp,
        "Depois, o Open Record fecha. Arraste a nova versão para Aplicativos e abra-a.",
    ),
    (Key::UpdatePercent, "{percent}%"),
    (Key::UpdateFailedTitle, "A atualização não começou"),
    (
        Key::UpdateProblemUnreachable,
        "Não foi possível acessar o GitHub. Verifique sua conexão com a internet e \
         tente de novo.",
    ),
    (
        Key::UpdateProblemBusy,
        "O GitHub pede para esperar. Tente de novo em uma hora.",
    ),
    (
        Key::UpdateProblemUnavailable,
        "O GitHub não forneceu o que foi pedido. Tente de novo mais tarde.",
    ),
    (
        Key::UpdateProblemCut,
        "o download foi interrompido. Verifique sua conexão com a internet e tente de \
         novo.",
    ),
    (
        Key::UpdateProblemMismatch,
        "o instalador não é o que foi publicado, por isso foi excluído. Tente de novo \
         ou baixe em Novidades.",
    ),
    (
        Key::UpdateProblemNoChecksum,
        "esta versão foi publicada sem o necessário para verificar o instalador, então \
         nada foi baixado. Espere a próxima versão.",
    ),
    (
        Key::UpdateProblemDiskFull,
        "o disco está cheio. Libere espaço e tente de novo.",
    ),
    (
        Key::UpdateProblemNotSaved,
        "não foi possível salvar o instalador na pasta temporária. Um antivírus pode \
         estar retendo o arquivo: espere um pouco e tente de novo.",
    ),
    (
        Key::UpdateProblemNotStarted,
        "o instalador não iniciou. Um antivírus pode ter bloqueado: tente de novo ou \
         baixe em Novidades.",
    ),
    (
        Key::UpdateProblemOther,
        "aconteceu algo inesperado. Tente de novo mais tarde.",
    ),
    (
        Key::CameraNameHelp,
        "Outros aplicativos mostram a câmera com este nome. Uma câmera ligada reinicia \
         para usar um nome novo.",
    ),
    (Key::CameraChecking, "Verificando a câmera…"),
    (Key::CameraInstalled, "Instalada."),
    (Key::CameraInstalledOn, "Instalada. A câmera está ligada."),
    (
        Key::CameraInstallHint,
        "Clique em Câmera virtual na Produção para instalar.",
    ),
    (
        Key::CameraNoComponent,
        "Esta versão do Open Record não tem o componente de câmera.",
    ),
    (
        Key::CameraRemoveQuestion,
        "Remover o componente da câmera? Os aplicativos perdem a câmera, e o Windows \
         vai pedir permissão.",
    ),
    (Key::CameraRemoved, "O componente da câmera foi removido."),
    (Key::CameraSaved, "Salvo."),
    (
        Key::CameraRestarted,
        "Salvo. A câmera reiniciou com o novo nome.",
    ),
    (Key::CameraNameField, "Nome da câmera"),
    (Key::CameraNameSection, "Nome"),
    (Key::CameraSaving, "Salvando…"),
    (Key::CameraComponent, "Componente"),
    (Key::CameraRemoving, "Removendo…"),
    (Key::CameraRemove, "Remover o componente da câmera"),
    (Key::CameraKeep, "Manter"),
    (Key::CameraRemoveConfirm, "Remover"),
    (Key::VideoNotPixels, "Digite um número inteiro de pixels."),
    (Key::VideoTooSmall, "Use 128 px ou mais."),
    (Key::VideoTooLarge, "Use 8192 px ou menos."),
    (
        Key::VideoOdd,
        "Use um número par: os codificadores de vídeo precisam disso.",
    ),
    (
        Key::VideoTooManyPixels,
        "Use no máximo 7680 × 4320 pixels no total.",
    ),
    (
        Key::VideoNotWide,
        "Uma tela PC é mais larga do que alta. Escolha um formato para este tamanho.",
    ),
    (
        Key::VideoNotTall,
        "Uma tela Mobile é mais alta do que larga. Escolha um formato para este \
         tamanho.",
    ),
    (
        Key::VideoNotSquare,
        "Uma tela quadrada tem largura igual à altura. Escolha um formato para este \
         tamanho.",
    ),
    (
        Key::VideoNotARate,
        "Digite uma taxa como 30, 59.94 ou 30000/1001.",
    ),
    (
        Key::VideoRateOutOfRange,
        "Use de 1 a 240 quadros por segundo.",
    ),
    (
        Key::VideoRateDenominator,
        "Use uma fração com denominador de no máximo 1001.",
    ),
    (Key::VideoSizeHelp, "De 128 a 8192 px, número par."),
    (Key::VideoRateHelp, "Quadros por segundo, como 30 ou 59.94."),
    (Key::VideoReading, "Lendo as telas…"),
    (
        Key::VideoCanvasesDrawnSmall,
        "Usadas na próxima gravação ou transmissão. O codificador por software deste \
         computador as reduz: 640×360 para uma tela de 1920×1080, no máximo 30 quadros \
         por segundo.",
    ),
    (
        Key::VideoCanvasesDrawn,
        "Usadas na próxima gravação ou transmissão.",
    ),
    (
        Key::VideoCanvasesNotDrawn,
        "Este computador usa o codificador por software: ele captura o monitor \
         principal e não desenha estas telas.",
    ),
    (
        Key::VideoUsedAtStart,
        "Gravar e Entrar ao vivo desenham estas telas, lidas a cada início; sem um \
         codificador H.264, o codificador AV1 por software as recebe reduzidas.",
    ),
    (Key::VideoPcOnly, "Só PC"),
    (Key::VideoMobileOnly, "Só Mobile"),
    (Key::VideoDual, "PC e Mobile"),
    (Key::VideoCustom, "Personalizado"),
    (Key::VideoCustomSize, "Tamanho personalizado"),
    (Key::VideoSummary, "{width} × {height}, {shape}, {rate} fps"),
    (
        Key::VideoSummaryCustom,
        "{width} × {height}, tamanho personalizado, {rate} fps",
    ),
    (Key::VideoTooMany, "Um perfil tem no máximo {count} telas."),
    (Key::VideoNoneEnabled, "Pelo menos uma tela fica ativada."),
    (Key::VideoEmpty, "É preciso ter pelo menos uma tela."),
    (Key::VideoCanvasName, "Tela {number}"),
    (Key::VideoCanvas, "Tela"),
    (Key::VideoSaved, "Salvo."),
    (
        Key::VideoNotSaved,
        "Não foi possível salvar as telas: {reason}.",
    ),
    (Key::VideoWidthName, "Largura de {name} em pixels"),
    (Key::VideoHeightName, "Altura de {name} em pixels"),
    (Key::VideoRateName, "Taxa de quadros de {name}"),
    (Key::VideoColourChoice, "Cor"),
    (Key::VideoShapeChoice, "Formato"),
    (Key::VideoColourName, "Cor de {name}"),
    (Key::VideoRec709, "Rec. 709"),
    (Key::VideoRec709Full, "Rec. 709, faixa completa"),
    (Key::VideoRec601, "Rec. 601"),
    (Key::VideoRec601Full, "Rec. 601, faixa completa"),
    (Key::VideoCanvases, "Telas"),
    (Key::VideoAdd, "Adicionar tela"),
    (Key::VideoUseDefaults, "Usar padrões"),
    (
        Key::VideoCustomCaption,
        "Ative as telas uma a uma, adicione ou remova.",
    ),
    (
        Key::VideoSetupCaption,
        "Quais telas ficam em uso. Uma tela desativada mantém suas configurações.",
    ),
    (Key::VideoApply, "Aplicar"),
    (Key::VideoWidth, "Largura"),
    (Key::VideoHeight, "Altura"),
    (Key::VideoRate, "Taxa de quadros"),
    (Key::VideoOnName, "Ativar {name}"),
    (Key::VideoRemove, "Remover"),
];
