//! The Saved clips section of the Recording page (`TASK.md` 18.1): its
//! rules as plain values, then the section in GPUI's test window over
//! in-memory ports, nothing on screen, used from the keyboard alone.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{Entity, Focusable, VisualTestContext};
use openrecord_application::in_memory::{
    InMemoryAudioRoutingRepository, InMemoryPreferencesStore, UnavailablePresetCodec,
};
use openrecord_application::ports::preferences::{ClipPreferences, PreferencesStore};
use openrecord_application::ports::recorder::RecordedTracks;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::ids::AudioTrackId;

use super::clips::{
    parse_lengths, with_clip_track, CLIP_EVERY_TRACK, CLIP_GAME, CLIP_NOTICE, CLIP_SOUND,
    CLIP_TRACK, LENGTHS_SAVE,
};
use super::output_tests::{control, frame, open_with, press, tab_to};
use crate::locale::Key;
use crate::media::MediaServices;
use crate::services::{AudioServices, UiServices};
use crate::views::production::media_fakes::FakeReplay;
use crate::views::settings::SettingsView;

fn typed(lengths: [&str; 3]) -> [String; 3] {
    lengths.map(str::to_owned)
}

#[test]
fn typed_lengths_are_seconds_the_buffer_can_hold() {
    assert_eq!(
        parse_lengths(&typed([" 15", "30 ", "1200"])),
        Ok([15, 30, 1200])
    );
    for (lengths, at, why) in [
        (["", "30", "60"], 0, Key::ReplayNotANumber),
        (["15", "1.5", "60"], 1, Key::ReplayNotANumber),
        (["15", "30", "0"], 2, Key::ReplaySecondsOutOfRange),
        (["15", "30", "1201"], 2, Key::ReplaySecondsOutOfRange),
        (["15", "99999999999", "60"], 1, Key::ReplaySecondsOutOfRange),
    ] {
        assert_eq!(parse_lengths(&typed(lengths)), Err((at, why)));
    }
}

#[test]
fn a_track_leaves_and_joins_the_choice_with_the_routing() {
    let [game, voice, gone] = [1, 2, 9].map(AudioTrackId::from_raw);
    let routed = [game, voice];
    let both = RecordedTracks::only(routed);
    let voice_only = with_clip_track(&both, game, false, &routed);
    assert_eq!(voice_only, RecordedTracks::only([voice]));
    assert_eq!(with_clip_track(&voice_only, game, true, &routed), both);
    // A track removed from the mixer leaves the choice.
    let stale = RecordedTracks::only([game, gone]);
    assert_eq!(with_clip_track(&stale, voice, true, &routed), both);
    // None at all is a choice: a clip without sound.
    let none = with_clip_track(&voice_only, voice, false, &routed);
    assert!(!none.is_all() && !none.keeps(game) && !none.keeps(voice));
}

/// The page over `preferences`, with clips to save and the default
/// routing.
fn open(preferences: &Arc<InMemoryPreferencesStore>) -> (VisualTestContext, Entity<SettingsView>) {
    let services = UiServices::in_memory();
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(UnavailablePresetCodec),
        )
        .expect("the default routing"),
    );
    open_with(UiServices {
        preferences: Arc::clone(preferences) as _,
        audio: AudioServices {
            routing: Some(routing),
            ..services.audio.clone()
        },
        media: MediaServices {
            replay: Some(FakeReplay::answering(Ok(PathBuf::from("clip.mkv")))),
            ..MediaServices::none()
        },
        ..services
    })
}

fn saved(preferences: &InMemoryPreferencesStore) -> ClipPreferences {
    preferences.clip_preferences().expect("the clip settings")
}

fn flip(cx: &mut VisualTestContext, view: &Entity<SettingsView>, kind: &str) {
    let target = control(view, cx, kind);
    tab_to(cx, &target, kind);
    press(cx, "space");
}

#[test]
fn the_switches_save_what_the_next_clip_reads() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(&preferences);
    let default = ClipPreferences::default();
    assert_eq!(saved(&preferences), default);

    flip(&mut cx, &view, CLIP_GAME);
    assert_eq!(saved(&preferences).game, !default.game);
    flip(&mut cx, &view, CLIP_EVERY_TRACK);
    let one_by_one = saved(&preferences).tracks;
    assert!(!one_by_one.is_all());
    // The first track out.
    flip(&mut cx, &view, CLIP_TRACK);
    let without = saved(&preferences).tracks;
    assert_ne!(without, one_by_one);
    assert!(!without.is_all());

    flip(&mut cx, &view, CLIP_NOTICE);
    flip(&mut cx, &view, CLIP_SOUND);
    let now = saved(&preferences);
    assert_eq!(now.notice, !default.notice);
    assert_eq!(now.sound, !default.sound);
    assert_eq!(now.tracks, without, "the other choices stay");
    assert_eq!(now.lengths, default.lengths);
}

#[test]
fn the_lengths_are_saved_together_once_they_can_be_used() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(&preferences);
    let default = ClipPreferences::default();
    let first = cx.update(|_, cx| {
        let input = view
            .read(cx)
            .recording
            .clips
            .inputs()
            .expect("the length fields are made")[0]
            .clone();
        input.read(cx).focus_handle(cx)
    });
    tab_to(&mut cx, &first, "the first length");
    let retype = |cx: &mut VisualTestContext, text: &str| {
        press(cx, "end");
        for _ in 0..10 {
            press(cx, "backspace");
        }
        cx.simulate_input(text);
        frame(cx);
    };
    // Refused: nothing is saved with Enter.
    retype(&mut cx, "0");
    press(&mut cx, "enter");
    assert_eq!(saved(&preferences), default);
    // Used, with Save.
    retype(&mut cx, "20");
    let save = control(&view, &cx, LENGTHS_SAVE);
    tab_to(&mut cx, &save, "Save");
    press(&mut cx, "enter");
    let now = saved(&preferences);
    assert_eq!(now.lengths, [20, default.lengths[1], default.lengths[2]]);
    view.read_with(&cx, |view, _| {
        assert_eq!(view.recording.clips.clips(), Some(&now));
    });
}
