//! The Portuguese texts of `english_refusals.rs`.

use super::Key;

/// The keys of those refusals with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::RefusedItemFlattened,
        "Este item foi achatado até sumir.",
    ),
    (
        Key::RefusedItemCut,
        "Este item foi cortado por excesso de cenas aninhadas.",
    ),
    (
        Key::RefusedItemHidden,
        "A fonte está oculta: o efeito dela não pode ser executado.",
    ),
    (
        Key::RefusedAlertsNotDrawn,
        "Não foi possível desenhar o widget de alertas.",
    ),
    (
        Key::RefusedAlertsRange,
        "As configurações do widget de alertas estão fora dos limites.",
    ),
    (
        Key::RefusedAlertsNoFont,
        "Não há nenhuma fonte de texto instalada para desenhar o widget de alertas.",
    ),
    (
        Key::RefusedChatRange,
        "As configurações do widget de chat estão fora dos limites.",
    ),
    (
        Key::RefusedChatNoFont,
        "Não há nenhuma fonte de texto instalada para desenhar o widget de chat.",
    ),
    (
        Key::RefusedTextNotDrawn,
        "Não foi possível desenhar o texto.",
    ),
    (
        Key::RefusedTextNoFont,
        "Não há nenhuma fonte de texto instalada para desenhar texto.",
    ),
    (
        Key::RefusedTextTooLarge,
        "O texto é grande demais para ser desenhado: no máximo {side} pixels de lado e \
         {area} megapixels.",
    ),
    (
        Key::RefusedPlaylistNone,
        "Nenhum dos vídeos da playlist pode ser reproduzido. {reason}",
    ),
    (
        Key::RefusedSlideImage,
        "Imagem {number} de {total}: {reason}",
    ),
    (
        Key::RefusedNoVideoHere,
        "Arquivos de vídeo ainda não podem ser lidos neste sistema.",
    ),
    (
        Key::RefusedSwitchNotSaved,
        "A escolha não foi salva ({reason}).",
    ),
    (
        Key::RefusedSetupNotFinished,
        "O Windows não conseguiu concluir {action} da câmera.",
    ),
    (Key::RefusedSetupInstalling, "a instalação"),
    (Key::RefusedSetupRemoving, "a remoção"),
    (
        Key::RefusedOwnEncoder,
        "Gravando em um codificador próprio.",
    ),
    (
        Key::RefusedOwnEncoderWhy,
        "Gravando em um codificador próprio: {reason}.",
    ),
    (
        Key::RefusedOwnPicture,
        "a gravação usa uma imagem diferente da transmissão",
    ),
    (
        Key::RefusedOwnCodec,
        "a gravação usa um codec diferente da transmissão",
    ),
    (
        Key::RefusedOwnSize,
        "a gravação usa um tamanho diferente da transmissão",
    ),
    (
        Key::RefusedOwnRate,
        "a gravação usa uma taxa de quadros diferente da transmissão",
    ),
    (
        Key::RefusedOwnContainer,
        "o tipo de arquivo da gravação não comporta o vídeo da transmissão",
    ),
    (
        Key::RefusedOwnFixedRate,
        "o codificador da transmissão não pode mudar de taxa enquanto está em uso",
    ),
    (
        Key::RefusedDelayNotHere,
        "O Atraso instantâneo não funciona nesta versão",
    ),
    (
        Key::RefusedDelayAsk,
        "isso reduz muito o atraso: é preciso confirmar",
    ),
    (
        Key::RefusedStreamSettings,
        "configurações de transmissão diferentes demais ao mesmo tempo; use as mesmas \
         em alguns canais",
    ),
    (
        Key::RefusedRelayUrl,
        "o endereço do relay é inválido: {reason}",
    ),
    (
        Key::RefusedRelayKey,
        "chave de transmissão do relay inválida: {reason}",
    ),
    (Key::RefusedRelayNone, "nenhum relay definido"),
    (
        Key::RefusedRelayTaken,
        "um canal usa o identificador reservado à chave do relay; remova-o primeiro",
    ),
    (
        Key::RefusedUploadRange,
        "o upload deve ser de 1 a {max} kb/s",
    ),
    (Key::RefusedUrlTooLong, "a URL tem mais de 2048 bytes"),
    (Key::RefusedUrlAscii, "a URL contém caracteres não ASCII"),
    (Key::RefusedUrlSpaces, "a URL contém espaços"),
    (
        Key::RefusedUrlControl,
        "a URL contém um caractere de controle",
    ),
    (
        Key::RefusedUrlNoScheme,
        "a URL não começa com um protocolo como rtmps://",
    ),
    (
        Key::RefusedUrlScheme,
        "a URL deve começar com {scheme}:// para este protocolo",
    ),
    (
        Key::RefusedUrlWhip,
        "uma URL WHIP deve usar https, ou http somente para este computador",
    ),
    (Key::RefusedUrlNoHost, "a URL não tem nome de servidor"),
    (
        Key::RefusedUrlHost,
        "o servidor da URL não é um nome ou endereço válido",
    ),
    (
        Key::RefusedUrlPort,
        "a porta da URL não é um número de 1 a 65535",
    ),
    (
        Key::RefusedUrlUser,
        "a URL contém nome de usuário ou senha; coloque as credenciais no campo da \
         chave de transmissão",
    ),
    (Key::RefusedUrlFragment, "a URL contém um fragmento #"),
    (
        Key::RefusedUrlSecret,
        "a URL SRT contém uma frase secreta ou um streamid; coloque a frase secreta no \
         campo dela e o ID da transmissão no campo da chave de transmissão",
    ),
    (Key::RefusedKeyEmpty, "a chave de transmissão está vazia"),
    (
        Key::RefusedKeyTooLong,
        "a chave de transmissão tem mais de 1024 bytes",
    ),
    (
        Key::RefusedKeySpaces,
        "a chave de transmissão contém espaços",
    ),
    (
        Key::RefusedKeyControl,
        "a chave de transmissão contém um caractere de controle",
    ),
    (Key::RefusedNodeInput, "entrada {id}"),
    (Key::RefusedNodeTrack, "faixa {id}"),
    (Key::RefusedNodeProcessor, "processador {id}"),
    (Key::RefusedNodeConnection, "ligação {id}"),
    (Key::RefusedNodeGroup, "grupo {id}"),
    (Key::RefusedNodePreset, "predefinição {id}"),
    (Key::RefusedNodeEffectPreset, "predefinição de efeitos {id}"),
    (Key::RefusedWhatTracks, "faixas"),
    (Key::RefusedWhatInputs, "entradas"),
    (Key::RefusedWhatNodes, "nós"),
    (Key::RefusedWhatConnections, "ligações"),
    (Key::RefusedWhatMixes, "mixagens de destino"),
    (Key::RefusedWhatGroups, "grupos"),
    (Key::RefusedWhatMetadata, "entradas de metadados"),
    (Key::RefusedWhatChains, "cadeias de efeitos"),
    (Key::RefusedRouteRecording, "gravação"),
    (Key::RefusedRouteStreaming, "transmissão"),
    (Key::RefusedRouteMonitoring, "monitoramento"),
    (Key::RefusedOutputRecorded, "faixa gravada {id}"),
    (Key::RefusedOutputStreaming, "a mixagem da transmissão"),
    (Key::RefusedOutputVod, "a faixa de VOD"),
    (Key::RefusedOutputDestination, "a mixagem do destino {id}"),
    (Key::RefusedIdInUse, "o identificador {id} já está em uso"),
    (
        Key::RefusedIndexPastEnd,
        "o índice {index} passa do fim ({len})",
    ),
    (
        Key::RefusedWrongEffect,
        "o efeito {number} é do tipo {found}, não {expected}",
    ),
    (
        Key::RefusedSendLevel,
        "o nível de {link} deve ir do silêncio a +24 dB",
    ),
    (Key::RefusedLimitReached, "o limite é de {most} {what}"),
    (
        Key::RefusedPasteLimit,
        "colar ultrapassaria o limite de {most} {what}",
    ),
    (
        Key::RefusedNameRules,
        "um nome tem de 1 a {max} caracteres e nenhum caractere de controle",
    ),
    (
        Key::RefusedNoRoom,
        "o roteamento não tem espaço para mais uma entrada ou saída",
    ),
    (Key::RefusedAlreadyCaptured, "{name} já captura isto"),
    (
        Key::RefusedNoFactoryPreset,
        "a predefinição de efeitos de fábrica {number} não existe",
    ),
    (
        Key::RefusedEffectPresetLimit,
        "são permitidas no máximo {max} predefinições de efeitos",
    ),
    (
        Key::RefusedNoEffectToSave,
        "{node} não tem efeito para salvar",
    ),
    (
        Key::RefusedTrimRange,
        "o ganho de entrada de {node} deve ir do silêncio a +24 dB",
    ),
    (
        Key::RefusedSyncRange,
        "o ajuste de sincronia de {node} deve ser de 0 a 1000 ms",
    ),
    (
        Key::RefusedLinkGainRange,
        "o ganho da ligação de {from} para {to} deve ir do silêncio a +24 dB",
    ),
    (Key::RefusedNoLink, "nenhuma ligação de {from} para {to}"),
    (Key::RefusedNothingToUndo, "nada para desfazer"),
    (Key::RefusedNothingToRedo, "nada para refazer"),
    (
        Key::RefusedIdTwice,
        "o identificador {id} é usado mais de uma vez",
    ),
    (
        Key::RefusedIdCounter,
        "o contador de identificadores ({next}) não está acima do identificador {used}",
    ),
    (Key::RefusedOverLimit, "{count} {what}, o limite é de {max}"),
    (Key::RefusedInvalidName, "{subject} tem um nome inválido"),
    (
        Key::RefusedGainOutside,
        "{subject} tem um ganho fora de 0..={max}",
    ),
    (
        Key::RefusedPanOutside,
        "{subject}: o pan está fora de -1..=1",
    ),
    (
        Key::RefusedTrimOutside,
        "{subject}: o ganho de entrada não está entre o silêncio e +24 dB",
    ),
    (
        Key::RefusedSyncOutside,
        "{subject}: o ajuste de sincronia passa de um segundo",
    ),
    (
        Key::RefusedMetadataInvalid,
        "{subject}: uma chave ou um valor de metadados é inválido",
    ),
    (
        Key::RefusedBalanceOutside,
        "{subject}: o balanço está fora de -1..=1",
    ),
    (
        Key::RefusedBalanceStereo,
        "{subject}: o balanço exige uma entrada estéreo",
    ),
    (
        Key::RefusedKeyNodeMissing,
        "{subject}: aciona um nó que não existe",
    ),
    (
        Key::RefusedKeyOfKey,
        "{subject}: uma entrada de sidechain não pode acionar outra entrada de \
         sidechain",
    ),
    (
        Key::RefusedKeyTwice,
        "{subject}: outra entrada de sidechain aciona o mesmo nó",
    ),
    (
        Key::RefusedLinkIntoInput,
        "{link}: uma entrada não pode receber ligação",
    ),
    (
        Key::RefusedLinkFromKey,
        "{link}: uma entrada de sidechain não alimenta nenhum nó",
    ),
    (
        Key::RefusedLinkToItself,
        "{link}: um nó não pode alimentar a si mesmo",
    ),
    (
        Key::RefusedLinkMissingNode,
        "{link} aponta para {node}, que não existe",
    ),
    (
        Key::RefusedLinkTwice,
        "{link} liga os mesmos nós que {other}",
    ),
    (Key::RefusedLoop, "loop de realimentação: {path}"),
    (
        Key::RefusedChannelOutside,
        "{subject}: a rota {index} usa um canal que não existe nos layouts",
    ),
    (Key::RefusedNoRecordedTrack, "nenhuma faixa é gravada"),
    (
        Key::RefusedDefaultTrack,
        "a faixa de reprodução padrão deve ser uma das faixas gravadas",
    ),
    (
        Key::RefusedRouteNoTrack,
        "a rota de {route} aponta para a faixa {id}, que não existe",
    ),
    (Key::RefusedTrackTwice, "a faixa {id} é gravada duas vezes"),
    (
        Key::RefusedRouteNoBus,
        "a rota de {route} aponta para {bus}, que não existe",
    ),
    (
        Key::RefusedNotMonitorBus,
        "{bus} não é um bus de monitoramento",
    ),
    (
        Key::RefusedNotDeviceOutput,
        "{bus} não é uma saída de dispositivo",
    ),
    (Key::RefusedTwoMasters, "há mais de um bus Master"),
    (
        Key::RefusedMixNoInput,
        "a mixagem do destino {id} aponta para {node}, que não existe",
    ),
    (
        Key::RefusedTwoMixes,
        "o destino {id} tem mais de uma mixagem",
    ),
    (
        Key::RefusedMonitorFeeds,
        "{bus} é um bus de monitoramento e alimenta {output}",
    ),
    (
        Key::RefusedLayoutNoNode,
        "o layout do editor aponta para {node}, que não existe",
    ),
    (
        Key::RefusedChainNoNode,
        "há uma cadeia de efeitos em {node}, que não existe",
    ),
    (
        Key::RefusedEffectAt,
        "efeitos de {node}, efeito {number}: {error}",
    ),
    (Key::RefusedEffectsOf, "efeitos de {node}: {error}"),
    (
        Key::RefusedLayoutNotEncoded,
        "a faixa {id} está em {layout}, que {codec} não consegue codificar",
    ),
    (
        Key::RefusedBitrateNotEncoded,
        "a faixa {id} é gravada a {kbps} kbit/s, taxa que {codec} não aceita em \
         {layout}",
    ),
    (Key::RefusedLayoutStereo, "estéreo"),
    (
        Key::RefusedNoDefaultOutput,
        "nenhum dispositivo de reprodução de áudio padrão",
    ),
    (
        Key::RefusedNoDefaultInput,
        "nenhum dispositivo de captura de áudio padrão",
    ),
    (
        Key::RefusedNotAnOutput,
        "este dispositivo de áudio é uma entrada, não uma saída",
    ),
    (
        Key::RefusedNotAnInput,
        "este dispositivo de áudio é uma saída, não uma entrada",
    ),
    (
        Key::RefusedDeviceDisabled,
        "o dispositivo de áudio está desativado",
    ),
    (
        Key::RefusedDeviceNotPresent,
        "o dispositivo de áudio não está presente",
    ),
    (
        Key::RefusedDeviceUnplugged,
        "o dispositivo de áudio está desconectado",
    ),
    (
        Key::RefusedAudioBackend,
        "o sistema de áudio {backend} falhou: {error}",
    ),
    (Key::RefusedMixPlan, "plano de mixagem inválido: {error}"),
    (Key::RefusedNoTap, "ponto de escuta {number} desconhecido"),
    (
        Key::RefusedTapLimit,
        "pontos de escuta demais (no máximo {max})",
    ),
    (
        Key::RefusedBufferShort,
        "{frames} amostras é menos do que este dispositivo permite (no mínimo {min} \
         amostras)",
    ),
    (
        Key::RefusedBufferLong,
        "{frames} amostras é mais do que este dispositivo permite (no máximo {max} \
         amostras)",
    ),
    (
        Key::RefusedBufferStep,
        "este dispositivo aceita buffers de {min} amostras, mais incrementos de \
         {step}; {frames} amostras não é um desses valores, o mais próximo é {nearest}",
    ),
    (
        Key::RefusedBufferLatency,
        "um buffer de entrada de {period} é maior que a latência de {latency} do motor \
         de áudio; o mixer tocaria silêncio no lugar desta entrada",
    ),
    (Key::RefusedAtCapture, "captura: {error}"),
    (Key::RefusedAtEncoder, "codificador: {error}"),
    (Key::RefusedAtFile, "gravação do arquivo: {error}"),
    (Key::RefusedAtThread, "thread de processamento: {error}"),
    (Key::RefusedAtSound, "áudio: {error}"),
    (Key::RefusedAtPause, "pausa: {error}"),
    (
        Key::RefusedBadPlan,
        "configurações de gravação inválidas: {error}",
    ),
    (Key::RefusedCapturePermission, "permissão negada: {what}"),
    (
        Key::RefusedCaptureWindowRefused,
        "o sistema se recusa a capturar esta janela",
    ),
    (
        Key::RefusedCaptureConfig,
        "configuração de captura não compatível: {error}",
    ),
    (
        Key::RefusedCaptureInit,
        "não foi possível iniciar a captura: {error}",
    ),
    (
        Key::RefusedCaptureLost,
        "o dispositivo foi perdido, mas pode voltar",
    ),
    (Key::RefusedCaptureLostForGood, "o dispositivo foi perdido"),
    (Key::RefusedSourceClosed, "fonte fechada"),
    (
        Key::RefusedBackendFailed,
        "o módulo {backend} falhou: {error}",
    ),
    (
        Key::RefusedEncoderConfig,
        "configuração de codificador não compatível: {error}",
    ),
    (
        Key::RefusedEncoderInit,
        "não foi possível iniciar o codificador: {error}",
    ),
    (Key::RefusedEncoderLost, "dispositivo perdido"),
    (Key::RefusedEncoderFrame, "quadro inválido: {error}"),
    (Key::RefusedEncoderBusy, "codificador ocupado"),
    (Key::RefusedFileUnsupported, "não compatível: {error}"),
    (Key::RefusedFilePacket, "pacote inválido: {error}"),
    (Key::RefusedFileState, "estado inválido: {error}"),
    (Key::RefusedFileIo, "erro de leitura ou gravação: {error}"),
    (
        Key::RefusedStingerRate,
        "um stinger é reproduzido entre {min} e {max} quadros por segundo",
    ),
    (
        Key::RefusedDefectIndex,
        "o índice de fragmentos está malformado",
    ),
];
