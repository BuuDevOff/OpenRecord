//! Destinations streamed from their own canvases, over fake launchers,
//! one per canvas, and a fake transport: nothing here opens a socket.

use std::sync::{Arc, Mutex};

use openrecord_domain::canvas::{CanvasSet, ConfiguredCanvas};
use openrecord_domain::ids::{CanvasId, DestinationId};
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::profile::{CanvasChoice, DestinationProfile, ProfileError};
use openrecord_domain::stream::Protocol;

use super::pipelines::CanvasPipelines;
use super::streams::{CanvasStatuses, CanvasStreams};
use crate::in_memory::{
    InMemoryCredentialStore, InMemoryDestinationRepository, InMemoryPreferencesStore,
};
use crate::ports::destinations::Secret;
use crate::ports::encoding::VideoCodec;
use crate::ports::muxing::MuxingPort;
use crate::ports::preferences::PreferencesStore;
use crate::ports::streaming::{LinkStatus, StreamFailure, StreamStatusPort};
use crate::services::destinations::{
    DestinationDraft, DestinationError, DestinationService, ResolvedTarget, StreamProfiles,
};
use crate::services::program_output::fakes::{
    streaming, wait_until, FakeLauncher, KeepingMuxing, LaneTransport,
};
use crate::services::program_output::{ProgramOutputs, ProgramRate};
use crate::services::streaming::StreamingService;

/// The launchers the factory made, by canvas.
type Made = Arc<Mutex<Vec<(CanvasId, Arc<FakeLauncher>)>>>;

/// What the factory makes for the Mobile canvas.
#[derive(Clone, Copy)]
enum Second {
    Composed,
    NotComposed,
    Unavailable,
}

struct Rig {
    preferences: Arc<InMemoryPreferencesStore>,
    primary: Arc<FakeLauncher>,
    primary_outputs: Arc<ProgramOutputs>,
    made: Made,
    destinations: Arc<DestinationService>,
    transport: Arc<LaneTransport>,
    /// The primary stream's service, as Go Live keeps it.
    streaming: Arc<StreamingService>,
    streams: Arc<CanvasStreams>,
}

fn rig_with(second: Second) -> Rig {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let primary = Arc::new(FakeLauncher::new(VideoCodec::H264));
    let muxing = Arc::new(KeepingMuxing::default()) as Arc<dyn MuxingPort>;
    let primary_outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&primary) as _,
        Arc::clone(&muxing),
    ));
    let made: Made = Arc::default();
    let seen = Arc::clone(&made);
    let pipelines = Arc::new(CanvasPipelines::new(
        Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
        Arc::clone(&primary),
        Arc::clone(&primary_outputs),
        muxing,
        Arc::new(move |canvas: &ConfiguredCanvas| {
            let launcher = match second {
                Second::Composed => FakeLauncher::new(VideoCodec::H264),
                Second::Unavailable => FakeLauncher::unavailable("The canvas shows no scene."),
                Second::NotComposed => return None,
            };
            let launcher = Arc::new(launcher);
            seen.lock()
                .unwrap()
                .push((canvas.id(), Arc::clone(&launcher)));
            Some(launcher)
        }),
    ));
    let destinations = Arc::new(DestinationService::new(
        Arc::new(InMemoryDestinationRepository::default()),
        Arc::new(InMemoryCredentialStore::default()),
    ));
    let transport = Arc::new(LaneTransport::default());
    let streaming_service = Arc::new(streaming(Arc::clone(&transport)));
    let made_by = Arc::clone(&transport);
    let streams = Arc::new(CanvasStreams::new(pipelines, move || {
        streaming(Arc::clone(&made_by))
    }));
    Rig {
        preferences,
        primary,
        primary_outputs,
        made,
        destinations,
        transport,
        streaming: streaming_service,
        streams,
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
