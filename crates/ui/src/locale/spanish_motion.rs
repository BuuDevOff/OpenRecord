//! The Spanish texts of `english_motion.rs`.

use super::Key;

/// The keys of the motion settings with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::StudioKindMotion, "Movimiento"),
    (
        Key::MotionHelp,
        "Las fuentes que muestran ambas escenas pasan de su lugar en la antigua a su lugar en la \
         nueva.",
    ),
    (Key::MotionPreset, "Listos para usar"),
    (Key::MotionPresetSmooth, "Suave"),
    (Key::MotionPresetQuick, "Rápido"),
    (Key::MotionPresetSpring, "Resorte"),
    (Key::MotionPresetPush, "Empuje"),
    (Key::MotionDelay, "Retraso en milisegundos"),
    (Key::MotionEasing, "Velocidad"),
    (Key::MotionEasingLinear, "Constante"),
    (Key::MotionEasingIn, "Inicio lento"),
    (Key::MotionEasingOut, "Final lento"),
    (Key::MotionEasingInOut, "Inicio y final lentos"),
    (Key::MotionEasingCurve, "Mi curva"),
    (Key::MotionCurve, "Curva: x1 y1 x2 y2"),
    (
        Key::MotionCurveHelp,
        "Los dos puntos de una curva de Bézier cúbica. x de 0 a 1, y de -1 a 2.",
    ),
    (
        Key::MotionCurveWrong,
        "Escribe cuatro números, por ejemplo 0.4 0 0.2 1. x de 0 a 1, y de -1 a 2.",
    ),
    (Key::MotionTurn, "Rotación"),
    (Key::MotionTurnShortest, "Camino más corto"),
    (Key::MotionTurnClockwise, "En sentido horario"),
    (Key::MotionTurnCounterclockwise, "En sentido antihorario"),
    (
        Key::MotionEnter,
        "Las fuentes que solo están en la escena nueva llegan",
    ),
    (
        Key::MotionLeave,
        "Las fuentes que solo están en la escena antigua salen",
    ),
    (Key::MotionFade, "Con un fundido"),
    (Key::MotionLeft, "Por la izquierda"),
    (Key::MotionRight, "Por la derecha"),
    (Key::MotionTop, "Por arriba"),
    (Key::MotionBottom, "Por abajo"),
    (Key::MotionScale, "Por su tamaño"),
    (Key::PairFrom, "De la escena"),
    (Key::PairTo, "A la escena"),
    (Key::PairAny, "Cualquier escena"),
    (
        Key::PairShared,
        "Estas dos escenas usan la transición del lienzo. Cámbiala aquí para darles la suya.",
    ),
    (
        Key::PairOwn,
        "Estas dos escenas tienen su propia transición, en este sentido.",
    ),
    (Key::PairForget, "Usar la del lienzo"),
    (Key::PairList, "Escenas con su propia transición"),
    (Key::PairLine, "{from} → {to}, {canvas}: {transition}"),
    (
        Key::RefusedMotionCurve,
        "un punto de la curva está fuera de sus límites",
    ),
    (
        Key::RefusedMotionDelay,
        "un movimiento espera {max}\u{a0}milisegundos como máximo",
    ),
    (
        Key::RefusedPairStinger,
        "un stinger se elige para un lienzo entero, no para dos escenas",
    ),
    (
        Key::RefusedTooManyPairs,
        "como máximo {max}\u{a0}pares de escenas tienen su propia transición",
    ),
    (Key::AnimationTitle, "Animación"),
    (Key::AnimationAdd, "Animar este elemento"),
    (Key::AnimationAddKey, "Añadir una clave"),
    (Key::AnimationRemoveKey, "Quitar esta clave"),
    (Key::AnimationClear, "Quitar la animación"),
    (Key::AnimationPlay, "Reproducir ahora"),
    (Key::AnimationKeys, "Claves de la animación"),
    (Key::AnimationKeyAt, "Clave en {ms}\u{a0}ms"),
    (
        Key::AnimationHelp,
        "Valores respecto al lugar del elemento, donde termina la animación.",
    ),
    (Key::AnimationLength, "Duración (ms)"),
    (Key::AnimationTime, "Momento (ms)"),
    (Key::AnimationRight, "Derecha (px)"),
    (Key::AnimationDown, "Abajo (px)"),
    (Key::AnimationTurn, "Rotación (°)"),
    (Key::AnimationSize, "Tamaño (%)"),
    (Key::AnimationOpacity, "Opacidad (%)"),
    (Key::AnimationOnStart, "Reproducir al empezar la escena"),
    (Key::AnimationRepeats, "Repetir"),
    (Key::AnimationNumber, "Escribe un número."),
    (Key::AnimationTaken, "Ya hay otra clave en este momento."),
    (
        Key::AnimationNoRoom,
        "No hay sitio para una clave entre estas dos.",
    ),
    (
        Key::RefusedTooManyKeys,
        "una animación tiene más de 64\u{a0}claves",
    ),
    (
        Key::RefusedAnimationLength,
        "una animación no dura entre 100\u{a0}milisegundos y 10\u{a0}minutos",
    ),
    (
        Key::RefusedKeyOrder,
        "las claves de una animación no están en orden antes de su final",
    ),
    (
        Key::RefusedKeyValue,
        "un valor de una animación está fuera de sus límites",
    ),
    (
        Key::RefusedKeyOpacity,
        "solo un elemento que muestra una fuente tiene claves que no son opacas",
    ),
    (Key::RefusedAnimation, "se rechazó la animación: {error}"),
];
