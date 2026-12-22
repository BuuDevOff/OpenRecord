//! Go Live with Instant Delay on the fake pipeline and fake transport
//! (ADR-0258): a delayed stream sends nothing newer than the delay, a
//! delay that cannot start stops the stream and says why, and a stream
//! without a delay is as before.

use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::stream::delay::state::{OutputState, ProtectionState};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_domain::stream::Protocol;
use openrecord_media_core::{FrameRate, ManualMediaClock};

use super::delay::{InstantDelay, PER_DESTINATION, SET_BEFORE_LIVE};
use super::*;
use crate::in_memory::{
    InMemoryCredentialStore, InMemoryDestinationRepository, InMemoryPreferencesStore,
};
use crate::ports::destinations::Secret;
use crate::ports::instant_delay::{DelayCommand, DelayCommandError, InstantDelayControl};
use crate::ports::live::GoLive;
use crate::ports::muxing::MuxingPort;
use crate::ports::packet_store::{DelayStorage, MediumError, PacketMedium};
use crate::ports::preferences::{
    DelayPlanPreferences, DelayPreferences, DestinationDelaySetting, PreferencesStore,
};
use crate::ports::streaming::{LinkStatus, StreamStatusPort};
use crate::services::destinations::DestinationDraft;
use crate::services::packet_store::MemoryMedium;
use crate::services::program_output::fakes::{
    streaming, wait_until, FakeLauncher, KeepingMuxing, LaneTransport,
};
use crate::services::program_output::ProgramLauncher;

/// Storage in memory, or a refusal in words: at the check and when made,
/// or only when made (the disk filled up meanwhile).
#[derive(Debug, Default)]
struct MemoryStorage {
    refuse: Option<String>,
    only_when_made: bool,
}

impl DelayStorage for MemoryStorage {
    fn check(&self, _sizing: &DelaySizing) -> Result<(), String> {
        if self.only_when_made {
            return Ok(());
        }
        self.refuse.clone().map_or(Ok(()), Err)
    }

    fn open(&self, _sizing: &DelaySizing) -> Result<Box<dyn PacketMedium>, MediumError> {
        match &self.refuse {
            Some(reason) => Err(MediumError::Failed(reason.clone())),
            None => Ok(Box::new(MemoryMedium::new(8 * 1024 * 1024))),
        }
    }
}

struct Rig {
    launcher: Arc<FakeLauncher>,
    outputs: Arc<ProgramOutputs>,
    transport: Arc<LaneTransport>,
    streaming: Arc<StreamingService>,
    preferences: Arc<InMemoryPreferencesStore>,
    clock: Arc<ManualMediaClock>,
    delay: Arc<InstantDelay>,
    live: LiveService,
    destinations: Arc<DestinationService>,
    destination: DestinationId,
}

fn rig(storage: MemoryStorage) -> Rig {
    let clock = Arc::new(ManualMediaClock::new());
    let mut launcher = FakeLauncher::new(VideoCodec::H264);
    launcher.clock = Some(Arc::clone(&clock));
    let launcher = Arc::new(launcher);
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::new(KeepingMuxing::default()) as Arc<dyn MuxingPort>,
    ));
    let destinations = Arc::new(DestinationService::new(
        Arc::new(InMemoryDestinationRepository::default()),
        Arc::new(InMemoryCredentialStore::default()),
    ));
    let destination = destinations
        .add(
            &DestinationDraft {
                platform: PlatformId::new("custom"),
                channel: "test_channel".into(),
                protocol: Protocol::Rtmp,
                ingest_url: Some("rtmp://127.0.0.1/live".into()),
                enabled: true,
            },
            Some(Secret::new("key")),
        )
        .unwrap();
    let transport = Arc::new(LaneTransport::default());
    let streaming = Arc::new(streaming(Arc::clone(&transport)));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let delay = Arc::new(InstantDelay::new(
        Arc::new(storage),
        Arc::clone(&preferences) as _,
        Arc::clone(&clock) as _,
    ));
    outputs.set_store_hook(Some(delay.hook()));
    let live = LiveService::new(
        Arc::clone(&outputs),
        Arc::clone(&streaming),
        Arc::clone(&destinations),
    )
    .with_delay(Arc::clone(&delay));
    Rig {
        launcher,
        outputs,
        transport,
        streaming,
        preferences,
        clock,
        delay,
        live,
        destinations,
        destination,
    }
}

impl Rig {
    fn set_delay(&self, seconds: u32) {
        self.preferences
            .save_delay_preferences(&DelayPreferences {
                target: StreamDelay::from_seconds(seconds).unwrap(),
                ..DelayPreferences::default()
            })
            .unwrap();
    }

    fn wait_live(&self) {
        wait_until("the destination to go live", || {
            self.streaming
                .statuses()
                .iter()
                .all(|status| matches!(status.status, LinkStatus::Live { .. }))
        });
    }

    /// Feed `count` frames and move the media clock to the last one.
    fn feed(&self, count: i64) {
        assert_eq!(self.launcher.capture.feed(count), count);
        let last = self.launcher.capture.next_index() - 1;
        self.clock.set(FrameRate::FPS_30.pts(last)).unwrap();
    }

    fn received(&self) -> usize {
        self.transport.received(self.destination.get()).len()
    }

    /// Add an enabled YouTube channel: a public destination.
    fn add_public(&self) -> DestinationId {
        self.destinations
            .add(
                &DestinationDraft {
                    platform: PlatformId::new("youtube"),
                    channel: "test_channel".into(),
                    protocol: Protocol::Rtmp,
                    ingest_url: Some("rtmp://127.0.0.1/yt".into()),
                    enabled: true,
                },
                Some(Secret::new("key")),
            )
            .unwrap()
    }
}

#[test]
fn a_delayed_stream_sends_nothing_newer_than_the_delay_and_lets_the_store_go_at_its_end() {
    let rig = rig(MemoryStorage::default());
    rig.set_delay(1);
    assert!(!rig.delay.hook().status().active);

    assert_eq!(rig.live.start(), Ok(1));
    rig.wait_live();
    assert!(
        rig.delay.hook().status().active,
        "the store woke for the stream"
    );

    // Half a second captured: building, nothing sent.
    rig.feed(15);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(rig.received(), 0, "sent before the delay");
    let readout = rig.delay.readout();
    assert_eq!(readout.state.output, OutputState::Priming);
    assert_eq!(readout.state.protection, ProtectionState::Requested);

    // Three seconds captured: what is one second old or more leaves, in
    // stored order from a keyframe, and nothing newer.
    for _ in 0..5 {
        rig.feed(15);
    }
    wait_until("the delayed frames", || rig.received() > 0);
    wait_until("the readout to say protected", || {
        let readout = rig.delay.readout();
        readout.state.output == OutputState::Delayed
            && readout.state.protection == ProtectionState::Active
    });
    let captured = rig.launcher.capture.next_index();
    let received = rig.transport.received(rig.destination.get());
    assert!(received[0].1, "the first frame sent is a keyframe");
    // Frames up to the one captured a second before the newest.
    assert!(
        i64::try_from(received.len()).unwrap() <= captured - 30,
        "{} frames sent of {captured} captured",
        received.len()
    );
    assert!(received.windows(2).all(|pair| pair[0].0 < pair[1].0));

    // A change while delayed is refused in words.
    assert!(matches!(
        rig.delay
            .command(DelayCommand::Target(StreamDelay::OFF), true),
        Err(DelayCommandError::Refused(_))
    ));

    assert_eq!(rig.live.stop(), Ok(()));
    assert!(!rig.delay.hook().status().active, "the store sleeps again");
    assert_eq!(
        rig.delay.readout().target,
        StreamDelay::from_seconds(1).unwrap()
    );
    assert_eq!(rig.delay.readout().state.output, OutputState::Armed);
}

#[test]
fn a_delay_the_disk_cannot_hold_refuses_go_live_before_anything_connects() {
    let rig = rig(MemoryStorage {
        refuse: Some("The delay needs 2 GB on disk and only 1 GB are free.".into()),
        only_when_made: false,
    });
    rig.set_delay(30);
    assert_eq!(
        rig.live.start(),
        Err(LiveError::Failed(
            "The delay needs 2 GB on disk and only 1 GB are free.".into()
        ))
    );
    assert!(!rig.outputs.is_streaming());
    assert!(!rig.delay.hook().status().active);
    assert!(matches!(
        rig.live.status(),
        LiveStatus::Ready { problem: Some(_) }
    ));
    assert_eq!(rig.received(), 0);
    // Refused before any destination connected or a pipeline started.
    assert_eq!(rig.transport.connects(rig.destination.get()), 0);
    assert_eq!(rig.launcher.launches().len(), 0, "a pipeline started");
}

#[test]
fn a_delay_whose_file_cannot_be_made_stops_the_stream_and_says_why() {
    let rig = rig(MemoryStorage {
        refuse: Some("The disk filled up while the delay was prepared.".into()),
        only_when_made: true,
    });
    rig.set_delay(30);
    assert_eq!(
        rig.live.start(),
        Err(LiveError::Failed(
            "The disk filled up while the delay was prepared.".into()
        ))
    );
    assert!(!rig.outputs.is_streaming(), "the stream stopped");
    assert!(!rig.delay.hook().status().active);
    assert!(matches!(
        rig.live.status(),
        LiveStatus::Ready { problem: Some(_) }
    ));
    assert_eq!(rig.received(), 0, "nothing reached the destination");
}

#[test]
fn a_channel_stopped_and_started_again_while_delayed_gets_only_content_the_delay_old() {
    let rig = rig(MemoryStorage::default());
    rig.set_delay(1);
    assert_eq!(rig.live.start(), Ok(1));
    rig.wait_live();
    for _ in 0..4 {
        rig.feed(15);
    }
    wait_until("the delayed frames", || rig.received() > 0);

    // Stopped alone, the channel gets nothing while frames go on.
    assert_eq!(rig.live.stop_destination(rig.destination), Ok(()));
    wait_until("the channel to stop", || {
        rig.streaming
            .statuses()
            .iter()
            .all(|status| status.status == LinkStatus::Stopped)
    });
    let before = rig.received();
    rig.feed(15);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(rig.received(), before, "a stopped channel got frames");

    // Started again: a new connection from a stored keyframe the delay
    // old, never live content.
    assert_eq!(rig.live.start_destination(rig.destination), Ok(()));
    rig.wait_live();
    for _ in 0..3 {
        rig.feed(15);
    }
    wait_until("frames on the new connection", || rig.received() > before);
    assert_eq!(rig.transport.connects(rig.destination.get()), 2);
    let captured = rig.launcher.capture.next_index();
    let again = rig.transport.received(rig.destination.get())[before..].to_vec();
    assert!(again[0].1, "the new connection starts at a keyframe");
    assert!(
        i64::try_from(again.len()).unwrap() <= captured - 30,
        "{} frames sent again of {captured} captured",
        again.len()
    );
    assert_eq!(rig.live.stop(), Ok(()));
    assert!(!rig.delay.hook().status().active);
}

#[test]
fn a_stream_without_a_delay_is_live_at_once_and_refuses_a_delay_until_it_ends() {
    let rig = rig(MemoryStorage::default());
    assert_eq!(rig.live.start(), Ok(1));
    rig.wait_live();
    rig.feed(15);
    wait_until("the live frames", || rig.received() == 15);
    assert!(
        !rig.delay.hook().status().active,
        "no store without a delay"
    );
    assert_eq!(
        rig.delay.command(
            DelayCommand::Target(StreamDelay::from_seconds(30).unwrap()),
            false
        ),
        Err(DelayCommandError::Refused(SET_BEFORE_LIVE.to_owned()))
    );
    assert_eq!(rig.live.stop(), Ok(()));
    rig.delay
        .command(
            DelayCommand::Target(StreamDelay::from_seconds(30).unwrap()),
            false,
        )
        .expect("set once the stream ended");
}

#[test]
fn competitive_protection_delays_the_public_channel_and_leaves_the_custom_server_live() {
    let rig = rig(MemoryStorage::default());
    let public = rig.add_public();
    // Each destination at 0, and Competitive Protection asks one second
    // of public destinations. (In the synchronized mode the custom server
    // would be raised with them, to stay in step.)
    rig.preferences
        .save_delay_plan(&DelayPlanPreferences {
            per_destination: true,
            minimum: StreamDelay::from_seconds(1).unwrap(),
            ..DelayPlanPreferences::DEFAULT
        })
        .unwrap();
    assert_eq!(
        rig.delay.armed(),
        Ok(Some(StreamDelay::from_seconds(1).unwrap()))
    );
    assert_eq!(rig.live.start(), Ok(2));
    rig.wait_live();
    assert!(rig.delay.hook().status().active);

    // The custom server streams live; the public channel gets nothing yet.
    rig.feed(15);
    wait_until("the live frames", || rig.received() == 15);
    assert_eq!(rig.transport.received(public.get()).len(), 0);
    let shown = rig.delay.destinations();
    let custom = shown
        .iter()
        .find(|d| d.destination == rig.destination)
        .unwrap();
    assert_eq!(custom.target, StreamDelay::OFF);
    assert_eq!(custom.output, OutputState::Disabled);
    let youtube = shown.iter().find(|d| d.destination == public).unwrap();
    assert_eq!(youtube.target, StreamDelay::from_seconds(1).unwrap());
    assert_eq!(youtube.output, OutputState::Priming);
    assert_eq!(youtube.below_minimum, None);

    for _ in 0..5 {
        rig.feed(15);
    }
    wait_until("the delayed frames", || {
        !rig.transport.received(public.get()).is_empty()
    });
    wait_until("the public channel to read delayed", || {
        rig.delay
            .destinations()
            .iter()
            .any(|d| d.destination == public && d.output == OutputState::Delayed)
    });
    let captured = rig.launcher.capture.next_index();
    let delayed = rig.transport.received(public.get());
    assert!(delayed[0].1, "a keyframe first");
    assert!(
        i64::try_from(delayed.len()).unwrap() <= captured - 30,
        "{} frames sent of {captured} captured",
        delayed.len()
    );
    wait_until("every frame live on the custom server", || {
        rig.received() == 90
    });
    assert_eq!(rig.live.stop(), Ok(()));
    assert!(!rig.delay.hook().status().active);
    assert_eq!(rig.delay.destinations(), Vec::new());
}

#[test]
fn each_destination_plays_its_own_delay_and_one_allowed_below_the_minimum_is_warned_about() {
    let rig = rig(MemoryStorage::default());
    let public = rig.add_public();
    let mut plan = DelayPlanPreferences {
        per_destination: true,
        minimum: StreamDelay::from_seconds(30).unwrap(),
        ..DelayPlanPreferences::DEFAULT
    };
    plan.set(DestinationDelaySetting {
        destination: rig.destination,
        delay: StreamDelay::from_seconds(1).unwrap(),
        below_minimum_allowed: false,
    });
    plan.set(DestinationDelaySetting {
        destination: public,
        delay: StreamDelay::from_seconds(2).unwrap(),
        below_minimum_allowed: true,
    });
    rig.preferences.save_delay_plan(&plan).unwrap();
    // The quick control does not set one delay for all now.
    assert_eq!(
        rig.delay.command(
            DelayCommand::Target(StreamDelay::from_seconds(60).unwrap()),
            false
        ),
        Err(DelayCommandError::Refused(PER_DESTINATION.to_owned()))
    );
    assert_eq!(rig.live.start(), Ok(2));
    rig.wait_live();
    for _ in 0..4 {
        rig.feed(15);
    }
    // One second captured past the first keyframe: the custom server's
    // delay is built, the public channel's is not.
    wait_until("the custom server's delayed frames", || rig.received() > 0);
    assert_eq!(rig.transport.received(public.get()).len(), 0);
    for _ in 0..4 {
        rig.feed(15);
    }
    wait_until("the public channel's delayed frames", || {
        !rig.transport.received(public.get()).is_empty()
    });
    let captured = rig.launcher.capture.next_index();
    assert!(i64::try_from(rig.received()).unwrap() <= captured - 30);
    let delayed = rig.transport.received(public.get()).len();
    assert!(
        i64::try_from(delayed).unwrap() <= captured - 60,
        "{delayed} frames sent of {captured} captured"
    );
    let shown = rig.delay.destinations();
    let youtube = shown.iter().find(|d| d.destination == public).unwrap();
    assert_eq!(youtube.target, StreamDelay::from_seconds(2).unwrap());
    assert_eq!(
        youtube.below_minimum,
        Some(StreamDelay::from_seconds(30).unwrap())
    );
    let custom = shown
        .iter()
        .find(|d| d.destination == rig.destination)
        .unwrap();
    assert_eq!(custom.target, StreamDelay::from_seconds(1).unwrap());
    assert_eq!(custom.below_minimum, None, "the custom server is exempt");
    assert_eq!(rig.live.stop(), Ok(()));
}

#[test]
fn a_program_that_stops_sending_frames_is_told_without_waiting_for_one() {
    let rig = rig(MemoryStorage::default());
    rig.set_delay(1);
    assert_eq!(rig.live.start(), Ok(1));
    rig.wait_live();
    for _ in 0..5 {
        rig.feed(15);
    }
    wait_until("the readout to say protected", || {
        rig.delay.readout().state.output == OutputState::Delayed
    });
    // No frame any more: only the clock goes on, past everything stored.
    // It goes on until the end, as the last frames may still be on their
    // way to the store and are stamped when they reach it.
    let at = std::cell::Cell::new(rig.launcher.capture.next_index());
    wait_until("the readout to say nothing is sent", || {
        at.set(at.get() + 3);
        rig.clock.set(FrameRate::FPS_30.pts(at.get())).unwrap();
        rig.delay.readout().state.output == OutputState::Failed
    });
    assert_eq!(rig.live.stop(), Ok(()));
    assert!(!rig.delay.hook().status().active);
}
