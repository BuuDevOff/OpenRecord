//! The Portuguese texts of `english_platforms.rs`.

use super::Key;

/// The keys of the platforms' restrictions in the destination form with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::PlatformTwitch,
        "Os servidores regionais vêm da API Get Ingest Server, e o vídeo vertical \
         precisa da transmissão Dual Format com Enhanced Broadcasting.",
    ),
    (
        Key::PlatformYoutube,
        "A URL do servidor aparece em cada transmissão no Live Control Room, a \
         primeira ativação pode levar até 24 horas, e o vídeo vertical não está \
         documentado.",
    ),
    (
        Key::PlatformTiktok,
        "Exige 18 anos ou a maioridade local e um número de seguidores que depende da \
         região; o TikTok fornece a URL do servidor e a chave de transmissão, e nem o \
         protocolo nem o vídeo vertical estão documentados.",
    ),
    (
        Key::PlatformInstagram,
        "O Live Producer tem acesso limitado no instagram.com, a chave de transmissão \
         muda a cada transmissão, e a página não diz se a URL RTMP é simples ou TLS.",
    ),
    (
        Key::PlatformKick,
        "A URL do servidor e a chave de transmissão são próprias de cada canal, só \
         H.264 com CBR é aceito, e o vídeo vertical não está documentado.",
    ),
    (
        Key::PlatformFacebook,
        "A URL de transmissão é própria de cada vídeo ao vivo, uma transmissão dura no \
         máximo 8 horas, e o vídeo vertical não está documentado.",
    ),
    (
        Key::PlatformX,
        "A URL do servidor RTMPS e a chave de transmissão pertencem a uma fonte de \
         transmissão criada no X, e o vídeo vertical não está documentado.",
    ),
    (
        Key::PlatformLinkedin,
        "Exige acesso ao LinkedIn Live, a URL e a chave de transmissão são geradas \
         para cada evento, e o vídeo vertical não está documentado.",
    ),
    (
        Key::PlatformSteam,
        "Exige uma conta sem limitações que tenha o jogo e a permissão Broadcast Live \
         ou a participação no Store Broadcast Beta, fornece um servidor de envio RTMP \
         com cada token sem dizer se é simples ou TLS, e aceita H.264 em 16:9 a 30 ou \
         60 fps, até 7000 kbps em CBR.",
    ),
    (
        Key::PlatformVimeo,
        "Exige um plano Professional, Studio ou Enterprise com Events, a URL de \
         transmissão é própria de cada evento, o SRT é limitado a 1080p30, e o vídeo \
         vertical não está documentado.",
    ),
    (
        Key::PlatformDailymotion,
        "O Dailymotion precisa ativar a transmissão ao vivo na conta, as URLs de \
         recepção são próprias de cada transmissão, e o vídeo vertical não está \
         documentado.",
    ),
    (
        Key::PlatformMixcloud,
        "Exige uma assinatura Mixcloud Pro, e o vídeo vertical não está documentado.",
    ),
    (
        Key::PlatformTelegram,
        "A URL do servidor RTMP e a chave de transmissão são próprias de cada \
         conversa, e nem o uso de RTMP simples ou TLS nem o vídeo vertical estão \
         documentados.",
    ),
    (
        Key::PlatformHuya,
        "A transmissão remota precisa primeiro ser ativada nas configurações do \
         streamer, o endereço de envio é obtido ao entrar ao vivo, e o vídeo vertical \
         não está documentado.",
    ),
    (
        Key::PlatformDouyu,
        "Aceita qualquer ferramenta RTMP com um código de transmissão fixo por \
         streamer, mas nem a URL do servidor nem o vídeo vertical estão documentados.",
    ),
    (
        Key::PlatformSinaweibo,
        "Aberto a veículos de mídia verificados e contas governamentais Blue V, com os \
         dois endereços de envio criados para cada transmissão ao vivo e nenhum \
         protocolo documentado.",
    ),
    (
        Key::PlatformNiconico,
        "A URL e a chave de transmissão vêm das configurações da ferramenta de \
         transmissão do niconico, e nem o protocolo nem o vídeo vertical estão \
         documentados.",
    ),
    (
        Key::PlatformOdnoklassniki,
        "A URL e a chave de transmissão vêm das configurações do codificador de vídeo \
         do grupo, e nem o protocolo nem o vídeo vertical estão documentados.",
    ),
    (
        Key::PlatformRestream,
        "Os servidores regionais vêm da lista pública de servidores do Restream, o SRT \
         precisa de certos planos pagos e da frase secreta gerada pelo Restream, e o \
         vídeo vertical não está documentado.",
    ),
    (
        Key::PlatformAmazonIvs,
        "O servidor de recepção e a chave de transmissão são atribuídos a cada canal, \
         e o SRT precisa de uma frase secreta, a menos que o canal permita recepção \
         não segura.",
    ),
    (
        Key::PlatformAmazonIvsRealTime,
        "Publica em um stage com um token de participante como bearer token, aceita \
         H.264 até 720p e 8,5 Mbps, e não documenta o vídeo vertical.",
    ),
    (
        Key::PlatformCloudflare,
        "A chave de transmissão é própria de cada entrada ao vivo, o envio deve ficar \
         entre 2 e 14 Mbps de H.264 com GOPs fechados de 2 a 10 segundos, e o vídeo \
         vertical não está documentado.",
    ),
    (
        Key::PlatformOwncast,
        "Hospedagem própria: a URL do servidor é a do seu próprio servidor Owncast e a \
         chave de transmissão é definida na administração dele; o vídeo vertical não \
         está documentado.",
    ),
];
