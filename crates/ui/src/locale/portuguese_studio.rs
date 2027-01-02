//! The Portuguese texts of `english_studio.rs`.

use super::Key;

/// The keys of the transition settings with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::StudioSettingsOne, "Transição: {transition}"),
    (Key::StudioSettingsEach, "Transição: uma por tela"),
    (Key::StudioSettings, "Configurações da transição"),
    (
        Key::StudioSettingsFor,
        "Telas às quais estas configurações se aplicam",
    ),
    (Key::StudioSettingsLine, "{canvas}: {transition}"),
    (Key::StudioKind, "Tipo de transição"),
    (Key::StudioKindCut, "Corte"),
    (Key::StudioKindFade, "Fade"),
    (Key::StudioKindWipe, "Cortina"),
    (Key::StudioKindStinger, "Stinger"),
    (Key::StudioTimed, "{kind}, {ms} ms"),
    (Key::StudioWiped, "{kind}, {ms} ms · {direction}"),
    (Key::StudioDirection, "Direção da cortina"),
    (Key::StudioWipeLeft, "Para a esquerda"),
    (Key::StudioWipeRight, "Para a direita"),
    (Key::StudioWipeUp, "Para cima"),
    (Key::StudioWipeDown, "Para baixo"),
    (Key::StudioDuration, "Duração em milissegundos"),
    (Key::StudioRange, "De {min} a {max}."),
    (
        Key::StudioNotInRange,
        "Digite um número inteiro de {min} a {max}.",
    ),
    (Key::StudioStingerChoose, "Escolher pasta…"),
    (
        Key::StudioStingerNone,
        "Escolha a pasta do stinger: imagens com transparência, uma por quadro, \
         reproduzidas na ordem dos nomes. Até lá, a transição continua como estava.",
    ),
    (Key::StudioStingerFolder, "Pasta: {folder}"),
    (Key::StudioStingerReading, "Lendo as imagens…"),
    (Key::StudioStingerRate, "Imagens por segundo"),
    (Key::StudioStingerCut, "Ponto de corte em milissegundos"),
    (
        Key::StudioStingerCutHelp,
        "Quando a nova cena substitui a antiga, até {max}.",
    ),
    (
        Key::StudioStingerRefused,
        "O stinger não foi usado: {reason}",
    ),
    (
        Key::StudioStingerLength,
        "As imagens devem durar de {min} a {max} milissegundos nesta taxa. A transição \
         continua como estava.",
    ),
    (
        Key::StudioStingerNotReady,
        "O stinger é exibido como um corte: {reason}",
    ),
    (
        Key::ServiceTheStingerFramesCannotBePlayed,
        "Os quadros do stinger não podem ser reproduzidos com esta taxa de quadros e \
         este ponto de corte.",
    ),
    (
        Key::ServiceStingerFrameOfFailed,
        "Quadro {number} de {total} do stinger: {error}",
    ),
    (
        Key::ServiceAStingerLastsBetween,
        "um stinger dura entre {min} e {max} milissegundos",
    ),
    (
        Key::ServiceAStingerCutPointIsWithin,
        "o ponto de corte de um stinger fica dentro da duração dele",
    ),
    (Key::StudioProgramMobile, "Programa, tela Mobile"),
    (Key::StudioPreviewSwitch, "Prévia da tela {canvas}"),
    (Key::StudioPreviewOff, "Prévia desativada"),
];
