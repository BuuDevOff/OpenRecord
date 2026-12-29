//! The finish in place against the classic writer: the same packets
//! written as a fragmented MP4 and finished, and written directly by
//! [`ClassicMp4Writer`] in the same flavor, must give the same tracks
//! (sample descriptions, every sample's bytes, duration, composition
//! offset and sync flag, the edit lists and the durations), with every
//! sample left where the fragmented writer put it. A finish cut short at
//! any of its steps is finished by the next call into the same bytes.

use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};
use std::time::Duration;

use openrecord_application::ports::encoding::{EncodedPacket, VideoCodec};
use openrecord_application::ports::muxing::{ContainerWriter, TrackConfig};

use super::*;
use crate::fmp4::tests::{length_prefixed, nal_packet, nal_track, packet};
use crate::remux::tests::{
    audio, audio_packet, audio_track, av1, fragmented, one, read, sorted, top,
};
use crate::{ClassicMp4Writer, Fmp4Writer};

/// A file in memory, on a volume of `room` bytes when it has one.
#[derive(Debug, Default)]
struct Memory {
    data: Cursor<Vec<u8>>,
    syncs: usize,
    room: Option<u64>,
}

impl Memory {
    fn new(data: Vec<u8>) -> Self {
        Self {
            data: Cursor::new(data),
            syncs: 0,
            room: None,
        }
    }

    fn contents(&self) -> &[u8] {
        self.data.get_ref()
    }
}

impl Read for Memory {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.data.read(buf)
    }
}

impl Write for Memory {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let at = self.data.position();
        match self.room {
            Some(room) if at + buf.len() as u64 > room => {
                let fits = usize::try_from(room.saturating_sub(at)).unwrap();
                if fits == 0 {
                    return Err(io::ErrorKind::StorageFull.into());
                }
                self.data.write(&buf[..fits])
            }
            _ => self.data.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Memory {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.data.seek(pos)
    }
}

impl FinishFile for Memory {
    fn sync(&mut self) -> io::Result<()> {
        self.syncs += 1;
        Ok(())
    }

    fn truncate(&mut self, len: u64) -> io::Result<()> {
        self.data.get_mut().truncate(usize::try_from(len).unwrap());
        Ok(())
    }
}

fn classic(
    flavor: ClassicFlavor,
    tracks: &[TrackConfig],
    packets: &[(usize, EncodedPacket)],
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut writer =
        ClassicMp4Writer::new(&mut out, flavor, tracks.to_vec(), Duration::from_secs(1)).unwrap();
    for (track, packet) in packets {
        writer.write_packet(*track, packet).unwrap();
    }
    writer.finish().unwrap();
    drop(writer);
    out
}

fn finished(fragmented: &[u8], flavor: ClassicFlavor) -> (Vec<u8>, Finished) {
    let mut file = Memory::new(fragmented.to_vec());
    let done = finish_file(&mut file, flavor).unwrap();
    assert_eq!(done.len, file.contents().len() as u64);
    assert!(!done.already);
    assert_eq!(file.syncs, 2, "after the moov, and after the head");
    (file.data.into_inner(), done)
}

/// A handler's type and name, in either form.
fn handler(hdlr: &[u8]) -> ([u8; 4], [u8; 4], String) {
    let component: [u8; 4] = hdlr[4..8].try_into().unwrap();
    let kind: [u8; 4] = hdlr[8..12].try_into().unwrap();
    let name = if component == [0; 4] {
        let name = &hdlr[24..];
        String::from_utf8_lossy(name.split(|byte| *byte == 0).next().unwrap()).into_owned()
    } else {
        let len = usize::from(hdlr[24]);
        String::from_utf8_lossy(&hdlr[25..25 + len]).into_owned()
    };
    (component, kind, name)
}

/// The handlers of every track: the media handler, then the data
/// handler of `minf` when there is one.
fn handlers(file: &[u8]) -> Vec<Vec<([u8; 4], [u8; 4])>> {
    let moov = top(file)
        .into_iter()
        .find(|(kind, _)| kind == b"moov")
        .unwrap()
        .1;
    children(moov)
        .unwrap()
        .into_iter()
        .filter(|child| &child.kind == b"trak")
        .map(|trak| {
            let mdia = one(trak.payload, *b"mdia");
            let minf = one(mdia, *b"minf");
            let mut found = vec![handler(one(mdia, *b"hdlr"))];
            if let Some(data) = children(minf)
                .unwrap()
                .into_iter()
                .find(|child| &child.kind == b"hdlr")
            {
                found.push(handler(data.payload));
            }
            found.into_iter().map(|(c, k, _)| (c, k)).collect()
        })
        .collect()
}

/// Finish the fragmented file of `tracks` and `packets` as `flavor` and
/// check it against the classic writer's; returns the finished file.
fn assert_finishes_as_classic(
    flavor: ClassicFlavor,
    tracks: &[TrackConfig],
    packets: &[(usize, EncodedPacket)],
    fragmented: &[u8],
) -> Vec<u8> {
    let (out, done) = finished(fragmented, flavor);
    let kinds: Vec<[u8; 4]> = top(&out).into_iter().map(|(kind, _)| kind).collect();
    assert_eq!(kinds, [*b"ftyp", *b"mdat", *b"moov"], "{flavor:?}");
    assert_eq!(
        done.movie_at,
        fragmented.len() as u64,
        "the moov is appended"
    );
    // Every byte before the moov is the recording's, but the mdat header
    // over the old moov's head and the brands.
    let ftyp_len = 8 + top(fragmented)[0].1.len();
    assert_eq!(
        &out[ftyp_len + 16..fragmented.len()],
        &fragmented[ftyp_len + 16..]
    );

    let expected_file = classic(flavor, tracks, packets);
    let expected = read(&expected_file);
    let found = read(&out);
    assert_eq!(found.tracks.len(), tracks.len());
    for (index, (found, expected)) in found.tracks.iter().zip(&expected.tracks).enumerate() {
        assert_eq!(
            found.stsd, expected.stsd,
            "{flavor:?} track {index}: sample description"
        );
        assert_eq!(found.samples, expected.samples, "{flavor:?} track {index}");
        assert_eq!(
            (found.timescale, found.media_duration),
            (expected.timescale, expected.media_duration),
            "{flavor:?} track {index}: mdhd"
        );
        assert_eq!(found.edits, expected.edits, "{flavor:?} track {index}");
        assert_eq!(found.tkhd_duration, expected.tkhd_duration, "{flavor:?}");
    }
    assert_eq!(found.movie, expected.movie, "{flavor:?}: mvhd");
    assert_eq!(handlers(&out), handlers(&expected_file), "{flavor:?}");
    let brands = top(&out)[0].1;
    match flavor {
        ClassicFlavor::Mp4 => {
            assert_eq!(&brands[..8], b"isom\0\0\x02\0");
            assert!(brands[8..].chunks(4).any(|brand| brand == b"isom"));
            assert!(brands[8..].chunks(4).all(|brand| brand != b"iso6"));
        }
        ClassicFlavor::QuickTime => {
            assert_eq!(&brands[..8], b"qt  \0\0\x02\0");
            assert!(brands[8..].chunks(4).all(|brand| brand == b"qt  "));
        }
    }
    out
}

fn av1_with_two_aac() -> (Vec<TrackConfig>, Vec<(usize, EncodedPacket)>) {
    let mut packets: Vec<(usize, EncodedPacket)> =
        (0..90).map(|i| (0, packet(i, i % 30 == 0))).collect();
    packets.extend((0..141).map(|k| (1, audio_packet(1, 0, 1024, k))));
    packets.extend((0..141).map(|k| (2, audio_packet(2, 0, 0, k))));
    (
        vec![av1(), audio(1024), audio_track(0, false)],
        sorted(packets),
    )
}

#[test]
fn av1_and_two_aac_tracks_finish_as_the_classic_writer_writes_mp4_and_mov() {
    let (tracks, packets) = av1_with_two_aac();
    let source = fragmented(&tracks, &packets);
    for flavor in [ClassicFlavor::Mp4, ClassicFlavor::QuickTime] {
        assert_finishes_as_classic(flavor, &tracks, &packets, &source);
    }
}

#[test]
fn h264_with_b_frames_finishes_with_its_offsets_and_edits() {
    // Decode order 0 3 1 2 6 4 5, decoding times two frames early.
    let order = [0, 3, 1, 2, 6, 4, 5];
    let mut packets: Vec<(usize, EncodedPacket)> = order
        .iter()
        .zip(0..)
        .map(|(&display, decode)| {
            let (annex_b, _) = nal_packet(VideoCodec::H264, display, decode - 2, display == 0);
            (0, length_prefixed(&annex_b))
        })
        .collect();
    packets.extend((0..12).map(|k| (1, audio_packet(1, -3200, 1024, k))));
    let tracks = [TrackConfig::Video(nal_track(VideoCodec::H264)), audio(1024)];
    let packets = sorted(packets);
    let source = fragmented(&tracks, &packets);
    for flavor in [ClassicFlavor::Mp4, ClassicFlavor::QuickTime] {
        let out = assert_finishes_as_classic(flavor, &tracks, &packets, &source);
        let found = read(&out);
        assert!(found.tracks[0].samples.iter().any(|sample| sample.2 != 0));
        assert_ne!(found.tracks[0].edits.len(), 0);
    }
}

#[test]
fn video_alone_from_the_single_track_writer_finishes_with_its_keyframes() {
    let video: Vec<EncodedPacket> = (0..75).map(|i| packet(i, i % 25 == 0)).collect();
    let mut source = Vec::new();
    let TrackConfig::Video(config) = av1() else {
        unreachable!()
    };
    let mut writer = Fmp4Writer::new(&mut source, config, Duration::from_millis(400)).unwrap();
    for packet in &video {
        writer.write_packet(0, packet).unwrap();
    }
    writer.finish().unwrap();
    drop(writer);
    let packets: Vec<(usize, EncodedPacket)> = video.into_iter().map(|p| (0, p)).collect();
    for flavor in [ClassicFlavor::Mp4, ClassicFlavor::QuickTime] {
        let out = assert_finishes_as_classic(flavor, &[av1()], &packets, &source);
        let sync: Vec<usize> = read(&out).tracks[0]
            .samples
            .iter()
            .enumerate()
            .filter(|(_, sample)| sample.3)
            .map(|(index, _)| index)
            .collect();
        assert_eq!(sync, [0, 25, 50]);
    }
}

#[test]
fn a_finish_cut_short_at_any_step_is_finished_again_into_the_same_bytes() {
    let (tracks, packets) = av1_with_two_aac();
    let source = fragmented(&tracks, &packets);
    for flavor in [ClassicFlavor::Mp4, ClassicFlavor::QuickTime] {
        let (whole, _) = finished(&source, flavor);
        let movie = &whole[source.len()..];
        // The moov appended in part or whole, before the head was written.
        let mut cuts: Vec<usize> = vec![0, 1, 7, 8, 9, 100, movie.len() - 1, movie.len()];
        cuts.dedup();
        for cut in cuts {
            let mut file = Memory::new([&source[..], &movie[..cut]].concat());
            let done = finish_file(&mut file, flavor).unwrap();
            assert!(!done.already, "{flavor:?}, cut {cut}");
            assert_eq!(file.contents(), &whole[..], "{flavor:?}, cut {cut}");
        }
        // The head written, the brands still the fragmented ones.
        let ftyp_len = 8 + top(&source)[0].1.len();
        let mut headed = whole.clone();
        headed[..ftyp_len].copy_from_slice(&source[..ftyp_len]);
        let mut file = Memory::new(headed);
        let done = finish_file(&mut file, flavor).unwrap();
        assert!(done.already);
        assert_eq!(done.movie_at, source.len() as u64);
        assert_eq!(file.contents(), &whole[..], "{flavor:?}: brands");
        // A finished file finishes as it is.
        let mut file = Memory::new(whole.clone());
        assert!(finish_file(&mut file, flavor).unwrap().already);
        assert_eq!(file.contents(), &whole[..]);
    }
}

#[test]
fn a_moov_longer_than_the_one_written_again_is_cut_back() {
    let (tracks, packets) = av1_with_two_aac();
    let source = fragmented(&tracks, &packets);
    let (whole, _) = finished(&source, ClassicFlavor::Mp4);
    // A moov after the fragments, followed by bytes of no box.
    let mut file = Memory::new([&whole[source.len()..], &[0xEE; 40][..]].concat());
    file.data.get_mut().splice(0..0, source.iter().copied());
    finish_file(&mut file, ClassicFlavor::Mp4).unwrap();
    assert_eq!(file.contents(), &whole[..]);
}

#[test]
fn what_it_cannot_finish_is_refused_before_anything_is_written() {
    let (tracks, packets) = av1_with_two_aac();
    let source = fragmented(&tracks, &packets);
    let refused = |data: Vec<u8>| {
        let mut file = Memory::new(data.clone());
        let error = finish_file(&mut file, ClassicFlavor::Mp4).unwrap_err();
        assert_eq!(file.contents(), &data[..], "{error}");
        assert_eq!(file.syncs, 0);
        error
    };
    // Cut inside its last fragment, or a few bytes into a fragment's
    // header: that is the recovery's to repair.
    assert_eq!(
        refused(source[..source.len() - 3].to_vec()),
        DefragmentError::Truncated
    );
    for stray in [
        &[0xFF_u8][..],
        &[0, 0x10, 0],
        &[0, 0x10, 0, 0, b'm', b'o', b'o'],
    ] {
        assert_eq!(
            refused([&source[..], stray].concat()),
            DefragmentError::Truncated
        );
    }
    // The init segment alone.
    let init_len: usize = top(&source)[..2]
        .iter()
        .map(|(_, payload)| payload.len() + 8)
        .sum();
    assert_eq!(
        refused(source[..init_len].to_vec()),
        DefragmentError::Unsupported("a file without fragments")
    );
    // A classic file the classic writer wrote, its moov at the end: it
    // is classic already, so only its brands are written again.
    let classic_file = classic(ClassicFlavor::Mp4, &tracks, &packets);
    let mut file = Memory::new(classic_file.clone());
    assert!(finish_file(&mut file, ClassicFlavor::Mp4).unwrap().already);
    // Neither moov nor mdat after the ftyp.
    let mut other = source.clone();
    other[ftyp_end(&source) + 4..ftyp_end(&source) + 8].copy_from_slice(b"wide");
    assert!(matches!(refused(other), DefragmentError::Unsupported(_)));
    // Something else than a file.
    assert!(matches!(
        refused(b"not a file at all".to_vec()),
        DefragmentError::Unsupported(_)
            | DefragmentError::Malformed(_)
            | DefragmentError::Truncated
    ));
}

fn ftyp_end(file: &[u8]) -> usize {
    8 + top(file)[0].1.len()
}

#[test]
fn a_moov_the_disk_cannot_hold_is_taken_back_and_the_recording_stays_fragmented() {
    let (tracks, packets) = av1_with_two_aac();
    let source = fragmented(&tracks, &packets);
    for room in [source.len() as u64, source.len() as u64 + 100] {
        let mut file = Memory::new(source.clone());
        file.room = Some(room);
        let error = finish_file(&mut file, ClassicFlavor::QuickTime).unwrap_err();
        assert_eq!(error, DefragmentError::Io(io::ErrorKind::StorageFull));
        assert_eq!(file.contents(), &source[..], "room {room}");
        // With room again, it finishes.
        file.room = None;
        let (whole, _) = finished(&source, ClassicFlavor::QuickTime);
        finish_file(&mut file, ClassicFlavor::QuickTime).unwrap();
        assert_eq!(file.contents(), &whole[..]);
    }
}

/// Where the payload of the `mvhd` of `file` starts.
fn mvhd_at(file: &[u8]) -> usize {
    let moov = ftyp_end(file) + 8;
    let mut at = moov;
    while &file[at + 4..at + 8] != b"mvhd" {
        at += usize::try_from(u32_at(file, at).unwrap()).unwrap();
    }
    at + 8
}

#[test]
fn the_length_of_a_fragmented_recording_is_written_in_its_header_and_nothing_else() {
    let (tracks, packets) = av1_with_two_aac();
    let source = fragmented(&tracks, &packets);
    let at = mvhd_at(&source) + 16;
    assert_eq!(u32_at(&source, at).unwrap(), 0, "as the writer leaves it");
    let expected = read(&classic(ClassicFlavor::Mp4, &tracks, &packets)).movie;

    let mut file = Memory::new(source.clone());
    write_length(&mut file).unwrap();
    let out = file.contents().to_vec();
    let length = u32_at(&out, at).unwrap();
    assert_ne!(length, 0);
    assert_eq!((1_000, u64::from(length)), expected, "the classic writer's");
    assert_eq!(file.syncs, 1);
    let mut others = out.clone();
    others[at..at + 4].fill(0);
    assert_eq!(others, source, "no other byte changed");

    // Again, it writes the same; and it can still be finished.
    write_length(&mut file).unwrap();
    assert_eq!(file.contents(), &out[..]);
    assert_finishes_as_classic(ClassicFlavor::Mp4, &tracks, &packets, &out);
}

#[test]
fn a_recording_cut_short_or_already_classic_keeps_its_header() {
    let (tracks, packets) = av1_with_two_aac();
    let source = fragmented(&tracks, &packets);
    for data in [
        source[..source.len() - 3].to_vec(),
        classic(ClassicFlavor::Mp4, &tracks, &packets),
        b"not a file at all".to_vec(),
    ] {
        let mut file = Memory::new(data.clone());
        write_length(&mut file).unwrap_err();
        assert_eq!(file.contents(), &data[..]);
        assert_eq!(file.syncs, 0);
    }
}
