//! The Portuguese texts of `english_processing.rs`.

use super::Key;

/// The keys of the section with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ProcessingSection, "Placa de vídeo e threads"),
    (
        Key::ProcessingUnavailable,
        "Escolher a placa de vídeo e as threads não está disponível nesta versão.",
    ),
    (Key::ProcessingReading, "Listando as placas de vídeo."),
    (
        Key::ProcessingNotRead,
        "Não foi possível ler estas configurações: {reason}",
    ),
    (Key::ProcessingNotSaved, "Não salvo: {reason}"),
    (
        Key::ProcessingApplies,
        "Usado na próxima gravação ou transmissão.",
    ),
    (Key::ProcessingAutomatic, "Automático"),
    (
        Key::ProcessingCard,
        "Placa de vídeo para gravação e transmissão",
    ),
    (
        Key::ProcessingCardHelp,
        "Compõe e codifica a cena. O codificador por software assume se a placa não \
         tiver nenhum que abra.",
    ),
    (Key::ProcessingCardNumbered, "{name} (nº {number})"),
    (Key::ProcessingCardGone, "A placa escolhida, ausente"),
    (
        Key::ProcessingCardGoneHelp,
        "A placa de vídeo que você escolheu não está neste computador agora. A escolha \
         automática é usada até ela voltar.",
    ),
    (
        Key::ProcessingOneCard,
        "Este computador tem uma placa de vídeo: {name}. Não há nada para escolher.",
    ),
    (
        Key::ProcessingNoCard,
        "Nenhuma placa de vídeo foi encontrada: a cena é composta no processador.",
    ),
    (
        Key::ProcessingCardsNotListed,
        "Não foi possível listar as placas de vídeo: {reason}",
    ),
    (
        Key::ProcessingThreads,
        "Threads do codificador por software",
    ),
    (
        Key::ProcessingThreadsHelp,
        "Só quando o processador codifica. Menos threads deixam mais para o seu jogo, \
         mas podem causar perda de quadros.",
    ),
];
