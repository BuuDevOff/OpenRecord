//! The Portuguese texts of `english_startup.rs`.

use super::Key;

/// The keys of safe mode and of the telemetry consent with their Portuguese
/// text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SafeModeTitle, "Modo de segurança"),
    (
        Key::SafeModeAsked,
        "O Open Record foi iniciado com --safe-mode.",
    ),
    (
        Key::SafeModeFailedStarts,
        "O Open Record iniciou em modo de segurança porque as últimas {count} \
         inicializações não foram concluídas.",
    ),
    (
        Key::SafeModeClosed,
        "As cenas salvas e suas fontes, o layout salvo, o roteamento de áudio e os \
         plugins não são abertos, e nada é salvo por cima deles.",
    ),
    (
        Key::SafeModeLeaveAsked,
        "Para sair do modo de segurança, feche o Open Record e inicie-o de novo sem \
         --safe-mode.",
    ),
    (
        Key::SafeModeLeaveAgain,
        "Para sair do modo de segurança, feche o Open Record e inicie-o de novo.",
    ),
    (Key::SafeModeAlreadyOpen, "O Open Record já está aberto"),
    (
        Key::SafeModeAlreadyOpenBody,
        "Para iniciá-lo em modo de segurança, feche-o primeiro e inicie-o de novo com \
         --safe-mode.",
    ),
    (Key::PrivacyTelemetry, "Relatórios de falhas e erros"),
    (
        Key::PrivacyTelemetryConsent,
        "Enviar relatórios de falhas e erros",
    ),
    (
        Key::PrivacyTelemetryNotSaved,
        "Não foi possível salvar sua resposta sobre os relatórios. {reason}",
    ),
    (Key::PrivacyStatistics, "Estatísticas de desempenho"),
    (
        Key::PrivacyStatisticsConsent,
        "Enviar estatísticas de desempenho",
    ),
    (
        Key::PrivacyStatisticsNotSaved,
        "Não foi possível salvar sua resposta sobre as estatísticas. {reason}",
    ),
    (Key::PrivacyLevel, "O que medir"),
    (Key::PrivacyLevelStandard, "Padrão"),
    (Key::PrivacyLevelAdvanced, "Avançado"),
    (Key::PrivacyLevelDiagnostic, "Diagnóstico"),
    (
        Key::PrivacyLevelStandardHelp,
        "Um resumo para cada gravação ou transmissão.",
    ),
    (
        Key::PrivacyLevelAdvancedHelp,
        "O mesmo resumo, com as médias de cada minuto.",
    ),
    (
        Key::PrivacyLevelDiagnosticHelp,
        "Mede a cada segundo para encontrar um problema. Volta para Padrão após 24 \
         horas.",
    ),
    (Key::PrivacySummaryShow, "Mostrar o último resumo"),
    (Key::PrivacySummaryHide, "Ocultar o resumo"),
    (Key::PrivacySummaryCopy, "Copiar o resumo"),
    (
        Key::PrivacySummaryNone,
        "Nenhum resumo ainda. Um é criado após uma gravação ou transmissão de mais de \
         30 segundos.",
    ),
    (Key::PrivacyUsage, "Estatísticas de uso"),
    (Key::PrivacyUsageConsent, "Enviar estatísticas de uso"),
];
