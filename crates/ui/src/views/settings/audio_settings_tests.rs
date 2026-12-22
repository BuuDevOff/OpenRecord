//! Tests of the Audio page's settings: the model without a window, every
//! edit through a real routing service, and the page in a headless GPUI
//! window.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::live::{GoLive, LiveError, LiveStatus};
use openrecord_application::ports::recorder::RecorderStatus;
use openrecord_application::services::audio_routing::{
    AudioRoutingError, AudioRoutingService, EditOutcome,
};
use openrecord_domain::audio_routing::{
    default_document, validate, BusKind, ChannelLayout, MixRef, NodeRef, RoutingDocument,
    RoutingIssue, TapPoint,
};
use openrecord_domain::ids::DestinationId;

use super::*;
use crate::services::{AudioServices, UiServices};
use crate::theme::{Appearance, ThemeSettings};

/// The default routing with a monitoring bus and a 7.1 track added.
fn wide_document() -> RoutingDocument {
    let mut document = default_document();
    let command = document.add_bus_command("Monitor", BusKind::Monitor, ChannelLayout::Stereo);
    command.apply(&mut document).expect("the bus is added");
    let mut surround = document.tracks[0].clone();
    surround.id = AudioTrackId::from_raw(document.allocate_id());
    surround.name = "Surround".into();
    surround.layout = ChannelLayout::SevenPointOne;
    document.tracks.push(surround);
    validate(&document).expect("the document validates");
    document
}

/// `document` with `edit` made, which must change it and keep it valid.
fn edited(document: &RoutingDocument, edit: AudioEdit) -> RoutingDocument {
    let routes = edited_routes(document, edit).expect("the edit is offered");
    let mut changed = document.clone();
    changed.routes = routes;
    validate(&changed).expect("the edited document validates");
    changed
}

#[test]
fn every_track_of_the_default_routing_is_recorded_at_160_kbit_s() {
    let rows = track_rows(&default_document());
    assert_eq!(rows.len(), 6);
    for (index, row) in rows.iter().enumerate() {
        assert_eq!(row.name, format!("Track {}", index + 1));
        assert_eq!(row.layout, ChannelLayout::Stereo);
        assert_eq!(row.bitrate_kbps, Some(160));
        assert_eq!(row.bitrates_kbps, &[96, 128, 160, 192]);
        assert_eq!(row.bitrate_index(), Some(2));
        assert!(row.can_flip);
        assert_eq!(track_caption(row, Language::English), "Stereo, recorded.");
    }
}

#[test]
fn the_last_recorded_track_cannot_be_flipped_and_a_7_1_track_starts_in_opus() {
    let mut document = wide_document();
    document.routes.recording.truncate(1);
    let first = document.tracks[0].id;
    document.routes.default_playback = Some(first);
    let rows = track_rows(&document);
    assert!(!rows[0].can_flip);
    assert_eq!(
        track_caption(&rows[0], Language::English),
        "Stereo, recorded. Recordings carry at least one track."
    );
    assert!(rows[1].can_flip);
    assert_eq!(
        track_caption(&rows[1], Language::English),
        "Stereo, not recorded."
    );
    // The AAC encoder does not take 7.1: Opus does.
    let surround = rows.last().expect("the 7.1 track");
    assert!(surround.can_flip);
    assert_eq!(
        track_caption(surround, Language::English),
        "7.1, not recorded."
    );
    assert_eq!(
        edited_routes(
            &document,
            AudioEdit::Record {
                track: first,
                on: false
            }
        ),
        None
    );
    assert_eq!(
        edited_routes(
            &document,
            AudioEdit::Record {
                track: surround.id,
                on: true
            }
        )
        .and_then(|routes| routes.recording.last().copied())
        .map(|entry| (entry.track, entry.encoding)),
        Some((
            surround.id,
            TrackEncoding {
                codec: AudioCodecChoice::Opus,
                bitrate_kbps: 512
            }
        ))
    );
}

#[test]
fn a_codec_is_chosen_per_track_and_keeps_the_bitrate_it_takes() {
    let routing = routing_service();
    let first = routing.document().tracks[0].id;
    let choose = |codec| {
        apply_audio_edit(
            &routing,
            AudioEdit::Codec {
                track: first,
                codec,
            },
        )
        .expect("the edit applies")
    };
    let encoding = || routing.document().routes.recording[0].encoding;
    assert_eq!(choose(AudioCodecChoice::Opus), EditOutcome::Applied);
    assert_eq!(encoding().codec, AudioCodecChoice::Opus);
    assert_eq!(encoding().bitrate_kbps, 160, "160 kbit/s suits both");
    assert_eq!(choose(AudioCodecChoice::Opus), EditOutcome::Unchanged);
    let row = &track_rows(&routing.document())[0];
    assert_eq!(row.bitrates_kbps, [96, 128, 160, 192, 256]);
    // The other tracks keep theirs.
    assert_eq!(
        routing.document().routes.recording[1].encoding,
        TrackEncoding::default()
    );

    // 7.1 in Opus is recorded; back in AAC, the caption says who refuses.
    let wide = AudioEdit::Layout {
        track: first,
        layout: ChannelLayout::SevenPointOne,
    };
    assert_eq!(
        apply_audio_edit(&routing, wide).expect("the edit applies"),
        EditOutcome::Applied
    );
    assert_eq!(routing.recording_issues(), Vec::<RoutingIssue>::new());
    assert_eq!(encoding().bitrate_kbps, 512);
    assert_eq!(choose(AudioCodecChoice::AacLc), EditOutcome::Applied);
    assert_eq!(routing.recording_issues().len(), 1);

    // FLAC and PCM: the 24-bit formats, at their samples' rate. An
    // imported 16-bit track shows as its codec and is left alone.
    assert_eq!(choose(AudioCodecChoice::Flac24), EditOutcome::Applied);
    assert_eq!(encoding().bitrate_kbps, 9_216);
    let mut document = routing.document();
    document.routes.recording[0].encoding.codec = AudioCodecChoice::Pcm16;
    let edit = AudioEdit::Codec {
        track: first,
        codec: AudioCodecChoice::Pcm24,
    };
    assert_eq!(edited_routes(&document, edit), None);

    // A track that is not recorded has no codec to change.
    document.routes.recording.remove(0);
    assert_eq!(edited_routes(&document, edit), None);
}

#[test]
fn the_codec_choice_edits_the_routing_from_the_keyboard() {
    let (view, mut cx, routing, _) = audio_page_with(LiveStatus::Ready { problem: None });
    let first = routing.document().tracks[0].id;
    let codec =
        |routing: &AudioRoutingService| routing.document().routes.recording[0].encoding.codec;
    press_on(&view, &mut cx, "audio-codec", first.get(), "right");
    assert_eq!(codec(&routing), AudioCodecChoice::Opus);
    // Its bitrates are the new codec's: End is the highest.
    press_on(&view, &mut cx, "audio-bitrate", first.get(), "end");
    assert_eq!(
        routing.document().routes.recording[0].encoding.bitrate_kbps,
        256
    );
    press_on(&view, &mut cx, "audio-codec", first.get(), "home");
    assert_eq!(codec(&routing), AudioCodecChoice::AacLc);
    view.read_with(&cx, |view, _| assert_eq!(view.audio_edits.problem(), None));
}

#[test]
fn a_rate_the_encoder_does_not_take_is_named_and_not_selected() {
    let mut document = default_document();
    document.routes.recording[0].encoding.bitrate_kbps = 320;
    let rows = track_rows(&document);
    assert_eq!(rows[0].bitrate_index(), None);
    let caption = track_caption(&rows[0], Language::English);
    assert!(caption.contains("320 kbit/s"), "{caption}");
    assert!(caption.contains("choose a bitrate"), "{caption}");
    // The fix offered is accepted.
    let track = rows[0].id;
    let fixed = edited(&document, AudioEdit::Bitrate { track, kbps: 160 });
    assert_eq!(fixed.routes.recording[0].encoding.bitrate_kbps, 160);
}

#[test]
fn turning_a_track_off_moves_the_default_track_to_the_first_left() {
    let document = default_document();
    let first = document.tracks[0].id;
    assert_eq!(document.routes.default_playback, Some(first));
    let changed = edited(
        &document,
        AudioEdit::Record {
            track: first,
            on: false,
        },
    );
    assert!(!changed.routes.is_recorded(first));
    assert_eq!(changed.routes.recording.len(), 5);
    assert_eq!(changed.routes.default_playback, Some(document.tracks[1].id));
    // Turning it off again changes nothing.
    assert_eq!(
        edited_routes(
            &changed,
            AudioEdit::Record {
                track: first,
                on: false
            }
        ),
        None
    );
}

#[test]
fn a_track_turned_on_goes_back_to_its_place_in_the_file() {
    let document = default_document();
    let third = document.tracks[2].id;
    let off = edited(
        &document,
        AudioEdit::Record {
            track: third,
            on: false,
        },
    );
    let on = edited(
        &off,
        AudioEdit::Record {
            track: third,
            on: true,
        },
    );
    let order: Vec<AudioTrackId> = on.routes.recording.iter().map(|e| e.track).collect();
    let tracks: Vec<AudioTrackId> = document.tracks.iter().map(|t| t.id).collect();
    assert_eq!(order, tracks);
    let entry = on.routes.recording[2];
    assert_eq!(entry.encoding, TrackEncoding::default());
    assert_eq!(
        edited_routes(
            &on,
            AudioEdit::Record {
                track: third,
                on: true
            }
        ),
        None
    );
}

#[test]
fn a_mono_track_is_recorded_at_the_mono_default() {
    let mut document = default_document();
    let last = document.tracks.len() - 1;
    document.routes.recording.truncate(last);
    document.tracks[last].layout = ChannelLayout::Mono;
    let track = document.tracks[last].id;
    let changed = edited(&document, AudioEdit::Record { track, on: true });
    let entry = changed
        .routes
        .recording
        .last()
        .expect("the track is recorded");
    assert_eq!(entry.track, track);
    assert_eq!(entry.encoding.bitrate_kbps, 96);
}

#[test]
fn only_the_bitrates_of_the_layout_are_accepted() {
    let document = default_document();
    let track = document.tracks[1].id;
    let changed = edited(&document, AudioEdit::Bitrate { track, kbps: 192 });
    assert_eq!(changed.routes.recording[1].encoding.bitrate_kbps, 192);
    for kbps in [160, 320, 768, 0] {
        assert_eq!(
            edited_routes(&document, AudioEdit::Bitrate { track, kbps }),
            None,
            "{kbps}"
        );
    }
    // A track that is not recorded has no bitrate to change.
    let off = edited(&document, AudioEdit::Record { track, on: false });
    assert_eq!(
        edited_routes(&off, AudioEdit::Bitrate { track, kbps: 192 }),
        None
    );
}

#[test]
fn streams_can_carry_a_bus_or_a_track_but_not_a_monitoring_bus() {
    let document = wide_document();
    let mixes = stream_mixes(&document);
    let names: Vec<&str> = mixes.iter().map(|(_, name)| name.as_str()).collect();
    assert_eq!(
        names,
        ["Master", "Track 1", "Track 2", "Track 3", "Track 4", "Track 5", "Track 6", "Surround"]
    );
    let master = MixRef::Bus(document.master().expect("a master").id);
    assert_eq!(document.routes.streaming, Some(master));
    assert_eq!(edited_routes(&document, AudioEdit::StreamMix(master)), None);
    let second = MixRef::Track(document.tracks[1].id);
    let changed = edited(&document, AudioEdit::StreamMix(second));
    assert_eq!(changed.routes.streaming, Some(second));
    let monitor = document
        .buses
        .iter()
        .find(|bus| bus.kind == BusKind::Monitor)
        .expect("the monitoring bus")
        .id;
    assert_eq!(
        edited_routes(&document, AudioEdit::StreamMix(MixRef::Bus(monitor))),
        None
    );
    let unknown = MixRef::Track(AudioTrackId::from_raw(9_999));
    assert_eq!(
        edited_routes(&document, AudioEdit::StreamMix(unknown)),
        None
    );
}

#[test]
fn only_a_recorded_track_can_be_the_default_one() {
    let document = default_document();
    let choices = default_choices(&document);
    assert_eq!(choices.len(), 6);
    assert_eq!(choices[0].1, "Track 1");
    let third = document.tracks[2].id;
    let changed = edited(&document, AudioEdit::DefaultTrack(third));
    assert_eq!(changed.routes.default_playback, Some(third));
    assert_eq!(
        edited_routes(&changed, AudioEdit::DefaultTrack(third)),
        None
    );
    let off = edited(
        &document,
        AudioEdit::Record {
            track: third,
            on: false,
        },
    );
    assert!(!default_choices(&off).iter().any(|(id, _)| *id == third));
    assert_eq!(edited_routes(&off, AudioEdit::DefaultTrack(third)), None);
}

#[test]
fn every_offered_edit_is_applied_by_the_routing_service() {
    let routing = AudioRoutingService::open(
        Arc::new(InMemoryAudioRoutingRepository::default()),
        Arc::new(UnavailablePresetCodec),
    )
    .expect("the routing opens");
    let document = routing.document();
    let first = document.tracks[0].id;
    let second = document.tracks[1].id;
    let edits = [
        AudioEdit::Record {
            track: first,
            on: false,
        },
        AudioEdit::Bitrate {
            track: second,
            kbps: 96,
        },
        AudioEdit::StreamMix(MixRef::Track(second)),
        AudioEdit::Record {
            track: first,
            on: true,
        },
        AudioEdit::DefaultTrack(first),
    ];
    for edit in edits {
        let outcome = routing
            .edit_with(|draft| {
                edited_routes(draft, edit).map(|routes| RoutingCommand::SetRoutes(Box::new(routes)))
            })
            .expect("the edit applies");
        assert_eq!(outcome, EditOutcome::Applied, "{edit:?}");
    }
    let applied = routing.document();
    assert!(applied.routes.is_recorded(first));
    assert_eq!(applied.routes.recording[1].encoding.bitrate_kbps, 96);
    assert_eq!(applied.routes.streaming, Some(MixRef::Track(second)));
    assert_eq!(applied.routes.default_playback, Some(first));
}

fn recording() -> RecorderStatus {
    RecorderStatus::Recording {
        path: PathBuf::from("take.mkv"),
        recorded: Duration::from_secs(1),
        note: None,
        paused: false,
    }
}

#[test]
fn nothing_changes_while_a_recording_or_a_stream_runs() {
    let idle_recorder = RecorderStatus::Unavailable {
        reason: "none".into(),
    };
    let idle_live = LiveStatus::Ready { problem: None };
    assert!(!outputs_run(&idle_recorder, &idle_live));
    for live in [
        LiveStatus::Starting,
        LiveStatus::Live { destinations: 1 },
        LiveStatus::Stopping,
    ] {
        assert!(outputs_run(&idle_recorder, &live), "{live:?}");
    }
    for recorder in [RecorderStatus::Starting, recording()] {
        assert!(outputs_run(&recorder, &idle_live), "{recorder:?}");
    }
}

#[test]
fn an_edit_not_applied_says_why_in_a_sentence() {
    let said = |result: &Result<EditOutcome, AudioRoutingError>| {
        edit_problem(result).map(|problem| problem.text(Language::English))
    };
    assert_eq!(said(&Ok(EditOutcome::Applied)), None);
    assert_eq!(said(&Ok(EditOutcome::Unchanged)), None);
    let pending = said(&Ok(EditOutcome::Pending(vec![
        RoutingIssue::NoRecordingTrack,
    ])))
    .expect("a pending edit is reported");
    assert!(pending.starts_with("Not applied yet"), "{pending}");
    assert!(pending.contains("mixer of the Production tab"), "{pending}");
    let failed = said(&Err(AudioRoutingError::NothingToUndo)).expect("a failed edit is reported");
    assert!(failed.starts_with("Could not change the audio routing"));
    assert!(failed.ends_with('.'));
    for language in Language::ALL {
        for key in [
            OUTPUTS_RUN,
            TRACKS_CAPTION,
            STREAM_CAPTION,
            NO_STREAM_MIX,
            DEFAULT_CAPTION,
        ] {
            let text = text(key, language);
            assert!(
                text.ends_with('.') && text.starts_with(char::is_uppercase),
                "{text}"
            );
        }
    }
    let pending = AudioProblem::Pending(Some("no recording track".to_owned()));
    assert!(pending
        .text(Language::French)
        .starts_with("Pas encore appliqué\u{a0}: "));
}

/// Go Live as a test sets it.
struct FakeLive(Mutex<LiveStatus>);

impl GoLive for FakeLive {
    fn status(&self) -> LiveStatus {
        self.0.lock().expect("the status lock").clone()
    }

    fn start(&self) -> Result<usize, LiveError> {
        Err(LiveError::Unavailable("not in this test".into()))
    }

    fn stop(&self) -> Result<(), LiveError> {
        Err(LiveError::Unavailable("not in this test".into()))
    }

    fn retry(&self, _: DestinationId) -> Result<(), LiveError> {
        Err(LiveError::Unavailable("not in this test".into()))
    }
}

/// The Audio page in a headless window, over an in-memory routing, with
/// Go Live reporting `live`.
fn audio_page_with(
    live: LiveStatus,
) -> (
    Entity<SettingsView>,
    VisualTestContext,
    Arc<AudioRoutingService>,
    Arc<FakeLive>,
) {
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(UnavailablePresetCodec),
        )
        .expect("the routing opens"),
    );
    let live = Arc::new(FakeLive(Mutex::new(live)));
    let mut audio = AudioServices::unavailable("unused");
    audio.routing = Some(Arc::clone(&routing));
    let services = UiServices {
        audio,
        live: Arc::clone(&live) as Arc<dyn GoLive>,
        ..UiServices::in_memory()
    };
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(960.0), px(720.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Audio, cx);
        view
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    (view, cx, routing, live)
}

#[test]
fn the_page_applies_an_edit_off_the_ui_thread_and_shows_the_result() {
    let (view, mut cx, routing, _) = audio_page_with(LiveStatus::Ready { problem: None });
    let second = routing.document().tracks[1].id;
    view.update(&mut cx, |view, cx| {
        view.edit_audio(
            AudioEdit::Bitrate {
                track: second,
                kbps: 192,
            },
            cx,
        );
    });
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    assert_eq!(
        routing.document().routes.recording[1].encoding.bitrate_kbps,
        192
    );
    view.read_with(&cx, |view, _| {
        assert_eq!(view.audio_edits.problem(), None);
        let shown = view.audio_summary.document().expect("the routing is shown");
        assert_eq!(shown.routes.recording[1].encoding.bitrate_kbps, 192);
    });
}

#[test]
fn the_page_refuses_an_edit_while_live_and_says_why() {
    let (view, mut cx, routing, live) = audio_page_with(LiveStatus::Live { destinations: 1 });
    let before = routing.document();
    let second = MixRef::Track(before.tracks[1].id);
    view.update(&mut cx, |view, cx| {
        view.edit_audio(AudioEdit::StreamMix(second), cx);
    });
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    assert_eq!(routing.document(), before);
    view.read_with(&cx, |view, _| {
        assert_eq!(
            view.audio_edits.problem().as_deref(),
            Some(text(OUTPUTS_RUN, Language::English))
        );
    });

    // Once the stream stops, the same edit goes through.
    *live.0.lock().expect("the status lock") = LiveStatus::Ready { problem: None };
    view.update(&mut cx, |view, cx| {
        view.edit_audio(AudioEdit::StreamMix(second), cx);
    });
    cx.run_until_parked();
    assert_eq!(routing.document().routes.streaming, Some(second));
    view.read_with(&cx, |view, _| assert_eq!(view.audio_edits.problem(), None));
}

/// A key pressed and released on the focused element of the window.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = gpui::Keystroke::parse(key).expect("a key name");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
}

/// Focus the page control named `kind` and `index`, then press `key`.
fn press_on(
    view: &Entity<SettingsView>,
    cx: &mut VisualTestContext,
    kind: &'static str,
    index: u64,
    key: &'static str,
) {
    let focus = view.update(cx, |view, cx| view.focus.get(kind, index, cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    press(cx, key);
}

#[test]
fn every_control_of_the_page_edits_the_routing_from_the_keyboard() {
    let (view, mut cx, routing, _) = audio_page_with(LiveStatus::Ready { problem: None });
    let document = routing.document();
    let first = document.tracks[0].id;
    let second = document.tracks[1].id;
    let last = document.tracks[5].id;

    // Right on the second track's bitrates: 160 to 192 kbit/s.
    press_on(&view, &mut cx, "audio-bitrate", second.get(), "right");
    assert_eq!(
        routing.document().routes.recording[1].encoding.bitrate_kbps,
        192
    );

    // Space on the first track's switch: it is no longer recorded, and
    // the default track moves to the second.
    press_on(&view, &mut cx, "audio-record", first.get(), "space");
    let routes = routing.document().routes;
    assert!(!routes.is_recorded(first));
    assert_eq!(routes.default_playback, Some(second));

    // Right on the stream mix: from Master to Track 1.
    press_on(&view, &mut cx, "audio-stream-mix", 0, "right");
    assert_eq!(
        routing.document().routes.streaming,
        Some(MixRef::Track(first))
    );

    // End on the default track: the last recorded track.
    press_on(&view, &mut cx, "audio-default-track", 0, "end");
    assert_eq!(routing.document().routes.default_playback, Some(last));

    // Space on the first track's switch again: recorded once more, back
    // in its place.
    press_on(&view, &mut cx, "audio-record", first.get(), "space");
    let routes = routing.document().routes;
    assert_eq!(routes.recording[0].track, first);
    assert_eq!(routes.recording.len(), 6);
    view.read_with(&cx, |view, _| assert_eq!(view.audio_edits.problem(), None));
}

/// A routing service over the default routing, in memory.
fn routing_service() -> AudioRoutingService {
    AudioRoutingService::open(
        Arc::new(InMemoryAudioRoutingRepository::default()),
        Arc::new(UnavailablePresetCodec),
    )
    .expect("the routing opens")
}

#[test]
fn a_layout_is_one_undo_step_and_what_stops_a_recording_shows_beside_the_track() {
    let routing = routing_service();
    let third = routing.document().tracks[2].id;
    let row = |routing: &AudioRoutingService| {
        track_rows(&routing.document())
            .into_iter()
            .find(|row| row.id == third)
            .expect("the third track")
    };
    assert_eq!(
        edited_routes(
            &routing.document(),
            AudioEdit::Layout {
                track: third,
                layout: ChannelLayout::Mono
            }
        ),
        None,
        "a layout is no change of the routes"
    );

    // Mono: the bitrate follows the layout, in the same step.
    let mono = AudioEdit::Layout {
        track: third,
        layout: ChannelLayout::Mono,
    };
    assert_eq!(
        apply_audio_edit(&routing, mono).expect("the edit applies"),
        EditOutcome::Applied
    );
    let shown = row(&routing);
    assert_eq!(shown.layout, ChannelLayout::Mono);
    assert_eq!(shown.problem, None);
    assert_eq!(track_caption(&shown, Language::English), "Mono, recorded.");
    assert_eq!(
        apply_audio_edit(&routing, mono).expect("the edit applies"),
        EditOutcome::Unchanged
    );

    // 7.1 is set, and the routing's recording issue shows beside it.
    let wide = AudioEdit::Layout {
        track: third,
        layout: ChannelLayout::SevenPointOne,
    };
    assert_eq!(
        apply_audio_edit(&routing, wide).expect("the edit applies"),
        EditOutcome::Applied
    );
    assert!(matches!(
        routing.recording_issues().as_slice(),
        [RoutingIssue::LayoutNotEncodable { track, .. }] if *track == third
    ));
    let shown = row(&routing);
    assert_eq!(shown.problem, Some(EncodingProblem::Layout));
    assert_eq!(
        track_caption(&shown, Language::English),
        "7.1. Recorded, but a recording cannot start: AAC-LC does not take this layout. Choose \
         another codec or layout."
    );
    assert!(track_caption(&shown, Language::French).starts_with("7.1. Enregistrée"));

    // Each undo takes one layout back, its bitrate with it.
    routing.undo().expect("an undo");
    assert_eq!(routing.recording_issues(), Vec::<RoutingIssue>::new());
    assert_eq!(row(&routing).layout, ChannelLayout::Mono);
    routing.undo().expect("an undo");
    let back = row(&routing);
    assert_eq!(back.layout, ChannelLayout::Stereo);
    assert_eq!(back.bitrate_kbps, Some(160));
}

#[test]
fn a_track_not_recorded_has_no_recording_issue_whatever_its_layout() {
    let routing = routing_service();
    let last = routing.document().tracks[5].id;
    let off = AudioEdit::Record {
        track: last,
        on: false,
    };
    assert_eq!(
        apply_audio_edit(&routing, off).expect("the edit applies"),
        EditOutcome::Applied
    );
    let wide = AudioEdit::Layout {
        track: last,
        layout: ChannelLayout::SevenPointOne,
    };
    assert_eq!(
        apply_audio_edit(&routing, wide).expect("the edit applies"),
        EditOutcome::Applied
    );
    assert_eq!(routing.recording_issues(), Vec::<RoutingIssue>::new());
    let rows = track_rows(&routing.document());
    let shown = rows.last().expect("the last track");
    assert_eq!(shown.problem, None);
    assert!(shown.can_flip);
    assert_eq!(
        track_caption(shown, Language::English),
        "7.1, not recorded."
    );
}

#[test]
fn a_monitoring_bus_that_feeds_what_leaves_the_program_is_said_on_the_page() {
    let mut document = default_document();
    let add = document.add_bus_command("Cue", BusKind::Monitor, ChannelLayout::Stereo);
    add.apply(&mut document).expect("the bus is added");
    let cue = NodeRef::Bus(document.buses.last().expect("the bus").id);
    let third = document.tracks[2].id;
    let master = NodeRef::Bus(document.master().expect("a master").id);
    assert_eq!(
        separation_warnings(&document, Language::English),
        Vec::<String>::new()
    );

    // Into a recorded track: said beside that track only.
    let connect = document.connect_command(cue, NodeRef::Track(third), TapPoint::PostFader);
    connect.apply(&mut document).expect("a link");
    let rows = track_rows(&document);
    assert_eq!(rows[2].monitors, ["Cue"]);
    assert_eq!(
        track_caption(&rows[2], Language::English),
        "Stereo, recorded. The monitoring bus Cue feeds it: solo and the monitor's fader would \
         change what it records."
    );
    assert_eq!(rows[0].monitors, Vec::<String>::new());
    assert_eq!(
        separation_warnings(&document, Language::English),
        Vec::<String>::new()
    );

    // Into Master: Track 1 and the stream mix, which Master feeds; and
    // the VOD track once it follows the third track.
    let connect = document.connect_command(cue, master, TapPoint::PostFader);
    connect.apply(&mut document).expect("a link");
    document.routes.vod = Some(third);
    let rows = track_rows(&document);
    assert_eq!(rows[0].monitors, ["Cue"]);
    let warnings = separation_warnings(&document, Language::English);
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings[0].contains("feeds the stream mix"), "{warnings:?}");
    assert!(warnings[1].contains("feeds the VOD track"), "{warnings:?}");
    let french = separation_warnings(&document, Language::French);
    assert!(french[0].starts_with("Le bus de retour Cue"), "{french:?}");
}

#[test]
fn the_layout_choice_edits_the_routing_from_the_keyboard() {
    let (view, mut cx, routing, _) = audio_page_with(LiveStatus::Ready { problem: None });
    let third = routing.document().tracks[2].id;

    // Left on the third track's layouts: from Stereo to Mono.
    press_on(&view, &mut cx, "audio-layout", third.get(), "left");
    assert_eq!(
        routing.document().track(third).map(|t| t.layout),
        Some(ChannelLayout::Mono)
    );
    // End: 7.1, which the encoder cannot take; the page says so.
    press_on(&view, &mut cx, "audio-layout", third.get(), "end");
    assert_eq!(
        routing.document().track(third).map(|t| t.layout),
        Some(ChannelLayout::SevenPointOne)
    );
    view.read_with(&cx, |view, _| {
        assert_eq!(view.audio_edits.problem(), None);
        let shown = view.audio_summary.document().expect("the routing is shown");
        let row = track_rows(shown)
            .into_iter()
            .find(|row| row.id == third)
            .expect("the third track");
        assert_eq!(row.problem, Some(EncodingProblem::Layout));
    });
    assert_eq!(routing.recording_issues().len(), 1);
}

#[test]
fn the_page_follows_a_leak_and_an_undo_made_elsewhere() {
    let (view, mut cx, routing, _) = audio_page_with(LiveStatus::Ready { problem: None });
    let shown_rows = |view: &Entity<SettingsView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            track_rows(view.audio_summary.document().expect("the routing is shown"))
        })
    };

    // A monitoring bus wired into Track 3, as the patchbay would.
    let add = routing
        .draft()
        .add_bus_command("Cue", BusKind::Monitor, ChannelLayout::Stereo);
    routing.edit(&add).expect("the bus is added");
    let cue = NodeRef::Bus(routing.draft().buses.last().expect("the bus").id);
    let third = routing.draft().tracks[2].id;
    let leak = routing
        .draft()
        .connect_command(cue, NodeRef::Track(third), TapPoint::PostFader);
    routing.edit(&leak).expect("the link is added");
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    assert_eq!(shown_rows(&view, &mut cx)[2].monitors, ["Cue"]);

    // Undone elsewhere, as Ctrl+Z in the matrix does: the page follows.
    routing.undo().expect("the link is undone");
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    assert_eq!(shown_rows(&view, &mut cx)[2].monitors, Vec::<String>::new());

    // A layout chosen on the page, then undone elsewhere.
    press_on(&view, &mut cx, "audio-layout", third.get(), "left");
    assert_eq!(shown_rows(&view, &mut cx)[2].layout, ChannelLayout::Mono);
    routing.undo().expect("the layout is undone");
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    assert_eq!(shown_rows(&view, &mut cx)[2].layout, ChannelLayout::Stereo);
}
