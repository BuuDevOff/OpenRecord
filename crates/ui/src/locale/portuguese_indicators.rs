//! The Portuguese texts of `english_indicators.rs`.

use super::Key;

/// The keys of the indicators with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::IndicatorNameEncoder, "codificador"),
    (Key::IndicatorNameMemory, "memória"),
    (Key::IndicatorNameVram, "memória de vídeo"),
    (Key::IndicatorNameDropped, "quadros perdidos"),
    (Key::IndicatorNameDisk, "disco"),
    (Key::IndicatorSpoken, "{name} {value}"),
    (Key::IndicatorSpokenHigh, "{name} {value}, nível alto"),
    (
        Key::IndicatorSpokenVeryHigh,
        "{name} {value}, nível muito alto",
    ),
    (Key::IndicatorJoin, "{first}; {second}"),
    (
        Key::IndicatorReadout,
        "O Open Record usa {figures}. Mostra os detalhes.",
    ),
    (Key::IndicatorAlsoHigh, "Também em nível alto: {figures}."),
    (Key::IndicatorCaptionEncoder, "Cod"),
    (Key::IndicatorCaptionDropped, "Perdas"),
    (Key::IndicatorCaptionDisk, "Disco"),
    (Key::IndicatorProcessor, "o processador"),
    (Key::IndicatorBusiestEngine, "o motor mais usado da placa"),
    (
        Key::IndicatorBusyVeryHigh,
        "{label}: {what} está com {system} de uso total; é provável que quadros \
         estejam sendo perdidos. Feche outros aplicativos ou reduza as configurações \
         de saída.",
    ),
    (
        Key::IndicatorBusyHigh,
        "{label}: {what} está com {system} de uso total; quadros podem ser perdidos. \
         Feche outros aplicativos ou reduza as configurações de saída.",
    ),
    (
        Key::IndicatorBusyBoth,
        "{label}: o Open Record usa {value}; {what} está com {system} de uso total.",
    ),
    (Key::IndicatorBusyOwn, "{label}: o Open Record usa {value}."),
    (
        Key::IndicatorBusySystem,
        "{label}: {what} está com {system} de uso total.",
    ),
    (Key::IndicatorUnmeasured, "{label}: sem medição."),
    (
        Key::IndicatorMemoryInUse,
        "{used} de {total} em uso neste computador",
    ),
    (
        Key::IndicatorMemoryFull,
        "Memória: {in_use}, quase tudo; o sistema pode ficar lento. Feche outros \
         aplicativos.",
    ),
    (
        Key::IndicatorMemoryBoth,
        "Memória: o Open Record usa {value}; {in_use}.",
    ),
    (
        Key::IndicatorMemoryOwn,
        "Memória: o Open Record usa {value}.",
    ),
    (Key::IndicatorMemorySystem, "Memória: {in_use}."),
    (Key::IndicatorMemoryUnmeasured, "Memória: sem medição."),
    (
        Key::IndicatorVramUses,
        "Memória de vídeo: o Open Record usa {value}.",
    ),
    (
        Key::IndicatorVramUnmeasured,
        "Memória de vídeo: sem medição.",
    ),
    (Key::IndicatorEncoder, "Codificador: {value} de uso."),
    (
        Key::IndicatorEncoderHigh,
        "Codificador: {value} de uso; quadros podem ser perdidos. Reduza a resolução, \
         a taxa de quadros ou a predefinição do codificador.",
    ),
    (Key::IndicatorNoFrame, "nenhum quadro"),
    (Key::IndicatorOneFrame, "{count} quadro"),
    (Key::IndicatorFrames, "{count} quadros"),
    (
        Key::IndicatorDropped,
        "Perdas: {counted} desde o início das saídas{share}.",
    ),
    (
        Key::IndicatorDroppedRising,
        "Perdas: {counted} desde o início das saídas{share}, e continua perdendo. \
         Feche outros aplicativos ou reduza as configurações de saída.",
    ),
    (
        Key::IndicatorDroppedMany,
        "Perdas: {counted} desde o início das saídas{share}, muitos agora há pouco. \
         Feche outros aplicativos ou reduza as configurações de saída.",
    ),
    (
        Key::IndicatorDiskAmple,
        "Disco: {value} livres onde a gravação é salva.",
    ),
    (
        Key::IndicatorDiskLow,
        "Disco: {value} livres onde a gravação é salva, o que é pouco; a gravação para \
         antes de o disco encher.",
    ),
    (
        Key::IndicatorDiskCritical,
        "Disco: {value} livres, abaixo do limite de parada; a gravação para e mantém o \
         arquivo.",
    ),
];
