//! The codec of recordings on the Recording page (ADR-0343): offered
//! where the format takes VP9 and the computer has an encoder, chosen from
//! the keyboard, and the reason said, in both languages, where it has
//! none. The section runs in GPUI's test window over in-memory ports.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{Entity, VisualTestContext};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::recorder::{RecordingCodec, RecordingContainer};
use openrecord_application::services::encoder_settings::output::OutputEncoder;
use openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource;
use openrecord_application::services::remux::AutoRemux;

use super::codec::{shown, Found, Shown, CODEC_FOCUS};
use super::output::{OutputChoice, CONTAINER_FOCUS};
use super::output_tests::{control, frame, open_with, press, tab_to};
use crate::locale::{text, Key, Language};
use crate::services::UiServices;
use crate::views::settings::SettingsView;

/// The encoders of a computer, whether VP9 is among them set by the test.
#[derive(Debug, Default)]
struct Encoders {
    vp9: Mutex<Option<bool>>,
    av1: AtomicBool,
    asked: AtomicUsize,
}

impl OutputEncoderSource for Encoders {
    fn output_encoder(&self) -> Option<OutputEncoder> {
        None
    }

    fn records_vp9(&self) -> Option<bool> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        *self.vp9.lock().unwrap()
    }

    fn records_av1(&self) -> Option<bool> {
        Some(self.av1.load(Ordering::Relaxed))
    }
}

fn open(
    container: RecordingContainer,
    vp9: Option<bool>,
) -> (
    VisualTestContext,
    Entity<SettingsView>,
    Arc<InMemoryPreferencesStore>,
    Arc<Encoders>,
) {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences
        .save_recording_container(Some(container))
        .unwrap();
    let encoders = Arc::new(Encoders::default());
    *encoders.vp9.lock().unwrap() = vp9;
    let (cx, view) = open_with(UiServices {
        preferences: Arc::clone(&preferences) as _,
        output_encoder: Arc::clone(&encoders) as _,
        ..UiServices::in_memory()
    });
    (cx, view, preferences, encoders)
}

fn offered(view: &Entity<SettingsView>, cx: &VisualTestContext) -> bool {
    view.read_with(cx, |view, _| view.focus.existing(CODEC_FOCUS, 0).is_some())
}

#[test]
fn vp9_is_offered_where_the_format_and_the_computer_take_it() {
    use RecordingCodec::{Automatic, Usual, Vp9};
    for container in RecordingContainer::ALL {
        let takes_vp9 = matches!(
            container,
            RecordingContainer::Matroska | RecordingContainer::WebM
        );
        for codec in [Automatic, Usual, Vp9] {
            for vp9 in [None, Some(false), Some(true)] {
                let av1 = Some(false);
                let shown = shown(container, codec, Found { av1, vp9 });
                // Without AV1 the usual codec is what the automatic choice
                // gives: it is shown only where it was chosen.
                let every = if codec == Usual {
                    vec![Automatic, Usual, Vp9]
                } else {
                    vec![Automatic, Vp9]
                };
                let (choices, said) = match (takes_vp9, codec, vp9) {
                    (false, ..) | (true, Automatic | Usual, None) => (Vec::new(), None),
                    (true, Automatic | Usual, Some(false)) => {
                        (Vec::new(), Some(Key::OutputCodecNoVp9))
                    }
                    (true, Automatic | Usual, Some(true)) => (every, None),
                    (true, _, Some(false)) => (every, Some(Key::OutputCodecNoVp9)),
                    (true, ..) => (every, Some(Key::OutputCodecVp9Help)),
                };
                assert_eq!(
                    shown,
                    Shown { choices, said },
                    "{container} {codec:?} {vp9:?}"
                );
            }
        }
    }
}

#[test]
fn av1_is_offered_in_every_format_where_the_card_encodes_it() {
    use RecordingCodec::{Automatic, Av1, Usual, Vp9};
    for container in RecordingContainer::ALL {
        let takes_vp9 = matches!(
            container,
            RecordingContainer::Matroska | RecordingContainer::WebM
        );
        let every = if takes_vp9 {
            vec![Automatic, Usual, Av1, Vp9]
        } else {
            vec![Automatic, Usual, Av1]
        };
        let card = Found {
            av1: Some(true),
            vp9: Some(true),
        };
        assert_eq!(shown(container, Usual, card).choices, every, "{container}");
        let automatic = shown(container, Automatic, card);
        assert_eq!(automatic.choices, every);
        assert_eq!(automatic.said, Some(Key::OutputCodecAutomaticHelp));
        let chosen = shown(container, Av1, card);
        assert_eq!(chosen.choices, every);
        assert_eq!(chosen.said, Some(Key::OutputCodecAv1Help));
        // Settings brought from a computer whose card encodes it.
        let gone = shown(
            container,
            Av1,
            Found {
                av1: Some(false),
                ..card
            },
        );
        let mut left = every;
        left.retain(|codec| *codec != Usual);
        assert_eq!(gone.choices, left, "it can be taken back");
        assert_eq!(gone.said, Some(Key::OutputCodecNoAv1));
    }
}

/// MP4 takes AV1 and no VP9: the choice is there, only for that card, and
/// the replay is said to come from the stream while the file can still be
/// converted.
#[test]
fn av1_is_chosen_in_mp4_and_kept() {
    let (mut cx, view, preferences, encoders) = open(RecordingContainer::ClassicMp4, None);
    assert!(!offered(&view, &cx));
    encoders.av1.store(true, Ordering::Relaxed);
    view.update(&mut cx, |_, cx| cx.notify());
    frame(&mut cx);
    let codec = control(&view, &cx, CODEC_FOCUS);
    tab_to(&mut cx, &codec, "the codec");
    // Nobody chose: the next recording is in AV1, and says as much.
    assert_eq!(
        preferences.recording_codec().unwrap(),
        RecordingCodec::Automatic
    );
    assert!(cx.debug_bounds("recording-replay-stream-only").is_some());
    press(&mut cx, "right");
    assert_eq!(
        preferences.recording_codec().unwrap(),
        RecordingCodec::Usual
    );
    assert!(cx.debug_bounds("recording-replay-stream-only").is_none());
    press(&mut cx, "right");
    assert_eq!(preferences.recording_codec().unwrap(), RecordingCodec::Av1);
    assert!(cx.debug_bounds("recording-replay-stream-only").is_some());
    assert!(cx.debug_bounds("recording-remux-not-vp9").is_none());
}

#[test]
fn vp9_is_chosen_from_the_keyboard_and_kept() {
    let (mut cx, view, preferences, _) = open(RecordingContainer::WebM, Some(true));
    let codec = control(&view, &cx, CODEC_FOCUS);
    tab_to(&mut cx, &codec, "the codec");
    press(&mut cx, "right");
    assert_eq!(preferences.recording_codec().unwrap(), RecordingCodec::Vp9);
    // Such a recording does not fill the replay, and the page says so.
    assert!(cx.debug_bounds("recording-replay-stream-only").is_some());
    // Nor is it converted, which is said once the conversion is on.
    assert!(cx.debug_bounds("recording-remux-not-vp9").is_none());
    view.update(&mut cx, |view, cx| {
        view.save_output(OutputChoice::Remux(AutoRemux::To(Container::Mp4)), cx);
    });
    frame(&mut cx);
    assert!(cx.debug_bounds("recording-remux-not-vp9").is_some());
    press(&mut cx, "left");
    assert_eq!(
        preferences.recording_codec().unwrap(),
        RecordingCodec::Automatic
    );
    assert!(cx.debug_bounds("recording-replay-stream-only").is_none());
    assert!(cx.debug_bounds("recording-remux-not-vp9").is_none());
}

/// A format that takes no VP9 shows no choice and asks for no encoder; the
/// choice is kept for when the format comes back.
#[test]
fn mp4_shows_no_codec_and_looks_for_no_encoder() {
    let (mut cx, view, preferences, encoders) = open(RecordingContainer::ClassicMp4, Some(true));
    preferences
        .save_recording_codec(RecordingCodec::Vp9)
        .unwrap();
    frame(&mut cx);
    assert!(!offered(&view, &cx));
    assert_eq!(encoders.asked.load(Ordering::Relaxed), 0);

    view.update(&mut cx, |view, cx| {
        view.save_output(OutputChoice::Container(RecordingContainer::Matroska), cx);
    });
    frame(&mut cx);
    assert!(offered(&view, &cx));
    assert!(encoders.asked.load(Ordering::Relaxed) > 0);
}

/// The encoders are listed off the page: it is drawn at once, and again
/// when they are known.
#[test]
fn a_computer_without_an_encoder_is_told_why_vp9_is_not_offered() {
    let (mut cx, view, _, encoders) = open(RecordingContainer::Matroska, None);
    assert!(!offered(&view, &cx));
    assert!(cx.debug_bounds("recording-output-codec-note").is_none());

    *encoders.vp9.lock().unwrap() = Some(false);
    cx.executor().advance_clock(Duration::from_secs(1));
    frame(&mut cx);
    assert!(!offered(&view, &cx), "nothing to choose");
    assert!(cx.debug_bounds("recording-output-codec-note").is_some());
    // The format above it can still be reached.
    let format = control(&view, &cx, CONTAINER_FOCUS);
    tab_to(&mut cx, &format, "the recording format");
}

#[test]
fn the_reason_and_the_limits_are_said_in_both_languages() {
    for language in Language::ALL {
        let none = text(Key::OutputCodecNoVp9, language);
        assert!(none.contains("Microsoft Store"), "{none}");
        assert!(none.starts_with("VP9 "), "{none}");
        let help = text(Key::OutputCodecVp9Help, language);
        assert!(help.contains("1280×720") && help.contains("30"), "{help}");
        assert!(text(Key::OutputCodecNoAv1, language).contains("AV1"));
    }
    assert_ne!(
        text(Key::OutputCodecNoVp9, Language::English),
        text(Key::OutputCodecNoVp9, Language::French)
    );
}
