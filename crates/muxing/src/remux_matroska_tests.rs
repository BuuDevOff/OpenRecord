//! The remux of a Matroska or WebM recording against the remux of the
//! same packets written as fragmented MP4: each track must hold the same
//! samples (bytes, sync flags, count) presented at the same times within
//! a millisecond, Matroska's precision, with the same video sample
//! description.

use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::time::Duration;

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, ContainerWriter, SyncWrite, TrackConfig, VideoTrackConfig,
};
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};

use super::super::tests::{
    audio, audio_packet, audio_track, av1, fragmented, read, remuxed, sorted, top, ReadTrack,
};
use super::*;
use crate::av1::tests::{obu, TD};
use crate::fmp4::tests::{length_prefixed, nal_packet, nal_track, packet};
use crate::matroska_scan::scan_matroska;
use crate::{write_defragmented, MatroskaFlavor, MatroskaWriter};

/// `packets` of `tracks` written by the Matroska writer.
pub(crate) fn matroska(
    flavor: MatroskaFlavor,
    tracks: &[TrackConfig],
    packets: &[(usize, EncodedPacket)],
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut writer =
        MatroskaWriter::new(&mut out, flavor, tracks.to_vec(), Duration::from_secs(2)).unwrap();
    for (track, packet) in packets {
        writer.write_packet(*track, packet).unwrap();
    }
    writer.finish().unwrap();
    drop(writer);
    out
}

/// The classic file `plan_matroska_remux` and `write_defragmented` make
/// of `file`, checked against the plan.
fn remuxed_matroska(file: &[u8]) -> Vec<u8> {
    let plan = plan_matroska_remux(&mut Cursor::new(file)).unwrap();
    let mut out = Vec::new();
    let written = write_defragmented(&plan, &mut Cursor::new(file), &mut out, &|| false).unwrap();
    assert_eq!(written, out.len() as u64);
    assert_eq!(plan.output_len(), out.len() as u64);
    assert_eq!(top(&out)[0].0, *b"ftyp");
    assert_eq!(top(&out)[1].0, *b"moov", "the moov comes first");
    out
}

/// When each sample of `track` is presented, in nanoseconds of the
/// movie, through its edit list.
fn presented(track: &ReadTrack, movie_timescale: u32) -> Vec<i128> {
    let mut empty = 0_i128;
    let mut media_time = 0_i128;
    for (duration, time) in &track.edits {
        if *time < 0 {
            empty += i128::from(*duration);
        } else {
            media_time = i128::from(*time);
            break;
        }
    }
    let scale = i128::from(track.timescale);
    let empty_ns = empty * 1_000_000_000 / i128::from(movie_timescale);
    let mut dts = 0_i128;
    track
        .samples
        .iter()
        .map(|(_, duration, offset, _)| {
            let at = empty_ns + (dts + i128::from(*offset) - media_time) * 1_000_000_000 / scale;
            dts += i128::from(*duration);
            at
        })
        .collect()
}

/// How long `track` lasts in the movie, in nanoseconds.
fn track_ns(track: &ReadTrack, movie_timescale: u32) -> i128 {
    i128::from(track.tkhd_duration) * 1_000_000_000 / i128::from(movie_timescale)
}

/// Remux the same packets from fragmented MP4 and from `flavor`, and
/// check that both classic files hold the same tracks.
fn assert_matches_fragmented(
    flavor: MatroskaFlavor,
    tracks: &[TrackConfig],
    packets: &[(usize, EncodedPacket)],
) -> Vec<u8> {
    let (from_fmp4, _) = remuxed(&fragmented(tracks, packets));
    let from_mkv = remuxed_matroska(&matroska(flavor, tracks, packets));
    let expected = read(&from_fmp4);
    let found = read(&from_mkv);
    assert_eq!(found.tracks.len(), expected.tracks.len());
    for (index, (found_track, expected_track)) in
        found.tracks.iter().zip(&expected.tracks).enumerate()
    {
        let bytes = |track: &ReadTrack| -> Vec<(Vec<u8>, bool)> {
            track
                .samples
                .iter()
                .map(|(data, _, _, sync)| (data.clone(), *sync))
                .collect()
        };
        assert_eq!(
            bytes(found_track),
            bytes(expected_track),
            "track {index}: sample bytes and sync flags"
        );
        let at = presented(found_track, found.movie.0);
        let want = presented(expected_track, expected.movie.0);
        for (k, (at, want)) in at.iter().zip(&want).enumerate() {
            assert!(
                (at - want).abs() <= 1_000_000,
                "track {index} sample {k}: presented at {at} ns, not {want} ns"
            );
        }
        let (length, want_length) = (
            track_ns(found_track, found.movie.0),
            track_ns(expected_track, expected.movie.0),
        );
        assert!(
            (length - want_length).abs() <= 1_000_000,
            "track {index}: lasts {length} ns, not {want_length} ns"
        );
        if index == 0 && matches!(tracks[0], TrackConfig::Video(_)) {
            assert_eq!(found_track.stsd, expected_track.stsd, "video sample entry");
        } else {
            assert_eq!(&found_track.stsd[12..16], b"mp4a");
        }
    }
    from_mkv
}

fn av1_and_audio() -> (Vec<TrackConfig>, Vec<(usize, EncodedPacket)>) {
    let mut packets: Vec<(usize, EncodedPacket)> =
        (0..90).map(|i| (0, packet(i, i % 30 == 0))).collect();
    packets.extend((0..141).map(|k| (1, audio_packet(1, 0, 1024, k))));
    packets.extend((0..141).map(|k| (2, audio_packet(2, 0, 0, k))));
    (
        vec![av1(), audio(1024), audio_track(0, false)],
        sorted(packets),
    )
}

/// A Matroska recording of AV1 and two AAC tracks, for the file tests.
pub(crate) fn av1_matroska_file() -> Vec<u8> {
    let (tracks, packets) = av1_and_audio();
    matroska(MatroskaFlavor::Matroska, &tracks, &packets)
}

#[test]
fn av1_and_two_aac_tracks_remux_as_from_fragmented_mp4() {
    let (tracks, packets) = av1_and_audio();
    let out = assert_matches_fragmented(MatroskaFlavor::Matroska, &tracks, &packets);
    let found = read(&out);
    assert_eq!(found.tracks[0].samples.len(), 90);
    assert_eq!(found.tracks[1].samples.len(), 141);
    // Whole frames: the times are snapped to the track's frame length.
    assert!(found.tracks[0]
        .samples
        .iter()
        .all(|sample| sample.1 == 3_000));
    // The primed track skips its priming, the other starts with its
    // first sample.
    assert_eq!(found.tracks[1].edits.first().map(|edit| edit.1), Some(1024));
    assert_eq!(found.tracks[2].edits, Vec::new());
}

#[test]
fn h264_with_b_frames_keeps_its_keyframes_and_presentation_order() {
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
    packets.extend((0..12).map(|k| (1, audio_packet(1, 0, 1024, k))));
    let tracks = [TrackConfig::Video(nal_track(VideoCodec::H264)), audio(1024)];
    let out = assert_matches_fragmented(MatroskaFlavor::Matroska, &tracks, &sorted(packets));
    let found = read(&out);
    assert!(found.tracks[0].samples.iter().any(|sample| sample.2 != 0));
    let first = presented(&found.tracks[0], found.movie.0);
    assert_eq!(first[0], 0, "the first picture opens the movie");
}

#[test]
fn audio_that_starts_late_begins_with_an_empty_edit() {
    let mut packets: Vec<(usize, EncodedPacket)> =
        (0..60).map(|i| (0, packet(i, i % 30 == 0))).collect();
    // Audio from 0.5 s.
    packets.extend((0..70).map(|k| (1, audio_packet(1, 24_000, 0, k))));
    let out = assert_matches_fragmented(
        MatroskaFlavor::Matroska,
        &[av1(), audio(0)],
        &sorted(packets),
    );
    assert_eq!(read(&out).tracks[1].edits[0], (500, -1));
}

#[test]
fn webm_with_av1_alone_remuxes() {
    let packets: Vec<(usize, EncodedPacket)> =
        (0..75).map(|i| (0, packet(i, i % 25 == 0))).collect();
    let out = assert_matches_fragmented(MatroskaFlavor::WebM, &[av1()], &packets);
    let sync: Vec<usize> = read(&out).tracks[0]
        .samples
        .iter()
        .enumerate()
        .filter(|(_, sample)| sample.3)
        .map(|(index, _)| index)
        .collect();
    assert_eq!(sync, [0, 25, 50]);
}

fn opus() -> TrackConfig {
    let mut head = b"OpusHead".to_vec();
    head.extend_from_slice(&[1, 2, 0x38, 0x01, 0x80, 0xBB, 0, 0, 0, 0, 0]);
    TrackConfig::Audio(AudioTrackConfig {
        codec: AudioCodec::Opus,
        sample_rate: 48_000,
        channels: 2,
        timescale: 48_000,
        codec_config: Some(Bytes::from(head)),
        priming_samples: 312,
        frame_samples: 960,
        name: String::new(),
        language: *b"und",
        default: true,
        avg_bitrate: 0,
        max_bitrate: 0,
    })
}

fn opus_packet(k: i64) -> EncodedPacket {
    let at = Timestamp::new(960 * k, 48_000);
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: Bytes::from(vec![0xFC, u8::try_from(k).unwrap()]),
        pts: at,
        dts: at,
        is_keyframe: true,
    }
}

#[test]
fn opus_in_webm_is_remuxed_with_its_packets_and_its_padding() {
    let mut packets: Vec<(usize, EncodedPacket)> =
        (0..30).map(|i| (0, packet(i, i == 0))).collect();
    packets.extend((0..49).map(|k| (1, opus_packet(k))));
    // The sound ends 100 samples into the last packet.
    let last = opus_packet(49);
    let end = Timestamp::new(last.dts.ticks + 100, 48_000);
    packets.push((1, EncodedPacket::audio_end(last.dts, end)));
    packets.push((1, last));
    let webm = matroska(MatroskaFlavor::WebM, &[av1(), opus()], &sorted(packets));
    let plan = plan_matroska_remux(&mut Cursor::new(&webm)).unwrap();
    assert_eq!(plan.samples(), 30 + 50);
    let mut out = Vec::new();
    write_defragmented(&plan, &mut Cursor::new(&webm), &mut out, &|| false).unwrap();
    let count = |needle: &[u8]| out.windows(needle.len()).filter(|w| *w == needle).count();
    assert_eq!(count(b"dOps"), 1);
    let boxed = |kind: &[u8], values: &[i32]| {
        let values = values.iter().flat_map(|value| value.to_be_bytes());
        kind.iter().copied().chain(values).collect::<Vec<u8>>()
    };
    // 50 packets of 960 samples, and an edit in 48 kHz ticks that stops 100
    // samples into the last. Matroska rounds the first block's time (6.5 ms)
    // to 7 ms: the sound starts 24 samples after the picture.
    assert_eq!(count(&boxed(b"stts", &[0, 1, 50, 960])), 1);
    let edits = [0, 2, 24, -1, 0x1_0000, 49 * 960 + 100, 0, 0x1_0000];
    assert_eq!(count(&boxed(b"elst", &edits)), 1);
}

#[test]
fn codecs_classic_mp4_does_not_hold_cut_files_and_gaps_are_refused() {
    // FLAC next to AV1.
    let TrackConfig::Audio(audio_track) = audio(0) else {
        unreachable!("an audio track");
    };
    let flac = TrackConfig::Audio(AudioTrackConfig {
        codec: AudioCodec::Flac,
        codec_config: Some(Bytes::from(crate::lossless::tests::flac_record(
            48_000, 2, 16,
        ))),
        ..audio_track
    });
    let mut packets: Vec<(usize, EncodedPacket)> =
        (0..30).map(|i| (0, packet(i, i == 0))).collect();
    packets.extend((0..40).map(|k| (1, audio_packet(1, 0, 0, k))));
    let lossless = matroska(MatroskaFlavor::Matroska, &[av1(), flac], &sorted(packets));
    assert!(matches!(
        plan_matroska_remux(&mut Cursor::new(&lossless)),
        Err(DefragmentError::Unsupported(_))
    ));

    // A recording cut inside its last cluster.
    let whole = av1_matroska_file();
    let cut = &whole[..whole.len() - 40];
    assert!(matches!(
        plan_matroska_remux(&mut Cursor::new(cut)),
        Err(DefragmentError::Truncated)
    ));

    // An audio packet missing in the middle.
    let mut packets: Vec<(usize, EncodedPacket)> =
        (0..30).map(|i| (0, packet(i, i == 0))).collect();
    packets.extend(
        (0..40)
            .filter(|k| *k != 20)
            .map(|k| (1, audio_packet(1, 0, 0, k))),
    );
    let gap = matroska(
        MatroskaFlavor::Matroska,
        &[av1(), audio(0)],
        &sorted(packets),
    );
    assert!(matches!(
        plan_matroska_remux(&mut Cursor::new(&gap)),
        Err(DefragmentError::Gap { track_id: 2 })
    ));

    // Not Matroska at all.
    assert!(plan_matroska_remux(&mut Cursor::new(b"\x00\x00\x00\x18ftypisom")).is_err());
}

#[test]
fn the_reader_finds_what_the_in_memory_scan_finds() {
    let file = av1_matroska_file();
    let in_memory = scan_matroska(&file).unwrap();
    let read = scan_matroska_reader(&mut Cursor::new(&file), 1 << 20).unwrap();
    assert_eq!(read, in_memory);
    assert_eq!(read.readable_len, file.len());
    let video = read.track(1).unwrap();
    assert_eq!(
        (video.pixel_width, video.pixel_height),
        (Some(320), Some(180))
    );
    assert_eq!(video.default_duration_ns, Some(33_333_333));
    let colour = video.colour.unwrap();
    assert_eq!((colour.matrix, colour.range), (Some(1), Some(1)));
    // A limit below a cluster's length is refused rather than read.
    assert!(matches!(
        scan_matroska_reader(&mut Cursor::new(&file), 64),
        Err(MatroskaReadError::TooLarge)
    ));
}

#[test]
fn hevc_video_keeps_its_record_and_frame_rate() {
    let packets: Vec<(usize, EncodedPacket)> = (0..20)
        .map(|i| {
            let (annex_b, _) = nal_packet(VideoCodec::Hevc, i, i, i % 10 == 0);
            (0, length_prefixed(&annex_b))
        })
        .collect();
    let track = VideoTrackConfig {
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        ..nal_track(VideoCodec::Hevc)
    };
    assert_matches_fragmented(
        MatroskaFlavor::Matroska,
        &[TrackConfig::Video(track)],
        &packets,
    );
}

/// A sink that cannot rewrite, as a pipe: every size stays unknown.
struct Pipe<'a>(&'a mut Vec<u8>);

impl io::Write for Pipe<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl SyncWrite for Pipe<'_> {
    fn sync_data(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A reader that counts the bytes read through it.
struct Counting<'a> {
    inner: Cursor<&'a [u8]>,
    read: u64,
}

impl Read for Counting<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buf)?;
        self.read += read as u64;
        Ok(read)
    }
}

impl Seek for Counting<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.inner.seek(to)
    }
}

#[test]
fn the_reader_reads_no_block_payload() {
    // 60 pictures of 64 KiB each, in clusters of known size, and the same
    // left with unknown sizes as on a pipe.
    let big = |index: i64, keyframe: bool| {
        let mut data = TD.to_vec();
        if keyframe {
            data.extend(obu(1, &[0xAA, 0xBB, 0xCC]));
        }
        data.extend(obu(6, &vec![u8::try_from(index).unwrap(); 64 << 10]));
        EncodedPacket {
            data: Bytes::from(data),
            ..packet(index, keyframe)
        }
    };
    let packets: Vec<(usize, EncodedPacket)> = (0..60).map(|i| (0, big(i, i % 30 == 0))).collect();
    let sized = matroska(MatroskaFlavor::Matroska, &[av1()], &packets);
    let mut piped = Vec::new();
    {
        let mut writer = MatroskaWriter::new(
            Pipe(&mut piped),
            MatroskaFlavor::Matroska,
            vec![av1()],
            Duration::from_secs(2),
        )
        .unwrap();
        for (track, packet) in &packets {
            writer.write_packet(*track, packet).unwrap();
        }
        writer.finish().unwrap();
    }
    for file in [&sized, &piped] {
        let mut counting = Counting {
            inner: Cursor::new(file.as_slice()),
            read: 0,
        };
        let scan = scan_matroska_reader(&mut counting, 1 << 20).unwrap();
        assert_eq!(scan, scan_matroska(file).unwrap());
        assert_eq!(scan.blocks.len(), 60);
        assert!(
            counting.read < 8 << 10,
            "{} bytes read of a {}-byte file",
            counting.read,
            file.len()
        );
    }
}

/// ffprobe's view of `bytes`, written to `name` in `dir`: per stream, its
/// type, the packets read and its duration in seconds, and whatever it
/// says is wrong.
fn ffprobe(dir: &std::path::Path, name: &str, bytes: &[u8]) -> (Vec<(String, u64, f64)>, String) {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    let output = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-count_packets",
            "-show_entries",
            "stream=codec_type,nb_read_packets,duration",
            "-of",
            "csv=p=0",
        ])
        .arg(&path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{name}");
    let streams = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| {
            let fields: Vec<&str> = line.trim().split(',').collect();
            (
                fields[0].to_owned(),
                fields[2].parse().unwrap(),
                fields[1].parse().unwrap(),
            )
        })
        .collect();
    (
        streams,
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn ffprobe_reads_a_remuxed_matroska_file_as_the_remuxed_fragmented_one() {
    let present = std::process::Command::new("ffprobe")
        .arg("-version")
        .output()
        .is_ok_and(|output| output.status.success());
    if !present {
        println!("SKIPPED: ffprobe is not on the PATH");
        return;
    }
    let (tracks, packets) = av1_and_audio();
    let (from_fmp4, _) = remuxed(&fragmented(&tracks, &packets));
    let from_mkv = remuxed_matroska(&matroska(MatroskaFlavor::Matroska, &tracks, &packets));
    let dir = std::env::temp_dir().join(format!("openrecord-remux-mkv-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (found, complaints) = ffprobe(&dir, "from-mkv.mp4", &from_mkv);
    let (expected, _) = ffprobe(&dir, "from-fmp4.mp4", &from_fmp4);
    println!("from MKV: {found:?}");
    // The synthetic samples are no real pictures or sound, so the
    // decoders complain of both files; the MP4 demuxer must not.
    let demuxer: Vec<&str> = complaints
        .lines()
        .filter(|line| line.starts_with("[mov,"))
        .collect();
    assert_eq!(demuxer, Vec::<&str>::new(), "the demuxer complains");
    assert_eq!(found.len(), 3);
    for ((kind, packets, duration), (want_kind, want_packets, want_duration)) in
        found.iter().zip(&expected)
    {
        assert_eq!((kind, packets), (want_kind, want_packets));
        assert!(
            (duration - want_duration).abs() <= 0.001,
            "{kind}: {duration} s, not {want_duration} s"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
