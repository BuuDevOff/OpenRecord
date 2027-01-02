//! The Portuguese texts of `english_transports.rs`.

use super::Key;

/// The keys of SRT and WHIP with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::TransportLatency, "Latência (ms)"),
    (Key::TransportLatencyAutomatic, "Automática"),
    (
        Key::TransportLatencyHelp,
        "Quanto tempo o servidor espera pelo reenvio de pacotes perdidos. Deixe vazio \
         para {default} ms; use cerca de quatro vezes o ping em uma conexão ruim.",
    ),
    (
        Key::TransportLatencyWrong,
        "Digite uma latência de {min} a {max} ms ou deixe em branco.",
    ),
    (
        Key::TransportSrtServer,
        "Escreva o endereço como srt://servidor:porta. O SRT não tem porta padrão nem \
         caminho.",
    ),
    (
        Key::TransportSrtKeyLength,
        "Use 16, 24 ou 32 para pbkeylen ou não o inclua.",
    ),
    (
        Key::TransportSrtMode,
        "É o Open Record que chama o servidor: use um endereço sem outro modo.",
    ),
    (
        Key::TransportSrtSecret,
        "Coloque a frase secreta no campo dela e o ID da transmissão no campo da \
         chave, não aqui.",
    ),
    (
        Key::TransportSrtCarries,
        "O SRT transporta vídeo H.264 ou HEVC e áudio AAC. AV1 não passa.",
    ),
    (
        Key::TransportCodec,
        "{protocol} não transporta vídeo {codec}. Escolha outro codec de vídeo.",
    ),
    (
        Key::TransportWhipCarries,
        "O WHIP transporta vídeo H.264 e áudio Opus. Mantenha os quadros B em 0 em \
         Configurações > Saída e ative este destino antes de iniciar uma gravação: o \
         som dele é codificado à parte.",
    ),
];
