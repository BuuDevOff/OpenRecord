//! Destinations streamed from their own canvases, over fake launchers,
//! one per canvas, and a fake transport: nothing here opens a socket.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use openrecord_domain::canvas::{CanvasSet, ConfiguredCanvas};
use openrecord_domain::ids::{AudioTrackId, CanvasId, DestinationId};
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::profile::{
    CanvasChoice, DestinationProfile, ProfileError, StreamCodec,
};
use openrecord_domain::stream::Protocol;
use openrecord_media_core::FrameRate;

use super::encode::StreamEncode;
use super::pipelines::{CanvasOutputs, CanvasPipelines};
use super::streams::{CanvasStatuses, CanvasStreams};
use crate::in_memory::{
    InMemoryCredentialStore, InMemoryDestinationRepository, InMemoryPreferencesStore,
};
use crate::ports::audio_engine::TapId;
use crate::ports::destinations::Secret;
use crate::ports::encoding::{AudioCodec, AudioEncoderConfig, VideoCodec};
use crate::ports::muxing::{Container, MuxingPort};
use crate::ports::preferences::PreferencesStore;
use crate::ports::streaming::{LinkStatus, StreamFailure, StreamStatusPort};
use crate::services::audio_plan::opus_outputs::OPUS_FRAME_SAMPLES;
use crate::services::audio_plan::outputs::StreamAudio;
use crate::services::destinations::{
    DestinationDraft, DestinationError, DestinationService, ResolvedTarget, StreamProfiles,
};
use crate::services::mux_loop::SyncPolicy;
use crate::services::program_output::fakes::{
    streaming, wait_until, FakeAudio, FakeLauncher, KeepingMuxing, LaneTransport,
};
use crate::services::program_output::{ProgramOutputs, ProgramRate, RecordingTarget};
use crate::services::recording::RecordingOutput;
use crate::services::recording_audio::{AudioTrackPlan, AAC_FRAME_SAMPLES};
use crate::services::streaming::StreamingService;

/// The launchers the factory made, by canvas.
type Made = Arc<Mutex<Vec<(CanvasId, Arc<FakeLauncher>)>>>;

/// What the factory makes for the Mobile canvas.
#[derive(Clone, Copy)]
enum Second {
    Composed,
    /// Composed, with one AAC track.
    Sounding,
    NotComposed,
    Unavailable,
}

/// The launchers made for streams with an encode of their own.
type Apart = Arc<Mutex<Vec<(CanvasId, StreamEncode, Arc<FakeLauncher>)>>>;

struct Rig {
    preferences: Arc<InMemoryPreferencesStore>,
    primary: Arc<FakeLauncher>,
    primary_outputs: Arc<ProgramOutputs>,
    made: Made,
    apart: Apart,
    destinations: Arc<DestinationService>,
    transport: Arc<LaneTransport>,
    /// The primary stream's service, as Go Live keeps it.
    streaming: Arc<StreamingService>,
    streams: Arc<CanvasStreams>,
    canvases: Arc<dyn CanvasOutputs>,
}

fn rig_with(second: Second) -> Rig {
    rig_of(FakeLauncher::new(VideoCodec::H264), second, false)
}

/// A launcher whose encoder switches its rate while it runs, or cannot.
fn with_rate(switches: bool) -> FakeLauncher {
    let mut launcher = FakeLauncher::new(VideoCodec::H264);
    launcher.switches = switches;
    launcher
}

/// A rig that makes encodes of their own for the streams that ask for
/// one, `apart` when it does.
fn rig_of(primary: FakeLauncher, second: Second, apart: bool) -> Rig {
    rig_making(primary, second, apart.then_some(FakeLauncher::new))
}

/// A rig whose encodes of their own `apart` launches, when there are some.
fn rig_making(
    primary: FakeLauncher,
    second: Second,
    apart: Option<fn(VideoCodec) -> FakeLauncher>,
) -> Rig {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let primary = Arc::new(primary);
    let switches = primary.switches;
    let muxing = Arc::new(KeepingMuxing::default()) as Arc<dyn MuxingPort>;
    let primary_outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&primary) as _,
        Arc::clone(&muxing),
    ));
    let made: Made = Arc::default();
    let seen = Arc::clone(&made);
    let pipelines = CanvasPipelines::new(
        Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
        Arc::clone(&primary),
        Arc::clone(&primary_outputs),
        muxing,
        Arc::new(move |canvas: &ConfiguredCanvas| {
            let launcher = match second {
                Second::Composed => with_rate(switches),
                Second::Sounding => {
                    let mut launcher = FakeLauncher::with_audio(sound(None));
                    launcher.switches = switches;
                    launcher
                }
                Second::Unavailable => FakeLauncher::unavailable("The canvas shows no scene."),
                Second::NotComposed => return None,
            };
            let launcher = Arc::new(launcher);
            seen.lock()
                .unwrap()
                .push((canvas.id(), Arc::clone(&launcher)));
            Some(launcher)
        }),
    );
    let streams_apart: Apart = Arc::default();
    let seen = Arc::clone(&streams_apart);
    let pipelines = Arc::new(if let Some(launch) = apart {
        pipelines.with_stream_launchers(Arc::new(
            move |canvas: &ConfiguredCanvas, encode: &StreamEncode| {
                let codec = encode.codec.unwrap_or(VideoCodec::H264);
                let launcher = Arc::new(launch(codec));
                seen.lock()
                    .unwrap()
                    .push((canvas.id(), *encode, Arc::clone(&launcher)));
                Some(launcher)
            },
        ))
    } else {
        pipelines
    });
    let destinations = Arc::new(DestinationService::new(
        Arc::new(InMemoryDestinationRepository::default()),
        Arc::new(InMemoryCredentialStore::default()),
    ));
    let transport = Arc::new(LaneTransport::default());
    let streaming_service = Arc::new(streaming(Arc::clone(&transport)));
    let made_by = Arc::clone(&transport);
    let canvases = Arc::clone(&pipelines) as Arc<dyn CanvasOutputs>;
    let streams = Arc::new(CanvasStreams::new(pipelines, move || {
        streaming(Arc::clone(&made_by))
    }));
    Rig {
        preferences,
        primary,
        primary_outputs,
        made,
        apart: streams_apart,
        destinations,
        transport,
        streaming: streaming_service,
        streams,
        canvases,
    }
}

fn rig() -> Rig {
    rig_with(Second::Composed)
}

fn mobile() -> CanvasId {
    CanvasSet::standard().canvases()[1].id()
}

/// A custom server, enabled, with a key, on the canvas `canvas` takes.
fn add(rig: &Rig, name: &str, canvas: Option<CanvasId>, video_kbps: Option<u32>) -> DestinationId {
    let id = rig
        .destinations
        .add(
            &DestinationDraft {
                platform: PlatformId::custom(),
                channel: "test_channel".into(),
                protocol: Protocol::Rtmp,
                ingest_url: Some(format!("rtmp://127.0.0.1/{name}")),
                enabled: true,
            },
            Some(Secret::new(format!("key-{name}"))),
        )
        .unwrap();
    let profile = DestinationProfile {
        canvas: canvas.map_or(CanvasChoice::Automatic, CanvasChoice::Canvas),
        video_kbps,
        ..DestinationProfile::default()
    };
    rig.destinations
        .set_profile(id, &profile, &CanvasSet::standard())
        .unwrap();
    id
}

/// Every enabled destination resolved, and their profiles, as Go Live
/// reads them.
fn resolved(rig: &Rig) -> (Vec<ResolvedTarget>, StreamProfiles) {
    let profiles = StreamProfiles::new(rig.destinations.enabled_profiles().unwrap());
    let resolved = profiles.check(rig.destinations.resolve_enabled().unwrap());
    (resolved, profiles)
}

fn ids(targets: &[ResolvedTarget]) -> Vec<DestinationId> {
    targets.iter().map(|(id, _)| *id).collect()
}

/// Wait until every destination of `ids` is live, read through the
/// statuses of every canvas.
fn wait_live(rig: &Rig, ids: &[DestinationId]) {
    let statuses = CanvasStatuses::new(
        Arc::clone(&rig.streaming) as Arc<dyn StreamStatusPort>,
        Arc::clone(&rig.streams),
    );
    wait_until("the destinations live", || {
        let all = statuses.statuses();
        ids.iter().all(|id| {
            all.iter().any(|status| {
                status.destination == *id && matches!(status.status, LinkStatus::Live { .. })
            })
        })
    });
}

fn launcher_of(rig: &Rig, canvas: CanvasId) -> Arc<FakeLauncher> {
    let made = rig.made.lock().unwrap();
    let (_, launcher) = made.iter().find(|(id, _)| *id == canvas).unwrap();
    Arc::clone(launcher)
}

#[test]
fn each_destination_streams_from_the_canvas_its_profile_takes() {
    let rig = rig();
    let pc_one = add(&rig, "pc", None, None);
    let vertical = add(&rig, "vertical", Some(mobile()), Some(3_000));
    let (targets, profiles) = resolved(&rig);
    let split = rig.streams.start(targets, &profiles).unwrap();
    assert_eq!(ids(&split.here), [pc_one]);
    assert_eq!(split.elsewhere, 1);
    assert!(rig.streams.holds(vertical));
    assert_eq!(rig.streams.canvas_of(vertical), Some(mobile()));
    assert!(!rig.streams.holds(pc_one));

    // The Mobile canvas launched alone, for its stream, at the bitrate
    // its destination asks for; the primary program is the caller's.
    let second = launcher_of(&rig, mobile());
    assert_eq!(
        second.launches(),
        [ProgramRate::Stream {
            max_kbps: Some(3_000)
        }]
    );
    assert_eq!(
        rig.primary.launches(),
        Vec::<ProgramRate>::new(),
        "the primary program is off"
    );

    // The caller streams the rest from the primary program.
    let streaming = Arc::clone(&rig.streaming);
    let here = split.here;
    rig.primary_outputs
        .start_stream(None, move |layout| streaming.start(here, layout))
        .unwrap();

    // Each destination gets the frames of its own canvas only.
    wait_live(&rig, &[pc_one, vertical]);
    assert_eq!(rig.primary.capture.feed(5), 5);
    assert_eq!(second.capture.feed(9), 9);
    wait_until("each canvas's frames on its destination", || {
        rig.transport.received(pc_one.get()).len() == 5
            && rig.transport.received(vertical.get()).len() == 9
    });

    // Both destinations' statuses read together.
    let statuses = CanvasStatuses::new(
        Arc::clone(&rig.streaming) as Arc<dyn StreamStatusPort>,
        Arc::clone(&rig.streams),
    );
    wait_until("both live", || {
        let all = statuses.statuses();
        all.len() == 2
            && all
                .iter()
                .all(|status| matches!(status.status, LinkStatus::Live { .. }))
    });
    let order: Vec<DestinationId> = statuses
        .statuses()
        .iter()
        .map(|status| status.destination)
        .collect();
    assert_eq!(order, [pc_one, vertical]);

    assert_eq!(rig.streams.stop(), 1);
    assert!(!rig.streams.holds(vertical));
    rig.primary_outputs.stop_stream().unwrap();
}

#[test]
fn the_destinations_of_one_canvas_share_one_encoder_at_their_lowest_bitrate() {
    let rig = rig();
    let one = add(&rig, "one", Some(mobile()), Some(4_000));
    let two = add(&rig, "two", Some(mobile()), Some(2_500));
    let (targets, profiles) = resolved(&rig);
    let split = rig.streams.start(targets, &profiles).unwrap();
    assert!(split.here.is_empty());
    assert_eq!(split.elsewhere, 2);
    let second = launcher_of(&rig, mobile());
    assert_eq!(
        second.launches(),
        [ProgramRate::Stream {
            max_kbps: Some(2_500)
        }]
    );
    assert_eq!(rig.made.lock().unwrap().len(), 1, "one pipeline");
    wait_live(&rig, &[one, two]);
    assert_eq!(second.capture.feed(4), 4);
    wait_until("both destinations fed by the one encoder", || {
        rig.transport.received(one.get()).len() == 4 && rig.transport.received(two.get()).len() == 4
    });
    rig.streams.stop();
}

#[test]
fn pc_only_streams_every_destination_from_the_primary_program() {
    let rig = rig();
    let mut set = CanvasSet::standard();
    set.set_enabled(mobile(), false).unwrap();
    rig.preferences.save_canvas_set(Some(&set)).unwrap();
    let one = add(&rig, "one", None, None);
    let two = add(&rig, "two", None, None);
    let (targets, profiles) = resolved(&rig);
    let split = rig.streams.start(targets, &profiles).unwrap();
    assert_eq!(ids(&split.here), [one, two]);
    assert_eq!(split.elsewhere, 0);
    assert!(
        rig.made.lock().unwrap().is_empty(),
        "nothing of the Mobile canvas"
    );
}

#[test]
fn a_destination_whose_canvas_was_turned_off_fails_alone_and_is_never_moved() {
    let rig = rig();
    let pc_one = add(&rig, "pc", None, None);
    let vertical = add(&rig, "vertical", Some(mobile()), None);
    let mut set = CanvasSet::standard();
    set.set_enabled(mobile(), false).unwrap();
    rig.preferences.save_canvas_set(Some(&set)).unwrap();
    let (targets, profiles) = resolved(&rig);
    let split = rig.streams.start(targets, &profiles).unwrap();
    assert_eq!(ids(&split.here), [pc_one, vertical], "the user's order");
    assert!(split.here[0].1.is_ok());
    assert!(matches!(
        split.here[1].1,
        Err(DestinationError::InvalidProfile(
            ProfileError::CanvasOff { .. }
        ))
    ));
    assert_eq!(split.elsewhere, 0);
    assert!(rig.made.lock().unwrap().is_empty());

    // Started on the primary program, it fails as not configured, with no
    // network I/O.
    let streaming = Arc::clone(&rig.streaming);
    let here = split.here;
    rig.primary_outputs
        .start_stream(None, move |layout| streaming.start(here, layout))
        .unwrap();
    let failed = rig
        .streaming
        .statuses()
        .into_iter()
        .find(|status| status.destination == vertical)
        .unwrap();
    assert_eq!(
        failed.status,
        LinkStatus::Failed {
            reason: StreamFailure::NotConfigured
        }
    );
    assert_eq!(rig.transport.connects(vertical.get()), 0);
    rig.primary_outputs.stop_stream().unwrap();
}

#[test]
fn a_build_that_composes_one_canvas_keeps_every_destination_on_the_program() {
    let rig = rig_with(Second::NotComposed);
    let pc_one = add(&rig, "pc", None, None);
    let vertical = add(&rig, "vertical", Some(mobile()), None);
    let (targets, profiles) = resolved(&rig);
    let split = rig.streams.start(targets, &profiles).unwrap();
    assert_eq!(ids(&split.here), [pc_one, vertical]);
    assert!(split.here.iter().all(|(_, target)| target.is_ok()));
    assert_eq!(split.elsewhere, 0);
}

#[test]
fn a_canvas_whose_pipeline_cannot_start_fails_the_start_and_leaves_nothing_running() {
    let rig = rig_with(Second::Unavailable);
    add(&rig, "pc", None, None);
    let vertical = add(&rig, "vertical", Some(mobile()), None);
    let (targets, profiles) = resolved(&rig);
    let error = rig.streams.start(targets, &profiles).unwrap_err();
    assert_eq!(
        error,
        "The Mobile canvas cannot stream: The canvas shows no scene."
    );
    assert!(!rig.streams.holds(vertical));
    assert_eq!(rig.streams.stop(), 0);
    assert_eq!(rig.transport.connects(vertical.get()), 0);
}

/// Record runs on both canvases and is paused: the start says to resume
/// it, as it does when the program alone records.
#[test]
fn a_canvas_whose_recording_is_paused_says_to_resume_it() {
    let rig = rig();
    add(&rig, "vertical", Some(mobile()), None);
    let outputs = rig.canvases.outputs(mobile()).unwrap();
    record(&outputs);
    launcher_of(&rig, mobile()).capture.feed(3);
    // Refused until the first picture is recorded.
    wait_until("the pause", || outputs.pause_recording().is_ok());
    let (targets, profiles) = resolved(&rig);
    assert_eq!(
        rig.streams.start(targets, &profiles).unwrap_err(),
        "The Mobile canvas cannot stream: Resume the recording before going live."
    );
    outputs.stop_recording().unwrap();
}

#[test]
fn one_destination_of_another_canvas_is_stopped_and_started_on_that_canvas() {
    let rig = rig();
    let pc_one = add(&rig, "pc", None, None);
    let vertical = add(&rig, "vertical", Some(mobile()), None);
    let (targets, profiles) = resolved(&rig);
    rig.streams.start(targets, &profiles).unwrap();
    wait_until("the vertical channel connected", || {
        rig.transport.connects(vertical.get()) == 1
    });
    // Not on another canvas: the caller's.
    let on_pc = rig.streams.outputs_for(pc_one, &rig.primary_outputs);
    assert!(Arc::ptr_eq(&on_pc, &rig.primary_outputs));
    let on_mobile = rig.streams.outputs_for(vertical, &rig.primary_outputs);
    assert!(!Arc::ptr_eq(&on_mobile, &rig.primary_outputs));
    on_mobile.stop_stream_destination(vertical).unwrap();
    let target = rig.destinations.resolve_publish_target(vertical);
    on_mobile
        .start_stream_destination(vertical, target, &|_, _| Ok(()))
        .unwrap();
    wait_until("the vertical channel connected again", || {
        rig.transport.connects(vertical.get()) == 2
    });
    rig.streams.stop();
}

/// Give destination `id` the profile `change` makes of its own.
fn ask(rig: &Rig, id: DestinationId, change: impl FnOnce(&mut DestinationProfile)) {
    let mut profile = rig.destinations.profile(id).unwrap();
    change(&mut profile);
    rig.destinations
        .set_profile(id, &profile, &CanvasSet::standard())
        .unwrap();
}

#[test]
fn a_destination_that_asks_for_another_encode_gets_one_of_its_canvas() {
    let rig = rig_of(FakeLauncher::new(VideoCodec::H264), Second::Composed, true);
    let shared = add(&rig, "shared", None, None);
    let slow = add(&rig, "slow", None, Some(1_500));
    ask(&rig, slow, |profile| profile.frame_rate = Some(30));
    let slow_too = add(&rig, "slow-too", None, Some(1_500));
    ask(&rig, slow_too, |profile| profile.frame_rate = Some(30));
    let av1 = add(&rig, "av1", Some(mobile()), None);
    ask(&rig, av1, |profile| profile.codec = Some(StreamCodec::Av1));
    let (targets, profiles) = resolved(&rig);
    let split = rig.streams.start(targets, &profiles).unwrap();
    assert_eq!(ids(&split.here), [shared]);
    assert_eq!(split.elsewhere, 3);

    let pc = CanvasSet::standard().canvases()[0].id();
    let apart = rig.apart.lock().unwrap().clone();
    let made: Vec<(CanvasId, StreamEncode)> = apart
        .iter()
        .map(|(canvas, encode, _)| (*canvas, *encode))
        .collect();
    assert_eq!(
        made,
        [
            (
                pc,
                StreamEncode {
                    video_kbps: Some(1_500),
                    frame_rate: Some(FrameRate::FPS_30),
                    ..StreamEncode::default()
                }
            ),
            (
                mobile(),
                StreamEncode {
                    codec: Some(VideoCodec::Av1),
                    ..StreamEncode::default()
                }
            ),
        ],
        "one encode for the two that ask for the same"
    );
    assert_eq!(
        apart[0].2.launches(),
        [ProgramRate::Stream {
            max_kbps: Some(1_500)
        }]
    );
    // The Mobile canvas's shared encoder has no destination: it is off.
    assert_eq!(
        launcher_of(&rig, mobile()).launches(),
        Vec::<ProgramRate>::new()
    );

    wait_live(&rig, &[slow, slow_too, av1]);
    assert_eq!(apart[0].2.capture.feed(4), 4);
    assert_eq!(apart[1].2.capture.feed(7), 7);
    wait_until("each encode's frames on its destinations", || {
        [(slow, 4), (slow_too, 4), (av1, 7)]
            .iter()
            .all(|(id, frames)| rig.transport.received(id.get()).len() == *frames)
    });
    // Stopped and started again alone on the encode it had.
    assert_eq!(rig.streams.canvas_of(slow), Some(pc));
    let outputs = rig.streams.outputs_for(slow, &rig.primary_outputs);
    assert!(!Arc::ptr_eq(&outputs, &rig.primary_outputs));
    assert_eq!(rig.streams.stop(), 2);
}

#[test]
fn two_bitrates_on_one_canvas_are_two_encodes_and_one_alone_is_none() {
    let rig = rig_of(FakeLauncher::new(VideoCodec::H264), Second::Composed, true);
    let one = add(&rig, "one", None, Some(4_000));
    let (targets, profiles) = resolved(&rig);
    let split = rig.streams.start(targets, &profiles).unwrap();
    assert_eq!((ids(&split.here), split.elsewhere), (vec![one], 0));

    let two = add(&rig, "two", None, Some(2_500));
    let (targets, profiles) = resolved(&rig);
    let split = rig.streams.start(targets, &profiles).unwrap();
    // The shared encoder runs at the first, the second gets its own.
    assert_eq!(ids(&split.here), [one]);
    assert_eq!(profiles.bitrate_cap(&split.here), Some(4_000));
    assert!(rig.streams.holds(two));
    let apart = rig.apart.lock().unwrap().clone();
    assert_eq!(apart.len(), 1);
    assert_eq!(
        apart[0].2.launches(),
        [ProgramRate::Stream {
            max_kbps: Some(2_500)
        }]
    );
    rig.streams.stop();
}

#[test]
fn a_canvas_recorded_at_a_fixed_rate_streams_from_an_encoder_of_its_own() {
    let rig = rig_of(with_rate(false), Second::Composed, true);
    let vertical = add(&rig, "vertical", Some(mobile()), None);
    let outputs = rig.canvases.outputs(mobile()).unwrap();
    assert!(outputs.takes_a_stream());
    outputs
        .start_recording(RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        })
        .unwrap();
    assert!(!outputs.takes_a_stream());
    let (targets, profiles) = resolved(&rig);
    let split = rig.streams.start(targets, &profiles).unwrap();
    assert_eq!(split.elsewhere, 1);
    let apart = rig.apart.lock().unwrap().clone();
    assert_eq!(apart.len(), 1);
    assert!(apart[0].1.is_shared(), "as the canvas's encoder would be");
    wait_live(&rig, &[vertical]);
    assert!(outputs.is_recording() && !outputs.is_streaming());
    rig.streams.stop();
    outputs.stop_recording().unwrap();
}

/// The sound of a pipeline: one AAC track, or with `opus` that track and
/// the same mix in Opus for `opus`.
fn sound(opus: Option<DestinationId>) -> FakeAudio {
    let track = |codec, frame_samples| AudioTrackPlan {
        tap: TapId::Track(AudioTrackId::from_raw(1)),
        name: "Stream".into(),
        language: *b"und",
        default: true,
        encoder: AudioEncoderConfig {
            codec,
            sample_rate: 48_000,
            channels: 2,
            bitrate_kbps: 160,
        },
        frame_samples,
    };
    let mut plan = vec![track(AudioCodec::Aac, AAC_FRAME_SAMPLES)];
    let mut routed = StreamAudio {
        tracks: vec![0],
        streaming: Some(0),
        default: vec![0],
        ..StreamAudio::default()
    };
    if let Some(destination) = opus {
        plan.push(AudioTrackPlan {
            default: false,
            ..track(AudioCodec::Opus, OPUS_FRAME_SAMPLES)
        });
        routed.tracks.push(1);
        routed.destinations.push((destination, vec![1]));
    }
    FakeAudio {
        engine: Arc::default(),
        tracks: 0,
        recorded: 1,
        streamed: Some(0),
        routed: Some(routed),
        plan: Some(plan),
    }
}

/// Start recording on `outputs`, into memory.
fn record(outputs: &ProgramOutputs) {
    outputs
        .start_recording(RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        })
        .unwrap();
}

/// A server that takes WHIP, turned on.
fn whip(rig: &Rig) -> DestinationId {
    rig.destinations
        .add(
            &DestinationDraft {
                platform: PlatformId::custom(),
                channel: "whip".into(),
                protocol: Protocol::Whip,
                ingest_url: Some("https://127.0.0.1/whip".into()),
                enabled: true,
            },
            Some(Secret::new("test-token".to_owned())),
        )
        .unwrap()
}

#[test]
fn a_whip_destination_whose_own_encoder_does_not_open_fails_alone() {
    let refuse = |_| FakeLauncher::unavailable("The encoder could not start.");
    let sounding = FakeLauncher::with_audio(sound(None));
    let rig = rig_making(sounding, Second::Composed, Some(refuse));
    let other = add(&rig, "other", None, None);
    record(&rig.primary_outputs);
    let late = whip(&rig);
    let (targets, profiles) = resolved(&rig);
    // It is left to the recording's encoder, as the other channel, and its
    // transport refuses it there.
    let split = rig.streams.start(targets, &profiles).unwrap();
    assert_eq!((ids(&split.here), split.elsewhere), (vec![other, late], 0));
    assert!(split.here.iter().all(|(_, target)| target.is_ok()));
    assert!(!rig.streams.holds(late));
    rig.primary_outputs.stop_recording().unwrap();
}

#[test]
fn on_another_canvas_too_it_leaves_the_other_destinations_live() {
    let refuse = |_| FakeLauncher::unavailable("The encoder could not start.");
    let rig = rig_making(
        FakeLauncher::new(VideoCodec::H264),
        Second::Sounding,
        Some(refuse),
    );
    let other = add(&rig, "other", Some(mobile()), None);
    let outputs = rig.canvases.outputs(mobile()).unwrap();
    record(&outputs);
    let late = whip(&rig);
    ask(&rig, late, |profile| {
        profile.canvas = CanvasChoice::Canvas(mobile());
    });
    let (targets, profiles) = resolved(&rig);
    // The recording's encoder takes the stream's rate at a picture.
    let capture = Arc::clone(&launcher_of(&rig, mobile()).capture);
    let split = std::thread::scope(|scope| {
        let start = scope.spawn(|| rig.streams.start(targets, &profiles));
        while !start.is_finished() {
            capture.feed(1);
            std::thread::sleep(Duration::from_millis(5));
        }
        start.join().unwrap().unwrap()
    });
    assert_eq!((split.here.len(), split.elsewhere), (0, 2));
    assert_eq!(rig.streams.canvas_of(late), Some(mobile()));
    wait_live(&rig, &[other]);
    assert_eq!(rig.streams.stop(), 1);
    assert!(outputs.is_recording(), "the recording goes on");
    outputs.stop_recording().unwrap();
}

#[test]
fn a_whip_destination_shares_the_encoder_opened_beside_a_fixed_rate_recording() {
    let rig = rig_of(with_rate(false), Second::Sounding, true);
    let other = add(&rig, "other", Some(mobile()), None);
    let outputs = rig.canvases.outputs(mobile()).unwrap();
    record(&outputs);
    let late = whip(&rig);
    ask(&rig, late, |profile| {
        profile.canvas = CanvasChoice::Canvas(mobile());
    });
    let (targets, profiles) = resolved(&rig);
    let split = rig.streams.start(targets, &profiles).unwrap();
    assert_eq!((split.here.len(), split.elsewhere), (0, 2));
    assert!(rig.streams.holds(other) && rig.streams.holds(late));
    assert_eq!(rig.apart.lock().unwrap().len(), 1, "one encoder for both");
    assert_eq!(rig.streams.stop(), 1);
    outputs.stop_recording().unwrap();
}

#[test]
fn a_whip_destination_turned_on_during_a_recording_gets_a_pipeline_with_its_sound() {
    // The recording started before the destination was on: AAC only.
    let rig = rig_of(
        FakeLauncher::with_audio(sound(None)),
        Second::Composed,
        true,
    );
    let other = add(&rig, "other", None, None);
    record(&rig.primary_outputs);
    let late = whip(&rig);
    let (targets, profiles) = resolved(&rig);
    let split = rig.streams.start(targets, &profiles).unwrap();
    assert_eq!(
        ids(&split.here),
        [other],
        "it shares the recording's encoder"
    );
    assert!(rig.streams.holds(late));
    let apart = rig.apart.lock().unwrap().clone();
    assert_eq!(apart.len(), 1);
    assert!(apart[0].1.is_shared(), "as the canvas's encoder would be");
    assert_eq!(apart[0].2.launches().len(), 1, "opened now, with its sound");
    assert!(rig.primary_outputs.is_recording());
    rig.streams.stop();
    rig.primary_outputs.stop_recording().unwrap();

    // With no recording the pipeline opens at Go Live: one for all.
    let (targets, profiles) = resolved(&rig);
    let split = rig.streams.start(targets, &profiles).unwrap();
    assert_eq!((ids(&split.here), split.elsewhere), (vec![other, late], 0));

    // On before the recording, its Opus sound is there: one for all too.
    let early = DestinationId::from_raw(1);
    let launcher = FakeLauncher::with_audio(sound(Some(early)));
    let rig = rig_of(launcher, Second::Composed, true);
    assert_eq!(whip(&rig), early);
    record(&rig.primary_outputs);
    let (targets, profiles) = resolved(&rig);
    let split = rig.streams.start(targets, &profiles).unwrap();
    assert_eq!((ids(&split.here), split.elsewhere), (vec![early], 0));
    rig.primary_outputs.stop_recording().unwrap();
}
