//! The Portuguese texts of `english_card_effects.rs`.

use super::Key;

/// The keys of the effects with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::EffectReady, "Roda na placa de vídeo."),
    (
        Key::EffectPreparing,
        "O efeito está sendo preparado. Até lá, a fonte aparece sem ele.",
    ),
    (
        Key::EffectFailed,
        "O efeito não funciona, então a fonte aparece sem ele: {error}",
    ),
    (
        Key::EffectNoFile,
        "Nenhum arquivo de shader foi escolhido, então a fonte aparece sem este efeito.",
    ),
    (
        Key::EffectFileUnreadable,
        "O arquivo de shader não existe, não é texto ou passa de 64 KB, então a fonte \
         aparece sem este efeito.",
    ),
    (
        Key::EffectTooSlow,
        "O efeito ocupou a placa de vídeo por tempo demais, então foi desativado nesta \
         fonte. Mude as configurações dele ou tente de novo.",
    ),
    (
        Key::EffectNotHere,
        "Os efeitos de plugins não estão disponíveis neste sistema. A fonte aparece \
         sem este.",
    ),
    (Key::EffectTryAgain, "Tentar de novo"),
    (Key::EffectPreset, "Predefinição"),
    (Key::EffectOwnValues, "Personalizado"),
    (Key::EffectReset, "Redefinir configurações"),
    (
        Key::EffectNotDrawn,
        "Uma visualização não conseguiu desenhar o efeito, então mostra a fonte sem \
         ele.",
    ),
    (Key::EffectWhyMissing, "O plugin dele não está instalado."),
    (
        Key::EffectWhyOff,
        "O plugin dele está desativado. Ative-o em Configurações > Plugins.",
    ),
    (Key::EffectWhyPreparing, "Está sendo preparado."),
    (
        Key::EffectWhyNoFile,
        "Nenhum arquivo de shader foi escolhido.",
    ),
    (
        Key::EffectWhyFile,
        "O arquivo de shader não existe, não é texto ou passa de 64 KB.",
    ),
    (
        Key::EffectWhySlow,
        "Ocupou a placa de vídeo por tempo demais e foi desativado.",
    ),
    (
        Key::EffectWhyNotHere,
        "Os efeitos de plugins não estão disponíveis neste sistema.",
    ),
    (
        Key::EffectWhyNotDrawn,
        "Não foi possível desenhá-lo ou ler a imagem dele.",
    ),
];
