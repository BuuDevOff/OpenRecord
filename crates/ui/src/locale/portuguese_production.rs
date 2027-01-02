//! The Portuguese texts of `english_production.rs`.

use super::Key;

/// The keys of the Production tab with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::StreamNoServer, "Sem servidor ou chave"),
    (Key::StreamNoProtocol, "Protocolo não compatível"),
    (Key::StreamNoCodec, "Codec não aceito"),
    (Key::StreamNoAac, "Sem codificador AAC"),
    (Key::StreamBadUrl, "URL do servidor inválida"),
    (Key::StreamNoHost, "Servidor não encontrado"),
    (Key::StreamRefused, "Conexão recusada"),
    (Key::StreamTimedOut, "Tempo esgotado"),
    (Key::StreamLost, "Conexão perdida"),
    (Key::StreamStalled, "Rede travada"),
    (Key::StreamCertificate, "Certificado recusado"),
    (Key::StreamTls, "Sem conexão segura"),
    (Key::StreamHandshake, "Negociação não concluída"),
    (Key::StreamRejected, "Chave recusada"),
    (Key::StreamProtocolError, "Servidor com erro"),
    (Key::StreamPluginOff, "Plugin parado"),
    (Key::StreamPluginBehind, "Plugin lento demais"),
    (Key::StreamPluginRefused, "Plugin indisponível"),
    (Key::StreamInternal, "Falha no Open Record"),
    (
        Key::StreamWhyNotConfigured,
        "o destino não tem uma URL de servidor ou chave de transmissão utilizável",
    ),
    (
        Key::StreamWhyUnsupportedProtocol,
        "este protocolo ainda não é compatível",
    ),
    (
        Key::StreamWhyUnsupportedCodec,
        "o protocolo não consegue levar os codecs da transmissão",
    ),
    (
        Key::StreamWhyNoAac,
        "este computador não tem codificador AAC para o som",
    ),
    (
        Key::StreamWhyInvalidServerUrl,
        "a URL do servidor não é válida para este protocolo",
    ),
    (
        Key::StreamWhyHostNotFound,
        "não foi possível localizar o servidor por esse nome",
    ),
    (
        Key::StreamWhyConnectionRefused,
        "o servidor recusou a conexão ou não pôde ser acessado",
    ),
    (Key::StreamWhyTimedOut, "o servidor não respondeu a tempo"),
    (Key::StreamWhyConnectionLost, "a conexão foi perdida"),
    (Key::StreamWhyStalled, "a rede parou de aceitar dados"),
    (
        Key::StreamWhyCertificate,
        "não foi possível verificar o certificado do servidor",
    ),
    (Key::StreamWhyTls, "a conexão segura falhou"),
    (
        Key::StreamWhyHandshake,
        "o servidor não concluiu a negociação do protocolo",
    ),
    (
        Key::StreamWhyRejected,
        "o servidor recusou a transmissão; verifique a chave de transmissão",
    ),
    (
        Key::StreamWhyProtocol,
        "o servidor enviou dados que violam o protocolo",
    ),
    (Key::StreamWhyPluginOff, "o plugin não está em execução"),
    (
        Key::StreamWhyPluginBehind,
        "o plugin não acompanha o ritmo da transmissão",
    ),
    (
        Key::StreamWhyPluginRefused,
        "o plugin não pode receber a transmissão, ou já recebe a de outro canal",
    ),
    (
        Key::StreamWhyInternal,
        "um erro interno interrompeu a transmissão",
    ),
    (
        Key::StreamDoKey,
        "Copie de novo o servidor e a chave de transmissão da plataforma em \
         Configurações > Destinos e clique em Tentar de novo na linha do canal.",
    ),
    (
        Key::StreamDoSetup,
        "Em Configurações > Destinos, verifique o servidor e a chave de transmissão do \
         canal. Se ele transmite uma tela própria, veja em Configurações > Vídeo se \
         essa tela está ativada. Depois clique em Tentar de novo na linha do canal.",
    ),
    (
        Key::StreamDoCodec,
        "Em Configurações > Destinos, escolha outro codec ou protocolo para o canal. \
         Com WHIP, defina os quadros B como 0 em Configurações > Saída e, se você \
         ativou o canal durante uma gravação, pare a gravação. Depois encerre a \
         transmissão e entre ao vivo de novo.",
    ),
    (
        Key::StreamDoAac,
        "No Linux, instale o FFmpeg pelo gerenciador de pacotes; em uma edição N do \
         Windows, instale o Media Feature Pack. Depois inicie o Open Record de novo.",
    ),
    (
        Key::StreamDoAddress,
        "Verifique o endereço do servidor em Configurações > Destinos e a conexão \
         deste computador com a internet, depois clique em Tentar de novo na linha do \
         canal.",
    ),
    (
        Key::StreamDoServer,
        "Verifique o endereço do servidor em Configurações > Destinos e se o servidor \
         está funcionando, depois clique em Tentar de novo na linha do canal.",
    ),
    (
        Key::StreamDoNetwork,
        "Verifique a conexão deste computador com a internet e clique em Tentar de \
         novo na linha do canal. Se ela cair de novo na hora, confira a chave de \
         transmissão: algumas plataformas fecham a conexão quando a chave está errada.",
    ),
    (
        Key::StreamDoCertificate,
        "Verifique o endereço do servidor em Configurações > Destinos e a data e a \
         hora deste computador. Se estiver tudo certo, avise o responsável pelo \
         servidor que o certificado dele não é confiável.",
    ),
    (
        Key::StreamDoPlugin,
        "Em Configurações > Plugins, veja se o plugin está ativado e, em Configurações \
         > Destinos, se nenhum outro canal o usa. Depois clique em Tentar de novo na \
         linha do canal.",
    ),
    (
        Key::StreamDoAgain,
        "Clique em Tentar de novo na linha do canal. Se não resolver, encerre a \
         transmissão e entre ao vivo de novo.",
    ),
    (Key::StreamFailedShort, "Falhou: {reason}"),
    (Key::StreamFailedSentence, "Falhou: {reason}."),
    (Key::StreamKbps, "{kbps} kbps"),
    (Key::StreamMbps, "{whole},{tenth} Mbps"),
    (Key::StreamLiveFor, "Ao vivo {time}"),
    (Key::StreamLiveForAt, "Ao vivo {time} · {bitrate}"),
    (Key::StreamLive, "Ao vivo"),
    (Key::StreamLiveAt, "Ao vivo · {bitrate}"),
    (Key::StreamDroppedOne, "{count} perdido"),
    (Key::StreamDroppedMany, "{count} perdidos"),
    (
        Key::StreamDroppedSentenceOne,
        "{count} quadro de vídeo perdido até agora ({share}).",
    ),
    (
        Key::StreamDroppedSentenceMany,
        "{count} quadros de vídeo perdidos até agora ({share}).",
    ),
    (Key::StreamShare, "{whole},{tenth}%"),
    (Key::StreamShareUnder, "menos de 0,1%"),
    (Key::StreamCongested, "Congestionado"),
    (
        Key::StreamCongestedSentence,
        "Congestionado: a conexão não está dando conta, então quadros de vídeo estão \
         sendo perdidos.",
    ),
    (
        Key::StreamReconnecting,
        "Reconectando (tentativa {attempt})",
    ),
    (
        Key::StreamReconnectingWhy,
        "Reconectando (tentativa {attempt}): {reason}.",
    ),
    (Key::StreamChannelsOne, "{count} canal"),
    (Key::StreamChannelsMany, "{count} canais"),
    (Key::StreamOnOf, "{summary}, em {live} de {channels}"),
    (
        Key::StreamCongestedOn,
        "{summary}, congestionado em {channels}",
    ),
    (Key::StreamConnecting, "Conectando…"),
    (Key::StreamStopping, "Parando…"),
    (Key::StreamFailedOn, "{summary}, em {channels}"),
    (Key::StreamFailedOnMany, "Falhou em {channels}"),
    (Key::StreamOnAir, "No ar há {time}"),
    (Key::StreamNoteJoin, "{first}; {second}"),
    (Key::StreamLostFramesOne, "o programa perdeu {count} quadro"),
    (
        Key::StreamLostFramesMany,
        "o programa perdeu {count} quadros",
    ),
    (
        Key::StreamLeftOutOne,
        "{count} pacote ficou de fora por causa da marcação de tempo",
    ),
    (
        Key::StreamLeftOutMany,
        "{count} pacotes ficaram de fora por causa da marcação de tempo",
    ),
    (
        Key::StreamJumpedOne,
        "o tempo da transmissão saltou {count} vez",
    ),
    (
        Key::StreamJumpedMany,
        "o tempo da transmissão saltou {count} vezes",
    ),
    (
        Key::StreamDriftedOne,
        "o som saiu de sincronia com a imagem {count} vez",
    ),
    (
        Key::StreamDriftedMany,
        "o som saiu de sincronia com a imagem {count} vezes",
    ),
    (Key::ChannelOffline, "Offline"),
    (Key::ChannelStopped, "Parado"),
    (Key::ChannelConnecting, "Conectando"),
    (Key::ChannelReconnecting, "Reconectando"),
    (Key::ChannelStopping, "Parando"),
    (Key::ChannelFailed, "Falhou"),
    (Key::ChannelDetail, "{status} · {platform} · {protocol}"),
    (Key::ChannelUnnamed, "Canal sem nome"),
    (Key::PlatformUnknown, "Plataforma desconhecida"),
    (Key::ChannelRetryName, "Tentar de novo {channel}"),
    (Key::ChannelSwitchName, "Entrar ao vivo em {channel}"),
    (Key::NotifyDroppedOne, "Um canal caiu: {reason}."),
    (Key::NotifyDroppedNamed, "{channel} caiu: {reason}."),
    (
        Key::NotifyStoppedNamed,
        "{channel} parou de transmitir: {reason}.",
    ),
    (Key::NotifyDroppedMany, "{count} canais caíram: {reason}."),
    (Key::NotifyDroppedBody, "O Open Record reconecta sozinho."),
    (
        Key::NotifyStoppedOne,
        "Um canal parou de transmitir: {reason}.",
    ),
    (
        Key::NotifyStoppedMany,
        "{count} canais pararam de transmitir: {reason}.",
    ),
    (Key::GoLiveLabel, "Entrar ao vivo"),
    (Key::GoLiveEnd, "Encerrar ao vivo"),
    (Key::GoLiveStartingLabel, "Iniciando…"),
    (Key::GoLiveEndingLabel, "Encerrando…"),
    (Key::GoLiveChecking, "Verificando a transmissão…"),
    (Key::GoLiveNoChannel, "Ative um canal primeiro."),
    (Key::GoLiveNoScene, "Adicione uma cena primeiro."),
    (Key::GoLiveAskTitle, "Encerrar a transmissão?"),
    (Key::GoLiveAskPlain, "Ela para em todos os canais."),
    (
        Key::GoLiveAskDelayed,
        "Os espectadores estão {left} atrasados. Eles veem o restante e então a \
         transmissão termina.",
    ),
    (Key::GoLiveCutTitle, "Cortar a transmissão agora?"),
    (
        Key::GoLiveCutBody,
        "Os espectadores ainda têm {left} para ver. Isso será perdido.",
    ),
    (Key::GoLiveCutNow, "Cortar agora"),
    (Key::GoLiveCutKeep, "Deixar terminar"),
    (Key::GoLiveEndsIn, "Termina em {left}"),
    (
        Key::GoLiveCutHint,
        "Encerrar a transmissão agora em vez de deixar terminar.",
    ),
    (
        Key::GoLiveStart,
        "Entrar ao vivo nos canais que estão ativados.",
    ),
    (
        Key::GoLiveStop,
        "Encerrar a transmissão em todos os canais.",
    ),
    (Key::GoLiveStarting, "Entrando ao vivo…"),
    (Key::GoLiveStopping, "Encerrando a transmissão…"),
    (
        Key::GoLiveUploadWarning,
        "A transmissão precisa de cerca de {need} kb/s de upload, mais do que os \
         {usable} kb/s que deveria usar dos {capacity} kb/s ({margin}% livres para \
         picos e outros usos da rede). Desative um canal ou reduza a taxa de bits, ou \
         clique em Entrar ao vivo de novo para iniciar mesmo assim.",
    ),
    (
        Key::GoLiveTermsTitle,
        "Em várias plataformas ao mesmo tempo:",
    ),
    (Key::GoLiveTermsForbidden, "Proibido por {platforms}."),
    (
        Key::GoLiveTermsConditions,
        "Permitido sob condições por {platforms}.",
    ),
    (
        Key::GoLiveTermsUnknown,
        "Regra desconhecida para {platforms}.",
    ),
    (
        Key::GoLiveTermsMore,
        "Isso não impede nada. Os detalhes estão em Configurações > Destinos.",
    ),
    (Key::RecordLabel, "Gravar"),
    (Key::RecordStopLabel, "Parar"),
    (Key::RecordStopName, "Parar a gravação"),
    (Key::RecordStartingLabel, "Iniciando…"),
    (Key::RecordStoppingLabel, "Parando…"),
    (Key::RecordChecking, "Verificando o gravador…"),
    (Key::RecordStarting, "Iniciando a gravação…"),
    (Key::RecordStopping, "Parando a gravação…"),
    (Key::RecordStartHint, "Iniciar gravação ({shortcut})."),
    (Key::RecordStopHint, "Parar gravação ({shortcut})."),
    (Key::RecordPauseLabel, "Pausar"),
    (Key::RecordResumeLabel, "Retomar"),
    (Key::RecordPauseName, "Pausar gravação"),
    (Key::RecordResumeName, "Retomar gravação"),
    (
        Key::RecordPauseHint,
        "Pausar a gravação; ela continua no mesmo arquivo.",
    ),
    (
        Key::RecordResumeHint,
        "Retomar a gravação no mesmo arquivo.",
    ),
    (Key::RecordSaved, "Salvo: {file}"),
    (Key::RecordSavedLostOne, "Um quadro perdido em {file}"),
    (Key::RecordSavedLost, "{count} quadros perdidos em {file}"),
    (Key::RecordPaused, "Em pausa: {file}"),
    (Key::RecordRecordingTo, "Gravando em {file}"),
    (Key::RecordSaving, "Salvando {file}…"),
    (
        Key::RecordMissing,
        "A última gravação foi movida ou excluída.",
    ),
];
