//! A network source timed by a manual clock, over a fake reader: no
//! socket is opened.

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use openrecord_media_core::{ColorSpace, PixelFormat};

use super::*;
use crate::ports::program::{VideoFileInfo, VideoFilePicture, VideoFileStream};

const MS: u64 = 1_000_000;

fn shaded(shade: u8) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 2,
        height: 2,
        stride: 8,
        data: Arc::from([shade, 0, 0, 255].repeat(4).into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

/// What each opening of the address gives: pictures, by time in
/// milliseconds and shade, or why it does not open.
type Openings = VecDeque<Result<Vec<(u64, u8)>, String>>;

/// An address whose openings are scripted; the last one, once read, waits
/// until the test ends as a silent server does.
struct Server {
    openings: Mutex<Openings>,
    opened: Mutex<Vec<String>>,
}

struct Playing {
    pictures: VecDeque<(u64, u8)>,
    width: u32,
}

impl NetworkVideoReader for Server {
    fn open(&self, address: &str) -> Result<Box<dyn VideoFileStream>, String> {
        self.opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(address.to_owned());
        let next = self.openings.lock().unwrap().pop_front();
        let pictures = next.unwrap_or_else(|| Err("The server did not answer.".into()))?;
        Ok(Box::new(Playing {
            width: if pictures.is_empty() { 0 } else { 2 },
            pictures: pictures.into(),
        }))
    }
}

impl VideoFileStream for Playing {
    fn info(&self) -> VideoFileInfo {
        VideoFileInfo {
            width: self.width,
            height: 2,
            duration_ns: None,
            has_audio: false,
        }
    }

    fn next_picture(&mut self) -> Result<Option<VideoFilePicture>, String> {
        Ok(self
            .pictures
            .pop_front()
            .map(|(at, shade)| VideoFilePicture {
                at_ns: at * MS,
                duration_ns: None,
                frame: shaded(shade),
            }))
    }

    fn seek(&mut self, _: u64) -> Result<(), String> {
        Err("a live stream cannot be sought".into())
    }
}

struct Rig {
    feed: NetworkFeed,
    server: Arc<Server>,
    now: Timestamp,
}

impl Rig {
    fn new(openings: impl IntoIterator<Item = Result<Vec<(u64, u8)>, String>>) -> Self {
        let server = Arc::new(Server {
            openings: Mutex::new(openings.into_iter().collect()),
            opened: Mutex::default(),
        });
        let reader = Arc::clone(&server) as Arc<dyn NetworkVideoReader>;
        Self {
            feed: NetworkFeed::open("http://a.example/live", &reader),
            server,
            now: Timestamp::from_nanos(0),
        }
    }

    fn at_ms(&mut self, ms: i64) {
        self.now = Timestamp::from_nanos(ms * 1_000_000);
    }

    fn shade(&self) -> Option<u8> {
        self.feed.frame().map(|frame| {
            let VideoFrame::Cpu { data, .. } = frame else {
                panic!("a CPU frame");
            };
            data[0]
        })
    }

    /// Poll until `done`: the helper thread may be slow, never wrong.
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            self.feed.poll(self.now);
            if done(self) {
                return;
            }
            assert!(Instant::now() < deadline, "waited for {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn shows(&mut self, shade: u8) {
        self.until(&format!("shade {shade}"), |rig| rig.shade() == Some(shade));
    }

    /// Polled again and again, it stays at `shade`.
    fn stays(&mut self, shade: u8) {
        for _ in 0..10 {
            std::thread::sleep(Duration::from_millis(2));
            self.feed.poll(self.now);
        }
        assert_eq!(self.shade(), Some(shade));
    }
}

fn live(count: u8, first_ms: u64) -> Vec<(u64, u8)> {
    (0..count)
        .map(|index| (first_ms + u64::from(index) * 100, index + 1))
        .collect()
}

#[test]
fn the_first_picture_shows_as_it_comes_and_the_rest_in_their_own_time() {
    // A stream joined an hour after it started, sent in one burst.
    let mut rig = Rig::new([Ok(live(20, 3_600_000))]);
    assert_eq!(rig.feed.problem(), Some("Connecting to the address."));
    rig.at_ms(5_000);
    rig.shows(1);
    assert_eq!(rig.feed.problem(), None);
    rig.stays(1);
    rig.at_ms(5_099);
    rig.stays(1);
    rig.at_ms(5_100);
    rig.shows(2);
    rig.at_ms(5_450);
    rig.shows(5);
    assert_eq!(
        *rig.server.opened.lock().unwrap(),
        ["http://a.example/live"]
    );
}

#[test]
fn a_stream_that_stalls_goes_on_live_and_one_whose_times_jump_too() {
    let mut pictures = live(2, 0);
    // The third picture comes 2 s late, then its times start over.
    pictures.extend([(200, 10), (300, 11), (0, 20), (100, 21), (900, 22)]);
    let mut rig = Rig::new([Ok(pictures)]);
    rig.shows(1);
    rig.at_ms(100);
    rig.shows(2);
    rig.at_ms(2_200);
    rig.shows(10);
    // The pace moved: the next one is 100 ms later, not 2 s ago.
    rig.stays(10);
    rig.at_ms(2_300);
    rig.shows(20);
    rig.stays(20);
    rig.at_ms(2_400);
    rig.shows(21);
}

#[test]
fn a_stream_that_ends_says_so_and_is_opened_again() {
    let mut rig = Rig::new([Ok(live(2, 0)), Err("No.".into()), Ok(live(2, 0))]);
    rig.shows(1);
    rig.at_ms(100);
    rig.until("its end", |rig| rig.feed.problem().is_some());
    assert_eq!(rig.shade(), None, "no old picture stays on air");
    rig.until("the refusal", |rig| rig.feed.problem() == Some("No."));
    rig.shows(1);
    assert!(rig.server.opened.lock().unwrap().len() >= 3);
}

#[test]
fn a_video_without_a_picture_is_refused() {
    let mut rig = Rig::new([Ok(Vec::new())]);
    rig.until("the refusal", |rig| {
        rig.feed.problem() == Some("This video has no picture.")
    });
}
