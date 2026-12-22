//! The clips a delayed stream prepares on a thread of its own, and what the
//! lanes are given of the user's choice (`TASK.md` 17.6c, 17.7b).

use std::path::Path;
use std::sync::atomic::AtomicUsize;
use std::time::Instant;

use super::super::SchedulerThread;
use super::*;
use crate::ports::preferences::DelayProfile;
use crate::ports::program::video_file::{VideoFileReader, VideoFileStream};
use crate::ports::program::StillImageLoader;
use crate::services::delay_cinema::retimer_tests::video_config;
use crate::services::delay_cinema::run_tests::{encoders, Codecs};
use crate::services::delay_flashback::spans::MarkKind;
use crate::services::packet_store::{MemoryMedium, StoreSettings};

const WAIT: Duration = Duration::from_secs(20);

fn wait(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Pictures, or none.
#[derive(Default)]
struct Files {
    read: AtomicUsize,
    missing: bool,
}

impl StillImageLoader for Files {
    fn load(&self, _path: &Path) -> Result<VideoFrame, String> {
        self.read.fetch_add(1, Ordering::SeqCst);
        if self.missing {
            return Err("The picture cannot be read.".to_owned());
        }
        Ok(VideoFrame::Cpu {
            format: openrecord_media_core::PixelFormat::Nv12,
            width: 2,
            height: 2,
            stride: 2,
            data: Arc::from(vec![200_u8; 6]),
            color_space: video_config().color_space,
            pts: openrecord_media_core::Timestamp::new(0, 30),
        })
    }
}

impl VideoFileReader for Files {
    fn open(&self, _path: &Path) -> Result<Box<dyn VideoFileStream>, String> {
        Err("no video here".to_owned())
    }
}

fn media(files: &Arc<Files>) -> FillerMedia {
    FillerMedia {
        images: Arc::clone(files) as Arc<dyn StillImageLoader>,
        videos: Arc::clone(files) as Arc<dyn VideoFileReader>,
        sounds: None,
        scenes: None,
    }
}

#[test]
fn the_clip_the_user_chose_is_encoded_on_a_session_of_its_own() {
    let (codecs, files) = (Arc::new(Codecs::default()), Arc::new(Files::default()));
    let clips = PreparedClips::default();
    assert!(clips.is_empty());
    let preparing = prepare(
        encoders(&codecs),
        DelayFiller::Media("C:/brb.png".into()),
        Some(media(&files)),
        clips.clone(),
        &SchedulerThread,
    )
    .expect("a thread starts");
    wait("the clip", || clips.filler().is_some());
    let clip = clips.filler().unwrap();
    assert_eq!(clip.video().packets().len(), 60, "two seconds");
    assert_eq!(clip.video().packets()[0].data[0], 200);
    assert_eq!(codecs.opened.load(Ordering::SeqCst), 1);
    assert!(clips.slate().is_none(), "the program makes the slate");
    drop(preparing);
}

#[test]
fn without_a_choice_nothing_is_opened_and_a_file_that_cannot_be_read_gives_no_clip() {
    let codecs = Arc::new(Codecs::default());
    let files = Arc::new(Files {
        missing: true,
        ..Files::default()
    });
    let clips = PreparedClips::default();
    let prepare = |filler, media| {
        prepare(
            encoders(&codecs),
            filler,
            media,
            clips.clone(),
            &SchedulerThread,
        )
    };
    let chosen = DelayFiller::Media("C:/gone.png".into());
    assert!(prepare(DelayFiller::Replay, Some(media(&files))).is_none());
    assert!(prepare(chosen.clone(), None).is_none());
    assert_eq!(codecs.opened.load(Ordering::SeqCst), 0);

    let preparing = prepare(chosen, Some(media(&files))).expect("a thread starts");
    wait("the picture to be asked for", || {
        files.read.load(Ordering::SeqCst) == 1
    });
    // Its drop waits for the thread, whose work is done by then.
    drop(preparing);
    assert!(clips.is_empty());
}

#[test]
fn the_lanes_get_what_the_profile_allows_of_the_choice() {
    let chosen = DelayEffectsPreferences {
        slow_motion: Some(50),
        replay_sign: true,
        catch_up: Some(125),
        ..DelayEffectsPreferences::DEFAULT
    };
    let of = |profile| {
        LaneEffects {
            chosen: Some(chosen.within(profile)),
            ..LaneEffects::default()
        }
        .settings()
    };
    let cinematic = of(DelayProfile::Cinematic);
    assert_eq!(
        cinematic.replay,
        Some(Retiming {
            speed: Speed::from_percent(50).unwrap(),
            marked: true,
        })
    );
    assert_eq!(cinematic.catch_up, Speed::from_percent(125));
    for profile in [DelayProfile::Balanced, DelayProfile::Competitive] {
        assert_eq!(of(profile), ControllerSettings::DEFAULT);
    }
    // Told nothing, the controller chooses its own replays.
    let (store, _writer) = PacketStore::new(
        Box::new(MemoryMedium::new(1024 * 1024)),
        StoreSettings::default(),
    );
    let director = |chosen: Option<DelayEffectsPreferences>| {
        LaneEffects {
            chosen,
            ..LaneEffects::default()
        }
        .director(&store)
        .chooses_replays()
    };
    assert!(!director(None));
    assert!(!director(Some(chosen.within(DelayProfile::Competitive))));
    assert!(director(Some(chosen.within(DelayProfile::Balanced))));
}

#[test]
fn marks_open_close_and_give_way_to_one_another() {
    let marks = DelayMarks::default();
    assert_eq!(marks.open(), (None, false));
    assert_eq!(marks.toggle_skip(MarkKind::Menu, 10), Some(MarkKind::Menu));
    assert!(marks.toggle_private(12));
    assert_eq!(marks.open(), (Some(MarkKind::Menu), true));
    // Another kind ends the menu where it begins.
    assert_eq!(
        marks.toggle_skip(MarkKind::Loading, 20),
        Some(MarkKind::Loading)
    );
    assert_eq!(marks.toggle_skip(MarkKind::Loading, 30), None);
    assert!(!marks.toggle_private(30));
    assert_eq!(marks.open(), (None, false));
    marks.toggle_skip(MarkKind::Brb, 40);
    marks.clear();
    assert_eq!(marks.open(), (None, false));
}
