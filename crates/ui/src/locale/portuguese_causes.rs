//! The Portuguese texts of `english_causes.rs`.

use super::Key;

/// The keys of the reasons a service gives for a failure with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CauseDiskFull, "o disco está cheio"),
    (Key::CauseAccessDenied, "o sistema negou o acesso"),
    (Key::CauseReadOnly, "o disco é somente leitura"),
    (Key::CauseInUse, "outro programa está usando o arquivo"),
    (Key::CauseMissing, "o arquivo ou a pasta não existe mais"),
    (
        Key::CauseCredentialsLocked,
        "o cofre de credenciais do sistema está bloqueado",
    ),
    (
        Key::CauseCredentialsUnavailable,
        "o cofre de credenciais do sistema não respondeu",
    ),
    (
        Key::CauseSecretUnreadable,
        "não é possível ler o segredo salvo",
    ),
    (
        Key::CauseSecretTooLong,
        "o segredo é maior do que o cofre de credenciais aceita",
    ),
    (
        Key::CauseNewerVersion,
        "o arquivo foi salvo por um Open Record mais novo",
    ),
    (
        Key::CauseUnreadable,
        "o arquivo está danificado ou não é o certo",
    ),
    (Key::CauseTooLarge, "o arquivo é grande demais"),
    (Key::CauseNotValid, "um valor não é permitido"),
    (Key::CauseOffline, "a rede não respondeu"),
    (Key::CauseCancelled, "a operação foi cancelada"),
    (
        Key::CauseNotAvailable,
        "esta versão não consegue fazer isso",
    ),
    (
        Key::CauseOther,
        "o sistema ou um arquivo recusou a operação",
    ),
];
