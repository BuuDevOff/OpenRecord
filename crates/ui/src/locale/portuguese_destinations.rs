//! The Portuguese texts of `english_destinations.rs`.

use super::Key;

/// The keys of the Destinations page with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::DestNoServer, "Nenhum servidor definido"),
    (Key::DestAutomaticServer, "Automático ({url})"),
    (Key::DestAdd, "Adicionar um destino"),
    (
        Key::DestUnreadable,
        "Não foi possível ler seus destinos: {error}.",
    ),
    (Key::DestYours, "Seus destinos"),
    (
        Key::DestNone,
        "Nenhum destino ainda. Adicione um para cada plataforma ou servidor em que \
         você transmite; ele aparece aqui e como canal em Produção.",
    ),
    (Key::DestCount, "{count} configurados · {enabled} ativados"),
    (Key::DestEdit, "Editar"),
    (Key::DestEditName, "Editar {channel}"),
    (Key::DestRemove, "Remover"),
    (Key::DestRemoveName, "Remover {channel}"),
    (Key::DestKeep, "Manter"),
    (
        Key::DestRemoveQuestion,
        "Remover {channel} de {platform}? A chave salva também será excluída.",
    ),
    (Key::DestUnknownPlatform, "Plataforma desconhecida"),
    (
        Key::DestMemoryNote,
        "Os destinos e as chaves de transmissão são perdidos quando o Open Record é \
         fechado.",
    ),
    (
        Key::DestSavedNote,
        "Os destinos ficam salvos na sua pasta de configurações, e as chaves de \
         transmissão, no cofre de credenciais do sistema.",
    ),
    (
        Key::DestSaveGone,
        "Não foi possível salvar este destino: ele foi removido nesse meio-tempo.",
    ),
    (
        Key::DestNotSaved,
        "Não foi possível salvar este destino: {error}.",
    ),
    (
        Key::DestNoStorage,
        "O armazenamento de destinos não está disponível.",
    ),
    (
        Key::DestNotChanged,
        "Não foi possível alterar este destino: {error}.",
    ),
    (
        Key::DestNotRemoved,
        "Não foi possível remover este destino: {error}.",
    ),
    (Key::DestPasteKey, "Cole a chave de transmissão"),
    (
        Key::DestPasteStreamId,
        "Cole o ID da transmissão ou a chave",
    ),
    (Key::DestPasteToken, "Cole o token de acesso"),
    (Key::DestSearch, "Buscar plataformas"),
    (Key::DestChannelPlaceholder, "Nome exibido em Produção"),
    (Key::DestChannel, "Canal"),
    (Key::DestAddress, "Endereço do servidor"),
    (Key::DestPastePassphrase, "Cole a frase secreta"),
    (Key::DestSrtPassphrase, "Frase secreta SRT"),
    (Key::DestCancel, "Cancelar"),
    (
        Key::DestDimmed,
        "As plataformas esmaecidas pedem login na conta, não uma chave de transmissão, \
         por isso ainda não podem ser adicionadas.",
    ),
    (Key::DestPlatforms, "Plataformas"),
    (Key::DestPick, "Escolha sua plataforma."),
    (
        Key::DestSignInOnly,
        "Pede login na conta, não uma chave de transmissão, por isso ainda não pode \
         ser adicionada.",
    ),
    (Key::DestAllCategories, "Todas {count}"),
    (Key::DestCategories, "Categoria da plataforma"),
    (
        Key::DestNoPlatforms,
        "Nenhuma plataforma na lista ainda. Use um servidor personalizado.",
    ),
    (
        Key::DestNoMatch,
        "Nenhuma plataforma corresponde a “{query}”. Tente um servidor personalizado.",
    ),
    (
        Key::DestMatches,
        "{matched} de {total} plataformas correspondem a “{query}”.",
    ),
    (Key::DestKeyKept, "Deixe vazio para manter a chave salva."),
    (Key::DestNoKeySaved, "Nenhuma chave salva. Opcional."),
    (Key::DestOptional, "Opcional."),
    (
        Key::DestKeyHelp,
        "No seu painel de {platform}. Nunca é copiada para a área de transferência.",
    ),
    (
        Key::DestPassphraseRemoved,
        "A frase secreta salva será excluída quando você salvar. Se preferir, digite \
         outra para substituí-la.",
    ),
    (
        Key::DestPassphraseKept,
        "Deixe vazio para manter a frase secreta salva.",
    ),
    (
        Key::DestPassphraseHelp,
        "Só se o servidor usar criptografia. De {min} a {max} caracteres.",
    ),
    (
        Key::DestSignInNote,
        "{platform} pede login na conta, não uma chave de transmissão, por isso ainda \
         não dá para adicionar aqui.",
    ),
    (Key::DestPassphrase, "Frase secreta"),
    (
        Key::DestUrlHelp,
        "No seu painel de {platform}, sem a chave de transmissão.",
    ),
    (Key::DestUrlHelpCustom, "Sem a chave de transmissão."),
    (Key::DestAutomaticRegion, "Automático: {region}"),
    (Key::DestCustomAddress, "Endereço personalizado"),
    (Key::DestTypedBelow, "Digitado abaixo"),
    (Key::DestEditTitle, "Editar destino"),
    (Key::DestAddSummary, "Defina o canal, o servidor e a chave."),
    (
        Key::DestEditSummary,
        "Altere o canal, o servidor ou a chave.",
    ),
    (Key::DestBack, "Voltar às plataformas"),
    (Key::DestNew, "Novo destino"),
    (Key::DestForm, "Destino"),
    (Key::DestChannelHelp, "O nome exibido em Produção."),
    (Key::DestProtocol, "Protocolo"),
    (Key::DestServer, "Servidor"),
    (Key::DestGuide, "Abrir o guia da plataforma"),
    (Key::DestGuideOpens, "Abre {url} no seu navegador"),
    (Key::DestKeepPassphrase, "Manter frase secreta"),
    (Key::DestRemovePassphrase, "Remover frase secreta"),
    (Key::DestSaving, "Salvando…"),
    (Key::DestSave, "Salvar alterações"),
    (Key::DestPluginName, "Plugin"),
    (Key::DestPluginDetail, "Um plugin instalado"),
    (Key::DestPluginChoice, "Qual plugin"),
    (
        Key::DestPluginHelp,
        "Ele recebe a imagem e o som da sua transmissão, e nenhuma chave de \
         transmissão. Precisa estar ativado em Configurações > Plugins. Não recebe \
         nada enquanto a transmissão passa pelo seu relay.",
    ),
    (Key::DestPluginNone, "Escolha um plugin."),
    (
        Key::DestPluginNoneInstalled,
        "Nenhum plugin instalado pode receber sua transmissão. O Marketplace lista \
         plugins para instalar.",
    ),
    (
        Key::DestPluginMissing,
        "Não instalado ou sem permissão para receber sua transmissão",
    ),
    (
        Key::DestPluginTaken,
        "{channel} já usa este plugin, que aceita uma transmissão por vez.",
    ),
    (
        Key::DestAnyServer,
        "Qualquer servidor RTMP, RTMPS, SRT ou WHIP",
    ),
    (Key::DestRegionAccount, "Por conta"),
    (Key::DestRegionGlobal, "Global"),
    (Key::DestRegionStream, "Por transmissão"),
    (
        Key::DestSecretInUrl,
        "Coloque os segredos no campo da chave, não aqui.",
    ),
    (
        Key::DestSrtSecretInUrl,
        "Coloque a frase secreta no campo dela e o ID da transmissão no campo da \
         chave, não aqui.",
    ),
    (Key::DestKeyStream, "Chave de transmissão"),
    (Key::DestKeyStreamId, "ID da transmissão ou chave"),
    (Key::DestKeyToken, "Token de acesso"),
    (
        Key::DestKeyCleared,
        "A chave não foi salva e foi apagada. Cole de novo.",
    ),
    (
        Key::DestPassphraseCleared,
        "A frase secreta não foi salva e foi apagada. Cole de novo.",
    ),
    (Key::DestChannelEmpty, "Digite um nome de canal."),
    (Key::DestChannelTooLong, "Use no máximo {max} caracteres."),
    (
        Key::DestControlCharacters,
        "Remova os caracteres de controle.",
    ),
    (Key::DestTaken, "Já configurado para {platform}."),
    (
        Key::DestUrlEmpty,
        "Digite um endereço de servidor, como {example}.",
    ),
    (
        Key::DestTooLong,
        "Longo demais: use no máximo {max} caracteres.",
    ),
    (Key::DestSpaces, "Remova os espaços."),
    (
        Key::DestAscii,
        "Use apenas ASCII. Escreva nomes internacionais em punycode (xn--).",
    ),
    (Key::DestScheme, "Comece o endereço com {scheme}://."),
    (Key::DestWhipHttps, "WHIP exige https://."),
    (
        Key::DestSchemeOther,
        "Começa com {written}://. Escolha {protocol} ou use {scheme}://.",
    ),
    (
        Key::DestSchemeWrong,
        "Endereços {protocol} começam com {scheme}://.",
    ),
    (
        Key::DestIpv6Open,
        "Feche o endereço IPv6 com ], como [2001:db8::1].",
    ),
    (
        Key::DestIpv6,
        "Escreva o endereço IPv6 assim: [2001:db8::1].",
    ),
    (Key::DestPort, "Use uma porta entre 1 e 65535."),
    (
        Key::DestHostMissing,
        "Adicione o nome do servidor depois de {scheme}://.",
    ),
    (
        Key::DestHost,
        "Use apenas letras, números, pontos, hifens e sublinhados no nome do servidor.",
    ),
    (Key::DestSrtPort, "SRT exige uma porta, como {example}."),
    (
        Key::DestPathMissing,
        "Adicione o caminho depois do nome do servidor, como {example}.",
    ),
    (
        Key::DestPassphraseEmpty,
        "Digite uma frase secreta ou deixe o campo vazio.",
    ),
    (
        Key::DestPassphraseLength,
        "Use de {min} a {max} caracteres.",
    ),
    (Key::DestKeyMissing, "Cole sua chave de transmissão."),
    (
        Key::DestStreamIdMissing,
        "Cole o ID da transmissão ou a chave.",
    ),
    (Key::DestTokenMissing, "Cole seu token de acesso."),
    (
        Key::DestKeySpaces,
        "Remova os espaços. Cole apenas a chave.",
    ),
    (
        Key::DestStreamIdSpaces,
        "Remova os espaços. Cole apenas o ID ou a chave.",
    ),
    (
        Key::DestTokenSpaces,
        "Remova os espaços. Cole apenas o token.",
    ),
    (Key::DestTitlePlaceholder, "O título da plataforma"),
    (Key::DestStreamTitle, "Título da transmissão"),
    (
        Key::DestCategoryPlaceholder,
        "O identificador da plataforma",
    ),
    (Key::DestCategory, "Categoria"),
    (
        Key::DestCustomNoTitle,
        "Um servidor personalizado não tem título para definir.",
    ),
    (
        Key::DestTitleApi,
        "Definido em {platform} quando você entra ao vivo, depois que {platform} \
         estiver com a conta conectada em Configurações > Contas. Se ficar vazio, \
         {platform} mantém o título que já tem.",
    ),
    (
        Key::DestTitleNoApi,
        "O Open Record não encontrou uma API oficial que defina o título em \
         {platform}: defina-o em {platform}.",
    ),
    (
        Key::DestTitleApiUnused,
        "O Open Record não pode usar a API oficial de {platform} para títulos: \
         defina-o em {platform}.",
    ),
    (
        Key::DestTermsAllowed,
        "Transmitir em outro lugar ao mesmo tempo: {platform} permite.",
    ),
    (
        Key::DestTermsConditions,
        "Transmitir em outro lugar ao mesmo tempo: {platform} permite sob condições.",
    ),
    (
        Key::DestTermsForbidden,
        "Transmitir em outro lugar ao mesmo tempo: {platform} proíbe.",
    ),
    (
        Key::DestTermsUnknown,
        "Transmitir em outro lugar ao mesmo tempo: o Open Record não encontrou nenhuma \
         regra de {platform}. Confira os termos.",
    ),
    (
        Key::DestTermsSource,
        "Lido em {date}; os termos podem mudar: {source}",
    ),
    (
        Key::DestTermsTwitch,
        "O público da Twitch deve receber pelo menos a mesma qualidade e atenção que \
         os outros, nada pode mandá-lo para a outra transmissão, e nenhuma ferramenta \
         pode mostrar o chat das outras plataformas na transmissão da Twitch. Um \
         acordo de exclusividade com a Twitch vem em primeiro lugar.",
    ),
    (
        Key::DestTermsYoutube,
        "A ajuda do YouTube explica como enviar a mesma transmissão para várias \
         plataformas ao mesmo tempo.",
    ),
    (
        Key::DestTermsKick,
        "No Kick Partner Program, ative a opção de multistreaming do Kick enquanto \
         você também transmite para uma plataforma assistida principalmente no \
         computador, como Twitch ou YouTube: o Kick passa a pagar uma taxa menor. O \
         Clipping Program não permite isso de forma alguma.",
    ),
    (
        Key::DestTermsTiktok,
        "As páginas do TikTok consultadas não trazem regra para uma LIVE comum. Elas \
         proíbem QR codes e informações de outras plataformas na tela, e a política do \
         TikTok Shop para a Tailândia proíbe transmitir em outro lugar durante uma \
         LIVE do Shop.",
    ),
    (
        Key::DestTermsInstagram,
        "O Instagram diz que um programa de transmissão pode enviar para ele e para \
         outras plataformas.",
    ),
    (
        Key::DestTermsFacebook,
        "As regras do Facebook Live, a ajuda sobre programas de transmissão e as \
         políticas para desenvolvedores não falam disso.",
    ),
    (
        Key::DestTermsX,
        "A ajuda do X diz que um serviço de multistreaming pode enviar uma mesma \
         transmissão para o X e para outras plataformas.",
    ),
    (
        Key::DestTermsLinkedin,
        "A ajuda do LinkedIn diz que algumas ferramentas de transmissão enviam para o \
         LinkedIn e para outra plataforma ao mesmo tempo.",
    ),
    (
        Key::DestTermsSteam,
        "A Steam diz que uma transmissão não precisa ser exclusiva dela.",
    ),
    (
        Key::DestTermsVimeo,
        "A ajuda do Vimeo explica como enviar um evento para outras plataformas ao \
         mesmo tempo.",
    ),
    (
        Key::DestTermsDailymotion,
        "A ajuda do Dailymotion explica como transmitir para ele e para outras \
         plataformas ao mesmo tempo.",
    ),
    (
        Key::DestTermsMixcloud,
        "O blog do Mixcloud só fala da própria prévia sem som na Twitch e no Facebook, \
         não da transmissão completa enviada para outro lugar.",
    ),
    (
        Key::DestTermsTelegram,
        "Os termos do Telegram e a página sobre transmissões ao vivo não falam disso.",
    ),
    (
        Key::DestTermsHuya,
        "O contrato da Huya para streamers não fala disso. As outras regras não foram \
         lidas, e um contrato com a Huya ou com uma guilda pode falar.",
    ),
    (
        Key::DestTermsDouyu,
        "Sem consentimento por escrito, o contrato de transmissão da Douyu proíbe \
         enviar a transmissão para uma plataforma concorrente, como Huya, Douyin, \
         Kuaishou ou Twitch.",
    ),
    (
        Key::DestTermsWeibo,
        "O contrato de serviço do Weibo e a página da API de transmissão ao vivo não \
         falam disso. O contrato para transmissões ao vivo não foi encontrado.",
    ),
    (
        Key::DestTermsNiconico,
        "O programa da própria plataforma, N Air, envia uma transmissão para vários \
         serviços ao mesmo tempo.",
    ),
    (
        Key::DestTermsOk,
        "O blog do Odnoklassniki explica como enviar as transmissões dele para outras \
         plataformas ao mesmo tempo.",
    ),
    (
        Key::DestTermsRestream,
        "Os termos do Restream não falam de transmitir em paralelo a ele. Cada \
         plataforma para a qual ele retransmite mantém a própria regra.",
    ),
    (
        Key::DestTermsCloudflare,
        "O próprio Cloudflare Stream pode retransmitir para outras plataformas.",
    ),
    (
        Key::DestTermsOwncast,
        "O servidor é seu, e o guia do Owncast indica uma forma de transmitir para \
         vários lugares ao mesmo tempo.",
    ),
    (Key::DestTitle, "Título"),
    (Key::DestTitleHelp, "Até {max} caracteres, em uma linha."),
    (
        Key::DestCategoryTwitch,
        "O número de uma categoria da Twitch (o ID do jogo).",
    ),
    (
        Key::DestCategoryYoutube,
        "O número de uma categoria de vídeo do YouTube (o ID da categoria).",
    ),
    (
        Key::DestCategoryKick,
        "O número de uma categoria do Kick (o ID da categoria).",
    ),
    (
        Key::DestCategoryX,
        "O identificador de uma categoria ao vivo do X, como gaming.",
    ),
    (
        Key::DestCategoryNotANumber,
        "A categoria é o número que a plataforma dá a ela.",
    ),
    (
        Key::DestTitleBothNeeded,
        "Esta plataforma exige título e categoria juntos.",
    ),
    (
        Key::DestTitlePlatformMax,
        "Esta plataforma aceita um título de até {max} caracteres.",
    ),
    (
        Key::DestTitleRefuses,
        "Esta plataforma recusa {characters} em um título.",
    ),
    (
        Key::DestTitleTooLong,
        "o título tem mais de {max} caracteres",
    ),
    (
        Key::DestCategoryTooLong,
        "a categoria tem mais de {max} caracteres",
    ),
    (
        Key::DestTitleControl,
        "o título deve ter uma única linha, sem caracteres de controle",
    ),
    (
        Key::DestCategoryControl,
        "a categoria é um identificador, sem espaços nem caracteres de controle",
    ),
    (Key::DestAutomatic, "Automático"),
    (Key::DestCanvasNumber, "Tela {number}"),
    (Key::DestAutomaticCanvas, "Automático: {canvas}"),
    (Key::DestCanvasOff, "{canvas} (desativada)"),
    (Key::DestCanvasGone, "Tela removida"),
    (
        Key::DestBitrateHelpLimit,
        "kbit/s. Vazio usa o máximo documentado por {platform}, {max} kbit/s, ou \
         menos: os destinos de uma mesma tela compartilham o codificador dela, na \
         menor taxa de bits que todos aceitam. Uma escolha feita aqui pode custar mais \
         um codificador a este computador.",
    ),
    (
        Key::DestBitrateHelp,
        "kbit/s. Vazio deixa o Open Record escolher: os destinos de uma mesma tela \
         compartilham o codificador dela, na menor taxa de bits que todos aceitam. Uma \
         escolha feita aqui pode custar mais um codificador a este computador.",
    ),
    (
        Key::DestBitrateWhole,
        "Digite a taxa de bits em kbit/s inteiros ou deixe vazio.",
    ),
    (Key::DestBitrateTooLarge, "A taxa de bits é alta demais."),
    (Key::DestProgramBitrate, "a taxa de bits do programa"),
    (Key::DestAtMost, "no máximo {kbps} kbit/s"),
    (Key::DestProgramCodec, "o codec do programa"),
    (
        Key::DestStreamsDisplay,
        "Transmite o monitor principal, {video} em {codec}: o codificador por software \
         deste computador não desenha as telas.",
    ),
    (
        Key::DestStreamsCanvas,
        "Transmite {canvas} em {width}x{height}, {fps} fps, {video} em {codec}, \
         {audio}.",
    ),
    (
        Key::DestStreamsSmaller,
        "Transmite {canvas} em tamanho reduzido pelo codificador por software deste \
         computador (640x360 para uma tela de 1920x1080, 30 fps no máximo), {video} em \
         {codec}, {audio}.",
    ),
    (Key::DestRoutedSound, "o som do roteamento"),
    (Key::DestSoundAt, "som a {kbps} kbit/s em {channels}"),
    (Key::DestFrameRate, "Taxa de quadros"),
    (Key::DestAudioBitrate, "Taxa de bits do áudio (kbit/s)"),
    (Key::DestAudioChannels, "Canais de áudio"),
    (
        Key::DestLowerRate,
        "{platform} aceita no máximo {max} quadros por segundo, então são transmitidos \
         {max}.",
    ),
    (Key::DestCanvas, "Tela"),
    (Key::DestVideoCodec, "Codec de vídeo"),
    (Key::DestStream, "Transmissão"),
    (Key::DestVideoBitrate, "Taxa de bits do vídeo"),
    (
        Key::DestLandscapeOnly,
        "{platform} documenta apenas vídeo na horizontal.",
    ),
    (
        Key::DestLargerThanDocumented,
        "{platform} documenta até {limit}; esta tela tem {size}.",
    ),
    (Key::DestWhyGone, "o destino não existe mais"),
    (Key::DestWhyPlatform, "a plataforma não está no catálogo"),
    (Key::DestWhyChannel, "o nome do canal não é permitido"),
    (
        Key::DestWhyProtocol,
        "{platform} não documenta recepção por {protocol}",
    ),
    (Key::DestWhyUrl, "o endereço do servidor não é válido"),
    (
        Key::DestWhyUrlNeeded,
        "esta plataforma fornece a URL do servidor por conta, transmissão ou evento: \
         copie da plataforma e cole aqui",
    ),
    (Key::DestWhyKey, "a chave de transmissão não é válida"),
    (Key::DestWhyPassphrase, "a frase secreta SRT não é válida"),
    (
        Key::DestWhyPassphraseSrt,
        "só um destino SRT aceita frase secreta",
    ),
    (
        Key::DestWhyOauth,
        "esta plataforma exige login na conta, o que ainda não está disponível",
    ),
    (
        Key::DestWhyNoKey,
        "nenhuma chave de transmissão está salva para este destino",
    ),
    (Key::DestWhyStorage, "falha no armazenamento: {error}"),
    (
        Key::DestWhyNoEncoder,
        "nenhum codificador deste computador gera vídeo para transmissão",
    ),
    (
        Key::DestWhyNoCodec,
        "nenhum codificador deste computador gera {codec}; escolha outro codec",
    ),
    (
        Key::DestWhyTooLarge,
        "nenhum codificador {codec} deste computador aceita {size}; escolha uma tela \
         menor",
    ),
    (
        Key::DestWhyTooFast,
        "nenhum codificador {codec} deste computador aceita {fps} quadros por segundo \
         neste tamanho; escolha uma taxa menor",
    ),
    (Key::DestWhyVideo, "vídeo"),
    (
        Key::DestWhyCanvasMissing,
        "a tela escolhida não existe mais; escolha outra",
    ),
    (
        Key::DestWhyCanvasOff,
        "a tela {name} está desativada; ative-a em Configurações > Vídeo ou escolha outra",
    ),
    (
        Key::DestWhyCodec,
        "{platform} aceita apenas H.264; {codec} só vai para um servidor personalizado",
    ),
    (
        Key::DestWhyBitrateRange,
        "a taxa de bits do vídeo deve ser de {min} a {max} kbit/s",
    ),
    (
        Key::DestWhyBitratePlatform,
        "{platform} aceita no máximo {max} kbit/s de vídeo",
    ),
    (
        Key::DestWhyRateRange,
        "a taxa de quadros deve ser de 1 a {max} quadros por segundo",
    ),
    (
        Key::DestWhyRatePlatform,
        "{platform} aceita no máximo {max} quadros por segundo",
    ),
    (
        Key::DestWhyRateCanvas,
        "a tela {name} desenha {fps} quadros por segundo; escolha essa taxa ou uma \
         menor",
    ),
    (
        Key::DestWhyAudioBitrate,
        "a taxa de bits do áudio deve ser 64, 96, 128, 160, 192, 256 ou 320 kbit/s",
    ),
];
