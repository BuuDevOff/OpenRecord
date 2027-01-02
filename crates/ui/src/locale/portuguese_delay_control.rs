//! The Portuguese texts of `english_delay_control.rs`.

use super::Key;

/// The keys of the quick control with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::DelayQuickOff, "Atraso desativado"),
    (Key::DelayQuickReady, "Atraso, {delay}"),
    (Key::DelayQuickBuilding, "Preparando, faltam {left}"),
    (Key::DelayQuickBuildingUntimed, "Preparando"),
    (Key::DelayQuickProtected, "Protegido, {delay}"),
    (Key::DelayQuickProtectedTo, "Protegido, {delay} → {target}"),
    (Key::DelayQuickPartly, "Parcialmente protegido, {delay}"),
    (Key::DelayQuickLowering, "Reduzindo para {delay}"),
    (Key::DelayQuickReturning, "Voltando ao vivo"),
    (Key::DelayQuickReconnecting, "Reconectando"),
    (Key::DelayQuickStopping, "Parando"),
    (
        Key::DelayQuickCatchingUp,
        "Reduzindo para {delay}, faltam cerca de {left}",
    ),
    (Key::DelayQuickFinishing, "Finalizando, faltam {left}"),
    (Key::DelayQuickDegraded, "Degradado"),
    (Key::DelayQuickSuspended, "Suspenso: não resta alternativa"),
    (Key::DelayQuickStorageLost, "Degradado: sem armazenamento"),
    (Key::DelayQuickNotProtected, "Não protegido"),
    (Key::DelayQuickProtectionOff, "Proteção desativada"),
    (
        Key::DelayQuickProtectionRequested,
        "Proteção ainda não ativa",
    ),
    (Key::DelayQuickProtectionActive, "Proteção ativa"),
    (
        Key::DelayQuickProtectionPartly,
        "Proteção ativa apenas nos canais com atraso",
    ),
    (
        Key::DelayQuickProtectionViolated,
        "Proteção rompida: a trava contra vazamentos reteve um pacote",
    ),
    (
        Key::DelayQuickDetail,
        "Atraso atual {current}, meta {target}",
    ),
    (
        Key::DelayQuickSentence,
        "{name}: {state}. {detail}. {protection}.",
    ),
    (Key::DelayQuickEach, "Atraso por canal"),
    (Key::DelayQuickMinutes, "{minutes} min"),
    (Key::DelayQuickMinutesSeconds, "{minutes} min {seconds} s"),
    (Key::DelayPanelClose, "Fechar Atraso instantâneo"),
    (Key::DelayPanelField, "Atraso em segundos"),
    (Key::DelayPanelSeconds, "segundos"),
    (Key::DelayPanelSlider, "Atraso"),
    (Key::DelayPanelCommon, "Atrasos comuns"),
    (Key::DelayPanelApplyTo, "Aplicar a"),
    (Key::DelayPanelAll, "Todos os canais"),
    (Key::DelayPanelOne, "Um canal por vez"),
    (Key::DelayPanelNoDelay, "sem atraso"),
    (Key::DelayPanelChannelOff, "desativado"),
    (
        Key::DelayPanelRelay,
        "Todos os canais: o relay aplica o mesmo atraso a eles.",
    ),
    (
        Key::DelayPanelNoChannel,
        "Nenhum canal ainda. O atraso vai valer para os que você adicionar.",
    ),
    (
        Key::DelayPanelAllDelay,
        "Todos os canais saem com {delay} de atraso.",
    ),
    (Key::DelayPanelAllLive, "Todos os canais saem sem atraso."),
    (
        Key::DelayPanelEach,
        "Cada canal tem o próprio atraso. Um atraso escolhido aqui vale para todos.",
    ),
    (Key::DelayPanelOneDelay, "{name} sai com {delay} de atraso."),
    (Key::DelayPanelOneLive, "{name} sai sem atraso."),
    (Key::DelayPanelPlays, "{name} está com {delay} de atraso."),
    (
        Key::DelayPanelGoing,
        "{name} está com {current} de atraso, indo para {delay}.",
    ),
    (Key::DelayPanelLiveNow, "{name} está ao vivo sem atraso."),
    (
        Key::DelayPanelSuspended,
        "{name} fica em suspensão até o fim da transmissão.",
    ),
    (
        Key::DelayPanelNotInStream,
        "{name} não está nesta transmissão: não dá para mudar o atraso agora.",
    ),
    (
        Key::DelayPanelRaised,
        "A Proteção competitiva mantém pelo menos {delay}.",
    ),
    (
        Key::DelayPanelBelow,
        "Isto está abaixo do mínimo da Proteção competitiva, que é de {delay}.",
    ),
    (
        Key::DelayPanelEnter,
        "Pressione Enter para aplicar {delay}.",
    ),
    (Key::DelayPanelRelease, "Solte para aplicar."),
    (Key::DelayPanelSending, "Aplicando o atraso…"),
    (
        Key::DelayPanelQuestion,
        "Reduzir o atraso de {name} para {delay}? A proteção cai muito.",
    ),
    (Key::DelayPanelMore, "Mais"),
    (Key::DelayQuickPresetOff, "Desativado"),
    (Key::DelayQuickLowerSection, "Quando o atraso diminui"),
    (Key::DelayQuickGradual, "Aos poucos"),
    (Key::DelayQuickSaveSkipped, "Salvar o que for pulado"),
    (Key::DelayQuickStopSection, "Encerrar a transmissão"),
    (
        Key::DelayQuickFinish,
        "Exibir o que está na fila e encerrar",
    ),
    (
        Key::DelayQuickSaveAndStop,
        "Encerrar agora e salvar o que está na fila",
    ),
    (
        Key::DelayQuickFinishChannel,
        "{name}: exibir o que está na fila e encerrar",
    ),
    (
        Key::DelayQuickSaveChannel,
        "{name}: encerrar agora e salvar o que está na fila",
    ),
    (Key::DelayQuickReturnToLive, "Voltar ao vivo"),
    (Key::DelayQuickEmergency, "Proteção de emergência"),
    (
        Key::DelayQuickQuestion,
        "Reduzir o atraso para {delay}? A proteção cai muito.",
    ),
    (Key::DelayQuickKeep, "Manter o atraso"),
    (Key::DelayQuickLower, "Reduzir"),
    (
        Key::DelayQuickUnavailable,
        "O Atraso instantâneo não funciona nesta versão.",
    ),
    (Key::DelayQuickRefused, "Não aplicado: {reason}"),
    (
        Key::DelayQuickNoDelay,
        "Escolha um atraso primeiro: nenhum foi usado ainda.",
    ),
    (Key::DelayQuickHeldBack, "Emergência: tudo retido"),
    (
        Key::DelayQuickLiveChannels,
        "Canais transmitindo ao vivo, sem atraso: {count}.",
    ),
    (
        Key::DelayQuickBelowMinimum,
        "Canais públicos abaixo do mínimo da Proteção competitiva: {count}.",
    ),
    (
        Key::DelayQuickChannelsSuspended,
        "Canais suspensos para não receberem nada antes da hora: {count}. Encerre a \
         transmissão e entre ao vivo de novo para trazê-los de volta.",
    ),
];
