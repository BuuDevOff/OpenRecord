//! The German texts of `english_motion.rs`.

use super::Key;

/// The keys of the motion settings with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::StudioKindMotion, "Bewegung"),
    (
        Key::MotionHelp,
        "Quellen, die in beiden Szenen vorkommen, bewegen sich von ihrem Platz in der \
         alten zu ihrem Platz in der neuen.",
    ),
    (Key::MotionPreset, "Fertige Vorlagen"),
    (Key::MotionPresetSmooth, "Sanft"),
    (Key::MotionPresetQuick, "Schnell"),
    (Key::MotionPresetSpring, "Federnd"),
    (Key::MotionPresetPush, "Schieben"),
    (Key::MotionDelay, "Verzögerung in Millisekunden"),
    (Key::MotionEasing, "Tempo"),
    (Key::MotionEasingLinear, "Gleichmäßig"),
    (Key::MotionEasingIn, "Langsamer Start"),
    (Key::MotionEasingOut, "Langsames Ende"),
    (Key::MotionEasingInOut, "Start und Ende langsam"),
    (Key::MotionEasingCurve, "Meine Kurve"),
    (Key::MotionCurve, "Kurve: x1 y1 x2 y2"),
    (
        Key::MotionCurveHelp,
        "Die zwei Punkte einer kubischen Bézierkurve. x von 0 bis 1, y von -1 bis 2.",
    ),
    (
        Key::MotionCurveWrong,
        "Geben Sie vier Zahlen ein, etwa 0.4 0 0.2 1. x von 0 bis 1, y von -1 bis 2.",
    ),
    (Key::MotionTurn, "Drehung"),
    (Key::MotionTurnShortest, "Kürzester Weg"),
    (Key::MotionTurnClockwise, "Im Uhrzeigersinn"),
    (Key::MotionTurnCounterclockwise, "Gegen Uhrzeigersinn"),
    (
        Key::MotionEnter,
        "Quellen, die nur die neue Szene hat, kommen",
    ),
    (
        Key::MotionLeave,
        "Quellen, die nur die alte Szene hat, gehen",
    ),
    (Key::MotionFade, "Mit Blende"),
    (Key::MotionLeft, "Von links"),
    (Key::MotionRight, "Von rechts"),
    (Key::MotionTop, "Von oben"),
    (Key::MotionBottom, "Von unten"),
    (Key::MotionScale, "Über die Größe"),
    (Key::PairFrom, "Von der Szene"),
    (Key::PairTo, "Zur Szene"),
    (Key::PairAny, "Alle Szenen"),
    (
        Key::PairShared,
        "Diese beiden Szenen nutzen den Übergang der Leinwand. Ändern Sie ihn hier, um \
         ihnen einen eigenen zu geben.",
    ),
    (
        Key::PairOwn,
        "Diese beiden Szenen haben in dieser Richtung einen eigenen Übergang.",
    ),
    (Key::PairForget, "Den der Leinwand nutzen"),
    (Key::PairList, "Szenen mit eigenem Übergang"),
    (Key::PairLine, "{from} → {to}, {canvas}: {transition}"),
    (
        Key::RefusedMotionCurve,
        "ein Punkt der Kurve liegt außerhalb des erlaubten Bereichs",
    ),
    (
        Key::RefusedMotionDelay,
        "eine Bewegung wartet höchstens {max}\u{a0}Millisekunden",
    ),
    (
        Key::RefusedPairStinger,
        "ein Stinger gilt für eine ganze Leinwand, nicht für zwei Szenen",
    ),
    (
        Key::RefusedTooManyPairs,
        "höchstens {max}\u{a0}{max:Szenenpaar hat|Szenenpaare haben} einen eigenen \
         Übergang",
    ),
    (Key::AnimationTitle, "Animation"),
    (Key::AnimationAdd, "Element animieren"),
    (Key::AnimationAddKey, "Key hinzufügen"),
    (Key::AnimationRemoveKey, "Diesen Key entfernen"),
    (Key::AnimationClear, "Animation entfernen"),
    (Key::AnimationPlay, "Jetzt abspielen"),
    (Key::AnimationKeys, "Keys der Animation"),
    (Key::AnimationKeyAt, "Key bei {ms}\u{a0}ms"),
    (
        Key::AnimationHelp,
        "Werte ab dem eigenen Platz des Elements, wo die Animation endet.",
    ),
    (Key::AnimationLength, "Länge (ms)"),
    (Key::AnimationTime, "Zeit (ms)"),
    (Key::AnimationRight, "Rechts (px)"),
    (Key::AnimationDown, "Runter (px)"),
    (Key::AnimationTurn, "Drehung (°)"),
    (Key::AnimationSize, "Größe (%)"),
    (Key::AnimationOpacity, "Deckkraft (%)"),
    (Key::AnimationOnStart, "Beim Start der Szene abspielen"),
    (Key::AnimationRepeats, "Wiederholen"),
    (Key::AnimationNumber, "Geben Sie eine Zahl ein."),
    (
        Key::AnimationTaken,
        "Zu dieser Zeit gibt es schon einen Key.",
    ),
    (
        Key::AnimationNoRoom,
        "Zwischen diesen beiden ist kein Platz für einen Key.",
    ),
    (
        Key::RefusedTooManyKeys,
        "eine Animation hat mehr als 64\u{a0}Keys",
    ),
    (
        Key::RefusedAnimationLength,
        "eine Animation dauert nicht zwischen 100\u{a0}Millisekunden und 10\u{a0}Minuten",
    ),
    (
        Key::RefusedKeyOrder,
        "die Keys einer Animation sind vor ihrem Ende nicht in der richtigen Reihenfolge",
    ),
    (
        Key::RefusedKeyValue,
        "ein Wert einer Animation liegt außerhalb des erlaubten Bereichs",
    ),
    (
        Key::RefusedKeyOpacity,
        "nur ein Element, das eine Quelle zeigt, hat Keys, die nicht voll deckend sind",
    ),
    (
        Key::RefusedAnimation,
        "die Animation wurde abgelehnt: {error}",
    ),
];
