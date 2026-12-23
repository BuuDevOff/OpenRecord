//! The sentences the workspace's crates keep as constants and hand to the
//! interface have a translation (ADR-0294): a check over their sources, so
//! that a sentence reworded or added there fails here until the catalog
//! follows.

use std::path::{Path, PathBuf};

use openrecord_application::ports::encoding::BackendKind;
use openrecord_application::services::encoder_settings::encoder_choice::{
    EncoderChoice, EncoderInUse,
};

use super::coverage_tests::{literals, walk};
use super::service::translated;
use super::{Key, Language};

/// The crates whose sentences reach the interface through a port, from
/// this crate's folder.
const CRATES: &[&str] = &[
    "../../apps/desktop/src",
    "../application/src",
    "../capture/src",
    "../virtual-camera/src",
];

/// Constants that are sentences but are not handed to the interface as
/// they are, with the reason.
const NOT_SHOWN: &[(&str, &str)] = &[
    (
        "The scene chosen to fill the delay is not in the scene collection that is open.",
        "logged only: the last moments play instead",
    ),
    (
        "The scene chosen to fill the delay could not be drawn.",
        "logged only: the last moments play instead",
    ),
    (
        "This build cannot draw a scene to fill the delay.",
        "logged only: the last moments play instead",
    ),
    (
        "Captures are left out of what fills a delay.",
        "said to the scene's drawing, which leaves the item out",
    ),
];

/// The sentences `source` declares: `const NAME: &str = "Words.";`.
fn sentences(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (at, declared) in source.match_indices(": &str =") {
        let after = source[at + declared.len()..].trim_start();
        if !after.starts_with('"') {
            continue;
        }
        let Some(literal) = literals(after).into_iter().next() else {
            continue;
        };
        let words = literal.text.replace("\\\"", "\"");
        if words.starts_with(char::is_uppercase) && words.ends_with('.') && words.contains(' ') {
            found.push(words);
        }
    }
    found
}

/// The sources that ship, not the tests nor the stand-ins only they use.
fn shipped(path: &Path) -> bool {
    let name = path.to_string_lossy().replace('\\', "/");
    !name.contains("test") && !name.contains("fake")
}

#[test]
fn every_sentence_the_services_keep_has_a_french_one() {
    let mut read = 0;
    let mut missing = Vec::new();
    for folder in CRATES {
        let mut files: Vec<PathBuf> = Vec::new();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(folder);
        walk(&root, &mut files);
        for file in files.into_iter().filter(|file| shipped(file)) {
            let source = std::fs::read_to_string(&file).expect("a readable source");
            for sentence in sentences(&source) {
                read += 1;
                let listed = NOT_SHOWN.iter().any(|(words, _)| *words == sentence);
                if !listed && translated(&sentence, Language::French).is_none() {
                    let name = file.file_name().unwrap_or_default().to_string_lossy();
                    missing.push(format!("{name}: {sentence:?}"));
                }
            }
        }
    }
    assert!(read >= 60, "only {read} sentences were read");
    assert!(
        missing.is_empty(),
        "sentences without a French one (add them to the service area of the catalog):\n{}",
        missing.join("\n")
    );
}

/// Every key of the service area is a sentence of a service: a slot where
/// it writes a value, and no two alike.
#[test]
fn no_two_sentences_of_the_services_are_the_same() {
    let mut seen = std::collections::HashSet::new();
    for key in Key::ALL
        .iter()
        .filter(|key| key.id().starts_with("service."))
    {
        let english = super::text(*key, Language::English);
        assert!(seen.insert(english), "{key:?}: {english:?} is there twice");
    }
}

/// What Record says of an encoder that gave way to the next one
/// (ADR-0330), whatever the card's maker.
#[test]
fn every_note_of_an_encoder_that_gave_way_has_a_french_one() {
    let cards = [
        BackendKind::HardwareNvidia,
        BackendKind::HardwareAmd,
        BackendKind::HardwareIntel,
        BackendKind::HardwareOther,
    ]
    .map(EncoderInUse::HardwareH264);
    let microsoft = EncoderInUse::MicrosoftH264;
    let av1 = EncoderInUse::SoftwareAv1;
    let given_way = cards
        .into_iter()
        .flat_map(|card| [(card, microsoft), (card, av1)])
        .chain([(microsoft, av1)]);
    for (refused, encoder) in given_way {
        let note = EncoderChoice {
            encoder,
            passed: refused.refusal().into_iter().collect(),
        }
        .fallback_note()
        .expect("an encoder gave way");
        let french = translated(&note, Language::French);
        assert!(french.is_some(), "{note}");
    }
}
