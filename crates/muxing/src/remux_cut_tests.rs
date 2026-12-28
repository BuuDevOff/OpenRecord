//! Cuts of the same packets in every container a recording has: the part
//! starts at a keyframe, holds the samples of that time and nothing else,
//! and the sound stays with the picture.

use std::io::Cursor;

use openrecord_application::ports::encoding::{EncodedPacket, VideoCodec};
use openrecord_application::ports::muxing::TrackConfig;

use super::super::tests::{
    audio, audio_packet, av1, av1_file, fragmented, read, sorted, top, ReadFile,
};
use super::super::tests_matroska::av1_matroska_file;
use super::super::{finish_file, write_defragmented, FinishFile};
use super::*;
use crate::fmp4::tests::{length_prefixed, nal_packet, nal_track};
use crate::ClassicFlavor;

struct Memory(Cursor<Vec<u8>>);

impl Read for Memory {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buf)
    }
}

impl std::io::Write for Memory {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Seek for Memory {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.0.seek(to)
    }
}

impl FinishFile for Memory {
    fn sync(&mut self) -> std::io::Result<()> {
        Ok(())
    }
    fn truncate(&mut self, len: u64) -> std::io::Result<()> {
        self.0.get_mut().truncate(usize::try_from(len).unwrap());
        Ok(())
    }
}

/// `fragmented` finished in place, as recordings and clips are.
fn finished(fragmented: Vec<u8>, flavor: ClassicFlavor) -> Vec<u8> {
    let mut file = Memory(Cursor::new(fragmented));
    finish_file(&mut file, flavor).unwrap();
    file.0.into_inner()
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn cut(file: &[u8], start: u64, end: u64) -> (ReadFile, CutParts, Vec<u8>) {
    let plan = plan_cut(&mut Cursor::new(file), ms(start), ms(end)).unwrap();
    let mut out = Vec::new();
    write_defragmented(&plan.file, &mut Cursor::new(file), &mut out, &|| false).unwrap();
    assert_eq!(plan.file.output_len(), out.len() as u64);
    (read(&out), plan, out)
}

/// Three seconds at 30 pictures a second, a keyframe each second, and
/// sound.
#[test]
fn a_part_starts_at_the_keyframe_before_and_holds_its_sound() {
    let whole = av1_file();
    let source = read(&finished(whole.clone(), ClassicFlavor::Mp4));
    let files = [
        whole.clone(),
        finished(whole, ClassicFlavor::Mp4),
        av1_matroska_file(),
    ];
    for (which, file) in files.iter().enumerate() {
        let (found, plan, _) = cut(file, 1_400, 2_300);
        assert_eq!(plan.start, ms(1_000), "file {which}");
        assert_eq!(plan.end, ms(2_300), "file {which}");
        assert!(!plan.quicktime);
        let video = &found.tracks[0];
        // Matroska keeps no frame duration: the ticks are others there.
        let pictures = |samples: &[(Vec<u8>, u32, i32, bool)]| {
            let kept = samples.iter().map(|one| (one.0.clone(), one.2, one.3));
            kept.collect::<Vec<_>>()
        };
        assert_eq!(
            pictures(&video.samples),
            pictures(&source.tracks[0].samples[30..69])
        );
        assert!(video.samples[0].3);
        assert_eq!(video.edits, []);
        // The sound heard at 1 s is in the packet that holds 1 s after the
        // priming, and an AAC decoder needs the one before.
        let sound = &found.tracks[1];
        let first = (48_000 + 1_024) / 1_024 - 1;
        let packets: Vec<_> = sound.samples.iter().map(|sample| &sample.0).collect();
        let expected: Vec<_> = source.tracks[1].samples[first..]
            .iter()
            .take(packets.len())
            .map(|sample| &sample.0)
            .collect();
        assert_eq!(packets, expected, "file {which}");
        let hidden = 48_000 + 1_024 - i64::try_from(first).unwrap() * 1_024;
        assert_eq!(sound.edits.len(), 1);
        assert_eq!(sound.edits[0].1, hidden, "file {which}");
        let heard = i64::try_from(sound.media_duration).unwrap() - hidden;
        assert!((62_400..62_400 + 1_024).contains(&heard), "{heard}");
    }
}

#[test]
fn the_start_shown_on_screen_is_the_keyframe_it_is_nearest() {
    let file = av1_file();
    assert_eq!(cut(&file, 1_990, 2_500).1.start, ms(2_000));
    assert_eq!(cut(&file, 1_900, 2_500).1.start, ms(1_000));
    // Past the end: all there is.
    let (all, plan, _) = cut(&file, 0, 60_000);
    assert_eq!((plan.start, plan.end), (ms(0), ms(3_000)));
    assert_eq!(all, read(&finished(file, ClassicFlavor::Mp4)));
}

#[test]
fn nothing_between_two_times_is_refused() {
    let file = av1_file();
    for (start, end) in [(1_000, 1_000), (1_500, 900)] {
        assert!(matches!(
            plan_cut(&mut Cursor::new(&file), ms(start), ms(end)),
            Err(DefragmentError::Unsupported(_))
        ));
    }
    for len in [0, 3, 40, file.len() - 5] {
        assert!(plan_cut(&mut Cursor::new(&file[..len]), ms(0), ms(900)).is_err());
    }
}

/// Two groups of seven pictures decoded 0 3 1 2 6 4 5.
fn with_b_frames() -> Vec<u8> {
    let order = [0, 3, 1, 2, 6, 4, 5];
    let mut packets: Vec<(usize, EncodedPacket)> = (0..2)
        .flat_map(|group| order.map(|display| (group, display)))
        .zip(0..)
        .map(|((group, display), decode)| {
            let (annex_b, _) = nal_packet(
                VideoCodec::H264,
                group * 7 + display,
                decode - 2,
                display == 0,
            );
            (0, length_prefixed(&annex_b))
        })
        .collect();
    packets.extend((0..24).map(|k| (1, audio_packet(1, -3_200, 1_024, k))));
    let tracks = [
        TrackConfig::Video(nal_track(VideoCodec::H264)),
        audio(1_024),
    ];
    fragmented(&tracks, &sorted(packets))
}

#[test]
fn pictures_decoded_early_come_with_those_shown_before_them() {
    let whole = with_b_frames();
    for file in [whole.clone(), finished(whole, ClassicFlavor::Mp4)] {
        let source = cut(&file, 0, 10_000).0;
        let video = &source.tracks[0];
        let rate = u64::from(video.timescale);
        let frame = u64::from(video.samples[0].1) * 1_000 / rate;
        // From the second group, up to its picture 4: 6 is decoded before
        // it, so 5 comes too.
        let (found, plan, _) = cut(&file, frame * 7 + 2, frame * 12 + frame / 2);
        assert_eq!(found.tracks[0].samples, video.samples[7..14]);
        assert_eq!(found.tracks[0].edits.len(), 1, "it hides the reordering");
        assert_eq!(found.tracks[0].edits[0].1, i64::from(video.samples[7].2));
        assert!(plan.end > plan.start + ms(frame * 6));
        // Up to its picture 1: 3 is decoded before it, so 2 comes too.
        let (found, ..) = cut(&file, frame * 7 + 2, frame * 8 + frame / 2);
        assert_eq!(found.tracks[0].samples, video.samples[7..11]);
    }
}

#[test]
fn a_part_of_a_quicktime_file_is_one() {
    let file = finished(av1_file(), ClassicFlavor::QuickTime);
    let (found, plan, out) = cut(&file, 1_000, 2_000);
    assert!(plan.quicktime);
    assert_eq!(&top(&out)[0].1[..4], b"qt  ");
    let descriptions = |file: &[u8]| {
        let read = read(file);
        read.tracks.into_iter().map(|t| t.stsd).collect::<Vec<_>>()
    };
    assert_eq!(descriptions(&out), descriptions(&file));
    assert_eq!(found.tracks[0].samples.len(), 30);
}

#[test]
fn a_sound_that_starts_after_the_part_is_late_or_left_empty() {
    let mut packets: Vec<(usize, EncodedPacket)> = (0..90)
        .map(|i| (0, crate::fmp4::tests::packet(i, i % 30 == 0)))
        .collect();
    // Sound from 1.5 s.
    packets.extend((0..70).map(|k| (1, audio_packet(1, 72_000, 0, k))));
    let whole = fragmented(&[av1(), audio(0)], &sorted(packets));
    for file in [whole.clone(), finished(whole, ClassicFlavor::Mp4)] {
        let (late, ..) = cut(&file, 1_000, 2_000);
        assert_eq!(late.tracks[1].edits[0], (500, -1));
        let (empty, ..) = cut(&file, 0, 900);
        assert_eq!(empty.tracks[1].samples.len(), 0);
        assert_eq!(empty.tracks[1].media_duration, 0);
    }
}

#[test]
fn damaged_tables_are_refused_without_a_panic() {
    let file = finished(av1_file(), ClassicFlavor::Mp4);
    let moov = top(&file)
        .iter()
        .find(|(kind, _)| kind == b"moov")
        .unwrap()
        .1;
    let at = file.len() - moov.len();
    for index in at..file.len() {
        for value in [0x00, 0x7F, 0xFF] {
            let mut damaged = file.clone();
            damaged[index] = value;
            let mut input = Cursor::new(&damaged[..]);
            if let Ok(plan) = plan_cut(&mut input, ms(500), ms(1_500)) {
                let _ = write_defragmented(&plan.file, &mut input, &mut Vec::new(), &|| false);
            }
        }
    }
}
