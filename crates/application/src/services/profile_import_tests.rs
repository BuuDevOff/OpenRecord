//! The dry run of a profile, and what is saved after it.

use std::path::PathBuf;

use super::*;
use openrecord_domain::stream::delay::DelayUnit;

use crate::in_memory::InMemoryPreferencesStore;
use crate::ports::encoding::{BackendDescriptor, BackendId, BackendKind, VideoCodec};
use crate::ports::preferences::DelayPreferences;
use crate::services::encoder_settings::output::{EncoderControls, PRESETS};
use crate::services::encoder_settings::EncoderLimits;

struct One(ProfileSettings);

impl OtherProgramProfiles for One {
    fn found(&self) -> Vec<FoundProfile> {
        vec![profile()]
    }

    fn read(&self, _: &FoundProfile) -> Result<ProfileSettings, ProfileReadError> {
        Ok(self.0.clone())
    }
}

fn profile() -> FoundProfile {
    FoundProfile {
        name: "Games".to_owned(),
        path: PathBuf::from("basic.ini"),
    }
}

fn encoder(modes: &[RateControlModeKind]) -> OutputEncoder {
    OutputEncoder {
        controls: EncoderControls {
            descriptor: BackendDescriptor {
                id: BackendId::new("software.test"),
                display_name: "Test encoder".into(),
                kind: BackendKind::Software,
                supported_video_codecs: vec![VideoCodec::H264],
                supported_audio_codecs: vec![],
                supported_pixel_formats: vec![],
                rate_control_modes: modes.to_vec(),
                max_width: 7680,
                max_height: 4320,
                max_fps_num: 240,
                max_fps_den: 1,
                supports_b_frames: false,
                supports_hdr: false,
            },
            limits: EncoderLimits {
                max_bitrate_kbps: 50_000,
                ..EncoderLimits::NONE
            },
            max_b_frames: 0,
            presets: PRESETS.map(|preset| (preset, String::new())),
        },
        frame_rate: FrameRate::FPS_60,
    }
}

fn everything() -> ProfileSettings {
    ProfileSettings {
        container: Some(RecordingContainer::Matroska),
        bitrate_kbps: Some(12_000),
        size: Some(Size::new(1280, 720)),
        frame_rate: Some(FrameRate {
            num: 30_000,
            den: 1_001,
        }),
        clip_seconds: Some(60),
        delay_seconds: Some(20),
        left_out: vec![LeftOut::SoundBitrate],
    }
}

fn over(settings: ProfileSettings) -> (ProfileImport, Arc<InMemoryPreferencesStore>) {
    let kept = Arc::new(InMemoryPreferencesStore::default());
    (
        ProfileImport::new(Arc::new(One(settings)), Arc::clone(&kept) as _),
        kept,
    )
}

#[test]
fn a_dry_run_saves_nothing_and_the_import_saves_what_it_showed() {
    let (import, kept) = over(everything());
    let encoder = encoder(&[RateControlModeKind::Cbr]);
    // What is not in the profile has to stay.
    let mine = DelayPreferences {
        unit: DelayUnit::MinutesSeconds,
        ..DelayPreferences::DEFAULT
    };
    kept.save_delay_preferences(&mine).unwrap();

    let plan = import.plan(&profile(), Some(&encoder)).unwrap();
    let standard = CanvasSet::standard();
    let before = pc_canvas(&standard).unwrap().settings();
    let ntsc = everything().frame_rate.unwrap();
    assert_eq!(
        plan.changes,
        [
            ProfileChange::Container(
                RecordingContainer::FragmentedMp4,
                RecordingContainer::Matroska
            ),
            ProfileChange::Bitrate(6_000, 12_000),
            ProfileChange::Size(before.size, Size::new(1280, 720)),
            ProfileChange::FrameRate(before.frame_rate, ntsc),
            ProfileChange::ClipLength(15, 60),
            ProfileChange::Delay(0, 20),
        ]
    );
    assert_eq!(plan.left_out, [LeftOut::SoundBitrate]);
    assert_eq!(kept.recording_container().unwrap(), None);
    assert_eq!(kept.canvas_set().unwrap(), None);
    assert_eq!(kept.output_video().unwrap(), None);

    import.apply(&plan, Some(&encoder)).unwrap();
    assert_eq!(
        kept.recording_container().unwrap(),
        Some(RecordingContainer::Matroska)
    );
    let video = kept.output_video().unwrap().unwrap();
    assert_eq!(
        (video.bitrate_kbps, video.peak_kbps >= 12_000),
        (12_000, true)
    );
    let set = kept.canvas_set().unwrap().unwrap();
    let canvas = pc_canvas(&set).unwrap().settings();
    assert_eq!(
        (canvas.size, canvas.frame_rate),
        (Size::new(1280, 720), ntsc)
    );
    let clips = kept.replay_preferences().unwrap().unwrap();
    assert_eq!((clips.seconds, clips.max_mib), (60, 256));
    let delay = kept.delay_preferences().unwrap().unwrap();
    assert_eq!(
        (delay.target.seconds(), delay.unit),
        (20, DelayUnit::MinutesSeconds)
    );
    assert!(
        !kept.clipping().unwrap_or_default(),
        "clips stay as they are"
    );

    let again = import.plan(&profile(), Some(&encoder)).unwrap();
    assert_eq!(again.changes, []);
}

#[test]
fn what_open_record_does_not_take_is_left_out() {
    let (import, kept) = over(ProfileSettings {
        container: None,
        bitrate_kbps: Some(90_000),
        size: Some(Size::new(1080, 1920)),
        frame_rate: Some(FrameRate { num: 1_000, den: 1 }),
        clip_seconds: Some(9_000),
        delay_seconds: Some(5_000),
        left_out: vec![LeftOut::Reconnect],
    });
    let plan = import
        .plan(&profile(), Some(&encoder(&[RateControlModeKind::Cbr])))
        .unwrap();
    assert_eq!(plan.changes, []);
    assert_eq!(
        plan.left_out,
        [
            LeftOut::Bitrate,
            LeftOut::Size,
            LeftOut::FrameRate,
            LeftOut::ClipLength,
            LeftOut::Delay,
            LeftOut::Reconnect,
        ]
    );
    import.apply(&plan, None).unwrap();
    assert_eq!(kept.canvas_set().unwrap(), None);
}

#[test]
fn a_bitrate_needs_an_encoder_that_works_with_one() {
    let bitrate = || {
        over(ProfileSettings {
            bitrate_kbps: Some(8_000),
            ..ProfileSettings::default()
        })
        .0
    };
    let quality = encoder(&[RateControlModeKind::Cq]);
    for encoder in [None, Some(&quality)] {
        let plan = bitrate().plan(&profile(), encoder).unwrap();
        assert_eq!(plan.changes, []);
        assert_eq!(plan.left_out, [LeftOut::Bitrate]);
    }
}

/// The standard canvas and the default container are kept as no choice.
#[test]
fn a_default_is_kept_as_no_choice() {
    let standard = CanvasSet::standard();
    let canvas = pc_canvas(&standard).unwrap();
    let (import, kept) = over(ProfileSettings {
        container: Some(RecordingContainer::FragmentedMp4),
        size: Some(canvas.settings().size),
        ..ProfileSettings::default()
    });
    kept.save_recording_container(Some(RecordingContainer::Mov))
        .unwrap();
    let mut set = standard.clone();
    set.set_size(canvas.id(), Size::new(1280, 720)).unwrap();
    kept.save_canvas_set(Some(&set)).unwrap();
    let plan = import.plan(&profile(), None).unwrap();
    assert_eq!(plan.changes.len(), 2);
    import.apply(&plan, None).unwrap();
    assert_eq!(kept.recording_container().unwrap(), None);
    assert_eq!(kept.canvas_set().unwrap(), None);
}
