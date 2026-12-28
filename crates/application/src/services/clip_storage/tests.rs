//! The media of a replay buffer alone: the clips' file, or memory and why.

use super::*;
use crate::ports::packet_store::{ReplayDisk, CLIPS_NO_DISK};

/// A storage whose files for clips are memory, or refused.
#[derive(Debug, Default)]
struct Files {
    refuse: Option<&'static str>,
    asked: Mutex<Vec<DelaySizing>>,
}

impl DelayStorage for Files {
    fn check(&self, _sizing: &DelaySizing) -> Result<(), String> {
        Ok(())
    }

    fn open(&self, _sizing: &DelaySizing) -> Result<Box<dyn PacketMedium>, MediumError> {
        Err(MediumError::Failed("no delay here".to_owned()))
    }

    fn open_clips(&self, sizing: &DelaySizing) -> Result<Box<dyn PacketMedium>, MediumError> {
        self.asked.lock().unwrap().push(*sizing);
        match self.refuse {
            Some(why) => Err(MediumError::Failed(why.to_owned())),
            None => Ok(Box::new(MemoryMedium::new(5_000))),
        }
    }
}

fn need(disk: Option<bool>) -> ReplayNeed {
    ReplayNeed {
        seconds: 1200,
        max_bytes: 1_000,
        extra_kbps: 160,
        disk: disk.map(|or_memory| ReplayDisk {
            video_kbps: 200_000,
            frames_per_second: 60,
            or_memory,
        }),
    }
}

#[test]
fn clips_wait_in_memory_unless_the_disk_is_asked_for() {
    let files = Arc::new(Files::default());
    let media = ReplayMedia::new(Arc::clone(&files) as _);
    assert_eq!(media.medium(&need(None)).unwrap().capacity(), 1_000);
    assert!(files.asked.lock().unwrap().is_empty());

    assert_eq!(media.medium(&need(Some(true))).unwrap().capacity(), 5_000);
    assert_eq!(media.replay_in_memory(), None);
    let asked = files.asked.lock().unwrap()[0];
    assert_eq!(asked.delay.seconds(), 1200);
    assert_eq!(asked.video_kbps, MAX_VIDEO_KBPS, "bounded");
    assert_eq!(asked.audio_kbps, AUDIO_KBPS + 160);
}

#[test]
fn a_disk_that_refuses_leaves_the_clips_in_memory_and_says_why() {
    let full = Files {
        refuse: Some("The disk is full: clips stay in memory."),
        ..Files::default()
    };
    let media = ReplayMedia::new(Arc::new(full));
    assert_eq!(media.medium(&need(Some(true))).unwrap().capacity(), 1_000);
    let why = media.replay_in_memory();
    assert_eq!(
        why.as_deref(),
        Some("The disk is full: clips stay in memory.")
    );
    // More room refused is told to whoever asked: the store stays.
    assert!(media.medium(&need(Some(false))).is_err());
    // The user goes back to memory.
    media.medium(&need(None)).unwrap();
    assert_eq!(media.replay_in_memory(), None);
}

/// A storage that knows nothing of clips.
#[derive(Debug)]
struct NoDisk;

impl DelayStorage for NoDisk {
    fn check(&self, _sizing: &DelaySizing) -> Result<(), String> {
        Ok(())
    }

    fn open(&self, _sizing: &DelaySizing) -> Result<Box<dyn PacketMedium>, MediumError> {
        Ok(Box::new(MemoryMedium::new(1)))
    }
}

#[test]
fn a_system_without_the_file_says_so() {
    let media = ReplayMedia::new(Arc::new(NoDisk));
    media.medium(&need(Some(true))).unwrap();
    assert_eq!(media.replay_in_memory().as_deref(), Some(CLIPS_NO_DISK));
}

#[test]
fn a_rate_is_guessed_from_the_picture_when_the_encoder_keeps_a_quality() {
    assert_eq!(guessed_kbps(VideoCodec::H264, 1920, 1080, 60), 24_883);
    assert_eq!(guessed_kbps(VideoCodec::Av1, 1920, 1080, 60), 15_552);
    assert_eq!(guessed_kbps(VideoCodec::H264, 16, 16, 1), 1_000);
    assert_eq!(
        guessed_kbps(VideoCodec::H264, 7680, 4320, 240),
        MAX_VIDEO_KBPS
    );
}
