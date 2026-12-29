//! The delay of one channel (TASK.md 17.12a, ADR-0420): what is saved, what
//! is asked first, every refusal in words, and what the panel reads. What a
//! channel sends meanwhile is in
//! `crates/streaming/tests/instant_delay_one_channel.rs`.

use std::path::{Path, PathBuf};

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::*;
use crate::errors::ApplicationError;
use crate::in_memory::{InMemoryCredentialStore, InMemoryDestinationRepository};
use crate::ports::destinations::DestinationRepository;
use crate::ports::instant_delay::{ChannelDelayReadout, DelayedStop};
use crate::ports::live::upload::{InMemoryUploadSettings, RELAY_DESTINATION};
use crate::ports::preferences::{AppearancePreferences, DiskSpaceLimits};
use crate::ports::virtual_camera::CameraName;
use crate::services::delay_multistream::MinimumNote;
use crate::services::destinations::{DestinationDraft, DestinationService, StreamKeyChange};
use crate::services::live::delay::{
    CHANGE_WHILE_FINISHING, CHANGE_WHILE_STARTING, CHANNEL_GONE, HELD_BACK, NOT_SAVED,
    ONE_DELAY_THROUGH_RELAY,
};
use crate::services::live::relay::UploadService;
use crate::services::live::NOT_IN_STREAM;
use openrecord_domain::naming::FileNameTemplate;

/// The channels 1 (YouTube), 2 (Twitch) and 3 (a custom server, off).
fn channels() -> (Arc<InMemoryDestinationRepository>, Arc<DestinationService>) {
    let repository = Arc::new(InMemoryDestinationRepository::default());
    let service = Arc::new(DestinationService::new(
        Arc::clone(&repository) as _,
        Arc::new(InMemoryCredentialStore::default()),
    ));
    for (platform, enabled) in [("youtube", true), ("twitch", true), ("custom", false)] {
        service
            .add(
                &DestinationDraft {
                    platform: PlatformId::new(platform),
                    channel: "test_channel".into(),
                    protocol: Protocol::Rtmp,
                    ingest_url: Some("rtmp://127.0.0.1/live".into()),
                    enabled,
                },
                None,
            )
            .expect("added");
    }
    (repository, service)
}

fn id(raw: u64) -> DestinationId {
    DestinationId::from_raw(raw)
}

/// A rig that knows [`channels`].
fn listed() -> (Rig, Arc<DestinationService>) {
    let mut rig = rig();
    let (repository, service) = channels();
    let list: Vec<u64> = repository
        .list()
        .unwrap()
        .iter()
        .map(|channel| channel.id.get())
        .collect();
    assert_eq!(list, [1, 2, 3]);
    rig.delay = std::mem::replace(&mut rig.delay, self::rig().delay).with_channels(repository);
    (rig, service)
}

fn streamed(raw: u64) -> StreamedDestination {
    StreamedDestination {
        destination: id(raw),
        exposure: Exposure::Public,
        relay: false,
    }
}

impl Rig {
    fn set(&self, raw: u64, delay: u32, confirmed: bool) -> Result<(), DelayCommandError> {
        self.delay.set_channel(id(raw), seconds(delay), confirmed)
    }

    fn save_target(&self, delay: u32) {
        self.preferences
            .save_delay_preferences(&DelayPreferences {
                target: seconds(delay),
                ..DelayPreferences::default()
            })
            .unwrap();
    }

    fn plan(&self) -> DelayPlanPreferences {
        self.preferences.delay_plan().unwrap().unwrap_or_default()
    }

    fn own(&self, raw: u64) -> StreamDelay {
        self.plan().asked(id(raw), StreamDelay::OFF)
    }

    fn readout_of(&self, raw: u64) -> ChannelDelayReadout {
        let all = self.delay.channels().channels;
        *all.iter()
            .find(|channel| channel.destination == id(raw))
            .expect("a channel")
    }

    /// A stream of channels 1 and 2, both 20 s behind.
    fn start_both(&self) {
        self.delay
            .resolve(&[streamed(1), streamed(2)])
            .map(|plan| self.delay.show_plan(plan))
            .expect("a plan");
        let shape = StreamShape {
            sizing: sizing(seconds(20)),
            audio: 1,
        };
        let lanes = at(seconds(20), vec![lane(), lane()]);
        self.delay
            .start_delayed_with(shape, lanes, Vec::new())
            .expect("delayed");
    }
}

fn refused(words: &str) -> Result<(), DelayCommandError> {
    Err(DelayCommandError::Refused(words.to_owned()))
}

#[test]
fn the_first_delay_of_one_channel_gives_each_the_one_it_is_asked() {
    let (rig, _) = listed();
    rig.save_target(90);
    let before = rig.delay.channels();
    assert!(!before.separate && !before.relayed);
    assert!(before
        .channels
        .iter()
        .all(|channel| channel.asked == seconds(90)
            && channel.played == seconds(90)
            && !channel.in_stream));
    assert_eq!(
        before
            .channels
            .iter()
            .map(|c| c.enabled)
            .collect::<Vec<_>>(),
        [true, true, false]
    );

    assert_eq!(rig.set(1, 300, false), Ok(()));
    assert!(rig.delay.channels().separate);
    assert_eq!(
        [rig.own(1), rig.own(2), rig.own(3)],
        [seconds(300), seconds(90), seconds(90)]
    );
    assert_eq!(saved_target(&rig), seconds(90), "the delay for all is kept");
    let checked = rig.storage.checked.lock().unwrap().clone();
    assert_eq!(checked.last().map(|s| s.delay), Some(seconds(300)));
    rig.assert_dormant();
}

#[test]
fn a_large_drop_is_asked_for_that_channel_alone() {
    let (rig, _) = listed();
    rig.save_target(300);
    // The other one stays at 300: the longest delay does not move.
    assert_eq!(
        rig.set(2, 15, false),
        Err(DelayCommandError::NeedsConfirmation)
    );
    assert!(!rig.plan().per_destination, "nothing saved");
    assert_eq!(rig.set(2, 15, true), Ok(()));
    assert_eq!([rig.own(1), rig.own(2)], [seconds(300), seconds(15)]);
    // Between the delays played: the minimum holds it at 200.
    let mut plan = rig.plan();
    plan.minimum = seconds(200);
    rig.preferences.save_delay_plan(&plan).unwrap();
    assert_eq!(rig.set(1, 250, false), Ok(()));
    assert_eq!(rig.delay.would_play(id(1), seconds(0)), seconds(200));
    assert_eq!(rig.set(1, 0, false), Ok(()), "250 s to 200 s");
}

#[test]
fn the_minimum_raises_a_channel_or_says_that_it_is_allowed_below() {
    let (rig, _) = listed();
    let mut plan = DelayPlanPreferences {
        per_destination: true,
        minimum: seconds(120),
        ..DelayPlanPreferences::DEFAULT
    };
    plan.set(DestinationDelaySetting {
        below_minimum_allowed: true,
        ..DestinationDelaySetting::unset(id(2))
    });
    rig.preferences.save_delay_plan(&plan).unwrap();
    assert_eq!(rig.set(1, 15, false), Ok(()));
    assert_eq!(rig.set(2, 15, false), Ok(()));
    let minimum = seconds(120);
    let raised = rig.readout_of(1);
    assert_eq!((raised.asked, raised.played), (seconds(15), minimum));
    assert_eq!(raised.minimum, Some(MinimumNote::Raised { minimum }));
    let below = rig.readout_of(2);
    assert_eq!((below.asked, below.played), (seconds(15), seconds(15)));
    assert_eq!(below.minimum, Some(MinimumNote::BelowMinimum { minimum }));
    assert_eq!(rig.readout_of(3).minimum, None);
}

#[test]
fn a_disk_without_room_refuses_a_raise_of_one_channel_and_never_a_lowering() {
    let (rig, _) = listed();
    rig.save_target(300);
    *rig.storage.refuse.lock().unwrap() = Some("Too long for this disk.".to_owned());
    assert_eq!(rig.set(1, 600, false), refused("Too long for this disk."));
    assert!(!rig.plan().per_destination, "nothing saved");
    assert_eq!(rig.set(1, 30, true), Ok(()));

    let (rig, _) = listed();
    rig.save_target(20);
    rig.start_both();
    *rig.storage.refuse.lock().unwrap() = Some("Too long for this disk.".to_owned());
    assert_eq!(rig.set(1, 600, false), refused("Too long for this disk."));
    assert!(!rig.plan().per_destination, "nothing saved");
    assert_eq!(rig.readout_of(1).asked, seconds(20));
    assert_eq!(rig.set(1, 5, true), Ok(()));
    assert_eq!(rig.readout_of(1).asked, seconds(5));
    assert_eq!(rig.readout_of(2).asked, seconds(20));
    rig.delay.end();
    rig.assert_dormant();
}

#[test]
fn a_channel_that_is_gone_or_not_in_the_stream_is_refused_in_words() {
    let (rig, _) = listed();
    assert_eq!(rig.set(9, 30, false), refused(CHANNEL_GONE));
    rig.save_target(20);
    rig.start_both();
    assert_eq!(rig.set(3, 30, false), refused(NOT_IN_STREAM));
    assert!(!rig.readout_of(3).in_stream);
    assert!(rig.readout_of(1).in_stream);
    // One that another canvas streams is part of it, and cannot be delayed.
    rig.delay.goes_to(&[id(1), id(2), id(3)]);
    assert!(rig.readout_of(3).in_stream);
    assert_eq!(rig.set(3, 30, false), refused(SET_BEFORE_LIVE));
    rig.delay.end();
    assert!(!rig.plan().per_destination, "nothing saved");
}

#[test]
fn a_stream_that_starts_or_finishes_refuses_the_delay_of_one_channel() {
    let (rig, _) = listed();
    rig.save_target(20);
    rig.delay.begin().expect("begun");
    assert_eq!(rig.set(1, 30, false), refused(CHANGE_WHILE_STARTING));
    rig.start_both();
    assert!(rig.delay.stop_lanes(DelayedStop::Finish, None));
    assert_eq!(rig.set(2, 10, false), refused(CHANGE_WHILE_FINISHING));
    rig.delay.end();
}

#[test]
fn an_emergency_refuses_the_delay_of_one_channel_until_it_ends() {
    let (rig, _) = listed();
    rig.save_target(20);
    rig.start_both();
    let emergency = rig.delay.command(DelayCommand::EmergencyProtection, false);
    assert_eq!(emergency, Ok(()));
    assert_eq!(rig.set(1, 30, false), refused(HELD_BACK));
    assert!(rig.delay.holds_back());
    let all = rig.delay.command(DelayCommand::Target(seconds(20)), true);
    assert_eq!(all, Ok(()));
    assert_eq!(rig.set(1, 30, false), Ok(()));
    rig.delay.end();
}

#[test]
fn a_relay_has_one_delay_for_all_its_channels() {
    let (rig, service) = listed();
    let upload = Arc::new(UploadService::new(
        Arc::new(InMemoryUploadSettings::default()),
        Arc::new(InMemoryCredentialStore::default()),
        service,
    ));
    upload
        .set_relay("rtmp://127.0.0.1/relay", true, StreamKeyChange::Keep)
        .expect("a relay");
    rig.delay.relayed_by(upload);
    rig.save_target(20);
    assert_eq!(rig.set(1, 30, false), refused(ONE_DELAY_THROUGH_RELAY));
    // Separate delays saved before: the relay plays the longest.
    let mut plan = DelayPlanPreferences {
        per_destination: true,
        ..DelayPlanPreferences::DEFAULT
    };
    for (raw, delay) in [(1, 60), (2, 10)] {
        plan.set(DestinationDelaySetting {
            delay: seconds(delay),
            ..DestinationDelaySetting::unset(id(raw))
        });
    }
    rig.preferences.save_delay_plan(&plan).unwrap();
    assert!(rig.delay.channels().relayed);
    assert_eq!(rig.readout_of(2).played, seconds(60));

    let relay = StreamedDestination {
        relay: true,
        ..streamed(RELAY_DESTINATION.get())
    };
    let resolved = rig.delay.resolve(&[relay]).expect("a plan");
    rig.delay.show_plan(resolved);
    let shape = StreamShape {
        sizing: sizing(seconds(60)),
        audio: 1,
    };
    rig.delay
        .start_delayed_with(
            shape,
            vec![PlannedLane {
                destination: RELAY_DESTINATION,
                delay: seconds(60),
                lane: lane(),
            }],
            Vec::new(),
        )
        .expect("delayed");
    assert_eq!(rig.set(1, 90, false), refused(ONE_DELAY_THROUGH_RELAY));
    let through = rig.readout_of(2);
    assert!(through.in_stream);
    assert_eq!(through.played, seconds(60));
    assert!(!rig.readout_of(3).in_stream, "it is off");
    rig.delay.end();
}

/// Settings changed for the next Go Live are not applied to the other
/// channels of the stream by the way, and stay saved.
#[test]
fn settings_saved_for_the_next_stream_do_not_reach_the_other_channels() {
    let (rig, _) = listed();
    rig.save_target(20);
    rig.start_both();
    rig.save_target(90);
    assert_eq!(rig.set(1, 30, false), Ok(()));
    let asked = |raw| rig.readout_of(raw).asked;
    assert_eq!([asked(1), asked(2)], [seconds(30), seconds(20)]);
    assert_eq!([rig.own(1), rig.own(2)], [seconds(30), seconds(90)]);
    rig.delay.end();
    assert_eq!(asked(2), seconds(90));
}

/// Preferences that keep everything but the plan.
struct NoPlan {
    kept: InMemoryPreferencesStore,
    plan: DelayPlanPreferences,
}

impl PreferencesStore for NoPlan {
    fn appearance(&self) -> Result<Option<AppearancePreferences>, ApplicationError> {
        self.kept.appearance()
    }
    fn save_appearance(&self, saved: AppearancePreferences) -> Result<(), ApplicationError> {
        self.kept.save_appearance(saved)
    }
    fn checks_for_updates(&self) -> Result<bool, ApplicationError> {
        self.kept.checks_for_updates()
    }
    fn save_checks_for_updates(&self, saved: bool) -> Result<(), ApplicationError> {
        self.kept.save_checks_for_updates(saved)
    }
    fn recordings_folder(&self) -> Result<Option<PathBuf>, ApplicationError> {
        self.kept.recordings_folder()
    }
    fn save_recordings_folder(&self, saved: Option<&Path>) -> Result<(), ApplicationError> {
        self.kept.save_recordings_folder(saved)
    }
    fn file_name_template(&self) -> Result<Option<FileNameTemplate>, ApplicationError> {
        self.kept.file_name_template()
    }
    fn save_file_name_template(
        &self,
        saved: Option<&FileNameTemplate>,
    ) -> Result<(), ApplicationError> {
        self.kept.save_file_name_template(saved)
    }
    fn camera_name(&self) -> Result<Option<CameraName>, ApplicationError> {
        self.kept.camera_name()
    }
    fn save_camera_name(&self, saved: &CameraName) -> Result<(), ApplicationError> {
        self.kept.save_camera_name(saved)
    }
    fn disk_space_limits(&self) -> Result<Option<DiskSpaceLimits>, ApplicationError> {
        self.kept.disk_space_limits()
    }
    fn save_disk_space_limits(
        &self,
        saved: Option<DiskSpaceLimits>,
    ) -> Result<(), ApplicationError> {
        self.kept.save_disk_space_limits(saved)
    }
    fn delay_preferences(&self) -> Result<Option<DelayPreferences>, ApplicationError> {
        self.kept.delay_preferences()
    }
    fn save_delay_preferences(&self, saved: &DelayPreferences) -> Result<(), ApplicationError> {
        self.kept.save_delay_preferences(saved)
    }
    fn delay_plan(&self) -> Result<Option<DelayPlanPreferences>, ApplicationError> {
        Ok(Some(self.plan.clone()))
    }
    fn save_delay_plan(&self, _: &DelayPlanPreferences) -> Result<(), ApplicationError> {
        Err(ApplicationError::Adapter("the disk is full".into()))
    }
}

/// The delay for all is saved first: when the mode cannot be, each channel
/// keeps its own.
#[test]
fn a_failure_between_the_two_saves_leaves_the_separate_delays() {
    let mut plan = DelayPlanPreferences {
        per_destination: true,
        ..DelayPlanPreferences::DEFAULT
    };
    plan.set(DestinationDelaySetting {
        delay: seconds(300),
        ..DestinationDelaySetting::unset(id(1))
    });
    let store = Arc::new(NoPlan {
        kept: InMemoryPreferencesStore::default(),
        plan,
    });
    let delay = InstantDelay::new(
        Arc::new(CountingStorage::default()),
        Arc::clone(&store) as _,
        Arc::new(ManualMediaClock::new()),
    );
    assert_eq!(
        delay.command(DelayCommand::Target(seconds(290)), false),
        refused(NOT_SAVED)
    );
    assert_eq!(
        store.delay_preferences().unwrap().unwrap().target,
        seconds(290)
    );
    assert_eq!(delay.armed(), Ok(Some(seconds(300))));
    assert_eq!(
        delay.set_channel(id(1), seconds(290), false),
        refused(NOT_SAVED)
    );
}
