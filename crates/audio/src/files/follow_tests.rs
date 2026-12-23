//! Followed sounds read by the follower and played by the pacer, step by
//! step on a manual clock: no thread, no device, no real file.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use openrecord_application::ports::audio::{AudioInputSink, InputPacket, PacketFlags, StreamEnd};
use openrecord_media_core::{ManualMediaClock, Timestamp};

use super::*;
use crate::files::stream::{Pacer, StreamCounters};

/// Media time everything starts at.
const START_NS: i64 = 10_000_000_000;
const MS: i64 = 1_000_000;

/// Files whose left sample is the frame's number and whose right one is
/// the file's, so a packet says exactly what it plays.
#[derive(Default)]
struct Files {
    /// Number and length in frames, by path.
    files: Mutex<HashMap<String, (f32, u64)>>,
    opened: Mutex<Vec<String>>,
}

struct Playing {
    number: f32,
    frames: u64,
    position: u64,
}

impl AudioFileDecoder for Files {
    fn open(&self, path: &Path) -> Result<Box<dyn DecodedAudio>, String> {
        let path = path.to_str().unwrap().to_owned();
        self.opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(path.clone());
        let files = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        let &(number, frames) = files.get(&path).ok_or("This file has no sound.")?;
        Ok(Box::new(Playing {
            number,
            frames,
            position: 0,
        }))
    }
}

impl DecodedAudio for Playing {
    fn read(&mut self, out: &mut [f32]) -> Result<usize, String> {
        let left = usize::try_from(self.frames.saturating_sub(self.position)).unwrap();
        let frames = left.min(out.len() / 2);
        for frame in out[..frames * 2].as_chunks_mut::<2>().0 {
            #[allow(clippy::cast_precision_loss)]
            let number = self.position as f32;
            *frame = [number, self.number];
            self.position += 1;
        }
        Ok(frames)
    }

    fn seek(&mut self, frame: u64) -> Result<(), String> {
        self.position = frame;
        Ok(())
    }
}

/// Every frame played, in order.
#[derive(Debug, Default)]
struct Heard(Arc<Mutex<Vec<[f32; 2]>>>);

impl AudioInputSink for Heard {
    fn on_packet(&mut self, packet: InputPacket<'_>) {
        let mut heard = self.0.lock().unwrap();
        if packet.flags == PacketFlags::SILENT {
            let len = heard.len() + packet.frames as usize;
            heard.resize(len, [0.0; 2]);
        } else {
            heard.extend_from_slice(packet.samples.as_chunks::<2>().0);
        }
    }

    fn on_stream_end(&mut self, _end: StreamEnd) {}
}

struct Rig {
    clock: Arc<ManualMediaClock>,
    timeline: Arc<SoundTimeline>,
    files: Arc<Files>,
    follower: Follower,
    pacer: Pacer,
    shared: Arc<Shared>,
    counters: Arc<StreamCounters>,
    heard: Arc<Mutex<Vec<[f32; 2]>>>,
}

fn cue(path: &str, origin_ms: i64, from_ms: i64) -> SoundCue {
    SoundCue {
        path: path.to_owned(),
        origin_ns: START_NS + origin_ms * MS,
        from_ns: START_NS + from_ms * MS,
    }
}

impl Rig {
    /// File "a" lasts one second, "b" 100 ms.
    fn new() -> Self {
        let clock = Arc::new(ManualMediaClock::new());
        clock.set(Timestamp::from_nanos(START_NS)).unwrap();
        let timeline = Arc::new(SoundTimeline::default());
        let files = Arc::new(Files {
            files: Mutex::new(
                [
                    ("a".to_owned(), (1.0, 48_000)),
                    ("b".to_owned(), (2.0, 4_800)),
                ]
                .into(),
            ),
            opened: Mutex::default(),
        });
        let (follower, rings) = Follower::new(
            Arc::clone(&timeline),
            Some(Arc::clone(&files) as Arc<dyn AudioFileDecoder>),
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        );
        let shared = Arc::new(Shared::default());
        let counters = Arc::new(StreamCounters::default());
        let heard = Heard::default();
        let frames = Arc::clone(&heard.0);
        let pacer = Pacer::new(
            Arc::clone(&shared),
            rings,
            Arc::clone(&counters),
            DECODED_CHANNELS,
            DECODED_RATE,
            START_NS,
            Box::new(heard),
        );
        Self {
            clock,
            timeline,
            files,
            follower,
            pacer,
            shared,
            counters,
            heard: frames,
        }
    }

    /// Let `ms` milliseconds pass, ten at a time.
    fn run(&mut self, ms: i64) {
        for _ in 0..ms / 10 {
            while self.follower.step(&self.shared) {}
            self.clock.advance(Duration::from_millis(10));
            let now = now_ns(self.clock.as_ref());
            self.pacer.deliver_due(now, false);
        }
    }

    /// The frame played at `ms` milliseconds.
    fn at(&self, ms: usize) -> [f32; 2] {
        self.heard.lock().unwrap()[ms * 48]
    }

    fn late(&self) -> u64 {
        self.counters.underrun_frames.load(Ordering::Relaxed)
    }
}

#[test]
fn the_sound_plays_at_the_instant_its_timeline_says() {
    let mut rig = Rig::new();
    // The file's start is due 25 ms from now.
    rig.timeline.set(vec![cue("a", 25, 25)]);
    rig.run(300);
    assert_eq!(rig.at(24), [0.0, 0.0]);
    let heard = rig.heard.lock().unwrap().clone();
    assert_eq!(heard[25 * 48 - 1], [0.0, 0.0]);
    for (frame, expected) in heard[25 * 48..].iter().zip(0_u16..) {
        assert_eq!(*frame, [f32::from(expected), 1.0]);
    }
    drop(heard);
    assert_eq!(rig.late(), 0);
}

#[test]
fn a_sound_already_playing_is_joined_where_its_picture_is() {
    let mut rig = Rig::new();
    rig.run(50);
    // The picture has been playing for half a second.
    rig.timeline.set(vec![cue("a", 50 - 500, 50 - 500)]);
    rig.run(100);
    assert_eq!(rig.at(49), [0.0, 0.0]);
    assert_eq!(rig.at(50), [24_000.0, 1.0]);
    assert_eq!(rig.at(149), [24_000.0 + 99.0 * 48.0, 1.0]);
}

#[test]
fn a_loop_or_the_next_file_starts_on_its_frame_without_a_gap() {
    let mut rig = Rig::new();
    // "a" for 100 ms, "b" from there, then "a" again after b's end.
    rig.timeline.set(vec![cue("a", 0, 0)]);
    rig.run(50);
    rig.timeline
        .set(vec![cue("a", 0, 0), cue("b", 100, 100), cue("a", 220, 220)]);
    rig.run(250);
    assert_eq!(rig.at(99), [99.0 * 48.0, 1.0]);
    assert_eq!(rig.at(100), [0.0, 2.0]);
    assert_eq!(rig.at(199), [99.0 * 48.0, 2.0]);
    assert_eq!(rig.at(200), [0.0, 0.0], "after the end of b");
    assert_eq!(rig.at(220), [0.0, 1.0]);
    assert_eq!(rig.late(), 0);
}

#[test]
fn a_loop_told_after_the_file_was_read_to_its_end_drops_nothing() {
    let mut rig = Rig::new();
    rig.timeline.set(vec![cue("b", 0, 0)]);
    rig.run(50);
    // The whole file is in the rings, and the silence after it was
    // passed over.
    rig.timeline.set(vec![cue("b", 0, 0), cue("b", 100, 100)]);
    rig.run(100);
    assert_eq!(rig.shared.epoch.load(Ordering::Relaxed), 0);
    assert_eq!(rig.at(99), [99.0 * 48.0, 2.0]);
    assert_eq!(rig.at(100), [0.0, 2.0]);
    assert_eq!(rig.at(149), [49.0 * 48.0, 2.0]);
}

#[test]
fn a_loop_of_the_same_file_does_not_open_it_again() {
    let mut rig = Rig::new();
    rig.timeline
        .set(vec![cue("b", 0, 0), cue("b", 80, 80), cue("b", 160, 160)]);
    rig.run(300);
    assert_eq!(rig.at(79), [79.0 * 48.0, 2.0]);
    assert_eq!(rig.at(80), [0.0, 2.0], "cut where the picture loops");
    assert_eq!(rig.at(160), [0.0, 2.0]);
    assert_eq!(*rig.files.opened.lock().unwrap(), ["b"]);
}

#[test]
fn a_pause_silences_what_was_read_ahead_and_play_goes_on_from_there() {
    let mut rig = Rig::new();
    rig.timeline.set(vec![cue("a", 0, 0)]);
    rig.run(100);
    rig.timeline.set(Vec::new());
    rig.run(100);
    assert_eq!(rig.at(99), [99.0 * 48.0, 1.0]);
    assert_eq!(rig.at(100), [0.0, 0.0]);
    assert_eq!(rig.at(199), [0.0, 0.0]);
    // Played again: 100 ms of the file were heard, 100 ms were not.
    rig.timeline.set(vec![cue("a", 100, 200)]);
    rig.run(50);
    assert_eq!(rig.at(200), [4_800.0, 1.0]);
}

#[test]
fn a_file_that_cannot_be_heard_is_silent_until_the_next_one() {
    let mut rig = Rig::new();
    rig.timeline
        .set(vec![cue("no sound", 0, 0), cue("a", 60, 60)]);
    rig.run(100);
    assert_eq!(rig.at(30), [0.0, 0.0]);
    assert_eq!(rig.at(60), [0.0, 1.0]);
    assert_eq!(rig.late(), 0);
    assert_eq!(
        *rig.files.opened.lock().unwrap(),
        ["no sound", "a"],
        "tried once"
    );
}

#[test]
fn a_file_replaced_while_nothing_shows_it_is_heard_when_shown_again() {
    let mut rig = Rig::new();
    rig.timeline.show(true);
    rig.timeline.set(vec![cue("new", 0, 0), cue("a", 20, 20)]);
    rig.run(50);
    // Paused, the file is kept.
    rig.timeline.set(Vec::new());
    rig.run(20);
    assert!(rig.follower.open.is_some());
    rig.timeline.set(vec![cue("new", 70, 70)]);
    rig.run(20);
    // Hidden, no file is held, so another program can write it.
    rig.timeline.show(false);
    rig.timeline.set(Vec::new());
    rig.run(10);
    assert!(rig.follower.open.is_none());
    let sound = ("new".to_owned(), (3.0, 48_000));
    rig.files.files.lock().unwrap().extend([sound]);
    rig.timeline.show(true);
    rig.timeline.set(vec![cue("new", 100, 100)]);
    rig.run(50);
    assert_eq!(rig.at(110), [480.0, 3.0]);
    assert_eq!(
        *rig.files.opened.lock().unwrap(),
        ["new", "a", "new", "new"]
    );
}

#[test]
fn a_list_edited_while_its_file_plays_drops_nothing_of_it() {
    let mut rig = Rig::new();
    rig.timeline.set(vec![cue("a", 0, 0)]);
    rig.run(50);
    // The same file from the same start, told again from now on.
    rig.timeline
        .set(vec![cue("a", 0, 50), cue("b", 1_000, 1_000)]);
    rig.run(50);
    assert_eq!(rig.shared.epoch.load(Ordering::Relaxed), 0);
    assert_eq!(rig.at(60), [60.0 * 48.0, 1.0]);
}

#[test]
fn a_clock_that_jumps_goes_on_with_the_frame_due_then() {
    let mut rig = Rig::new();
    rig.timeline.set(vec![cue("a", 0, 0)]);
    rig.run(50);
    // The computer slept for 700 ms.
    rig.clock.advance(Duration::from_millis(700));
    while rig.follower.step(&rig.shared) {}
    let now = now_ns(rig.clock.as_ref());
    rig.pacer.rebase(now);
    rig.pacer.deliver_due(now, false);
    let last = *rig.heard.lock().unwrap().last().unwrap();
    assert_eq!(last, [0.0, 0.0], "nothing older than the present is read");
    rig.run(50);
    let last = *rig.heard.lock().unwrap().last().unwrap();
    assert_eq!(last, [800.0 * 48.0 - 1.0, 1.0]);
}

#[test]
fn a_file_that_is_not_heard_says_why_until_one_is() {
    use openrecord_application::ports::audio_engine::{SoundProblem, SoundTrouble, SourceKey};

    let mut rig = Rig::new();
    let problems = Arc::new(Problems::default());
    let key = SourceKey(4);
    let trouble = |path: &str, problem| {
        Some(SoundTrouble {
            path: path.to_owned(),
            problem,
        })
    };
    rig.follower.problems = Some((key, Arc::clone(&problems)));
    rig.timeline.set(vec![cue("silent.mp4", 0, 0)]);
    rig.run(20);
    assert_eq!(
        problems.of(key),
        trouble("silent.mp4", SoundProblem::NoSound)
    );
    rig.timeline.set(vec![cue("a", 0, 20)]);
    rig.run(20);
    assert_eq!(problems.of(key), None, "the next file is heard");
    // Without a decoder, no file is.
    rig.follower.decoder = None;
    rig.timeline.set(vec![cue("b", 0, 40)]);
    rig.run(20);
    assert_eq!(problems.of(key), trouble("b", SoundProblem::Format));
    problems.retain(|kept| kept != key);
    assert_eq!(problems.of(key), None);
}
