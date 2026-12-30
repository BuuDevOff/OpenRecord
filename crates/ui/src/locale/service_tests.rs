//! The sentences and the refusals the workspace's crates write and hand to
//! the interface have a translation (ADR-0294): a check over their sources, so
//! that a sentence reworded or added there fails here until the catalog
//! follows.

use std::path::{Path, PathBuf};

use openrecord_application::ports::encoding::BackendKind;
use openrecord_application::services::encoder_settings::encoder_choice::{
    EncoderChoice, EncoderInUse, PassedOver,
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
    "../compositor/src",
];

/// Sentences that are not handed to the interface as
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
        "The active scene, {}×{} at {} fps, {}.",
        "the last slot, H.264 (NVENC), is two of the catalog's",
    ),
    (
        "Captures are left out of what fills a delay.",
        "said to the scene's drawing, which leaves the item out",
    ),
];

/// Files whose sentences the interface does not look up by their words,
/// with the reason. One listed here must still need to be.
const ELSEWHERE: &[(&str, &str)] = &[
    (
        "ports/browser_page.rs",
        "said by the variant of the problem",
    ),
    (
        "ports/plugin_pictures.rs",
        "said by the variant of the problem",
    ),
    (
        "audio_engine/sound_problems.rs",
        "said by the variant of the problem",
    ),
    (
        "capture/src/audio_file.rs",
        "read back as a problem of a sound",
    ),
    ("system_files/sound.rs", "read back as a problem of a sound"),
    (
        "system_files/refusals.rs",
        "the catalog names the kind of file",
    ),
    ("ports/chat.rs", "said by the variant of the error"),
    (
        "ports/chat/pictures.rs",
        "a picture not shown leaves its text, never a reason",
    ),
    (
        "ports/global_hotkeys.rs",
        "said by the variant of the error",
    ),
    ("ports/keep_awake.rs", "for the log"),
    ("ports/notifications.rs", "for the log"),
    ("ports/plugin_host.rs", "said by the variant of the error"),
    (
        "ports/plugin_registry.rs",
        "said by the variant of the error",
    ),
    (
        "ports/plugin_showcase.rs",
        "said by the variant of the error",
    ),
    (
        "plugin_catalog/install.rs",
        "said by the variant of the error",
    ),
    (
        "ports/profile_import.rs",
        "said by the variant of the error",
    ),
    ("ports/clip_import.rs", "said by the variant of the error"),
    (
        "ports/settings_archive.rs",
        "said by the variant of the error",
    ),
    ("services/alerts.rs", "said by the variant of the refusal"),
    ("live/upload.rs", "said from the figures of the warning"),
    (
        "services/adaptive_policy.rs",
        "said from the fields of the step",
    ),
    (
        "destinations/metadata.rs",
        "said by the platform and the variant",
    ),
    ("program_output/stream_bitrate.rs", "for the log"),
    (
        "ports/recovery.rs",
        "the reports of a check, for the log and the tools",
    ),
    (
        "services/recovery.rs",
        "pieces of a sentence; the catalog has it whole",
    ),
    ("stingers/in_memory.rs", "a stand-in the tests use"),
    (
        "capture/src/video_file.rs",
        "the catalog names the kind of file",
    ),
];

/// The sources of the errors whose words reach a page through a slot, from
/// this crate's folder: every message of theirs is in the catalog.
const REFUSALS: &[&str] = &[
    "../domain/src/audio_routing/commands.rs",
    "../domain/src/audio_routing/effects.rs",
    "../domain/src/audio_routing/sends.rs",
    "../domain/src/audio_routing/validate.rs",
    "../domain/src/audio_routing/monitoring.rs",
    "../domain/src/audio_routing/node_editor/clipboard.rs",
    "../domain/src/audio_routing/node_editor/edit.rs",
    "../domain/src/studio.rs",
    "../application/src/ports/audio.rs",
    "../application/src/ports/audio/endpoint_details.rs",
    "../application/src/ports/audio_engine.rs",
    "../application/src/ports/capture.rs",
    "../application/src/ports/encoding.rs",
    "../application/src/ports/instant_delay.rs",
    "../application/src/ports/live.rs",
    "../application/src/ports/muxing.rs",
    "../application/src/ports/oauth.rs",
    "../application/src/ports/recorder.rs",
    "../application/src/ports/recording_library.rs",
    "../application/src/ports/recycle_bin.rs",
    "../application/src/ports/remux.rs",
    "../application/src/ports/remux/stems.rs",
    "../application/src/ports/startup_recovery.rs",
    "../application/src/ports/virtual_camera.rs",
    "../application/src/services/audio_plan/monitoring.rs",
    "../application/src/services/audio_routing.rs",
    "../application/src/services/live/relay.rs",
    "../application/src/services/pause.rs",
    "../application/src/services/recording.rs",
    "../application/src/services/remux/stems.rs",
    "../application/src/services/screenshot.rs",
    "../application/src/services/updates.rs",
    "../application/src/services/video_devices/negotiation.rs",
    "../application/src/services/virtual_camera.rs",
];

/// Messages of [`REFUSALS`] that hold another in full, or that a page says
/// by the variant.
const HELD: &[(&str, &str)] = &[
    ("7: 7", "each reason is in the catalog after its subject"),
    (
        "a 7 lasts between 7 and 7 milliseconds",
        "the transition's fields say the bounds by the variant",
    ),
    (
        "no default 7 audio endpoint",
        "the catalog has one for each direction",
    ),
    (
        "audio endpoint flow mismatch: expected 7, found 7",
        "the catalog has one for each direction",
    ),
    (
        "audio endpoint is not active (7)",
        "the catalog has one for each state",
    ),
    (
        "device lost (recoverable=7)",
        "the catalog has one for each case",
    ),
];

/// `text`, a literal as a source writes it, with a number in each slot.
fn filled(text: &str) -> String {
    let mut said = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        said.push_str(before);
        said.push('7');
        rest = after.split_once('}').map_or("", |(_, tail)| tail);
    }
    said + rest
}

/// The sentences `source` writes, constants and formats alike.
fn sentences(source: &str) -> Vec<String> {
    literals(source)
        .into_iter()
        .map(|literal| literal.text.replace("\\\"", "\""))
        .filter(|words| {
            words.starts_with(char::is_uppercase) && words.ends_with('.') && words.contains(' ')
        })
        .collect()
}

/// The messages of the errors `source` declares: `#[error("words {slot}")]`.
fn messages(source: &str) -> Vec<String> {
    source
        .match_indices("#[error(")
        .filter_map(|(at, start)| {
            let after = source[at + start.len()..].trim_start();
            let literal = after.starts_with('"').then(|| literals(after))?;
            Some(filled(&literal.into_iter().next()?.text))
        })
        .filter(|message| message != "7")
        .collect()
}

/// The sources that ship, not the tests nor the stand-ins only they use.
fn shipped(path: &Path) -> bool {
    let name = path.to_string_lossy().replace('\\', "/");
    !name.contains("test") && !name.contains("fake")
}

#[test]
fn every_sentence_the_services_write_has_a_french_one() {
    let mut read = 0;
    let mut missing = Vec::new();
    let mut needed = vec![false; ELSEWHERE.len()];
    for folder in CRATES {
        let mut files: Vec<PathBuf> = Vec::new();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(folder);
        walk(&root, &mut files);
        for file in files.into_iter().filter(|file| shipped(file)) {
            let name = file.to_string_lossy().replace('\\', "/");
            let source = std::fs::read_to_string(&file).expect("a readable source");
            for sentence in sentences(&source) {
                read += 1;
                if NOT_SHOWN.iter().any(|(words, _)| *words == sentence)
                    || translated(&filled(&sentence), Language::French).is_some()
                {
                    continue;
                }
                if let Some(index) = ELSEWHERE.iter().position(|(end, _)| name.ends_with(end)) {
                    needed[index] = true;
                } else {
                    let name = file.file_name().unwrap_or_default().to_string_lossy();
                    missing.push(format!("{name}: {sentence:?}"));
                }
            }
        }
    }
    assert!(read >= 200, "only {read} sentences were read");
    assert!(
        missing.is_empty(),
        "sentences without a French one (add them to the service area of the catalog):\n{}",
        missing.join("\n")
    );
    let listed: Vec<&str> = ELSEWHERE
        .iter()
        .zip(needed)
        .filter_map(|((file, _), needed)| (!needed).then_some(*file))
        .collect();
    assert!(
        listed.is_empty(),
        "listed as said elsewhere, but the catalog has all their sentences: {listed:?}"
    );
}

/// An edit of the routing a page refuses, a device it cannot open, a
/// recording that does not start: the reason stands inside a French line.
#[test]
fn every_refusal_a_page_repeats_has_a_french_one() {
    let mut read = 0;
    let mut missing = Vec::new();
    for file in REFUSALS {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
        let source = std::fs::read_to_string(&path).expect("a readable source");
        for message in messages(&source) {
            read += 1;
            let held = HELD.iter().any(|(words, _)| *words == message);
            if !held && translated(&message, Language::French).is_none() {
                missing.push(format!("{file}: {message:?}"));
            }
        }
    }
    assert!(read >= 150, "only {read} messages were read");
    assert!(
        missing.is_empty(),
        "refusals without a French one (add them to the refusals of the catalog):\n{}",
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
    // And of a chosen graphics card that is not there (ADR-0345).
    let note = EncoderChoice {
        encoder: av1,
        passed: vec![PassedOver::ChosenCardMissing],
    }
    .fallback_note()
    .expect("the choice is not followed");
    assert!(translated(&note, Language::French).is_some(), "{note}");
}

/// The messages of [`HELD`] whose slot is a value of ours: each value has
/// its own sentence.
#[test]
fn each_state_of_a_device_is_said_in_french() {
    use openrecord_application::ports::audio::{AudioDeviceError, AudioFlow, EndpointState};
    use openrecord_application::ports::capture::CaptureError;

    let (render, capture) = (AudioFlow::Render, AudioFlow::Capture);
    let flows = [(render, capture), (capture, render)]
        .map(|(expected, actual)| AudioDeviceError::WrongFlow { expected, actual }.to_string());
    let states = [
        EndpointState::Disabled,
        EndpointState::NotPresent,
        EndpointState::Unplugged,
    ]
    .map(|state| AudioDeviceError::NotActive(state).to_string());
    let lost =
        [true, false].map(|recoverable| CaptureError::DeviceLost { recoverable }.to_string());
    for said in flows.iter().chain(&states).chain(&lost) {
        assert!(translated(said, Language::French).is_some(), "{said}");
    }
}

/// A refusal inside the line of a page, as the page fills it.
#[test]
fn a_refusal_stands_in_french_inside_a_french_line() {
    let line = |key, slot, said: &str| super::fill(key, Language::French, &[(slot, said)]);
    let pending = line(Key::AudioPending, "issue", "no track is recorded");
    assert!(
        pending.contains("(aucune piste n’est enregistrée)"),
        "{pending}"
    );
    let relay = line(Key::UploadRelayUrlRefused, "reason", "the URL has no host");
    assert!(relay.contains("l’adresse n’a pas de nom"), "{relay}");
    let record = line(
        Key::ServiceCouldNotStartRecording,
        "error",
        "muxer: i/o error: something nobody wrote",
    );
    assert!(
        record.contains("écriture du fichier\u{a0}: le fichier n’a pas pu être écrit"),
        "{record}"
    );
}

/// Settings names the page "Délai instantané", so what sends the user there
/// says the same.
#[test]
fn french_names_the_delay_as_its_page_does() {
    let page = super::text(Key::CategoryInstantDelay, Language::French);
    assert_eq!(page, "Délai instantané");
    for key in Key::ALL {
        let french = super::text(*key, Language::French);
        assert!(!french.contains("Instant Delay"), "{key:?}: {french}");
    }
}
