//! The Portuguese texts of `english_motion.rs`.

use super::Key;

/// The keys of the motion settings with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::StudioKindMotion, "Movimento"),
    (
        Key::MotionHelp,
        "As fontes que aparecem nas duas cenas se movem do lugar na cena antiga para o \
         lugar na nova.",
    ),
    (Key::MotionPreset, "Prontas para usar"),
    (Key::MotionPresetSmooth, "Suave"),
    (Key::MotionPresetQuick, "Rápida"),
    (Key::MotionPresetSpring, "Mola"),
    (Key::MotionPresetPush, "Empurrão"),
    (Key::MotionDelay, "Atraso em milissegundos"),
    (Key::MotionEasing, "Velocidade"),
    (Key::MotionEasingLinear, "Uniforme"),
    (Key::MotionEasingIn, "Início lento"),
    (Key::MotionEasingOut, "Final lento"),
    (Key::MotionEasingInOut, "Início e final lentos"),
    (Key::MotionEasingCurve, "Minha curva"),
    (Key::MotionCurve, "Curva: x1 y1 x2 y2"),
    (
        Key::MotionCurveHelp,
        "Os dois pontos de uma curva de Bézier cúbica. x de 0 a 1, y de -1 a 2.",
    ),
    (
        Key::MotionCurveWrong,
        "Digite quatro números, como 0.4 0 0.2 1. x de 0 a 1, y de -1 a 2.",
    ),
    (Key::MotionTurn, "Rotação"),
    (Key::MotionTurnShortest, "Caminho mais curto"),
    (Key::MotionTurnClockwise, "Sentido horário"),
    (Key::MotionTurnCounterclockwise, "Sentido anti-horário"),
    (Key::MotionEnter, "Fontes que só estão na nova cena entram"),
    (Key::MotionLeave, "Fontes que só estão na cena antiga saem"),
    (Key::MotionFade, "Com fade"),
    (Key::MotionLeft, "Pela esquerda"),
    (Key::MotionRight, "Pela direita"),
    (Key::MotionTop, "Por cima"),
    (Key::MotionBottom, "Por baixo"),
    (Key::MotionScale, "Pelo tamanho"),
    (Key::PairFrom, "Da cena"),
    (Key::PairTo, "Para a cena"),
    (Key::PairAny, "Qualquer cena"),
    (
        Key::PairShared,
        "Estas duas cenas usam a transição da tela. Mude aqui para dar a elas uma \
         própria.",
    ),
    (
        Key::PairOwn,
        "Estas duas cenas têm uma transição própria, neste sentido.",
    ),
    (Key::PairForget, "Usar a da tela"),
    (Key::PairList, "Cenas com transição própria"),
    (Key::PairLine, "{from} → {to}, {canvas}: {transition}"),
    (
        Key::RefusedMotionCurve,
        "um ponto da curva está fora dos limites",
    ),
    (
        Key::RefusedMotionDelay,
        "um movimento espera no máximo {max} milissegundos",
    ),
    (
        Key::RefusedPairStinger,
        "um stinger é escolhido para uma tela inteira, não para duas cenas",
    ),
    (
        Key::RefusedTooManyPairs,
        "no máximo {max} pares de cenas têm transição própria",
    ),
    (Key::AnimationTitle, "Animação"),
    (Key::AnimationAdd, "Animar este item"),
    (Key::AnimationAddKey, "Adicionar um ponto-chave"),
    (Key::AnimationRemoveKey, "Remover este ponto-chave"),
    (Key::AnimationClear, "Remover a animação"),
    (Key::AnimationPlay, "Reproduzir agora"),
    (Key::AnimationKeys, "Pontos-chave da animação"),
    (Key::AnimationKeyAt, "Ponto-chave em {ms} ms"),
    (
        Key::AnimationHelp,
        "Valores em relação ao lugar do próprio item, onde a animação termina.",
    ),
    (Key::AnimationLength, "Duração (ms)"),
    (Key::AnimationTime, "Tempo (ms)"),
    (Key::AnimationRight, "Direita (px)"),
    (Key::AnimationDown, "Baixo (px)"),
    (Key::AnimationTurn, "Rotação (°)"),
    (Key::AnimationSize, "Tamanho (%)"),
    (Key::AnimationOpacity, "Opacidade (%)"),
    (Key::AnimationOnStart, "Reproduzir quando a cena começar"),
    (Key::AnimationRepeats, "Repetir"),
    (Key::AnimationNumber, "Digite um número."),
    (
        Key::AnimationTaken,
        "Já existe outro ponto-chave nesse tempo.",
    ),
    (
        Key::AnimationNoRoom,
        "Não há espaço para um ponto-chave entre estes dois.",
    ),
    (
        Key::RefusedTooManyKeys,
        "uma animação tem mais de 64 pontos-chave",
    ),
    (
        Key::RefusedAnimationLength,
        "a duração de uma animação não está entre 100 milissegundos e 10 minutos",
    ),
    (
        Key::RefusedKeyOrder,
        "os pontos-chave de uma animação não estão em ordem antes do fim dela",
    ),
    (
        Key::RefusedKeyValue,
        "um valor de uma animação está fora dos limites",
    ),
    (
        Key::RefusedKeyOpacity,
        "só um item que mostra uma fonte tem pontos-chave que não são opacos",
    ),
    (Key::RefusedAnimation, "animação inválida: {error}"),
];
