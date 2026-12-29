//! Go Live with Instant Delay on the fake pipeline and fake transport
//! (ADR-0258): a delayed stream sends nothing newer than the delay, a
//! delay that cannot start stops the stream and says why, a stream
//! without a delay is as before, and the delay changes, starts, ends and
//! plays out while the stream runs (ADR-0300).

use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::ids::AudioTrackId;
use openrecord_domain::stream::delay::state::{OutputState, ProtectionState};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_domain::stream::Protocol;
use openrecord_media_core::{FrameRate, ManualMediaClock};

use super::delay::clip::{ClipSaver, ClipSpan};
use super::delay::{InstantDelay, CHANNEL_FINISHING};
use super::*;
use crate::in_memory::{
    InMemoryCredentialStore, InMemoryDestinationRepository, InMemoryPreferencesStore,
};
use crate::ports::audio_engine::TapId;
use crate::ports::destinations::Secret;
use crate::ports::encoding::{AudioCodec, AudioEncoderConfig};
use crate::ports::instant_delay::{
    DelayCommand, DelayCommandError, DelayReadout, DelayedStop, InstantDelayControl,
};
use crate::ports::live::GoLive;
use crate::ports::muxing::MuxingPort;
use crate::ports::packet_store::{DelayStorage, MediumError, PacketMedium, ReplayNeed};
use crate::ports::preferences::{
    DelayPlanPreferences, DelayPreferences, DestinationDelaySetting, PreferencesStore,
};
use crate::ports::streaming::{LinkStatus, StreamStatusPort};
use crate::services::audio_plan::outputs::StreamAudio;
use crate::services::destinations::DestinationDraft;
use crate::services::packet_store::MemoryMedium;
use crate::services::program_output::fakes::{
    streaming, wait_until, FakeAudio, FakeEngine, FakeLauncher, KeepingMuxing, LaneTransport,
};
use crate::services::program_output::ProgramLauncher;
use crate::services::recording_audio::AudioTrackPlan;

mod proof;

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
    rig_saving(storage, None)
}

fn rig_saving(storage: MemoryStorage, clips: Option<Arc<KeptClips>>) -> Rig {
    rig_launching(storage, clips, FakeLauncher::new(VideoCodec::H264))
}

fn rig_launching(
    storage: MemoryStorage,
    clips: Option<Arc<KeptClips>>,
    mut launcher: FakeLauncher,
) -> Rig {
    let clock = Arc::new(ManualMediaClock::new());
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
    let mut delay = InstantDelay::new(
        Arc::new(storage),
        Arc::clone(&preferences) as _,
        Arc::clone(&clock) as _,
    );
    if let Some(clips) = clips {
        delay = delay.with_clips(clips);
    }
    let delay = Arc::new(delay);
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

/// Keeps what the delay asks to save.
#[derive(Debug, Default)]
struct KeptClips(std::sync::Mutex<Vec<ClipSpan>>);

impl ClipSaver for KeptClips {
    fn save(&self, clip: ClipSpan) {
        self.0.lock().unwrap().push(clip);
    }
}

impl Rig {
    /// Reach `seconds` as the quick control does.
    fn command(&self, seconds: u32) -> Result<(), DelayCommandError> {
        let delay = StreamDelay::from_seconds(seconds).unwrap();
        self.delay.command(DelayCommand::Target(delay), false)
    }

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

    /// Feed frames until `done`, a tenth of a second at a time: on a loaded
    /// machine the last ones may reach the store late, and are stamped when
    /// they do.
    fn feed_until(&self, what: &str, done: impl Fn() -> bool) {
        wait_until(what, || {
            if done() {
                return true;
            }
            self.feed(3);
            std::thread::sleep(Duration::from_millis(2));
            done()
        });
    }

    /// Feed `count` frames a tenth of a second at a time to a channel one
    /// second behind, each step once the store has the frames of the step,
    /// stamped with the clock before it, and once the channel has those a
    /// second old, up to frame `end` where the output stops. In a burst a
    /// lane starved of CPU by a loaded machine would be congested and drop
    /// frames, as it should.
    fn feed_behind(&self, count: i64, end: i64) {
        for _ in 0..count / 3 {
            let last = self.feed_stored();
            // The newest due is the last of a step stamped a second ago.
            let due = usize::try_from((last - 31).min(end)).unwrap_or(0);
            wait_until("the frames a second old", || self.received() >= due);
        }
    }

    /// Feed a tenth of a second and move the media clock to its last
    /// frame, which is returned, once the store has the frames.
    fn feed_stored(&self) -> i64 {
        let stored = || {
            let store = self.delay.hook().status().store;
            store.expect("the store is awake").packets
        };
        let before = stored();
        assert_eq!(self.launcher.capture.feed(3), 3);
        wait_until("the frames in the store", || stored() >= before + 3);
        let last = self.launcher.capture.next_index() - 1;
        self.clock.set(FrameRate::FPS_30.pts(last)).unwrap();
        last
    }

    /// Feed frames until `seconds` of delay are built and play, each tenth
    /// of a second once the channel has seen the one before. On a loaded
    /// machine the clock would else run seconds ahead: the delay would be
    /// built that much too long, or the store count as stalled, as it
    /// should.
    fn build(&self, seconds: u64) {
        let built = |readout: DelayReadout| {
            readout.state.output == OutputState::Delayed
                && readout.current >= Duration::from_secs(seconds)
        };
        loop {
            let before = self.delay.readout();
            if built(before) {
                return;
            }
            self.feed_stored();
            wait_until("the channel to see the time", || {
                let now = self.delay.readout();
                built(now) || now.current > before.current
            });
        }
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
    rig.feed_until("the delayed frames", || rig.received() > 0);
    rig.feed_until("the readout to say protected", || {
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
    rig.feed_until("the delayed frames", || rig.received() > 0);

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
    rig.feed_until("frames on the new connection", || rig.received() > before);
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
fn a_stream_without_a_delay_is_live_at_once_and_takes_one_while_it_runs() {
    let rig = rig(MemoryStorage::default());
    assert_eq!(rig.live.start(), Ok(1));
    rig.wait_live();
    rig.feed(15);
    wait_until("the live frames", || rig.received() == 15);
    assert!(
        !rig.delay.hook().status().active,
        "no store without a delay"
    );
    let connects = rig.transport.connects(rig.destination.get());

    // One second of delay, asked while the channel streams live: the store
    // wakes, the producers are left out at once, and the same connection
    // goes on with what is captured from then on, one second old.
    rig.command(1).expect("a delay while live");
    assert!(rig.delay.hook().status().active, "the store woke");
    let asked_at = rig.launcher.capture.next_index();
    let live = rig.received();
    rig.feed(15);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(rig.received(), live, "sent before the delay is built");
    assert_eq!(rig.delay.readout().state.output, OutputState::Priming);
    for _ in 0..5 {
        rig.feed(15);
    }
    rig.feed_until("the delayed frames", || rig.received() > live);
    rig.feed_until("the readout to say protected", || {
        rig.delay.readout().state.output == OutputState::Delayed
    });
    let captured = rig.launcher.capture.next_index();
    let received = rig.transport.received(rig.destination.get());
    assert!(received[live].1, "it goes on at a keyframe");
    assert!(
        i64::try_from(received.len() - live).unwrap() <= captured - 30 - asked_at,
        "{} frames sent since of {captured} captured, asked at {asked_at}",
        received.len() - live
    );
    assert!(
        received.windows(2).all(|pair| pair[0].0 < pair[1].0),
        "the connection's times only grow"
    );
    assert_eq!(
        rig.transport.connects(rig.destination.get()),
        connects,
        "the connection stayed"
    );
    assert_eq!(rig.launcher.launches().len(), 1, "the pipeline stayed");
    assert_eq!(rig.live.stop(), Ok(()));
    assert!(!rig.delay.hook().status().active);
    // Saved, as the quick control does: the next stream starts with it.
    assert_eq!(
        rig.delay.readout().target,
        StreamDelay::from_seconds(1).unwrap()
    );
}

#[test]
fn the_delay_is_raised_lowered_and_taken_off_on_the_same_connection() {
    let rig = rig(MemoryStorage::default());
    rig.set_delay(1);
    assert_eq!(rig.live.start(), Ok(1));
    rig.wait_live();
    rig.build(1);

    // Raised: what plays is held, and what was seen plays meanwhile.
    rig.command(3).expect("raised");
    wait_until("the raise to reach the lane", || {
        rig.delay.readout().state.output == OutputState::IncreasingDelay
    });
    assert_eq!(
        rig.delay.readout().target,
        StreamDelay::from_seconds(3).unwrap()
    );
    rig.build(3);

    // Lowered to one second: the confirmation is off for two seconds less,
    // and one skip gets there.
    rig.command(1).expect("lowered");
    wait_until("one second of delay", || {
        let readout = rig.delay.readout();
        readout.state.output == OutputState::Delayed && readout.current < Duration::from_secs(2)
    });
    rig.feed(15);

    // Back to live: no delay any more, the stream goes on.
    rig.delay
        .command(DelayCommand::ReturnToLive, false)
        .expect("back to live");
    wait_until("the delay to be off", || {
        rig.delay.readout().state.output == OutputState::Disabled
    });
    let before = rig.received();
    rig.feed(30);
    rig.feed_until("frames once live again", || rig.received() > before);
    let received = rig.transport.received(rig.destination.get());
    assert!(
        received.windows(2).all(|pair| pair[0].0 < pair[1].0),
        "the connection's times only grow"
    );
    assert_eq!(rig.transport.connects(rig.destination.get()), 1);
    assert_eq!(rig.launcher.launches().len(), 1);
    assert_eq!(rig.live.stop(), Ok(()));
    assert_eq!(
        rig.preferences.delay_preferences().unwrap().unwrap().target,
        StreamDelay::OFF
    );
}

#[test]
fn a_large_drop_while_live_asks_first_and_changes_nothing_meanwhile() {
    let rig = rig(MemoryStorage::default());
    rig.set_delay(20);
    assert_eq!(rig.live.start(), Ok(1));
    rig.wait_live();
    for command in [
        DelayCommand::ReturnToLive,
        DelayCommand::Target(StreamDelay::from_seconds(5).unwrap()),
    ] {
        assert_eq!(
            rig.delay.command(command, false),
            Err(DelayCommandError::NeedsConfirmation)
        );
    }
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(
        rig.delay.readout().target,
        StreamDelay::from_seconds(20).unwrap()
    );
    rig.delay
        .command(DelayCommand::ReturnToLive, true)
        .expect("confirmed");
    wait_until("the delay to be off", || {
        rig.delay.readout().target.is_off()
    });
    assert_eq!(rig.live.stop(), Ok(()));
}

#[test]
fn finishing_a_delayed_stream_plays_out_what_waits_then_ends_on_its_own() {
    let rig = rig(MemoryStorage::default());
    rig.set_delay(1);
    assert_eq!(rig.live.start(), Ok(1));
    rig.wait_live();
    rig.feed_behind(75, i64::MAX);
    wait_until("a second of delay", || {
        rig.delay.readout().state.output == OutputState::Delayed
    });
    let captured = rig.launcher.capture.next_index();
    assert_eq!(rig.delay.finishing(), None, "nothing was asked to end");
    assert_eq!(rig.live.stop_delayed(DelayedStop::Finish, None), Ok(()));
    wait_until("the countdown", || rig.delay.readout().countdown.is_some());
    assert!(rig.delay.finishing().is_some(), "End Live counts down");
    assert!(
        matches!(rig.live.status(), LiveStatus::Live { .. }),
        "the stream goes on while it plays out"
    );
    // The delay is not changed any more.
    assert!(matches!(rig.command(5), Err(DelayCommandError::Refused(_))));
    // Every frame captured before the command plays, and none after.
    rig.feed_behind(60, captured);
    wait_until("the stream to end", || {
        matches!(rig.live.status(), LiveStatus::Ready { problem: None })
    });
    assert!(!rig.outputs.is_streaming());
    assert!(!rig.delay.hook().status().active, "the store sleeps again");
    let sent = i64::try_from(rig.received()).unwrap();
    assert_eq!(sent, captured, "frames sent, captured before the command");
}

/// End stream is the emergency stop too: whatever the delay does, playing
/// out what waits or building a longer one, the stream ends with the call
/// and what waited is never sent.
#[test]
fn end_stream_cuts_short_a_stream_that_plays_out_and_a_delay_being_built() {
    for finishing in [true, false] {
        let rig = rig(MemoryStorage::default());
        rig.set_delay(1);
        assert_eq!(rig.live.start(), Ok(1));
        rig.wait_live();
        rig.feed_behind(75, i64::MAX);
        wait_until("a second of delay", || {
            rig.delay.readout().state.output == OutputState::Delayed
        });
        if finishing {
            assert_eq!(rig.live.stop_delayed(DelayedStop::Finish, None), Ok(()));
            wait_until("the countdown", || rig.delay.readout().countdown.is_some());
        } else {
            rig.command(60).expect("raised");
            wait_until("the raise to reach the lane", || {
                rig.delay.readout().state.output == OutputState::IncreasingDelay
            });
        }
        assert_eq!(rig.live.stop(), Ok(()));
        assert!(!rig.outputs.is_streaming(), "finishing: {finishing}");
        assert!(!rig.delay.hook().status().active, "the store sleeps again");
        assert!(matches!(
            rig.live.status(),
            LiveStatus::Ready { problem: None }
        ));
        if finishing {
            // The clock stood still: the newest second was not due yet.
            let due = usize::try_from(rig.launcher.capture.next_index() - 30).unwrap();
            assert!(rig.received() <= due, "{} of {due} due", rig.received());
        }
    }
}

#[test]
fn one_channel_finishes_alone_while_the_others_stream_on() {
    let rig = rig(MemoryStorage::default());
    let public = rig.add_public();
    rig.set_delay(1);
    assert_eq!(rig.live.start(), Ok(2));
    rig.wait_live();
    for _ in 0..5 {
        rig.feed(15);
    }
    rig.feed_until("a second of delay", || {
        rig.delay.readout().state.output == OutputState::Delayed
    });
    assert_eq!(
        rig.live.stop_delayed(DelayedStop::Finish, Some(public)),
        Ok(())
    );
    assert_eq!(rig.delay.finishing(), None, "the stream itself goes on");
    // What it holds plays out as it was: its delay stays, in words.
    wait_until("the channel to say that it finishes", || {
        let shown = rig.delay.destinations();
        shown
            .iter()
            .any(|d| d.destination == public && d.output == OutputState::Stopping)
    });
    assert_eq!(
        rig.delay.set_channel(public, StreamDelay::OFF, true),
        Err(DelayCommandError::Refused(CHANNEL_FINISHING.to_owned()))
    );
    let status_of = |destination| {
        // The interface polls the status.
        let _ = rig.live.status();
        rig.streaming
            .statuses()
            .iter()
            .find(|status| status.destination == destination)
            .expect("a channel")
            .status
    };
    wait_until("the channel to finish and close", || {
        rig.feed(3);
        status_of(public) == LinkStatus::Stopped
    });
    assert!(matches!(
        status_of(rig.destination),
        LinkStatus::Live { .. }
    ));
    assert!(matches!(rig.live.status(), LiveStatus::Live { .. }));
    let before = rig.received();
    rig.feed(15);
    wait_until("the other channel to go on", || rig.received() > before);
    assert_eq!(rig.live.stop(), Ok(()));
}

#[test]
fn a_delayed_stop_without_a_delay_is_a_plain_stop() {
    let rig = rig(MemoryStorage::default());
    assert_eq!(
        rig.live.stop_delayed(DelayedStop::Finish, None),
        Err(LiveError::NotLive)
    );
    assert_eq!(rig.live.start(), Ok(1));
    rig.wait_live();
    assert_eq!(rig.live.stop_delayed(DelayedStop::Finish, None), Ok(()));
    assert!(!rig.outputs.is_streaming());
    assert!(matches!(rig.live.status(), LiveStatus::Ready { .. }));
}

#[test]
fn what_is_left_when_the_stream_stops_is_handed_over_and_stays_readable() {
    let kept = Arc::new(KeptClips::default());
    let rig = rig_saving(MemoryStorage::default(), Some(Arc::clone(&kept)));
    // The replay buffer keeps the store awake too, in 100 bytes of its own:
    // without the delay's storage nothing would be left to save.
    let replay = rig
        .delay
        .hook()
        .hold_replay(ReplayNeed {
            seconds: 1,
            max_bytes: 100,
            extra_kbps: 0,
            disk: None,
        })
        .expect("the replay");
    let capacity = || rig.delay.hook().status().store.expect("awake").capacity;
    rig.set_delay(1);
    assert_eq!(rig.live.start(), Ok(1));
    rig.wait_live();
    for _ in 0..5 {
        rig.feed(15);
    }
    rig.feed_until("a second of delay", || {
        rig.delay.readout().state.output == OutputState::Delayed
    });
    assert_eq!(
        rig.live.stop_delayed(DelayedStop::SaveRemaining, None),
        Ok(())
    );
    assert!(!rig.outputs.is_streaming(), "it stopped at once");
    let clips = std::mem::take(&mut *kept.0.lock().unwrap());
    assert_eq!(clips.len(), 1);
    let clip = clips.into_iter().next().unwrap().clip().expect("held");
    assert!(clip.estimate() > 100);
    assert!(capacity() > 100, "the delay's storage while it is written");
    drop(clip);
    wait_until("the replay's own memory", || capacity() == 100);
    drop(replay);
    assert!(!rig.delay.hook().status().active);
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
    rig.feed_until("the delayed frames", || {
        !rig.transport.received(public.get()).is_empty()
    });
    rig.feed_until("the public channel to read delayed", || {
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
    // Frames fed faster than the clock may overrun a live queue on a loaded
    // machine: it resumes at a keyframe, and still ends at the newest one.
    rig.feed_until("the newest frame live on the custom server", || {
        let live = rig.transport.received(rig.destination.get());
        let newest = rig.launcher.capture.next_index() - 1;
        live.len() > delayed.len() && live.last().is_some_and(|&(pts, _)| pts == newest)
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
        protected: None,
    });
    plan.set(DestinationDelaySetting {
        destination: public,
        delay: StreamDelay::from_seconds(2).unwrap(),
        below_minimum_allowed: true,
        protected: None,
    });
    rig.preferences.save_delay_plan(&plan).unwrap();
    assert_eq!(rig.live.start(), Ok(2));
    rig.wait_live();
    for _ in 0..4 {
        rig.feed(15);
    }
    // One second captured past the first keyframe: the custom server's
    // delay is built, the public channel's is not.
    rig.feed_until("the custom server's delayed frames", || rig.received() > 0);
    let early = rig.transport.received(public.get()).len();
    assert!(i64::try_from(early).unwrap() <= (rig.launcher.capture.next_index() - 60).max(0));
    for _ in 0..4 {
        rig.feed(15);
    }
    rig.feed_until("the public channel's delayed frames", || {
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

    // A return to live is for all of them, and ends the separate delays.
    let returned = rig.delay.command(DelayCommand::ReturnToLive, true);
    assert_eq!(returned, Ok(()));
    assert!(
        !rig.preferences
            .delay_plan()
            .unwrap()
            .unwrap()
            .per_destination
    );
    rig.feed_until("no delay on the channel allowed below", || {
        rig.delay.destinations().iter().all(|d| d.target.is_off())
    });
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
    rig.feed_until("the readout to say protected", || {
        rig.delay.readout().state.output == OutputState::Delayed
    });
    // No frame any more: only the clock goes on, past everything stored.
    // It goes on until the end, as the last frames may still be on their
    // way to the store and are stamped when they reach it.
    let at = std::cell::Cell::new(rig.launcher.capture.next_index());
    wait_until("the readout to say nothing new is sent", || {
        at.set(at.get() + 3);
        rig.clock.set(FrameRate::FPS_30.pts(at.get())).unwrap();
        rig.delay.readout().state.output == OutputState::ProtectedFallback
    });
    assert_eq!(rig.live.stop(), Ok(()));
    assert!(!rig.delay.hook().status().active);
}

/// An enabled WHIP destination has its mix encoded in Opus beside the AAC
/// of the others (ADR-0312): one more track of the stream, which must not
/// keep a delayed channel that does not publish it from sending.
#[test]
fn the_opus_track_of_a_whip_destination_leaves_the_delayed_channels_alone() {
    let engine = Arc::new(FakeEngine::default());
    let track = |number: u64, codec, frame_samples| AudioTrackPlan {
        tap: TapId::Track(AudioTrackId::from_raw(number)),
        name: format!("Track {number}"),
        language: *b"und",
        default: number == 1,
        encoder: AudioEncoderConfig {
            codec,
            sample_rate: 48_000,
            channels: 2,
            bitrate_kbps: 160,
        },
        frame_samples,
    };
    let launcher = FakeLauncher::with_audio(FakeAudio {
        engine: Arc::clone(&engine),
        tracks: 2,
        recorded: 0,
        streamed: Some(0),
        routed: Some(StreamAudio {
            tracks: vec![0, 1],
            streaming: Some(0),
            default: vec![0],
            destinations: vec![(DestinationId::from_raw(99), vec![1])],
            ..StreamAudio::default()
        }),
        plan: Some(vec![
            track(1, AudioCodec::Aac, 1_024),
            track(2, AudioCodec::Opus, 960),
        ]),
    });
    let rig = rig_launching(MemoryStorage::default(), None, launcher);
    rig.set_delay(1);
    assert_eq!(rig.live.start(), Ok(1));
    rig.wait_live();
    rig.feed_until("the delayed frames", || {
        engine.feed_until((rig.launcher.capture.next_index() + 10) * 1_600);
        rig.received() > 30
    });
    wait_until("their sound", || {
        !rig.transport
            .received_audio(rig.destination.get())
            .is_empty()
    });
    assert_eq!(rig.live.stop(), Ok(()));
}

/// What the only channel publishes when it keeps a source live, streaming
/// `seconds` behind: the taps its audio came from, and how often the codecs
/// of the mix were asked for.
fn published_keeping_a_source_live(seconds: u32) -> (Vec<u32>, usize) {
    use std::collections::BTreeSet;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::ports::audio_engine::TapId;
    use crate::ports::encoding::{AudioCodec, AudioEncoderConfig};
    use crate::ports::live_audio::LiveAudioError;
    use crate::services::audio_plan::live_split::delayed_tap;
    use crate::services::audio_plan::outputs::StreamAudio;
    use crate::services::delay_live_audio::kept_lane::KeptMix;
    use crate::services::delay_live_audio::LivePermit;
    use crate::services::program_output::fakes::{FakeAudio, FakeEngine};
    use crate::services::recording_audio::{AudioTrackPlan, AAC_FRAME_SAMPLES};
    use openrecord_domain::audio_routing::InputId;
    use openrecord_domain::ids::AudioTrackId;

    // The in-memory repository numbers destinations from 1.
    let channel = DestinationId::from_raw(1);
    let track = |tap: TapId| AudioTrackPlan {
        tap,
        name: tap.to_string(),
        language: *b"und",
        default: false,
        encoder: AudioEncoderConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            bitrate_kbps: 160,
        },
        frame_samples: AAC_FRAME_SAMPLES,
    };
    let engine = Arc::new(FakeEngine::default());
    let mut launcher = FakeLauncher::with_audio(FakeAudio {
        engine: Arc::clone(&engine),
        tracks: 2,
        recorded: 0,
        streamed: Some(0),
        routed: Some(StreamAudio {
            tracks: vec![0, 1],
            streaming: Some(0),
            default: vec![0],
            delayed: vec![(channel, vec![1])],
            ..StreamAudio::default()
        }),
        plan: Some(vec![
            track(TapId::Track(AudioTrackId::from_raw(1))),
            track(delayed_tap(channel)),
        ]),
    });
    let asked = Arc::new(AtomicUsize::new(0));
    launcher.kept = vec![KeptMix {
        destination: channel,
        permit: LivePermit::for_tests(channel, BTreeSet::from([InputId::from_raw(1)])),
        entry: 1,
        engine: Arc::clone(&engine) as _,
        codecs: {
            let asked = Arc::clone(&asked);
            // No codec here: the channel goes on with the delayed part.
            Arc::new(move |_: &[u8]| {
                asked.fetch_add(1, Ordering::SeqCst);
                Err(LiveAudioError::Open("none in this test".into()))
            })
        },
        split: Arc::new(()),
    }];
    let rig = rig_launching(MemoryStorage::default(), None, launcher);
    assert_eq!(rig.destination, channel);
    rig.set_delay(seconds);
    assert_eq!(rig.live.start(), Ok(1));
    rig.wait_live();
    let heard = || rig.transport.received_audio(channel.get());
    // 1600 engine samples per frame at 30 fps.
    rig.feed_until("sound at the channel", || {
        engine.feed_until(rig.launcher.capture.next_index() * 1_600);
        heard().len() > 20
    });
    assert_eq!(rig.live.stop(), Ok(()));
    let mut tags: Vec<u32> = heard().iter().map(|seen| seen.tag.to_bits()).collect();
    tags.dedup();
    (tags, asked.load(Ordering::SeqCst))
}

#[test]
fn a_channel_that_keeps_a_source_live_publishes_the_delayed_part_only_while_delayed() {
    use crate::ports::audio_engine::TapId;
    use crate::services::audio_plan::live_split::delayed_tap;
    use crate::services::program_output::fakes::tap_tag;
    use openrecord_domain::ids::AudioTrackId;

    let delayed = tap_tag(delayed_tap(DestinationId::from_raw(1))).to_bits();
    let whole = tap_tag(TapId::Track(AudioTrackId::from_raw(1))).to_bits();
    assert_ne!(delayed, whole);
    // Delayed: its mix without the kept source, whose live part the
    // codecs were asked to mix in.
    assert_eq!(published_keeping_a_source_live(1), (vec![delayed], 1));
    // Live: its whole mix, and nothing to mix.
    assert_eq!(published_keeping_a_source_live(0), (vec![whole], 0));
}

#[test]
fn emergency_protection_holds_a_live_stream_back_until_a_delay_is_set() {
    let rig = rig(MemoryStorage::default());
    assert_eq!(rig.live.start(), Ok(1));
    rig.wait_live();
    rig.feed_until("live frames", || rig.received() > 30);
    assert!(!rig.delay.holds_back());

    assert_eq!(
        rig.delay.command(DelayCommand::EmergencyProtection, false),
        Ok(())
    );
    assert!(rig.delay.holds_back());
    let pressed = rig.received();
    // Twice the delay it starts with: nothing plays in this rig, which has
    // no pause picture, and nothing captured since leaves however old.
    let frames = i64::from(super::delay::EMERGENCY_DELAY_SECONDS) * 30 * 2;
    for _ in 0..frames / 30 {
        rig.feed(30);
        std::thread::sleep(Duration::from_millis(6));
    }
    std::thread::sleep(Duration::from_millis(50));
    let sent = rig.transport.received(rig.destination.get());
    // What may play meanwhile is checked in the controller's own tests.
    let newest = sent[..pressed].iter().map(|frame| frame.0).max().unwrap();
    assert!(rig.delay.holds_back());
    assert!(matches!(
        rig.streaming.statuses()[0].status,
        LinkStatus::Live { .. }
    ));
    let readout = rig.delay.readout();
    assert_ne!(readout.state.output, OutputState::Delayed, "{readout:?}");

    // A large drop from the delay it holds over: asked first, and held
    // back meanwhile.
    assert_eq!(rig.command(1), Err(DelayCommandError::NeedsConfirmation));
    assert!(rig.delay.holds_back());
    let one = StreamDelay::from_seconds(1).unwrap();
    assert_eq!(rig.delay.command(DelayCommand::Target(one), true), Ok(()));
    assert!(!rig.delay.holds_back());
    rig.feed_until("the delayed stream", || {
        rig.delay.readout().state.output == OutputState::Delayed
    });
    rig.feed_until("the stream to go on past what was held", || {
        let resumed = rig.transport.received(rig.destination.get());
        resumed.last().is_some_and(|frame| frame.0 > newest)
    });
    assert_eq!(rig.live.stop(), Ok(()));
}

#[test]
fn a_delay_ends_the_hold_of_channels_with_their_own_delays_never_below_them() {
    let rig = rig(MemoryStorage::default());
    let public = rig.add_public();
    let seconds = |seconds| StreamDelay::from_seconds(seconds).unwrap();
    let mut plan = DelayPlanPreferences {
        per_destination: true,
        ..DelayPlanPreferences::DEFAULT
    };
    for (destination, delay) in [(rig.destination, 1), (public, 3)] {
        plan.set(DestinationDelaySetting {
            destination,
            delay: seconds(delay),
            below_minimum_allowed: true,
            protected: None,
        });
    }
    rig.preferences.save_delay_plan(&plan).unwrap();
    assert_eq!(rig.live.start(), Ok(2));
    rig.wait_live();
    assert_eq!(
        rig.delay.command(DelayCommand::EmergencyProtection, false),
        Ok(())
    );
    assert!(rig.delay.holds_back());

    // Returning to live is not the only way out.
    assert_eq!(rig.command(2), Ok(()));
    assert!(!rig.delay.holds_back());
    let target = |id| {
        let shown = rig.delay.destinations();
        shown.iter().find(|d| d.destination == id).unwrap().target
    };
    // The lanes tell their target at the scheduler's next turn: the delay
    // asked, and its own where that is longer.
    rig.feed_until("the delays of both channels", || {
        target(rig.destination) == seconds(2) && target(public) == seconds(3)
    });
    assert_eq!(
        rig.preferences.delay_plan().unwrap(),
        Some(plan),
        "the settings stay"
    );
    // The hold over, the next one is for all of them.
    assert_eq!(rig.command(2), Ok(()));
    rig.feed_until("one delay for both channels", || {
        target(rig.destination) == seconds(2) && target(public) == seconds(2)
    });
    assert!(
        !rig.preferences
            .delay_plan()
            .unwrap()
            .unwrap()
            .per_destination
    );
    assert_eq!(rig.live.stop(), Ok(()));
}

#[test]
fn a_channel_started_again_during_an_emergency_is_held_back_too() {
    let rig = rig(MemoryStorage::default());
    rig.set_delay(1);
    assert_eq!(rig.live.start(), Ok(1));
    rig.wait_live();
    rig.build(1);
    assert_eq!(
        rig.delay.command(DelayCommand::EmergencyProtection, false),
        Ok(())
    );
    rig.feed_until("the output to hold", || {
        rig.delay.readout().state.output == OutputState::ProtectedFallback
    });
    assert_eq!(rig.live.stop_destination(rig.destination), Ok(()));
    wait_until("the channel to stop", || {
        rig.streaming.statuses()[0].status == LinkStatus::Stopped
    });
    assert_eq!(rig.live.start_destination(rig.destination), Ok(()));
    rig.wait_live();
    // Ten times the delay: what is captured from now on is old enough.
    for _ in 0..10 {
        rig.feed(30);
        std::thread::sleep(Duration::from_millis(6));
        let output = rig.delay.readout().state.output;
        assert_ne!(output, OutputState::Delayed, "the hold ended by itself");
    }
    assert!(rig.delay.holds_back());
    assert_eq!(rig.command(1), Ok(()));
    rig.feed_until("the delayed stream", || {
        rig.delay.readout().state.output == OutputState::Delayed
    });
    assert_eq!(rig.live.stop(), Ok(()));
}

/// The menu of one channel, "Play what waits, then stop" and "Stop now and
/// save what waits", then started again: still in the emergency.
#[test]
fn a_channel_that_finished_during_an_emergency_is_held_back_when_started_again() {
    for stop in [DelayedStop::Finish, DelayedStop::SaveRemaining] {
        let rig = rig(MemoryStorage::default());
        let public = rig.add_public();
        rig.set_delay(1);
        assert_eq!(rig.live.start(), Ok(2));
        rig.wait_live();
        rig.build(1);
        assert_eq!(
            rig.delay.command(DelayCommand::EmergencyProtection, false),
            Ok(())
        );
        let output_of = |id: DestinationId| {
            let shown = rig.delay.destinations();
            shown.iter().find(|d| d.destination == id).unwrap().output
        };
        rig.feed_until("the channel to hold", || {
            output_of(public) == OutputState::ProtectedFallback
        });
        assert_eq!(rig.live.stop_delayed(stop, Some(public)), Ok(()));
        let status_of = |id: DestinationId| {
            let _ = rig.live.status();
            let statuses = rig.streaming.statuses();
            statuses
                .iter()
                .find(|s| s.destination == id)
                .unwrap()
                .status
        };
        wait_until("the channel to stop", || {
            status_of(public) == LinkStatus::Stopped
        });
        assert_eq!(rig.live.start_destination(public), Ok(()));
        rig.wait_live();
        for _ in 0..10 {
            rig.feed(30);
            std::thread::sleep(Duration::from_millis(6));
            assert_ne!(output_of(public), OutputState::Delayed, "{stop:?}");
        }
        assert!(rig.delay.holds_back());
        assert_eq!(rig.live.stop(), Ok(()));
    }
}

/// The hold ended while the channel was stopped: it takes the delay in
/// force when it starts, and does not stay held back for good.
#[test]
fn a_channel_stopped_during_an_emergency_that_ended_since_plays_when_started_again() {
    for stop in [DelayedStop::Finish, DelayedStop::SaveRemaining] {
        for (command, plays) in [
            (
                DelayCommand::Target(StreamDelay::from_seconds(1).unwrap()),
                OutputState::Delayed,
            ),
            (DelayCommand::ReturnToLive, OutputState::Disabled),
        ] {
            let rig = rig(MemoryStorage::default());
            let public = rig.add_public();
            rig.set_delay(1);
            assert_eq!(rig.live.start(), Ok(2));
            rig.wait_live();
            rig.build(1);
            let output = || {
                let shown = rig.delay.destinations();
                shown
                    .iter()
                    .find(|d| d.destination == public)
                    .unwrap()
                    .output
            };
            assert_eq!(
                rig.delay.command(DelayCommand::EmergencyProtection, false),
                Ok(())
            );
            rig.feed_until("the channel to hold", || {
                output() == OutputState::ProtectedFallback
            });
            assert_eq!(rig.live.stop_delayed(stop, Some(public)), Ok(()));
            wait_until("the channel to stop", || {
                let _ = rig.live.status();
                let statuses = rig.streaming.statuses();
                statuses
                    .iter()
                    .any(|s| s.destination == public && s.status == LinkStatus::Stopped)
            });
            assert_eq!(rig.delay.command(command, true), Ok(()));
            assert!(!rig.delay.holds_back());
            assert_eq!(rig.live.start_destination(public), Ok(()));
            rig.wait_live();
            rig.feed_until("the channel to play", || output() == plays);
            assert_eq!(rig.live.stop(), Ok(()));
        }
    }
}

#[test]
fn emergency_protection_ends_at_once_a_stream_that_plays_out() {
    let rig = rig(MemoryStorage::default());
    rig.set_delay(1);
    assert_eq!(rig.live.start(), Ok(1));
    rig.wait_live();
    rig.feed_behind(75, i64::MAX);
    wait_until("a second of delay", || {
        rig.delay.readout().state.output == OutputState::Delayed
    });
    assert_eq!(rig.live.stop_delayed(DelayedStop::Finish, None), Ok(()));
    wait_until("the countdown", || rig.delay.readout().countdown.is_some());
    assert_eq!(
        rig.delay.command(DelayCommand::EmergencyProtection, false),
        Ok(())
    );
    // The clock stands still: what waits is not due, and never leaves.
    wait_until("the stream to end", || {
        matches!(rig.live.status(), LiveStatus::Ready { problem: None })
    });
    let due = usize::try_from(rig.launcher.capture.next_index() - 30).unwrap();
    assert!(rig.received() <= due, "{} of {due} due", rig.received());
    assert!(!rig.delay.hook().status().active, "the store sleeps again");
}

#[test]
fn emergency_protection_that_cannot_store_anything_says_so_and_is_not_shown_on() {
    let rig = rig(MemoryStorage {
        refuse: Some("The disk is full.".into()),
        only_when_made: true,
    });
    assert_eq!(rig.live.start(), Ok(1));
    rig.wait_live();
    assert_eq!(
        rig.delay.command(DelayCommand::EmergencyProtection, false),
        Err(DelayCommandError::Refused("The disk is full.".into()))
    );
    assert!(!rig.delay.holds_back(), "it streams live");
    let before = rig.received();
    rig.feed_until("the live stream to go on", || rig.received() > before + 10);
    assert_eq!(rig.live.stop(), Ok(()));
}
