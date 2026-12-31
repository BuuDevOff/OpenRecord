//! What the transition settings of studio mode say, and the numbers typed
//! in them (ADR-0291). Pure: no view, no service.

use openrecord_application::services::studio::stingers::StingerError;
use openrecord_domain::canvas::FrameRate;
use openrecord_domain::studio::{
    CanvasTarget, StudioCanvas, StudioError, Transition, TransitionKind, WipeDirection,
};

use crate::locale::{fill, text, Key, Language, Reason};

/// The kinds offered, in the order of the control. Stinger is last: it is
/// left out of a build that reads none.
pub(super) const KINDS: [TransitionKind; 5] = [
    TransitionKind::Cut,
    TransitionKind::Fade,
    TransitionKind::Wipe,
    TransitionKind::Motion,
    TransitionKind::Stinger,
];

/// The rates a stinger can play at, in images per second.
pub(super) const RATES: [u32; 5] = [24, 25, 30, 50, 60];
/// The place in [`RATES`] of the rate a folder is first read at.
pub(super) const FIRST_RATE: usize = 2;

/// A whole number of images per second.
pub(super) const fn rate(fps: u32) -> FrameRate {
    FrameRate { num: fps, den: 1 }
}

/// How far an arrow key moves a number of milliseconds, further with
/// Shift.
pub(super) const fn step(large: bool) -> u32 {
    if large {
        500
    } else {
        50
    }
}

/// The key naming `canvas`.
pub(super) const fn canvas_key(canvas: StudioCanvas) -> Key {
    match canvas {
        StudioCanvas::Pc => Key::SelectionPc,
        StudioCanvas::Mobile => Key::SelectionMobile,
    }
}

/// The key naming a choice of canvases.
pub(super) const fn target_key(target: CanvasTarget) -> Key {
    match target {
        CanvasTarget::Both => Key::PanelBothCanvases,
        CanvasTarget::One(canvas) => canvas_key(canvas),
    }
}

/// The canvas whose settings a choice of canvases shows: PC for both.
pub(super) const fn first_of(target: CanvasTarget) -> StudioCanvas {
    match target {
        CanvasTarget::Both => StudioCanvas::Pc,
        CanvasTarget::One(canvas) => canvas,
    }
}

/// The key naming a kind of transition.
pub(super) const fn kind_key(kind: TransitionKind) -> Key {
    match kind {
        TransitionKind::Cut => Key::StudioKindCut,
        TransitionKind::Fade => Key::StudioKindFade,
        TransitionKind::Wipe => Key::StudioKindWipe,
        TransitionKind::Stinger => Key::StudioKindStinger,
        TransitionKind::Motion => Key::StudioKindMotion,
    }
}

/// The key naming the direction of a wipe.
pub(super) const fn direction_key(direction: WipeDirection) -> Key {
    match direction {
        WipeDirection::Left => Key::StudioWipeLeft,
        WipeDirection::Right => Key::StudioWipeRight,
        WipeDirection::Up => Key::StudioWipeUp,
        WipeDirection::Down => Key::StudioWipeDown,
    }
}

/// `transition` in a few words: "Wipe, 300 ms · To the left".
pub(super) fn summary(transition: Transition, language: Language) -> String {
    let kind = text(kind_key(transition.kind()), language);
    if transition.kind() == TransitionKind::Cut {
        return kind.to_owned();
    }
    let ms = transition.duration_ms().to_string();
    match transition.wipe_direction() {
        Some(direction) => fill(
            Key::StudioWiped,
            language,
            &[
                ("kind", kind),
                ("ms", &ms),
                ("direction", text(direction_key(direction), language)),
            ],
        ),
        None => fill(Key::StudioTimed, language, &[("kind", kind), ("ms", &ms)]),
    }
}

/// A whole number of milliseconds as typed, with its unit or without.
pub(super) fn parse_ms(typed: &str) -> Option<u32> {
    let typed = typed.trim();
    let digits = typed.strip_suffix("ms").unwrap_or(typed).trim_end();
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Why a transition was refused.
pub(super) fn refusal(error: StudioError, language: Language) -> String {
    let (min, max) = (Transition::MIN_MS, Transition::MAX_MS);
    match error {
        StudioError::TransitionDuration(TransitionKind::Stinger) => {
            range_text(Key::StudioStingerLength, min, max, language)
        }
        StudioError::TransitionDuration(_) => range_text(Key::StudioNotInRange, min, max, language),
        // The settings offer no rate, folder or cut point the domain
        // refuses, but for a folder that holds fewer images than before.
        _ => Reason::of(&error).said_in(language),
    }
}

/// Why a stinger was not used. Names no file.
pub(super) fn stinger_refusal(error: &StingerError, language: Language) -> String {
    match error {
        StingerError::Unreadable(reason) => because(Key::StudioStingerRefused, reason, language),
        StingerError::Transition(error) => refusal(*error, language),
    }
}

/// `key` with its `{reason}`, a sentence a loader said.
pub(super) fn because(key: Key, reason: &str, language: Language) -> String {
    let reason = Reason::from(reason).said_in(language);
    fill(key, language, &[("reason", &reason)])
}

/// `key` with its `{min}` and `{max}`.
pub(super) fn range_text(key: Key, min: u32, max: u32, language: Language) -> String {
    fill(
        key,
        language,
        &[("min", &min.to_string()), ("max", &max.to_string())],
    )
}

#[cfg(test)]
mod tests {
    use openrecord_domain::studio::StingerSettings;

    use super::*;

    #[test]
    fn a_transition_is_said_in_both_languages() {
        let wipe = Transition::wipe_toward(WipeDirection::Up, 900).unwrap();
        assert_eq!(summary(wipe, Language::English), "Wipe, 900 ms · Upwards");
        assert_eq!(
            summary(wipe, Language::French),
            "Volet, 900\u{a0}ms · Vers le haut"
        );
        assert_eq!(summary(Transition::CUT, Language::English), "Cut");
        assert_eq!(
            summary(Transition::DEFAULT, Language::French),
            "Fondu, 300\u{a0}ms"
        );
        assert_eq!(
            summary(Transition::stinger(1_200, 600).unwrap(), Language::English),
            "Stinger, 1200 ms"
        );
    }

    #[test]
    fn only_whole_milliseconds_are_read() {
        for (typed, ms) in [
            ("300", Some(300)),
            (" 300 ms ", Some(300)),
            ("300ms", Some(300)),
            ("0", Some(0)),
            ("", None),
            ("ms", None),
            ("-300", None),
            ("+300", None),
            ("0.3", None),
            ("99999999999", None),
        ] {
            assert_eq!(parse_ms(typed), ms, "{typed:?}");
        }
    }

    #[test]
    fn every_kind_and_rate_offered_is_taken() {
        for kind in KINDS {
            assert!(Transition::new(kind, 300).is_ok());
        }
        assert_eq!(RATES[FIRST_RATE], 30);
        for fps in RATES {
            assert!(StingerSettings::new("frames", rate(fps), 0).is_ok());
        }
    }

    #[test]
    fn too_many_pairs_are_refused_in_the_language_of_the_user() {
        for error in [StudioError::TooManyPairs, StudioError::TooManyPairsInAll] {
            let english = refusal(error, Language::English);
            let french = refusal(error, Language::French);
            assert!(english.contains("pairs of scenes"), "{english}");
            assert!(french.contains("paires") && french != english, "{french}");
        }
        let all = refusal(StudioError::TooManyPairsInAll, Language::French);
        assert!(all.contains("5000"), "{all}");
    }

    #[test]
    fn a_refusal_says_what_to_do() {
        assert_eq!(
            refusal(
                StudioError::TransitionDuration(TransitionKind::Fade),
                Language::English
            ),
            "Enter a whole number from 50 to 20000."
        );
        assert_eq!(
            stinger_refusal(
                &StingerError::Unreadable("The stinger folder could not be read.".into()),
                Language::French
            ),
            "Le stinger n’a pas été utilisé\u{a0}: Le dossier du stinger n’a pas pu être lu."
        );
        // What the loader says of a cut point past the images found, of an
        // image it cannot read, and of a kept stinger now too short.
        for (said, french) in [
            (
                "The stinger's frames cannot be played with this frame rate and cut point.",
                "Les images du stinger ne peuvent pas être jouées à ce rythme avec ce point de coupe.",
            ),
            (
                "Stinger frame 3 of 40: The image file is damaged or not an image.",
                "Image 3 sur 40 du stinger\u{a0}: Le fichier image est endommagé ou n’est pas une image.",
            ),
            (
                "a stinger lasts between 50 and 20000 milliseconds",
                "un stinger dure de 50 à 20000\u{a0}millisecondes",
            ),
            (
                "a stinger's cut point is within its length",
                "le point de coupe d’un stinger est dans sa durée",
            ),
        ] {
            assert_eq!(
                because(Key::StudioStingerNotReady, said, Language::French),
                format!("Le stinger est joué comme une coupe\u{a0}: {french}")
            );
        }
        assert!(stinger_refusal(
            &StingerError::Transition(StudioError::TransitionDuration(TransitionKind::Stinger)),
            Language::English
        )
        .contains("from 50 to 20000"));
    }
}
