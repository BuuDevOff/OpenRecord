//! A span of a real store written through a recording muxer: it starts at
//! a keyframe at zero, holds exactly the span, and stays in the store
//! until it is written.

use std::sync::{Arc, Mutex};

use openrecord_domain::stream::delay::StreamDelay;

use super::*;
use crate::ports::muxing::{Checkpoint, ContainerWriter, TrackIndex};
use crate::services::delay_multistream::test_support::{content, Format, Program};
use crate::services::packet_store::StoreSettings;

/// What a muxer was given.
#[derive(Debug, Default)]
struct Written {
    tracks: usize,
    /// Track, the packet's own number, decoding time in ns.
    packets: Vec<(TrackIndex, i64, i64)>,
    finished: bool,
}

#[derive(Debug, Clone, Default)]
struct RecordingMuxer(Arc<Mutex<Written>>);

impl MuxingPort for RecordingMuxer {
    fn supported_containers(&self) -> Vec<Container> {
        vec![Container::Mkv]
    }

    fn open(
        &self,
        _container: Container,
        tracks: Vec<TrackConfig>,
        _sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        self.0.lock().unwrap().tracks = tracks.len();
        Ok(Box::new(self.clone()))
    }
}

impl ContainerWriter for RecordingMuxer {
    fn write_packet(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        let (_, number) = content(packet);
        let at = packet.dts.as_nanos().unwrap();
        self.0.lock().unwrap().packets.push((track, number, at));
        Ok(())
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        self.0.lock().unwrap().finished = true;
        Ok(MuxSummary::default())
    }

    fn checkpoint(&self) -> Checkpoint {
        Checkpoint::default()
    }

    fn sync(&mut self) -> Result<(), MuxError> {
        Ok(())
    }
}

const GOP: i64 = 30;

fn program(seconds: i64) -> Program {
    let format = Format {
        audio_tracks: 2,
        ..Format::DEFAULT
    };
    let mut program = Program::new(format, 16 * 1024 * 1024, StoreSettings::default());
    for _ in 0..seconds * GOP {
        program.step();
    }
    program
}

fn position_of(program: &Program, frame: i64) -> u64 {
    program
        .store
        .keyframe_at_or_before(Timestamp::from_nanos(program.video_capture(frame)), None)
        .expect("a keyframe")
        .position
}

fn sink() -> MuxSink {
    Box::new(Vec::new())
}

fn video(written: &Written) -> Vec<i64> {
    written
        .packets
        .iter()
        .filter(|(track, _, _)| *track == 0)
        .map(|(_, number, _)| *number)
        .collect()
}

#[test]
fn a_skipped_span_is_written_from_its_keyframe_with_the_stream_s_tracks_alone() {
    let mut program = program(0);
    let cursor = program
        .store
        .open_cursor(StreamDelay::MAX)
        .expect("a cursor");
    for _ in 0..10 * GOP {
        program.step();
    }
    let (from, to) = (
        position_of(&program, 2 * GOP),
        position_of(&program, 5 * GOP),
    );
    // The span began in the middle of a group: its keyframe comes along.
    let span = ClipSpan::new(cursor, from + 1, ClipEnd::Position(to), Some(1));
    // The program goes on for a minute before anyone writes it.
    for _ in 0..60 * GOP {
        program.step();
    }
    let clip = span.clip().expect("held");
    assert_eq!(clip.tracks().len(), 2, "the video and the stream's audio");
    assert_eq!(clip.estimate(), to - from);
    let muxer = RecordingMuxer::default();
    let (_, played) = clip.write(&muxer, Container::Mkv, sink()).expect("written");
    let written = muxer.0.lock().unwrap();
    assert!(written.finished);
    assert_eq!(written.tracks, 2);
    assert_eq!(video(&written), (2 * GOP..5 * GOP).collect::<Vec<_>>());
    assert_eq!(written.packets[0].2, 0, "it starts at zero");
    assert!(written
        .packets
        .iter()
        .all(|(track, _, at)| *track < 2 && *at >= 0));
    assert!(written.packets.iter().any(|(track, _, _)| *track == 1));
    assert_eq!(played.as_millis(), 3_000);
}

#[test]
fn what_is_left_is_written_to_the_last_frame_captured_before_the_stop() {
    let program = program(6);
    let cursor = program
        .store
        .open_cursor(StreamDelay::MAX)
        .expect("a cursor");
    let from = position_of(&program, 3 * GOP);
    let until = program.video_capture(5 * GOP);
    let span = ClipSpan::new(cursor, from, ClipEnd::Captured(until), None);
    let muxer = RecordingMuxer::default();
    span.clip()
        .expect("held")
        .write(&muxer, Container::Mkv, sink())
        .expect("written");
    let written = muxer.0.lock().unwrap();
    assert_eq!(written.tracks, 3);
    assert_eq!(video(&written), (3 * GOP..=5 * GOP).collect::<Vec<_>>());
}

#[test]
fn video_after_a_gap_waits_for_a_keyframe_and_a_new_encoder_session_ends_the_clip() {
    let mut program = program(2);
    let cursor = program
        .store
        .open_cursor(StreamDelay::MAX)
        .expect("a cursor");
    for _ in 0..10 {
        program.step();
    }
    program
        .writer
        .append_gap(3, Timestamp::from_nanos(program.now(program.video)))
        .expect("a gap");
    program.video += 3;
    while program.video < 4 * GOP {
        program.step();
    }
    program.epoch = program
        .writer
        .begin_epoch(program.format.tracks())
        .expect("epoch");
    for _ in 0..GOP {
        program.step();
    }
    let from = position_of(&program, 2 * GOP);
    let span = ClipSpan::new(cursor, from, ClipEnd::Captured(i64::MAX), None);
    let muxer = RecordingMuxer::default();
    span.clip()
        .expect("held")
        .write(&muxer, Container::Mkv, sink())
        .expect("written");
    let expected: Vec<i64> = (2 * GOP..2 * GOP + 10).chain(3 * GOP..4 * GOP).collect();
    assert_eq!(video(&muxer.0.lock().unwrap()), expected);
}

#[test]
fn a_span_the_store_let_go_of_is_empty() {
    let program = program(2);
    let newest = program.store.stats().newest;
    let cursor = program
        .store
        .open_cursor(StreamDelay::OFF)
        .expect("a cursor");
    let from = position_of(&program, 0);
    let span = ClipSpan::new(cursor, from, ClipEnd::Position(from), None);
    assert!(matches!(span.clip(), Err(ClipError::Empty)));
    assert!(newest > 0);
}
