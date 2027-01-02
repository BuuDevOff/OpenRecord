//! The sentences the services say through their ports, in the language of
//! the interface (ADR-0294).
//!
//! Many ports carry why something failed, or what is missing, as one
//! English sentence for the user: the recorder, Go Live, the preview, the
//! sources, recovery, the library. The log keeps that sentence. The
//! catalog has each of them under an identifier that starts with
//! `service.`, whose English text is the service's own, with a slot where
//! the service writes a name or a number. This module finds the entry a
//! sentence was made from, takes the values of its slots and fills the
//! translation with them; a value that is a sentence of a service itself
//! is translated too.
//!
//! The recorder also says why the recordings folder cannot be used, in the
//! words the Recording page has its own entries for
//! ([`FOLDER_PROBLEMS`]): those are found too.
//!
//! A sentence the catalog lacks stays in English rather than being
//! guessed. The tests of the services' crates are not needed to notice
//! one: `service_tests.rs` reads their sources, and `desktop`'s
//! `french_tests` hold the sentences the app wires to the catalog.

use std::collections::HashMap;
use std::sync::LazyLock;

use openrecord_application::ErrorCause;

use super::reason::cause_key;
use super::{catalog, text, Key, Language};

/// What the layer an error came through writes before it, which says
/// nothing to the user.
const LAYERS: [&str; 1] = ["adapter failure: "];

/// Where the Recording page's entries of a recordings folder that cannot
/// be used start: the English of each is the port's own sentence
/// (`FolderProblem`), which a start puts after "Could not start
/// recording: ".
const FOLDER_PROBLEMS: &str = "settings.recording.folder.problem.";

/// The slots that hold why something failed.
const CAUSES: [&str; 3] = ["error", "reason", "what"];

/// The slots that hold a name the user or the system gave: a source named
/// "stereo" keeps its name.
const NAMES: [&str; 5] = ["name", "names", "copy", "folder", "backend"];

/// The slots that hold a quantity, whose decimals most languages write
/// after a comma.
const QUANTITIES: [&str; 11] = [
    "count",
    "needed",
    "available",
    "free",
    "most",
    "duration",
    "size",
    "period",
    "latency",
    "expected",
    "found",
];

/// What stands between the items of a list a service writes: the nodes of
/// a feedback loop, the reasons of a note.
const LISTS: [&str; 2] = [" → ", "; "];

/// How deep a value of a slot is translated in turn: "Could not go live:
/// The PC canvas cannot stream: the chosen canvas no longer exists."
const DEPTH: usize = 4;

/// A piece of a sentence with slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Piece {
    /// Written as is.
    Written(&'static str),
    /// The value of this slot.
    Slot(&'static str),
}

/// The services' sentences: those without a slot by their English, then
/// those with some, the most written words first, so that the most
/// precise one is found.
struct Sentences {
    whole: HashMap<&'static str, Key>,
    slotted: Vec<(Key, Vec<Piece>)>,
}

static SENTENCES: LazyLock<Sentences> = LazyLock::new(|| {
    let mut whole = HashMap::new();
    let mut slotted = Vec::new();
    for key in Key::ALL
        .iter()
        .copied()
        .filter(|key| key.id().starts_with("service."))
    {
        let english = catalog::english(key);
        let pieces = pieces(english);
        if pieces.len() == 1 && matches!(pieces[0], Piece::Written(_)) {
            whole.insert(english, key);
        } else {
            slotted.push((key, pieces));
        }
    }
    for key in Key::ALL
        .iter()
        .copied()
        .filter(|key| key.id().starts_with(FOLDER_PROBLEMS))
    {
        // A sentence several services say has its own entry already.
        whole.entry(catalog::english(key)).or_insert(key);
    }
    slotted.sort_by_key(|(_, pieces)| std::cmp::Reverse(written(pieces)));
    Sentences { whole, slotted }
});

/// How many bytes of `pieces` are written, not values.
fn written(pieces: &[Piece]) -> usize {
    pieces
        .iter()
        .map(|piece| match piece {
            Piece::Written(words) => words.len(),
            Piece::Slot(_) => 0,
        })
        .sum()
}

/// `template` cut at its `{slot}`s.
fn pieces(template: &'static str) -> Vec<Piece> {
    let mut found = Vec::new();
    let mut rest = template;
    while let Some((before, after)) = rest.split_once('{') {
        let Some((name, tail)) = after.split_once('}') else {
            break;
        };
        if !before.is_empty() {
            found.push(Piece::Written(before));
        }
        found.push(Piece::Slot(name));
        rest = tail;
    }
    if !rest.is_empty() {
        found.push(Piece::Written(rest));
    }
    found
}

/// Whether the slot `name` may hold `value`: "input 3" is a part of the
/// routing and "input device" is not, "1.5 MB" is a size and "the URL is
/// longer than 2048 bytes" is not.
fn fits(name: &str, value: &str) -> bool {
    match name {
        "id" => value.bytes().all(|byte| byte.is_ascii_digit()),
        "count" => value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.'),
        _ => true,
    }
}

/// The values the slots of `pieces` have in `said`, or `None` when `said`
/// was not made from them. A value ends where the next written piece
/// starts; the last piece, when written, is what `said` ends with.
fn values<'a>(pieces: &[Piece], said: &'a str) -> Option<Vec<(&'static str, &'a str)>> {
    let mut found = Vec::new();
    let mut rest = said;
    let mut at = 0;
    while at < pieces.len() {
        match pieces[at] {
            Piece::Written(words) => {
                rest = rest.strip_prefix(words)?;
                at += 1;
            }
            Piece::Slot(name) => {
                let end = match pieces.get(at + 1) {
                    None => rest.len(),
                    Some(Piece::Written(words)) if at + 2 == pieces.len() => {
                        rest.strip_suffix(words)?.len()
                    }
                    Some(Piece::Written(words)) => rest.find(words)?,
                    // Two slots side by side: nothing tells them apart.
                    Some(Piece::Slot(_)) => return None,
                };
                if end == 0 || !fits(name, &rest[..end]) {
                    return None;
                }
                found.push((name, &rest[..end]));
                rest = &rest[end..];
                at += 1;
            }
        }
    }
    rest.is_empty().then_some(found)
}

/// `said`, a sentence of a service in English, in `language`; `None` when
/// the catalog does not have it.
pub(super) fn translated(said: &str, language: Language) -> Option<String> {
    translated_within(said, language, DEPTH).or_else(|| {
        // A clause of a service that a page wrote as a sentence.
        let (first, clause) = said.strip_suffix('.')?.split_at_checked(1)?;
        let clause = format!("{}{clause}", first.to_lowercase());
        let translated = translated_within(&clause, language, DEPTH)?;
        let mut letters = translated.chars();
        let first: String = letters.next()?.to_uppercase().collect();
        Some(format!("{first}{}.", letters.as_str()))
    })
}

/// `said`, why something failed as a service or an adapter wrote it, in
/// `language`: its sentence, or what it comes down to; `None` when
/// neither is known, so that its own words are kept.
pub(super) fn cause_words(said: &str, language: Language) -> Option<String> {
    translated(said, language).or_else(|| cause(said, language))
}

/// `value`, what the slot `name` of a service's sentence holds, in
/// `language`.
fn value_words(name: &str, value: &str, language: Language, depth: usize) -> String {
    if NAMES.contains(&name) {
        return value.to_owned();
    }
    let translated = |value: &str| {
        let depth = depth.checked_sub(1)?;
        translated_within(value, language, depth)
    };
    if let Some(words) = translated(value) {
        return words;
    }
    if CAUSES.contains(&name) {
        // A whole sentence whose full stop became its place's: "The
        // Mobile canvas cannot stream: The encoder could not start."
        if let Some(words) = translated(&format!("{value}.")) {
            return words.strip_suffix('.').map(str::to_owned).unwrap_or(words);
        }
    }
    for separator in LISTS {
        if value.contains(separator) {
            let items: Vec<String> = value
                .split(separator)
                .map(|item| translated(item).unwrap_or_else(|| item.to_owned()))
                .collect();
            let separator = match (separator, language) {
                ("; ", Language::French) => "\u{a0}; ",
                (separator, _) => separator,
            };
            return items.join(separator);
        }
    }
    if CAUSES.contains(&name) {
        if let Some(words) = cause(value, language) {
            return words;
        }
    }
    if QUANTITIES.contains(&name) {
        return language.number(value.to_owned());
    }
    value.to_owned()
}

/// `value` with the point of its decimals as a comma: "1.5" is "1,5".
pub(super) fn decimal_comma(value: &str) -> String {
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    match value.split_once('.') {
        Some((before, after))
            if digit(before.chars().next_back()) && digit(after.chars().next()) =>
        {
            format!("{before},{after}")
        }
        _ => value.to_owned(),
    }
}

fn translated_within(said: &str, language: Language, depth: usize) -> Option<String> {
    let said = LAYERS
        .iter()
        .find_map(|layer| said.strip_prefix(layer))
        .unwrap_or(said);
    if let Some(key) = SENTENCES.whole.get(said) {
        return Some(text(*key, language).to_owned());
    }
    SENTENCES.slotted.iter().find_map(|(key, pieces)| {
        let values = values(pieces, said)?;
        let values: Vec<(&str, String)> = values
            .into_iter()
            .map(|(name, value)| {
                // "The {name} canvas cannot stream": a name of the app's own.
                let of_canvas = name == "name" && catalog::english(*key).contains("{name} canvas");
                let words = if of_canvas {
                    super::canvas_name(value, language).to_owned()
                } else {
                    value_words(name, value, language, depth)
                };
                (name, words)
            })
            .collect();
        let slots: Vec<(&str, &str)> = values
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        Some(super::fill(*key, language, &slots))
    })
}

/// What `said`, a failure an adapter wrote, comes down to: always known
/// for an application error, which names itself, so that its English never
/// stands in another language's sentence. `None` for other words nothing
/// is known of, which are kept.
fn cause(said: &str, language: Language) -> Option<String> {
    let cause = ErrorCause::of_failure(said)
        .or_else(|| Some(ErrorCause::of_text(said)).filter(|cause| *cause != ErrorCause::Other))?;
    Some(text(cause_key(cause), language).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn french(said: &str) -> Option<String> {
        translated(said, Language::French)
    }

    #[test]
    fn a_sentence_is_found_by_its_english() {
        assert_eq!(
            french("The stream could not start.").as_deref(),
            Some("Le stream n’a pas pu démarrer.")
        );
        assert_eq!(
            french("This system does not allow this window to be captured.").as_deref(),
            Some("Ce système n’autorise pas la capture de cette fenêtre.")
        );
        assert_eq!(french("Something nobody wrote."), None);
    }

    #[test]
    fn names_and_numbers_go_where_french_puts_them() {
        assert_eq!(
            french("Primary display, 1920×1080 at 30 fps, H.264 (NVENC).").as_deref(),
            Some("Écran principal, 1920×1080 à 30\u{a0}images/s, H.264 (NVENC).")
        );
        // The encoder's name is a word of the catalog itself.
        assert_eq!(
            french("The active scene, 640×360 at 30 fps, AV1 (software).").as_deref(),
            Some("La scène active, 640×360 à 30\u{a0}images/s, AV1 (logiciel).")
        );
        assert_eq!(
            french("WebM cannot hold AAC sound.").as_deref(),
            Some("WebM n’accepte pas le son AAC.")
        );
    }

    #[test]
    fn a_reason_inside_a_sentence_is_translated_too() {
        assert_eq!(
            french(
                "Could not go live: The PC canvas cannot stream: the chosen canvas no longer \
                 exists."
            )
            .as_deref(),
            Some(
                "Impossible de passer en direct\u{a0}: Le canevas PC ne peut pas être \
                 diffusé\u{a0}: le canevas choisi n’existe plus."
            )
        );
        // A reason that is a sentence of its own lost its full stop.
        assert_eq!(
            french(
                "Could not go live: The Mobile canvas cannot stream: Resume the recording before \
                 going live."
            )
            .as_deref(),
            Some(
                "Impossible de passer en direct\u{a0}: Le canevas Mobile ne peut pas être \
                 diffusé\u{a0}: Reprenez l’enregistrement avant de passer en direct."
            )
        );
        // What a canvas that does not start says to do is kept whole.
        assert_eq!(
            french(
                "Could not go live: The Mobile canvas cannot stream: No scene is on air on this \
                 canvas: add a scene first."
            )
            .as_deref(),
            Some(
                "Impossible de passer en direct\u{a0}: Le canevas Mobile ne peut pas être \
                 diffusé\u{a0}: Aucune scène n’est à l’antenne sur ce canevas\u{a0}: ajoutez \
                 d’abord une scène."
            )
        );
        let refused = "The Mobile canvas is not recorded: The encoder could not start: close \
                       other apps that record or stream, or turn off a canvas you do not need, \
                       then try again.";
        assert_eq!(
            french(refused).as_deref(),
            Some(
                "Le canevas Mobile n’est pas enregistré\u{a0}: L’encodeur n’a pas pu \
                 démarrer\u{a0}: fermez les autres applications qui enregistrent ou diffusent, \
                 ou éteignez un canevas dont vous n’avez pas besoin, puis réessayez."
            )
        );
        // What the system said comes down to a cause.
        let denied = if cfg!(windows) { 5 } else { 13 };
        assert_eq!(
            french(&format!(
                "storage failed: adapter failure: cannot access destinations.json: No. (os \
                 error {denied})"
            ))
            .as_deref(),
            Some("l’enregistrement a échoué\u{a0}: le système a refusé l’accès")
        );
        assert_eq!(
            french("The sign-in timed out.").as_deref(),
            Some("La connexion a pris trop de temps.")
        );
        // An unknown reason keeps its words inside a known sentence.
        assert_eq!(
            french("cannot start the installer: xyz").as_deref(),
            Some("le programme d’installation n’a pas pu démarrer\u{a0}: xyz")
        );
    }

    #[test]
    fn an_adapter_s_failure_is_never_left_in_english() {
        let known = "adapter failure: cannot access preferences.json: denied (os error 1)";
        let said = cause_words(known, Language::French).expect("a cause");
        assert!(!said.contains("adapter"), "{said}");
        assert_eq!(
            cause_words("adapter failure: something nobody wrote", Language::French).as_deref(),
            Some("le système ou un fichier l’a refusé")
        );
        assert_eq!(
            french("storage failed: adapter failure: something nobody wrote").as_deref(),
            Some("l’enregistrement a échoué\u{a0}: le système ou un fichier l’a refusé")
        );
        assert_eq!(
            cause_words("something nobody wrote", Language::French),
            None
        );
        // What the switch of the web pages says, in its page's own line.
        assert_eq!(
            french("The choice was not saved (permission denied).").as_deref(),
            Some("Le choix n’a pas été enregistré (accès refusé).")
        );
    }

    #[test]
    fn a_part_of_the_routing_is_named_and_a_name_is_kept() {
        assert_eq!(
            french("the trim of input 3 must be a gain from silence to +24 dB").as_deref(),
            Some(
                "le gain d’entrée doit être compris entre le silence et +24\u{a0}dB \
                 (entrée 3)"
            )
        );
        assert_eq!(
            french("feedback loop: input 1 → bus 2 → input 1").as_deref(),
            Some("le son tourne en boucle\u{a0}: entrée 1 → bus 2 → entrée 1")
        );
        assert_eq!(
            french("Windows could not finish removing the camera.").as_deref(),
            Some("Windows n’a pas pu terminer la suppression de la caméra.")
        );
        // Not the number of a part, nor a size.
        assert_eq!(french("input device gone"), None);
        assert_eq!(french("the text is longer than 99 bytes"), None);
        assert_eq!(
            french("The stereo canvas is not recorded: too many canvases").as_deref(),
            Some("Le canevas stereo n’est pas enregistré\u{a0}: trop de canevas")
        );
        assert_eq!(
            french("Recording on an encoder of its own: it uses another codec than the stream; it uses another size than the stream.").as_deref(),
            Some(
                "Enregistrement sur un encodeur à part\u{a0}: il utilise un autre codec que le \
                 stream\u{a0}; il utilise une autre taille que le stream."
            )
        );
    }

    #[test]
    fn a_quantity_takes_the_comma_and_a_layout_does_not() {
        let said = french(
            "Fragment 4 is damaged (its header is malformed); it and everything after it, 1.5 \
             MB, cannot be used.",
        );
        assert_eq!(
            said.as_deref(),
            Some(
                "Le fragment 4 est endommagé (son en-tête est mal formé)\u{a0}; lui et tout ce \
                 qui suit, 1,5\u{a0}Mo, ne peuvent pas servir."
            )
        );
        assert_eq!(
            french("The file lasts 8.5 s, but its journal recorded 14 s.").as_deref(),
            Some("Le fichier dure 8,5 s, mais son journal en a noté 14 s.")
        );
        assert_eq!(
            french("track 2 is 5.1, which Opus cannot encode").as_deref(),
            Some("la piste 2 est en 5.1, ce que Opus ne peut pas encoder")
        );
    }

    #[test]
    fn portuguese_says_the_services_with_its_own_comma() {
        let portuguese = |said| translated(said, Language::Portuguese);
        let said = portuguese("The file lasts 8.5 s, but its journal recorded 14 s.");
        assert!(said.is_some_and(|said| said.contains("8,5\u{a0}s") || said.contains("8,5 s")));
        assert_eq!(portuguese("Something nobody wrote."), None);
    }

    #[test]
    fn every_sentence_of_the_services_finds_itself() {
        for key in Key::ALL
            .iter()
            .filter(|key| key.id().starts_with("service."))
        {
            let english = text(*key, Language::English);
            // A slot filled with its own name, or a number.
            let said = english
                .replace("{id}", "7")
                .replace("{count}", "7")
                .replace(['{', '}'], "");
            let found = translated(&said, Language::English);
            assert_eq!(found.as_deref(), Some(said.as_str()), "{key:?}");
            let in_french = french(&said).expect("a translation");
            assert_ne!(in_french, said, "{key:?}");
        }
    }

    #[test]
    fn the_layer_an_error_came_through_is_left_out() {
        assert_eq!(
            french("adapter failure: The disk is full.").as_deref(),
            Some("Le disque est plein.")
        );
    }
}
