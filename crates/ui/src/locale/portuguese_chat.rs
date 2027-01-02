//! The Portuguese texts of `english_chat.rs`.

use super::Key;

/// The keys of the chat panel and the chat widget with their Portuguese
/// text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ChatTitleGlobal, "Chat global"),
    (Key::ChatTitleProvider, "Chat {provider}"),
    (Key::ChatHide, "Ocultar o chat"),
    (Key::ChatPin, "Fixar o chat"),
    (Key::ChatUnpin, "Desafixar o chat"),
    (
        Key::ChatPinned,
        "Fixado: o chat continua aberto quando outro painel é aberto.",
    ),
    (Key::ChatNotConnected, "Nenhum chat conectado"),
    (
        Key::ChatNotConnectedBody,
        "Ative um destino da Twitch, do YouTube ou da Kick nas configurações e abra o \
         chat de novo.",
    ),
    (Key::ChatNoMessages, "Nenhuma mensagem ainda"),
    (
        Key::ChatNoMessagesBody,
        "As novas mensagens aparecem embaixo.",
    ),
    (
        Key::ChatNoMatch,
        "Nenhuma mensagem corresponde aos filtros.",
    ),
    (Key::ChatRemoved, "Mensagem removida."),
    (
        Key::ChatShowingLast,
        "Mostrando as últimas {count} mensagens.",
    ),
    (
        Key::ChatChannelsJoined,
        "{joined} de {total} chats conectados.",
    ),
    (
        Key::ChatFailed,
        "{channel}: {reason} Clique em Tentar de novo.",
    ),
    (
        Key::ChatBadChannel,
        "{channel}: este nome de canal não é válido para esta plataforma. Corrija em \
         Configurações > Destinos e clique em Tentar de novo.",
    ),
    (
        Key::ChatSignedOut,
        "{channel}: o login desta conta não funciona mais, então dá para ler este \
         chat, mas não escrever nele. Entre de novo em Configurações > Contas e clique \
         em Tentar de novo.",
    ),
    (Key::ChatTryAgain, "Tentar de novo"),
    (
        Key::ChatReconnecting,
        "{channel}: sem conexão, o Open Record continua tentando. {reason}",
    ),
    (
        Key::ChatSignInToUse,
        "{channel}: entre em Configurações > Contas para usar este chat e clique em \
         Tentar de novo.",
    ),
    (
        Key::ChatNotSent,
        "{channel}: sua última mensagem não foi enviada. {reason}",
    ),
    (
        Key::ChatWriteOnly,
        "{channel}: o Open Record pode escrever neste chat, mas a plataforma não \
         permite que ele o leia.",
    ),
    (
        Key::ChatNotLive,
        "{channel}: este chat abre junto com a transmissão ao vivo.",
    ),
    (Key::ChatNewMessages, "Novas mensagens: {count}"),
    (Key::ChatBadgeBroadcaster, "Streamer"),
    (Key::ChatBadgeModerator, "Moderador"),
    (Key::ChatBadgeVip, "VIP"),
    (Key::ChatBadgeSubscriber, "Inscrito"),
    (Key::ChatBadgeVerified, "Verificado"),
    (Key::ChatAllPlatforms, "Todas as plataformas"),
    (Key::ChatSearch, "Pesquisar mensagens"),
    (Key::ChatUser, "Filtrar por usuário"),
    (Key::ChatLinksAny, "Todas as mensagens"),
    (Key::ChatLinksOnly, "Com links"),
    (Key::ChatLinksNone, "Sem links"),
    (Key::ChatEmotePictures, "Imagens dos emotes"),
    (Key::ChatAvatars, "Fotos de perfil"),
    (
        Key::ChatPicturesNote,
        "Quando ativadas, as imagens são carregadas dos servidores da plataforma.",
    ),
    (Key::ChatAll, "Tudo"),
    (Key::ChatSearchOpen, "Pesquisar e filtrar"),
    (
        Key::ChatSearchActive,
        "Pesquisar e filtrar: há um filtro ativo",
    ),
    (Key::ChatOptions, "Imagens"),
    (Key::ChatLinks, "Links"),
    (Key::ChatClearFilters, "Limpar os filtros"),
    (Key::ChatOpenDestinations, "Abrir Destinos"),
    (Key::ChatCount, "{count} / {max}"),
    (Key::ChatEmoji, "Emoji"),
    (Key::ChatEmojiSearch, "Pesquisar emoji"),
    (Key::ChatEmojiNone, "Nenhum emoji encontrado."),
    (Key::ChatEmojiFound, "Resultados"),
    (Key::ChatEmojiRecent, "Recentes"),
    (Key::ChatEmojiEmotes, "Emotes vistos neste chat"),
    (Key::ChatEmojiSmileys, "Carinhas"),
    (Key::ChatEmojiGestures, "Gestos e corações"),
    (Key::ChatEmojiGaming, "Jogos e festas"),
    (Key::ChatEmojiNature, "Animais e natureza"),
    (Key::ChatEmojiFood, "Comidas e bebidas"),
    (Key::ChatEmojiObjects, "Objetos e viagens"),
    (Key::ChatEmojiSymbols, "Símbolos"),
    (Key::ChatSendTo, "Enviar para:"),
    (
        Key::ChatNoTargets,
        "Adicione um destino nas configurações para escrever no chat dele.",
    ),
    (Key::ChatReadOnly, "Somente leitura"),
    (Key::ChatMessage, "Escreva uma mensagem"),
    (Key::ChatSend, "Enviar"),
    (Key::ChatSent, "Enviada para todos os canais escolhidos."),
    (
        Key::ChatSentToOthers,
        "Enviada para os outros canais escolhidos.",
    ),
    (Key::ChatWriteFirst, "Escreva uma mensagem primeiro."),
    (Key::ChatTooLong, "A mensagem tem mais de {max} caracteres."),
    (Key::ChatChooseTarget, "Escolha um canal para enviar."),
    (Key::ChatOutcome, "{channel}: {reason}"),
    (Key::ChatReasonNotJoined, "Este chat não está conectado."),
    (
        Key::ChatReasonReadOnly,
        "Dá para ler este chat, mas não escrever nele.",
    ),
    (
        Key::ChatReasonNotSignedIn,
        "Entre nesta plataforma para escrever no chat dela.",
    ),
    (
        Key::ChatReasonTooLong,
        "Esta plataforma aceita no máximo {max} caracteres.",
    ),
    (
        Key::ChatReasonRateLimited,
        "Mensagens demais: aguarde {seconds} s.",
    ),
    (
        Key::ChatReasonNetwork,
        "Não foi possível acessar o servidor do chat.",
    ),
    (
        Key::ChatReasonTls,
        "Não foi possível estabelecer a conexão segura com o servidor do chat.",
    ),
    (
        Key::ChatReasonCertificate,
        "O certificado do servidor do chat não é confiável.",
    ),
    (
        Key::ChatReasonRefused,
        "O servidor do chat recusou a conexão.",
    ),
    (
        Key::ChatReasonProtocol,
        "O servidor do chat respondeu de forma inesperada.",
    ),
    (Key::ChatReasonClosed, "A conexão com o chat está fechada."),
    (
        Key::ChatReasonInvalidChannel,
        "Este nome de canal não é válido para esta plataforma.",
    ),
    (
        Key::ChatReasonQuotaUsed,
        "O limite diário da plataforma para este chat foi atingido.",
    ),
    (
        Key::ChatReasonMessageRefused,
        "A plataforma recusou a mensagem.",
    ),
    (Key::ChatTimeUtc, "{time} UTC"),
    (
        Key::ChatMessageLabel,
        "{author} em {platform} às {time}: {text}",
    ),
    (Key::SourceKindChatWidget, "Widget de chat"),
];
