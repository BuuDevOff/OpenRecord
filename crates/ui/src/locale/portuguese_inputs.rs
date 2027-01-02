//! The Portuguese texts of `english_inputs.rs`.

use super::Key;

/// Its keys with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::PluginsConsentInputEvents,
        "Ver as teclas e os botões que você pressiona enquanto o overlay dele aparece \
         em uma cena. Oculte-os antes de digitar uma senha",
    ),
    (
        Key::HotkeysHideInputs,
        "Ocultar as teclas dos plugins ou mostrá-las de novo",
    ),
    (Key::InputsShown, "Teclas visíveis"),
    (Key::InputsHidden, "Teclas ocultas"),
    (Key::InputsNotSeen, "Sem teclas"),
    (
        Key::InputsShownTip,
        "{plugins} vê as teclas e os botões que você pressiona. Oculte-os antes de \
         digitar uma senha: clique aqui ou pressione {keys}.",
    ),
    (
        Key::InputsHiddenTip,
        "Nenhum plugin vê as teclas e os botões que você pressiona. Para mostrá-los de \
         novo, clique aqui ou pressione {keys}.",
    ),
    (
        Key::InputsProblemTip,
        "{plugins} não pode receber as teclas e os botões que você pressiona. {reason}",
    ),
    (
        Key::InputsNotInThisBuild,
        "Esta versão não os informa aos plugins.",
    ),
    (
        Key::InputsLinux,
        "O Linux só deixa um programa ver as teclas digitadas em outros com direitos \
         sobre todas as teclas do computador, o que o Open Record não pede.",
    ),
    (
        Key::InputsMacOs,
        "É necessária a permissão Monitoramento de Entrada do macOS, que esta versão \
         não pede.",
    ),
    (
        Key::InputsRefused,
        "O Windows não deixou o Open Record vê-los, ou não consegue dizer onde uma \
         senha é digitada. Uma nova tentativa é feita a cada poucos segundos.",
    ),
];
