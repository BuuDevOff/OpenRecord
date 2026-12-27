//! The player on fakes: pictures whose colour is their number, and a
//! sound whose clock the test moves. No device, no file.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

use super::*;
use crate::ports::program::VideoFileInfo;

/// Time between two pictures: 100 a second.
const STEP_NS: u64 = 10_000_000;
const ROOM: (u32, u32) = (64, 64);

/// A video of `pictures` pictures of 8 by 4 pixels, each of one colour:
/// its number.
#[derive(Default)]
struct Video {
    pictures: u64,
    has_audio: bool,
    /// How long decoding one picture takes.
    decode: Duration,
    /// The picture reading fails at.
    fails_at: Option<u64>,
    seeks: AtomicUsize,
    skips: AtomicUsize,
    open: Arc<AtomicUsize>,
}

struct Videos(Arc<Video>);

impl VideoFileReader for Videos {
    fn open(&self, path: &Path) -> Result<Box<dyn VideoFileStream>, String> {
        if path == Path::new("gone.mp4") {
            return Err("The file is missing.".to_owned());
        }
        self.0.open.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Stream {
            video: Arc::clone(&self.0),
            next: 0,
        }))
    }
}

struct Stream {
    video: Arc<Video>,
    next: u64,
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.video.open.fetch_sub(1, Ordering::SeqCst);
    }
}

impl VideoFileStream for Stream {
    fn info(&self) -> VideoFileInfo {
        VideoFileInfo {
            width: 8,
            height: 4,
            duration_ns: Some(self.video.pictures * STEP_NS),
            has_audio: self.video.has_audio,
        }
    }

    fn next_picture(&mut self) -> Result<Option<VideoFilePicture>, String> {
        std::thread::sleep(self.video.decode);
        if self.video.fails_at == Some(self.next) {
            return Err("The video is damaged.".to_owned());
        }
        if self.next >= self.video.pictures {
            return Ok(None);
        }
        let number = self.next;
        self.next += 1;
        let colour = u8::try_from(number % 256).unwrap();
        Ok(Some(VideoFilePicture {
            at_ns: number * STEP_NS,
            duration_ns: Some(STEP_NS),
            frame: VideoFrame::Cpu {
                format: PixelFormat::Bgra8,
                width: 8,
                height: 4,
                stride: 32,
                data: Arc::from(vec![colour; 8 * 4 * 4]),
                color_space: ColorSpace::SRGB,
                pts: Timestamp::from_nanos(0),
            },
        }))
    }

    fn seek(&mut self, at_ns: u64) -> Result<(), String> {
        self.video.seeks.fetch_add(1, Ordering::SeqCst);
        self.next = (at_ns / STEP_NS).min(self.video.pictures.saturating_sub(1));
        Ok(())
    }

    fn skip_to(&mut self, at_ns: u64) {
        self.video.skips.fetch_add(1, Ordering::SeqCst);
        self.next = self
            .next
            .max((at_ns / STEP_NS).min(self.video.pictures.saturating_sub(1)));
    }
}

/// Where the ear of the sound is said to be.
const STARTING: u64 = u64::MAX;
const OVER: u64 = u64::MAX - 1;

#[derive(Default)]
struct Ear {
    clock: AtomicU64,
    playing: AtomicBool,
    plays: Mutex<Vec<u64>>,
    volume: Mutex<f32>,
    refuses: bool,
}

struct Sounds(Arc<Ear>);

impl ClipSounds for Sounds {
    fn open(&self, _: &Path) -> Result<Box<dyn ClipSound>, String> {
        Ok(Box::new(Sound(Arc::clone(&self.0))))
    }
}

struct Sound(Arc<Ear>);

impl std::fmt::Debug for Sound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sound")
    }
}

impl ClipSound for Sound {
    fn play(&mut self, from_ns: u64) -> Result<(), String> {
        if self.0.refuses {
            return Err("No listening device was found.".to_owned());
        }
        lock(&self.0.plays).push(from_ns);
        self.0.playing.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn pause(&mut self) {
        self.0.playing.store(false, Ordering::SeqCst);
    }

    fn set_volume(&mut self, volume: f32) {
        *lock(&self.0.volume) = volume;
    }

    fn clock(&self) -> SoundClock {
        match self.0.clock.load(Ordering::SeqCst) {
            STARTING => SoundClock::Starting,
            OVER => SoundClock::Over,
            at => SoundClock::At(at),
        }
    }
}

fn player(video: Video, ear: Option<&Arc<Ear>>) -> (ClipPlayerService, Arc<Video>) {
    let video = Arc::new(video);
    let sounds = ear.map(|ear| Arc::new(Sounds(Arc::clone(ear))) as Arc<dyn ClipSounds>);
    (
        ClipPlayerService::new(Arc::new(Videos(Arc::clone(&video))), sounds),
        video,
    )
}

/// Wait until `done` says so of the state, for ten seconds at most.
fn until(player: &ClipPlayerService, done: impl Fn(&ClipState) -> bool) -> ClipState {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let state = player.state();
        if done(&state) {
            return state;
        }
        assert!(Instant::now() < deadline, "still {state:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The number of the picture shown.
fn shown(player: &ClipPlayerService) -> Option<u8> {
    player.picture().map(|picture| picture.bgra[0])
}

fn until_shown(player: &ClipPlayerService, number: u8) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while shown(player) != Some(number) {
        assert!(Instant::now() < deadline, "still {:?}", shown(player));
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn at(number: u64) -> Duration {
    Duration::from_nanos(number * STEP_NS)
}

fn nanos(time: Duration) -> u64 {
    u64::try_from(time.as_nanos()).unwrap()
}

#[test]
fn a_file_opens_paused_on_its_first_picture_made_to_fit() {
    let (player, _) = player(
        Video {
            pictures: 30,
            ..Video::default()
        },
        None,
    );
    assert_eq!(player.state(), ClipState::default());
    player.open(Path::new("clip.mp4"), (4, 4));
    let state = until(&player, |state| state.phase == ClipPhase::Ready);
    assert_eq!(state.pixels, (8, 4));
    assert_eq!(state.duration, Some(at(30)));
    assert_eq!(state.sound, ClipSoundState::Silent);
    assert!(!state.playing && !state.ended);
    until_shown(&player, 0);
    let picture = player.picture().unwrap();
    assert_eq!((picture.width, picture.height), (4, 2));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(shown(&player), Some(0), "nothing plays before Play");
}

#[test]
fn without_a_sound_it_plays_in_real_time_to_its_end_and_again() {
    let (player, _) = player(
        Video {
            pictures: 20,
            ..Video::default()
        },
        None,
    );
    player.open(Path::new("clip.mp4"), ROOM);
    for _ in 0..2 {
        let started = Instant::now();
        player.play();
        until(&player, |state| state.playing && !state.ended);
        let state = until(&player, |state| state.ended);
        assert!(started.elapsed() >= at(20), "{:?}", started.elapsed());
        assert!(!state.playing);
        assert_eq!(state.position, at(20));
        assert_eq!(shown(&player), Some(19));
    }
}

#[test]
fn a_seek_shows_the_picture_of_that_time_and_keeps_playing_or_not() {
    let (player, video) = player(
        Video {
            pictures: 200,
            ..Video::default()
        },
        None,
    );
    player.open(Path::new("clip.mp4"), ROOM);
    player.seek(at(120));
    until_shown(&player, 120);
    let state = until(&player, |state| state.position == at(120));
    assert!(!state.playing);
    player.play();
    until(&player, |state| state.position > at(125));
    player.seek(at(20));
    let state = until(&player, |state| state.position < at(100));
    assert!(state.playing);
    player.pause();
    until(&player, |state| !state.playing);
    // Past the end: the last picture.
    player.seek(Duration::from_secs(60));
    until_shown(&player, 199);
    assert_eq!(player.state().position, at(200));
    assert_eq!(video.seeks.load(Ordering::SeqCst), 3);
}

#[test]
fn seeks_that_wait_together_become_the_last_one() {
    let (player, video) = player(
        Video {
            pictures: 200,
            decode: Duration::from_millis(20),
            ..Video::default()
        },
        None,
    );
    player.open(Path::new("clip.mp4"), ROOM);
    until(&player, |state| state.phase == ClipPhase::Ready);
    for number in 0..150 {
        player.seek(at(number));
    }
    until_shown(&player, 149);
    let seeks = video.seeks.load(Ordering::SeqCst);
    assert!(seeks < 20, "{seeks} seeks");
}

#[test]
fn the_picture_follows_what_is_heard_then_the_clock() {
    let ear = Arc::new(Ear::default());
    ear.clock.store(STARTING, Ordering::SeqCst);
    let (player, _) = player(
        Video {
            pictures: 100,
            has_audio: true,
            ..Video::default()
        },
        Some(&ear),
    );
    player.set_volume(50);
    player.open(Path::new("clip.mp4"), ROOM);
    let state = until(&player, |state| state.phase == ClipPhase::Ready);
    assert_eq!(state.sound, ClipSoundState::Heard);
    player.seek(at(10));
    player.play();
    until(&player, |state| state.playing);
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(shown(&player), Some(10), "the device has not started");
    for number in [11, 30, 31] {
        ear.clock.store(nanos(at(number)), Ordering::SeqCst);
        until_shown(&player, u8::try_from(number).unwrap());
    }
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(shown(&player), Some(31), "the sound waits, so do pictures");
    // The sound is shorter than the pictures.
    ear.clock.store(OVER, Ordering::SeqCst);
    until(&player, |state| state.ended);
    assert_eq!(shown(&player), Some(99));
    assert!(!ear.playing.load(Ordering::SeqCst), "the device is closed");
    assert_eq!(*lock(&ear.plays), [nanos(at(10))]);
    assert!((*lock(&ear.volume) - 0.25).abs() < 1e-6);
    player.set_volume(0);
    let deadline = Instant::now() + Duration::from_secs(10);
    while *lock(&ear.volume) > 0.0 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_sound_that_cannot_be_heard_is_said_and_the_pictures_play() {
    let ear = Arc::new(Ear {
        refuses: true,
        ..Ear::default()
    });
    let video = || Video {
        pictures: 10,
        has_audio: true,
        ..Video::default()
    };
    let (with_refusal, _) = player(video(), Some(&ear));
    let (without_sounds, _) = player(video(), None);
    for (player, reason) in [
        (with_refusal, "No listening device was found."),
        (
            without_sounds,
            "Open Record cannot play sound on this system yet.",
        ),
    ] {
        player.open(Path::new("clip.mp4"), ROOM);
        player.play();
        let state = until(&player, |state| state.ended);
        assert_eq!(state.sound, ClipSoundState::Unheard(reason.to_owned()));
    }
}

#[test]
fn a_file_that_cannot_be_read_says_why() {
    let (player, _) = player(
        Video {
            pictures: 10,
            fails_at: Some(5),
            ..Video::default()
        },
        None,
    );
    player.open(Path::new("gone.mp4"), ROOM);
    let state = until(&player, |state| matches!(state.phase, ClipPhase::Failed(_)));
    assert_eq!(
        state.phase,
        ClipPhase::Failed("The file is missing.".into())
    );
    player.open(Path::new("clip.mp4"), ROOM);
    player.play();
    let state = until(&player, |state| matches!(state.phase, ClipPhase::Failed(_)));
    assert_eq!(
        state.phase,
        ClipPhase::Failed("The video is damaged.".into())
    );
    assert!(!state.playing);
    // The commands of a file that failed do nothing.
    player.play();
    player.close();
    assert_eq!(player.state(), ClipState::default());
}

#[test]
fn a_video_without_a_picture_says_so() {
    let (player, _) = player(Video::default(), None);
    player.open(Path::new("clip.mp4"), ROOM);
    let state = until(&player, |state| matches!(state.phase, ClipPhase::Failed(_)));
    assert_eq!(
        state.phase,
        ClipPhase::Failed("This video has no picture.".into())
    );
}

#[test]
fn once_closed_no_thread_holds_the_file() {
    let (player, video) = player(
        Video {
            pictures: 1_000,
            decode: Duration::from_millis(5),
            ..Video::default()
        },
        None,
    );
    for _ in 0..5 {
        player.open(Path::new("clip.mp4"), ROOM);
        player.play();
    }
    until(&player, |state| state.position > at(3));
    // Only the one open now is still held.
    player.wait_closed();
    assert_eq!(video.open.load(Ordering::SeqCst), 1);
    player.close();
    assert_eq!(player.state(), ClipState::default());
    assert!(player.picture().is_none());
    player.wait_closed();
    assert_eq!(video.open.load(Ordering::SeqCst), 0);
    player.close();
    player.wait_closed();
}

#[test]
fn decoding_too_slowly_skips_pictures_and_never_time() {
    let (player, video) = player(
        Video {
            pictures: 100,
            decode: Duration::from_millis(60),
            ..Video::default()
        },
        None,
    );
    player.open(Path::new("clip.mp4"), ROOM);
    until(&player, |state| state.phase == ClipPhase::Ready);
    let started = Instant::now();
    player.play();
    until(&player, |state| state.ended);
    // Every picture would take 6 s; the clip lasts 1 s, and a busy
    // computer adds to it.
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(video.skips.load(Ordering::SeqCst) > 0);
}

#[test]
fn a_new_room_fits_the_picture_shown_again() {
    let (player, _) = player(
        Video {
            pictures: 30,
            ..Video::default()
        },
        None,
    );
    player.open(Path::new("clip.mp4"), (2, 2));
    player.seek(at(7));
    until_shown(&player, 7);
    assert_eq!(player.picture().unwrap().width, 2);
    player.set_room(ROOM);
    let deadline = Instant::now() + Duration::from_secs(10);
    while player.picture().unwrap().width != 8 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(shown(&player), Some(7));
    assert!(!format!("{player:?}").contains("clip"));
}
