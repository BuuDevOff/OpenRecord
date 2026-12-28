//! Which pictures an edit encodes, and what it reads of a video.

use std::io::Cursor;

use super::*;
use crate::remux::tests::av1_file;

/// The exact cut of a video whose samples are shown at `in_file`, one tick
/// each, with keyframes at `keys`: the runs encoded, then what is copied.
fn cut(in_file: &[i64], keys: &[usize], part: Range) -> Option<(Vec<Range>, Range)> {
    let sync: Vec<bool> = (0..in_file.len()).map(|at| keys.contains(&at)).collect();
    let exact = exact(in_file, &sync, part.0, part.1)?;
    let runs = exact.stretches.iter().map(|run| (run.start, run.end));
    Some((runs.collect(), exact.copied))
}

#[test]
fn only_the_pictures_before_the_next_keyframe_are_encoded() {
    let plain: Vec<i64> = (0..40).collect();
    let cut = |part| cut(&plain, &[0, 10, 20, 30], part);
    assert_eq!(cut((13, 35)), Some((vec![(13, 20)], (20, 35))));
    assert_eq!(cut((10, 35)), Some((vec![], (10, 35))), "a keyframe");
    assert_eq!(cut((13, 17)), Some((vec![(13, 17)], (0, 0))));
    assert_eq!(cut((13, 20)), Some((vec![(13, 20)], (0, 0))));
    // One picture before a keyframe: on to the next one.
    assert_eq!(cut((19, 35)), Some((vec![(19, 30)], (30, 35))));
    assert_eq!(cut((39, 40)), Some((vec![(39, 40)], (0, 0))));
    let late = super::tests::cut(&plain, &[5], (3, 9));
    assert_eq!(late, None, "nothing decodes the first");
}

#[test]
fn an_end_among_pictures_decoded_early_is_encoded_too() {
    // I P B B, groups of eight: the P before the pictures it shows after.
    let group = [0, 3, 1, 2, 6, 4, 5, 7];
    let in_file: Vec<i64> = (0..4)
        .flat_map(|g| group.iter().map(move |at| g * 8 + at))
        .collect();
    let cut = |part| cut(&in_file, &[0, 8, 16, 24], part);
    let whole = Some((vec![(5, 8)], (8, 28)));
    assert_eq!(cut((5, 28)), whole, "the last four stand alone");
    assert_eq!(cut((5, 26)), Some((vec![(5, 8), (24, 26)], (8, 24))));
}

#[test]
fn a_keyframe_with_pictures_shown_around_it_starts_nothing() {
    // The keyframe at 3 is followed by two pictures shown before it.
    let in_file = [0, 1, 2, 5, 3, 4, 6, 7, 8, 9];
    let found = cut(&in_file, &[0, 3, 7], (1, 10));
    assert_eq!(found, Some((vec![(1, 7)], (7, 10))), "the next whole one");
}

#[test]
fn the_video_is_described_and_its_rate_is_a_known_one() {
    let file = av1_file();
    let part = (Duration::ZERO, Duration::from_secs(1));
    let plan = plan_edit(&mut Cursor::new(&file), part, Edit::Whole).unwrap();
    assert_eq!(plan.video.codec, Some(VideoCodec::Av1));
    assert_eq!((plan.video.width, plan.video.height), (320, 180));
    assert_eq!(plan.video.frame_rate, FrameRate::FPS_30);
    assert_eq!(
        plan.video.color_space,
        openrecord_media_core::ColorSpace::BT709_SDR
    );
    assert!(plan.record.as_ref().is_some_and(|record| record.len() > 4));
    assert_eq!(plan.stretches()[0].len(), 30);

    let of = |timescale: u32, durations: &[u32]| {
        let mut parts = read_parts(&mut Cursor::new(&file)).unwrap();
        let track = &mut parts.movie.tracks[0];
        track.timescale = timescale;
        let sample = track.samples[0];
        track.samples = durations
            .iter()
            .map(|duration| Sample {
                duration: *duration,
                ..sample
            })
            .collect();
        frame_rate(track)
    };
    assert_eq!(of(90_000, &[1_501, 1_502, 1_501]), rate(60_000, 1_001));
    assert_eq!(of(90_000, &[1_500, 1_500, 9_000]), rate(60, 1));
    assert_eq!(of(60_000, &[1_001, 1_001]), rate(60_000, 1_001));
    assert_eq!(
        of(90_000, &[6_000, 6_000]),
        rate(15, 1),
        "none of the usual"
    );
}

#[test]
fn two_files_are_read_as_one() {
    let mut joined = Joined::new(Cursor::new(b"abc"), Cursor::new(b"defg")).unwrap();
    assert_eq!(joined.seek(SeekFrom::End(0)).unwrap(), 7);
    let mut read = |at: u64, len: usize| {
        joined.seek(SeekFrom::Start(at)).unwrap();
        let mut out = vec![0; len];
        joined.read_exact(&mut out).unwrap();
        String::from_utf8(out).unwrap()
    };
    assert_eq!(read(0, 7), "abcdefg");
    assert_eq!(read(4, 2), "ef");
    assert_eq!(read(1, 4), "bcde");
}
