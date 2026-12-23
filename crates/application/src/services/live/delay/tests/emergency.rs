//! Emergency protection takes effect whatever the settings and the disk
//! allow, and says why when it cannot.

use std::path::{Path, PathBuf};

use super::*;
use crate::errors::ApplicationError;
use crate::ports::preferences::{AppearancePreferences, DiskSpaceLimits};
use crate::ports::virtual_camera::CameraName;
use openrecord_domain::naming::FileNameTemplate;

const EMERGENCY: DelayCommand = DelayCommand::EmergencyProtection;

fn live(delay: &InstantDelay) {
    delay.streams_to(&channel());
    delay.start_undelayed_with(
        StreamShape {
            sizing: sizing(StreamDelay::OFF),
            audio: 1,
        },
        Vec::new(),
    );
}

/// A long delay saved for later is no reason to stream on in the open: the
/// hold needs none, and a shorter one fits.
#[test]
fn a_saved_delay_the_disk_cannot_hold_does_not_refuse_the_emergency() {
    let rig = rig();
    rig.delay
        .command(DelayCommand::Target(seconds(600)), false)
        .expect("set while there was room");
    *rig.storage.most.lock().unwrap() = Some(seconds(60));
    live(&rig.delay);
    assert_eq!(rig.delay.command(EMERGENCY, false), Ok(()));
    assert!(rig.delay.holds_back());
    let opened = rig.storage.opened_for.lock().unwrap().clone();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].delay, seconds(EMERGENCY_DELAY_SECONDS));
    assert_eq!(saved_target(&rig), seconds(600), "the settings stay");
    rig.delay.end();
    rig.assert_dormant();
}

/// The channels play from the storage they have: what they hold back needs
/// no more, though the delay asked last found no room.
#[test]
fn a_raise_that_found_no_storage_does_not_refuse_the_emergency() {
    let rig = rig();
    rig.delay.resolve(&channel()).expect("a plan");
    delayed(&rig);
    let mut tap = StoreTap::new(
        rig.delay.hook(),
        Format::DEFAULT.tracks(),
        Arc::new(ManualMediaClock::new()),
    );
    tap.offer_video(&EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::AnnexB,
        data: bytes::Bytes::from_static(&[0, 0, 0, 1, 0x65, 0x88]),
        pts: Timestamp::from_nanos(0),
        dts: Timestamp::from_nanos(0),
        is_keyframe: true,
    });
    let packets = || rig.delay.hook().status().store.expect("awake").packets;
    wait_until("packet stored", || packets() == 1);
    rig.storage.unwritable.store(true, Ordering::SeqCst);
    let raise = DelayCommand::Target(seconds(90));
    assert_eq!(rig.delay.command(raise, false), Ok(()));
    wait_until("word of the storage that failed", || {
        rig.delay.readout().state.storage == StorageHealth::Failed
    });
    *rig.storage.refuse.lock().unwrap() = Some("The disk is full.".to_owned());
    assert_eq!(rig.delay.command(EMERGENCY, false), Ok(()));
    assert!(rig.delay.holds_back());
    rig.delay.end();
}

#[test]
fn an_emergency_while_the_stream_starts_says_that_it_starts() {
    let rig = rig();
    rig.delay.begin().expect("begun");
    assert_eq!(
        rig.delay.command(EMERGENCY, false),
        Err(DelayCommandError::Refused(
            crate::services::live::delay::CHANGE_WHILE_STARTING.to_owned()
        ))
    );
    rig.delay.end();
}

/// The preferences, on a disk that no longer answers.
struct Unreadable;

fn gone<T>() -> Result<T, ApplicationError> {
    Err(ApplicationError::Adapter("the disk is gone".into()))
}

impl PreferencesStore for Unreadable {
    fn appearance(&self) -> Result<Option<AppearancePreferences>, ApplicationError> {
        gone()
    }
    fn save_appearance(&self, _: AppearancePreferences) -> Result<(), ApplicationError> {
        gone()
    }
    fn checks_for_updates(&self) -> Result<bool, ApplicationError> {
        gone()
    }
    fn save_checks_for_updates(&self, _: bool) -> Result<(), ApplicationError> {
        gone()
    }
    fn recordings_folder(&self) -> Result<Option<PathBuf>, ApplicationError> {
        gone()
    }
    fn save_recordings_folder(&self, _: Option<&Path>) -> Result<(), ApplicationError> {
        gone()
    }
    fn file_name_template(&self) -> Result<Option<FileNameTemplate>, ApplicationError> {
        gone()
    }
    fn save_file_name_template(
        &self,
        _: Option<&FileNameTemplate>,
    ) -> Result<(), ApplicationError> {
        gone()
    }
    fn camera_name(&self) -> Result<Option<CameraName>, ApplicationError> {
        gone()
    }
    fn save_camera_name(&self, _: &CameraName) -> Result<(), ApplicationError> {
        gone()
    }
    fn disk_space_limits(&self) -> Result<Option<DiskSpaceLimits>, ApplicationError> {
        gone()
    }
    fn save_disk_space_limits(&self, _: Option<DiskSpaceLimits>) -> Result<(), ApplicationError> {
        gone()
    }
    fn delay_preferences(&self) -> Result<Option<DelayPreferences>, ApplicationError> {
        gone()
    }
    fn delay_plan(&self) -> Result<Option<DelayPlanPreferences>, ApplicationError> {
        gone()
    }
}

#[test]
fn settings_that_cannot_be_read_do_not_refuse_the_emergency() {
    let delay = InstantDelay::new(
        Arc::new(CountingStorage::default()),
        Arc::new(Unreadable),
        Arc::new(ManualMediaClock::new()),
    );
    live(&delay);
    assert_eq!(delay.command(EMERGENCY, false), Ok(()));
    assert!(delay.holds_back());
    delay.end();
}
