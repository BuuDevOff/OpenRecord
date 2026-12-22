//! Go Live on the PC and the Mobile canvas, over fake launchers, one per
//! canvas, and a fake transport: nothing here opens a socket.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use openrecord_domain::canvas::{CanvasSet, ConfiguredCanvas};
use openrecord_domain::ids::{CanvasId, DestinationId};
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_domain::stream::profile::{CanvasChoice, DestinationProfile};
use openrecord_domain::stream::Protocol;

use super::super::delay::InstantDelay;
use super::super::LiveService;
use crate::in_memory::{
    InMemoryCredentialStore, InMemoryDestinationRepository, InMemoryPreferencesStore,
};
use crate::ports::destinations::Secret;
use crate::ports::encoding::VideoCodec;
use crate::ports::live::{GoLive, LiveError};
use crate::ports::muxing::MuxingPort;
use crate::ports::packet_store::{DelaySizing, DelayStorage, MediumError, PacketMedium};
use crate::ports::preferences::{DelayPreferences, PreferencesStore};
use crate::ports::streaming::{LinkStatus, StreamFailure, StreamStatusPort};
use crate::services::destinations::{DestinationDraft, DestinationService, StreamProfiles};
use crate::services::multi_canvas::{CanvasPipelines, CanvasStatuses, CanvasStreams};
use crate::services::packet_store::MemoryMedium;
use crate::services::program_output::fakes::{
    streaming, wait_until, FakeLauncher, KeepingMuxing, LaneTransport,
};
use crate::services::program_output::{ProgramOutputs, ProgramRate};
use crate::services::streaming::StreamingService;

type Made = Arc<Mutex<Vec<(CanvasId, Arc<FakeLauncher>)>>>;

struct Rig {
    primary: Arc<FakeLauncher>,
    made: Made,
    destinations: Arc<DestinationService>,
    transport: Arc<LaneTransport>,
    statuses: CanvasStatuses,
    streams: Arc<CanvasStreams>,
    preferences: Arc<InMemoryPreferencesStore>,
    live: LiveService,
}

/// Delay storage in memory.
#[derive(Debug)]
struct MemoryStorage;

impl DelayStorage for MemoryStorage {
    fn check(&self, _sizing: &DelaySizing) -> Result<(), String> {
        Ok(())
    }

    fn open(&self, _sizing: &DelaySizing) -> Result<Box<dyn PacketMedium>, MediumError> {
        Ok(Box::new(MemoryMedium::new(8 * 1024 * 1024)))
    }
}

fn rig_over(transport: LaneTransport) -> Rig {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let primary = Arc::new(FakeLauncher::new(VideoCodec::H264));
    let muxing = Arc::new(KeepingMuxing::default()) as Arc<dyn MuxingPort>;
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&primary) as _,
        Arc::clone(&muxing),
    ));
    let made: Made = Arc::default();
    let seen = Arc::clone(&made);
    let pipelines = Arc::new(CanvasPipelines::new(
        Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
        Arc::clone(&primary),
        Arc::clone(&outputs),
        muxing,
        Arc::new(move |canvas: &ConfiguredCanvas| {
            let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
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
    let transport = Arc::new(transport);
    let primary_streaming: Arc<StreamingService> = Arc::new(streaming(Arc::clone(&transport)));
    let made_by = Arc::clone(&transport);
    let streams = Arc::new(CanvasStreams::new(pipelines, move || {
        streaming(Arc::clone(&made_by))
    }));
    let statuses = CanvasStatuses::new(
        Arc::clone(&primary_streaming) as Arc<dyn StreamStatusPort>,
        Arc::clone(&streams),
    );
    let delay = Arc::new(InstantDelay::new(
        Arc::new(MemoryStorage),
        Arc::clone(&preferences) as _,
        Arc::new(openrecord_media_core::SystemMediaClock::new()),
    ));
    outputs.set_store_hook(Some(delay.hook()));
    let live = LiveService::new(outputs, primary_streaming, Arc::clone(&destinations))
        .with_delay(delay)
        .with_canvases(Arc::clone(&streams));
    Rig {
        primary,
        made,
        destinations,
        transport,
        statuses,
        streams,
        preferences,
        live,
    }
}

fn rig() -> Rig {
    rig_over(LaneTransport::default())
}

fn mobile() -> CanvasId {
    CanvasSet::standard().canvases()[1].id()
}

/// A custom server with a key, on `canvas` when one is named.
fn add(rig: &Rig, name: &str, canvas: Option<CanvasId>) -> DestinationId {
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
    if let Some(canvas) = canvas {
        let profile = DestinationProfile {
            canvas: CanvasChoice::Canvas(canvas),
            ..DestinationProfile::default()
        };
        rig.destinations
            .set_profile(id, &profile, &CanvasSet::standard())
            .unwrap();
    }
    id
}

fn second(rig: &Rig) -> Arc<FakeLauncher> {
    let made = rig.made.lock().unwrap();
    assert_eq!(made.len(), 1, "one pipeline beside the program");
    assert_eq!(made[0].0, mobile());
    Arc::clone(&made[0].1)
}

fn status_of(rig: &Rig, id: DestinationId) -> Option<LinkStatus> {
    rig.statuses
        .statuses()
        .into_iter()
        .find(|status| status.destination == id)
        .map(|status| status.status)
}

fn wait_live(rig: &Rig, ids: &[DestinationId]) {
    wait_until("the destinations live", || {
        ids.iter()
            .all(|id| matches!(status_of(rig, *id), Some(LinkStatus::Live { .. })))
    });
}

#[test]
fn go_live_sends_each_destination_its_own_canvas_and_stop_ends_both() {
    let rig = rig();
    let pc = add(&rig, "pc", None);
    let vertical = add(&rig, "vertical", Some(mobile()));
    assert_eq!(rig.live.start(), Ok(2));
    let second = second(&rig);
    assert_eq!(
        rig.primary.launches(),
        [ProgramRate::Stream { max_kbps: None }]
    );
    assert_eq!(second.launches(), [ProgramRate::Stream { max_kbps: None }]);
    wait_live(&rig, &[pc, vertical]);

    assert_eq!(rig.primary.capture.feed(6), 6);
    assert_eq!(second.capture.feed(3), 3);
    wait_until("each canvas on its destination", || {
        rig.transport.received(pc.get()).len() == 6
            && rig.transport.received(vertical.get()).len() == 3
    });

    assert_eq!(rig.live.stop(), Ok(()));
    assert!(!rig.streams.holds(vertical), "the Mobile stream ended");
    assert_eq!(rig.live.stop(), Err(LiveError::NotLive));
}

#[test]
fn destinations_all_on_the_mobile_canvas_leave_the_program_off() {
    let rig = rig();
    let vertical = add(&rig, "vertical", Some(mobile()));
    assert_eq!(rig.live.start(), Ok(1));
    let second = second(&rig);
    assert_eq!(
        rig.primary.launches(),
        Vec::<ProgramRate>::new(),
        "nothing of the PC canvas runs"
    );
    wait_live(&rig, &[vertical]);
    assert_eq!(second.capture.feed(4), 4);
    wait_until("the Mobile frames", || {
        rig.transport.received(vertical.get()).len() == 4
    });
    assert_eq!(rig.live.stop(), Ok(()));
    assert!(!rig.streams.holds(vertical));
}

#[test]
fn a_retry_of_a_mobile_destination_reaches_the_mobile_stream() {
    let refusing = LaneTransport {
        refusing: HashSet::from([2]),
        ..LaneTransport::default()
    };
    let rig = rig_over(refusing);
    let pc = add(&rig, "pc", None);
    let vertical = add(&rig, "vertical", Some(mobile()));
    assert_eq!(vertical.get(), 2);
    assert_eq!(rig.live.start(), Ok(2));
    wait_until("the Mobile destination failed", || {
        matches!(
            status_of(&rig, vertical),
            Some(LinkStatus::Failed {
                reason: StreamFailure::ConnectionRefused
            })
        )
    });
    let connects = rig.transport.connects(vertical.get());
    assert_eq!(rig.live.retry(vertical), Ok(()));
    wait_until("one more connection of the Mobile destination", || {
        rig.transport.connects(vertical.get()) > connects
    });
    // Stopped alone, on its canvas; the PC destination goes on.
    assert_eq!(rig.live.stop_destination(vertical), Ok(()));
    assert!(matches!(
        status_of(&rig, pc),
        Some(LinkStatus::Live { .. } | LinkStatus::Connecting)
    ));
    assert_eq!(rig.live.stop(), Ok(()));
}

#[test]
fn with_a_delay_set_every_destination_streams_the_delayed_program() {
    let rig = rig();
    add(&rig, "pc", None);
    let vertical = add(&rig, "vertical", Some(mobile()));
    rig.preferences
        .save_delay_preferences(&DelayPreferences {
            target: StreamDelay::from_seconds(5).unwrap(),
            ..DelayPreferences::default()
        })
        .unwrap();
    let profiles = StreamProfiles::new(rig.destinations.enabled_profiles().unwrap());
    let resolved = rig.destinations.resolve_enabled().unwrap();
    let kept = rig.live.split_by_canvas(resolved, &profiles).unwrap();
    assert_eq!(kept.len(), 2, "both on the program");
    assert!(rig.made.lock().unwrap().is_empty(), "no Mobile pipeline");
    assert!(!rig.streams.holds(vertical));
}

/// The destinations the interface lists, in its order.
fn listed(rig: &Rig) -> Vec<DestinationId> {
    rig.statuses
        .statuses()
        .iter()
        .map(|status| status.destination)
        .collect()
}

fn set_delay(rig: &Rig, target: StreamDelay) {
    rig.preferences
        .save_delay_preferences(&DelayPreferences {
            target,
            ..DelayPreferences::default()
        })
        .unwrap();
}

#[test]
fn the_statuses_are_those_of_the_running_stream_alone() {
    let rig = rig();
    let pc = add(&rig, "pc", None);
    let vertical = add(&rig, "vertical", Some(mobile()));
    // Delayed, both go out through the program.
    set_delay(&rig, StreamDelay::from_seconds(5).unwrap());
    assert_eq!(rig.live.start(), Ok(2));
    wait_live(&rig, &[pc, vertical]);
    assert_eq!(rig.live.stop(), Ok(()));

    // Then the Mobile canvas alone: nothing of the first stream shows.
    set_delay(&rig, StreamDelay::OFF);
    rig.destinations.set_enabled(pc, false).unwrap();
    assert_eq!(rig.live.start(), Ok(1));
    assert_eq!(listed(&rig), [vertical]);
    wait_live(&rig, &[vertical]);
    assert_eq!(rig.live.stop(), Ok(()));

    // Then delayed again: the Mobile stream's status is gone.
    set_delay(&rig, StreamDelay::from_seconds(5).unwrap());
    assert_eq!(rig.live.start(), Ok(1));
    assert_eq!(listed(&rig), [vertical]);
    wait_live(&rig, &[vertical]);
    assert_eq!(rig.live.stop(), Ok(()));
}
