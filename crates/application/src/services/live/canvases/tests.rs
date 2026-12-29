//! Go Live on the PC and the Mobile canvas, over fake launchers, one per
//! canvas, and a fake transport: nothing here opens a socket.

mod measures;

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use openrecord_domain::canvas::{CanvasSet, ConfiguredCanvas};
use openrecord_domain::ids::{CanvasId, DestinationId};
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_domain::stream::profile::{CanvasChoice, DestinationProfile};
use openrecord_domain::stream::Protocol;

use super::super::delay::{InstantDelay, CHANGE_WHILE_STARTING, SET_BEFORE_LIVE};
use super::super::relay::UploadService;
use super::super::{LiveService, NOT_IN_STREAM, THROUGH_RELAY};
use crate::in_memory::{
    InMemoryCredentialStore, InMemoryDestinationRepository, InMemoryPreferencesStore,
};
use crate::ports::destinations::{CredentialStore, Secret};
use crate::ports::encoding::VideoCodec;
use crate::ports::instant_delay::{
    DelayCommand, DelayCommandError, DelayReadout, InstantDelayControl,
};
use crate::ports::live::upload::{InMemoryUploadSettings, UploadSettingsStore, RELAY_DESTINATION};
use crate::ports::live::{GoLive, LiveError, LiveStatus};
use crate::ports::muxing::MuxingPort;
use crate::ports::packet_store::{DelaySizing, DelayStorage, MediumError, PacketMedium};
use crate::ports::preferences::{DelayPlanPreferences, DelayPreferences, PreferencesStore};
use crate::ports::streaming::{LinkStatus, StreamFailure, StreamStatusPort};
use crate::services::destinations::{
    DestinationDraft, DestinationService, StreamKeyChange, StreamProfiles,
};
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
    upload: Arc<UploadService>,
    /// Whether the encoder of a canvas made from now on fails after five
    /// frames.
    failing_second: Arc<AtomicBool>,
    preferences: Arc<InMemoryPreferencesStore>,
    delay: Arc<InstantDelay>,
    /// Run when the Mobile canvas's launcher is made: in the middle of a
    /// start.
    meanwhile: Meanwhile,
    live: LiveService,
}

type Meanwhile = Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>;

/// A delay, in seconds, whose storage cannot be made.
const UNSTORABLE: u32 = 7;

/// Delay storage in memory.
#[derive(Debug)]
struct MemoryStorage;

impl DelayStorage for MemoryStorage {
    fn check(&self, _sizing: &DelaySizing) -> Result<(), String> {
        Ok(())
    }

    fn open(&self, sizing: &DelaySizing) -> Result<Box<dyn PacketMedium>, MediumError> {
        if sizing.delay.seconds() == UNSTORABLE {
            return Err(MediumError::Failed("The disk is full.".to_owned()));
        }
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
    let failing_second = Arc::new(AtomicBool::new(false));
    let fails = Arc::clone(&failing_second);
    let meanwhile = Meanwhile::default();
    let during = Arc::clone(&meanwhile);
    let pipelines = Arc::new(CanvasPipelines::new(
        Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
        Arc::clone(&primary),
        Arc::clone(&outputs),
        muxing,
        Arc::new(move |canvas: &ConfiguredCanvas| {
            if let Some(act) = during.lock().unwrap().take() {
                act();
            }
            let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
            if fails.load(Ordering::SeqCst) {
                *launcher.encoding.fail_after.lock().unwrap() = Some(5);
            }
            seen.lock()
                .unwrap()
                .push((canvas.id(), Arc::clone(&launcher)));
            Some(launcher)
        }),
    ));
    let credentials: Arc<dyn CredentialStore> = Arc::new(InMemoryCredentialStore::default());
    let destinations = Arc::new(DestinationService::new(
        Arc::new(InMemoryDestinationRepository::default()),
        Arc::clone(&credentials),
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
    let upload = Arc::new(UploadService::new(
        Arc::new(InMemoryUploadSettings::default()) as Arc<dyn UploadSettingsStore>,
        credentials,
        Arc::clone(&destinations),
    ));
    let live = LiveService::new(outputs, primary_streaming, Arc::clone(&destinations))
        .with_upload(Arc::clone(&upload))
        .with_delay(Arc::clone(&delay))
        .with_canvases(Arc::clone(&streams));
    Rig {
        primary,
        made,
        destinations,
        transport,
        statuses,
        streams,
        upload,
        failing_second,
        preferences,
        delay,
        meanwhile,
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
    let kept = rig
        .live
        .split_by_canvas(resolved, &profiles, rig.delay.begin().unwrap().is_some())
        .unwrap();
    assert_eq!(kept.len(), 2, "both on the program");
    assert!(rig.made.lock().unwrap().is_empty(), "no Mobile pipeline");
    assert!(!rig.streams.holds(vertical));
}

#[test]
fn a_minimum_that_delays_none_of_the_channels_leaves_each_on_its_canvas() {
    // Competitive Protection is set but only custom servers start: the
    // plan delays none of them, so none loses its own canvas (ADR-0282).
    let rig = rig();
    let pc = add(&rig, "pc", None);
    let vertical = add(&rig, "vertical", Some(mobile()));
    rig.preferences
        .save_delay_plan(&DelayPlanPreferences {
            minimum: StreamDelay::from_seconds(120).unwrap(),
            ..DelayPlanPreferences::DEFAULT
        })
        .unwrap();
    assert_eq!(rig.live.start(), Ok(2));
    let second = second(&rig);
    wait_live(&rig, &[pc, vertical]);
    assert_eq!(second.capture.feed(3), 3);
    wait_until("the Mobile canvas on its destination", || {
        rig.transport.received(vertical.get()).len() == 3
    });
    assert_eq!(rig.live.stop(), Ok(()));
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

#[test]
fn a_relayed_stream_shows_none_of_the_canvases_before_it() {
    let rig = rig();
    let vertical = add(&rig, "vertical", Some(mobile()));
    assert_eq!(rig.live.start(), Ok(1));
    wait_live(&rig, &[vertical]);
    assert_eq!(rig.live.stop(), Ok(()));
    rig.upload
        .set_relay(
            "rtmp://127.0.0.1/relay",
            true,
            StreamKeyChange::Replace(Secret::new("relay-key")),
        )
        .unwrap();
    assert_eq!(rig.live.start(), Ok(1));
    assert_eq!(listed(&rig), [RELAY_DESTINATION]);
    // The relay goes on sending to the channel, whatever its switch says.
    let refused = Err(LiveError::Failed(THROUGH_RELAY.into()));
    assert_eq!(rig.live.stop_destination(vertical), refused);
    assert_eq!(rig.live.start_destination(vertical), refused);
    assert_eq!(rig.live.stop(), Ok(()));
}

#[test]
fn a_channel_switched_off_or_removed_while_the_stream_starts_leaves_the_air() {
    let rig = rig();
    let kept = add(&rig, "kept", None);
    let off = add(&rig, "off", None);
    let vertical = add(&rig, "vertical", Some(mobile()));
    let removed = add(&rig, "removed", Some(mobile()));
    // While the Mobile pipeline opens: the start has read the channels.
    let destinations = Arc::clone(&rig.destinations);
    *rig.meanwhile.lock().unwrap() = Some(Box::new(move || {
        destinations.set_enabled(off, false).unwrap();
        destinations.remove(removed).unwrap();
    }));
    assert_eq!(rig.live.start(), Ok(4));
    for id in [off, removed] {
        assert_eq!(status_of(&rig, id), Some(LinkStatus::Stopped));
    }
    wait_live(&rig, &[kept, vertical]);
    assert_eq!(rig.live.stop(), Ok(()));
}

fn enable_mobile(rig: &Rig, on: bool) {
    let mut set = CanvasSet::standard();
    set.set_enabled(mobile(), on).unwrap();
    rig.preferences.save_canvas_set(Some(&set)).unwrap();
}

fn not_in_stream() -> Result<(), LiveError> {
    Err(LiveError::Failed(NOT_IN_STREAM.into()))
}

#[test]
fn a_channel_whose_canvas_is_off_is_never_retried_onto_the_program() {
    let rig = rig();
    let pc = add(&rig, "pc", None);
    let vertical = add(&rig, "vertical", Some(mobile()));
    enable_mobile(&rig, false);
    assert_eq!(rig.live.start(), Ok(2));
    wait_live(&rig, &[pc]);
    let failed = Some(LinkStatus::Failed {
        reason: StreamFailure::NotConfigured,
    });
    assert_eq!(status_of(&rig, vertical), failed);
    assert_eq!(rig.live.retry(vertical), Ok(()));
    assert_eq!(status_of(&rig, vertical), failed, "refused again");
    assert_eq!(rig.live.start_destination(vertical), Ok(()));
    assert_eq!(status_of(&rig, vertical), failed);

    // Turned on since: it streams from the next start, not the program.
    enable_mobile(&rig, true);
    assert_eq!(rig.live.retry(vertical), not_in_stream());
    assert_eq!(rig.transport.connects(vertical.get()), 0);
    assert_eq!(rig.live.stop(), Ok(()));
}

/// A Twitch channel on the Mobile canvas, without its key.
fn add_keyless(rig: &Rig) -> (DestinationId, DestinationDraft) {
    let draft = DestinationDraft {
        platform: PlatformId::new("twitch"),
        channel: "test_channel".into(),
        protocol: Protocol::Rtmp,
        ingest_url: None,
        enabled: true,
    };
    let id = rig.destinations.add(&draft, None).unwrap();
    let profile = DestinationProfile {
        canvas: CanvasChoice::Canvas(mobile()),
        ..DestinationProfile::default()
    };
    rig.destinations
        .set_profile(id, &profile, &CanvasSet::standard())
        .unwrap();
    (id, draft)
}

#[test]
fn a_channel_given_its_key_while_live_gets_the_picture_of_its_canvas() {
    let rig = rig();
    let pc = add(&rig, "pc", None);
    let vertical = add(&rig, "vertical", Some(mobile()));
    let (keyless, draft) = add_keyless(&rig);
    assert_eq!(rig.live.start(), Ok(3));
    wait_live(&rig, &[pc, vertical]);
    assert_eq!(rig.streams.canvas_of(keyless), Some(mobile()));
    assert_eq!(rig.transport.connects(keyless.get()), 0);
    let key = StreamKeyChange::Replace(Secret::new("test-key"));
    rig.destinations.update(keyless, &draft, key).unwrap();
    assert_eq!(rig.live.retry(keyless), Ok(()));
    wait_live(&rig, &[keyless]);
    let second = second(&rig);
    assert_eq!(second.capture.feed(3), 3);
    assert_eq!(rig.primary.capture.feed(5), 5);
    wait_until("the Mobile frames on both", || {
        rig.transport.received(keyless.get()).len() == 3
            && rig.transport.received(vertical.get()).len() == 3
    });
    assert_eq!(rig.live.stop(), Ok(()));
}

#[test]
fn a_channel_given_its_key_while_its_canvas_is_off_air_joins_at_the_next_start() {
    let rig = rig();
    let pc = add(&rig, "pc", None);
    let (keyless, draft) = add_keyless(&rig);
    assert_eq!(rig.live.start(), Ok(2));
    wait_live(&rig, &[pc]);
    assert!(rig.made.lock().unwrap().is_empty(), "no Mobile pipeline");
    let key = StreamKeyChange::Replace(Secret::new("test-key"));
    rig.destinations.update(keyless, &draft, key).unwrap();
    assert_eq!(rig.live.retry(keyless), not_in_stream());
    assert_eq!(rig.transport.connects(keyless.get()), 0);
    assert_eq!(rig.live.stop(), Ok(()));
    assert_eq!(rig.live.start(), Ok(2));
    wait_live(&rig, &[pc, keyless]);
    assert!(rig.streams.holds(keyless));
    assert_eq!(rig.live.stop(), Ok(()));
}

#[test]
fn a_delay_set_during_the_start_reaches_no_canvas_and_the_control_refuses_it() {
    let rig = rig();
    let pc = add(&rig, "pc", None);
    let vertical = add(&rig, "vertical", Some(mobile()));
    let half_a_minute = StreamDelay::from_seconds(30).unwrap();
    // While the Mobile pipeline opens: from the quick control, and saved
    // under it, as the settings page does.
    let answer = Arc::new(Mutex::new(None));
    let (delay, preferences) = (Arc::clone(&rig.delay), Arc::clone(&rig.preferences));
    let given = Arc::clone(&answer);
    *rig.meanwhile.lock().unwrap() = Some(Box::new(move || {
        let command = DelayCommand::Target(half_a_minute);
        *given.lock().unwrap() = Some(delay.command(command, false));
        preferences
            .save_delay_preferences(&DelayPreferences {
                target: half_a_minute,
                ..DelayPreferences::default()
            })
            .unwrap();
    }));
    assert_eq!(rig.live.start(), Ok(2));
    assert_eq!(
        *answer.lock().unwrap(),
        Some(Err(DelayCommandError::Refused(
            CHANGE_WHILE_STARTING.into()
        )))
    );

    // Neither canvas is delayed, and nothing says one is.
    assert_eq!(rig.delay.readout(), DelayReadout::OFF);
    wait_live(&rig, &[pc, vertical]);
    assert_eq!(rig.primary.capture.feed(4), 4);
    wait_until("the PC frames at once", || {
        rig.transport.received(pc.get()).len() == 4
    });
    assert_eq!(rig.live.stop(), Ok(()));

    // The next stream is delayed as saved, on the program alone.
    assert_eq!(rig.live.start(), Ok(2));
    assert_eq!(rig.delay.readout().target, half_a_minute);
    assert!(!rig.streams.holds(vertical));
    assert_eq!(rig.live.stop(), Ok(()));
}

#[test]
fn one_channel_beside_the_program_keeps_the_whole_stream_from_a_delay() {
    let refused = Err(DelayCommandError::Refused(SET_BEFORE_LIVE.to_owned()));
    let rig = rig();
    let pc = add(&rig, "pc", None);
    let beside = add(&rig, "beside", Some(mobile()));
    assert_eq!(rig.live.start(), Ok(2));
    wait_live(&rig, &[pc, beside]);
    // Held back for no channel, the program's included, and never shown
    // as held.
    for command in [
        DelayCommand::EmergencyProtection,
        DelayCommand::Target(StreamDelay::from_seconds(30).unwrap()),
    ] {
        assert_eq!(rig.delay.command(command, false), refused);
    }
    // Nor can one of its channels alone, on whichever canvas.
    for channel in [pc, beside] {
        let half_a_minute = StreamDelay::from_seconds(30).unwrap();
        assert_eq!(
            rig.delay.set_channel(channel, half_a_minute, false),
            refused
        );
    }
    assert_eq!(rig.delay.readout(), DelayReadout::OFF);
    assert_eq!(rig.live.stop(), Ok(()));
}

#[test]
fn a_start_that_fails_lets_the_delay_be_changed_again() {
    let rig = rig();
    add(&rig, "pc", None);
    set_delay(&rig, StreamDelay::from_seconds(UNSTORABLE).unwrap());
    assert!(matches!(rig.live.start(), Err(LiveError::Failed(_))));
    let command = DelayCommand::Target(StreamDelay::from_seconds(8).unwrap());
    assert_eq!(rig.delay.command(command, false), Ok(()));
}

#[test]
fn a_canvas_whose_encoder_fails_fails_its_channels_and_the_other_canvas_goes_on() {
    let rig = rig();
    let pc = add(&rig, "pc", None);
    let vertical = add(&rig, "vertical", Some(mobile()));
    rig.failing_second.store(true, Ordering::SeqCst);
    assert_eq!(rig.live.start(), Ok(2));
    wait_live(&rig, &[pc, vertical]);
    let _ = second(&rig).capture.feed(12);
    wait_until("the Mobile channel failed", || {
        assert_eq!(rig.live.status(), LiveStatus::Live { destinations: 2 });
        status_of(&rig, vertical)
            == Some(LinkStatus::Failed {
                reason: StreamFailure::Internal,
            })
    });
    assert_eq!(rig.live.retry(vertical), not_in_stream());

    // The PC canvas never noticed, whose stream goes on.
    assert_eq!(rig.primary.capture.feed(6), 6);
    wait_until("the PC frames", || {
        rig.transport.received(pc.get()).len() == 6
    });
    assert_eq!(rig.live.stop(), Ok(()));
    assert_eq!(rig.live.status(), LiveStatus::Ready { problem: None });
}
