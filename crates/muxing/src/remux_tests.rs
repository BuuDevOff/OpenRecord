//! The remux against the classic writer: the same packets written as a
//! fragmented MP4 and remuxed, and written directly by
//! [`ClassicMp4Writer`], must give the same tracks: sample descriptions,
//! every sample's bytes, duration, composition offset and sync flag, the
//! edit lists and the durations of `mvhd`, `tkhd` and `mdhd`.

use std::io::Cursor;
use std::process::Command;
use std::time::Duration;

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, ContainerWriter, TrackConfig, VideoTrackConfig,
};
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};

use super::*;
use crate::fmp4::tests::{length_prefixed, nal_packet, nal_track, packet};
use crate::{ClassicFlavor, ClassicMp4Writer, Fmp4MultitrackWriter};

const AV1C: [u8; 4] = [0x81, 0x00, 0x0C, 0x00];
const ASC: [u8; 2] = [0x11, 0x90];

pub(crate) fn av1() -> TrackConfig {
    TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::Av1,
        width: 320,
        height: 180,
        frame_rate: FrameRate::FPS_30,
        timescale: 30,
        codec_config: Some(Bytes::from_static(&AV1C)),
        color_space: ColorSpace::BT709_SDR,
    })
}

pub(crate) fn audio(priming: u32) -> TrackConfig {
    audio_track(priming, true)
}

pub(crate) fn audio_track(priming: u32, default: bool) -> TrackConfig {
    TrackConfig::Audio(AudioTrackConfig {
        codec: AudioCodec::Aac,
        sample_rate: 48_000,
        channels: 2,
        timescale: 48_000,
        codec_config: Some(Bytes::from_static(&ASC)),
        priming_samples: priming,
        frame_samples: 1024,
        name: "Mic".into(),
        language: *b"eng",
        default,
        avg_bitrate: 128_000,
        max_bitrate: 128_000,
    })
}

/// Audio packet `k` whose first input sample (after `priming`) lands on
/// `start + 1024 k` at 48 kHz.
pub(crate) fn audio_packet(tag: u8, start: i64, priming: i64, k: i64) -> EncodedPacket {
    let at = Timestamp::new(start - priming + 1024 * k, 48_000);
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: Bytes::from(vec![tag, u8::try_from(k % 251).unwrap(), 0xA0, 0xA1]),
        pts: at,
        dts: at,
        is_keyframe: true,
    }
}

pub(crate) fn sorted(mut packets: Vec<(usize, EncodedPacket)>) -> Vec<(usize, EncodedPacket)> {
    packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
    packets
}

pub(crate) fn fragmented(tracks: &[TrackConfig], packets: &[(usize, EncodedPacket)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut writer =
        Fmp4MultitrackWriter::new(&mut out, tracks.to_vec(), Duration::from_millis(400)).unwrap();
    for (track, packet) in packets {
        writer.write_packet(*track, packet).unwrap();
    }
    writer.finish().unwrap();
    drop(writer);
    out
}

fn classic(tracks: &[TrackConfig], packets: &[(usize, EncodedPacket)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut writer = ClassicMp4Writer::new(
        &mut out,
        ClassicFlavor::Mp4,
        tracks.to_vec(),
        Duration::from_secs(1),
    )
    .unwrap();
    for (track, packet) in packets {
        writer.write_packet(*track, packet).unwrap();
    }
    writer.finish().unwrap();
    drop(writer);
    out
}

pub(crate) fn remuxed(fragmented: &[u8]) -> (Vec<u8>, Defragmented) {
    let plan = plan_defragment(&mut Cursor::new(fragmented)).unwrap();
    let mut out = Vec::new();
    let written =
        write_defragmented(&plan, &mut Cursor::new(fragmented), &mut out, &|| false).unwrap();
    assert_eq!(written, out.len() as u64);
    assert_eq!(plan.output_len(), out.len() as u64);
    (out, plan)
}

// A small reader of classic files.

pub(crate) fn top(file: &[u8]) -> Vec<([u8; 4], &[u8])> {
    children(file)
        .unwrap()
        .into_iter()
        .map(|child| (child.kind, child.payload))
        .collect()
}

pub(crate) fn one(data: &[u8], kind: [u8; 4]) -> &[u8] {
    children(data)
        .unwrap()
        .into_iter()
        .find(|child| child.kind == kind)
        .unwrap_or_else(|| panic!("no {}", String::from_utf8_lossy(&kind)))
        .payload
}

fn maybe(data: &[u8], kind: [u8; 4]) -> Option<&[u8]> {
    children(data)
        .unwrap()
        .into_iter()
        .find(|child| child.kind == kind)
        .map(|child| child.payload)
}

fn be32(data: &[u8], at: usize) -> u32 {
    u32_at(data, at).unwrap()
}

/// Duration of an `mvhd` or `mdhd`, in its timescale, and the timescale.
fn header_times(payload: &[u8]) -> (u32, u64) {
    if payload[0] == 1 {
        (be32(payload, 20), u64_at(payload, 24).unwrap())
    } else {
        (be32(payload, 12), u64::from(be32(payload, 16)))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ReadTrack {
    pub(crate) tkhd_duration: u64,
    pub(crate) edits: Vec<(u64, i64)>,
    pub(crate) timescale: u32,
    pub(crate) media_duration: u64,
    pub(crate) stsd: Vec<u8>,
    /// (bytes, duration, composition offset, sync).
    pub(crate) samples: Vec<(Vec<u8>, u32, i32, bool)>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ReadFile {
    pub(crate) movie: (u32, u64),
    pub(crate) tracks: Vec<ReadTrack>,
}

fn runs(table: Option<&[u8]>) -> Vec<(u32, u32)> {
    table.map_or_else(Vec::new, |table| {
        (0..be32(table, 4) as usize)
            .map(|i| (be32(table, 8 + 8 * i), be32(table, 12 + 8 * i)))
            .collect()
    })
}

fn expand<T: Copy>(runs: &[(u32, T)]) -> Vec<T> {
    runs.iter()
        .flat_map(|(count, value)| std::iter::repeat_n(*value, *count as usize))
        .collect()
}

/// The edit list of a `trak` payload: (duration, media time).
fn read_edits(trak: &[u8]) -> Vec<(u64, i64)> {
    maybe(trak, *b"edts").map_or_else(Vec::new, |edts| {
        let elst = one(edts, *b"elst");
        (0..be32(elst, 4) as usize)
            .map(|i| {
                if elst[0] == 1 {
                    let at = 8 + 20 * i;
                    (
                        u64_at(elst, at).unwrap(),
                        i64::from_be_bytes(elst[at + 8..at + 16].try_into().unwrap()),
                    )
                } else {
                    let at = 8 + 12 * i;
                    (
                        u64::from(be32(elst, at)),
                        i64::from(i32::from_be_bytes(elst[at + 4..at + 8].try_into().unwrap())),
                    )
                }
            })
            .collect()
    })
}

pub(crate) fn read(file: &[u8]) -> ReadFile {
    let boxes = top(file);
    assert!(
        boxes.iter().all(|(kind, _)| kind != b"moof"),
        "a classic file has no fragments"
    );
    let moov = boxes.iter().find(|(kind, _)| kind == b"moov").unwrap().1;
    assert!(maybe(moov, *b"mvex").is_none());
    let movie = header_times(one(moov, *b"mvhd"));
    let mut tracks = Vec::new();
    for trak in children(moov)
        .unwrap()
        .into_iter()
        .filter(|child| &child.kind == b"trak")
    {
        let trak = trak.payload;
        let tkhd = one(trak, *b"tkhd");
        let tkhd_duration = if tkhd[0] == 1 {
            u64_at(tkhd, 28).unwrap()
        } else {
            u64::from(be32(tkhd, 20))
        };
        let edits = read_edits(trak);
        let mdia = one(trak, *b"mdia");
        let (timescale, media_duration) = header_times(one(mdia, *b"mdhd"));
        let stbl = one(one(mdia, *b"minf"), *b"stbl");
        let durations = expand(&runs(Some(one(stbl, *b"stts"))));
        let offsets: Vec<i32> = expand(
            &runs(maybe(stbl, *b"ctts"))
                .into_iter()
                .map(|(count, offset)| (count, offset.cast_signed()))
                .collect::<Vec<_>>(),
        );
        let stsz = one(stbl, *b"stsz");
        let count = be32(stsz, 8) as usize;
        let sizes: Vec<u32> = (0..count)
            .map(|i| match be32(stsz, 4) {
                0 => be32(stsz, 12 + 4 * i),
                constant => constant,
            })
            .collect();
        let sync: Option<Vec<u32>> = maybe(stbl, *b"stss").map(|stss| {
            (0..be32(stss, 4) as usize)
                .map(|i| be32(stss, 8 + 4 * i))
                .collect()
        });
        let chunks: Vec<u64> = if let Some(stco) = maybe(stbl, *b"stco") {
            (0..be32(stco, 4) as usize)
                .map(|i| u64::from(be32(stco, 8 + 4 * i)))
                .collect()
        } else {
            let co64 = one(stbl, *b"co64");
            (0..be32(co64, 4) as usize)
                .map(|i| u64_at(co64, 8 + 8 * i).unwrap())
                .collect()
        };
        let per_chunk_box = one(stbl, *b"stsc");
        let entries: Vec<(u32, u32)> = (0..be32(per_chunk_box, 4) as usize)
            .map(|i| {
                (
                    be32(per_chunk_box, 8 + 12 * i),
                    be32(per_chunk_box, 12 + 12 * i),
                )
            })
            .collect();
        let mut samples = Vec::new();
        let mut index = 0;
        for (chunk, offset) in chunks.iter().enumerate() {
            let number = u32::try_from(chunk + 1).unwrap();
            let per_chunk = entries
                .iter()
                .rev()
                .find(|(first, _)| *first <= number)
                .unwrap()
                .1;
            let mut at = usize::try_from(*offset).unwrap();
            for _ in 0..per_chunk {
                let size = sizes[index] as usize;
                samples.push((
                    file[at..at + size].to_vec(),
                    durations[index],
                    offsets.get(index).copied().unwrap_or(0),
                    sync.as_ref()
                        .is_none_or(|sync| sync.contains(&u32::try_from(index + 1).unwrap())),
                ));
                at += size;
                index += 1;
            }
        }
        assert_eq!(index, count);
        tracks.push(ReadTrack {
            tkhd_duration,
            edits,
            timescale,
            media_duration,
            stsd: one(stbl, *b"stsd").to_vec(),
            samples,
        });
    }
    ReadFile { movie, tracks }
}

fn assert_matches_classic(tracks: &[TrackConfig], packets: &[(usize, EncodedPacket)]) -> Vec<u8> {
    let fragmented = fragmented(tracks, packets);
    let (out, plan) = remuxed(&fragmented);
    let expected = read(&classic(tracks, packets));
    let found = read(&out);
    assert_eq!(found.tracks.len(), tracks.len());
    for (index, (found, expected)) in found.tracks.iter().zip(&expected.tracks).enumerate() {
        assert_eq!(
            found.stsd, expected.stsd,
            "track {index}: sample description"
        );
        assert_eq!(found.samples, expected.samples, "track {index}: samples");
        assert_eq!(
            (found.timescale, found.media_duration),
            (expected.timescale, expected.media_duration),
            "track {index}: mdhd"
        );
        assert_eq!(found.edits, expected.edits, "track {index}: edits");
        assert_eq!(
            found.tkhd_duration, expected.tkhd_duration,
            "track {index}: tkhd"
        );
    }
    assert_eq!(found.movie, expected.movie, "mvhd");
    assert_eq!(plan.tracks(), tracks.len());
    assert_eq!(plan.samples(), packets.len() as u64);
    assert_eq!(top(&out)[0].0, *b"ftyp");
    assert_eq!(top(&out)[1].0, *b"moov", "the moov comes first");
    out
}

#[test]
fn av1_and_two_audio_tracks_remux_as_the_classic_writer_writes_them() {
    let mut packets: Vec<(usize, EncodedPacket)> =
        (0..90).map(|i| (0, packet(i, i % 30 == 0))).collect();
    packets.extend((0..141).map(|k| (1, audio_packet(1, 0, 1024, k))));
    packets.extend((0..141).map(|k| (2, audio_packet(2, 0, 0, k))));
    let out = assert_matches_classic(
        &[av1(), audio(1024), audio_track(0, false)],
        &sorted(packets),
    );
    let brands = &one_top(&out, *b"ftyp")[8..];
    assert!(brands.chunks(4).any(|brand| brand == b"isom"));
    assert!(brands.chunks(4).all(|brand| brand != b"iso6"));
}

fn one_top(file: &[u8], kind: [u8; 4]) -> &[u8] {
    top(file)
        .into_iter()
        .find(|(found, _)| *found == kind)
        .unwrap()
        .1
}

#[test]
fn h264_with_b_frames_keeps_offsets_keyframes_and_both_edits() {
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
    let out = assert_matches_classic(&tracks, &sorted(packets));
    let found = read(&out);
    assert!(found.tracks[0].samples.iter().any(|sample| sample.2 != 0));
    assert_ne!(found.tracks[0].edits.len(), 0);
}

#[test]
fn audio_that_starts_late_begins_with_an_empty_edit() {
    let mut packets: Vec<(usize, EncodedPacket)> =
        (0..60).map(|i| (0, packet(i, i % 30 == 0))).collect();
    // Audio from 0.5 s.
    packets.extend((0..70).map(|k| (1, audio_packet(1, 24_000, 0, k))));
    let out = assert_matches_classic(&[av1(), audio(0)], &sorted(packets));
    let found = read(&out);
    assert_eq!(found.tracks[1].edits[0], (500, -1));
}

#[test]
fn video_alone_remuxes_with_its_keyframes() {
    let packets: Vec<(usize, EncodedPacket)> =
        (0..75).map(|i| (0, packet(i, i % 25 == 0))).collect();
    let out = assert_matches_classic(&[av1()], &packets);
    let found = read(&out);
    let sync: Vec<usize> = found.tracks[0]
        .samples
        .iter()
        .enumerate()
        .filter(|(_, sample)| sample.3)
        .map(|(index, _)| index)
        .collect();
    assert_eq!(sync, [0, 25, 50]);
}

pub(crate) fn av1_file() -> Vec<u8> {
    let mut packets: Vec<(usize, EncodedPacket)> =
        (0..90).map(|i| (0, packet(i, i % 30 == 0))).collect();
    packets.extend((0..141).map(|k| (1, audio_packet(1, 0, 1024, k))));
    fragmented(&[av1(), audio(1024)], &sorted(packets))
}

#[test]
fn files_it_cannot_remux_are_refused() {
    let file = av1_file();
    // Cut inside the last fragment.
    assert_eq!(
        plan_defragment(&mut Cursor::new(&file[..file.len() - 3])).unwrap_err(),
        DefragmentError::Truncated
    );
    // A classic file has nothing to defragment.
    let mut packets: Vec<(usize, EncodedPacket)> =
        (0..30).map(|i| (0, packet(i, i == 0))).collect();
    packets.extend((0..10).map(|k| (1, audio_packet(1, 0, 0, k))));
    let classic = classic(&[av1(), audio(0)], &sorted(packets));
    assert!(matches!(
        plan_defragment(&mut Cursor::new(&classic)).unwrap_err(),
        DefragmentError::Unsupported(_)
    ));
    // Not an MP4.
    assert!(plan_defragment(&mut Cursor::new(b"not an mp4 at all".to_vec())).is_err());
}

/// Found by `tests/fuzz_readers.rs`: a track run without per-sample
/// fields describes any number of samples in 8 bytes. With its count
/// set to 2^32 - 1 the planner pushed a sample for each, gigabytes for
/// a file of a few kilobytes; it now refuses a run of more samples than
/// the file has bytes before reading any.
#[test]
fn a_track_run_of_more_samples_than_the_file_has_bytes_is_refused() {
    let mut file = av1_file();
    let trun = file
        .windows(4)
        .position(|window| window == b"trun")
        .unwrap();
    // Version 0, no flags: no data offset and no per-sample field.
    file[trun + 4..trun + 8].fill(0);
    file[trun + 8..trun + 12].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(
        plan_defragment(&mut Cursor::new(&file)).unwrap_err(),
        DefragmentError::Malformed("more samples than the file has bytes")
    );
}

#[test]
fn a_fragment_that_leaves_time_out_is_a_gap() {
    let mut file = av1_file();
    // Push the decoding time of the third fragment's first traf later.
    let mut moofs = 0;
    let mut at = 0;
    while at < file.len() {
        let size = be32(&file, at) as usize;
        if &file[at + 4..at + 8] == b"moof" {
            moofs += 1;
            if moofs == 3 {
                let moof = &file[at + 8..at + size];
                let tfdt = moof
                    .windows(4)
                    .position(|window| window == b"tfdt")
                    .unwrap();
                // Version 1: 8 bytes of time after the version and flags.
                let time_at = at + 8 + tfdt + 8;
                let time = u64_at(&file, time_at).unwrap() + 1;
                file[time_at..time_at + 8].copy_from_slice(&time.to_be_bytes());
                break;
            }
        }
        at += size;
    }
    assert!(matches!(
        plan_defragment(&mut Cursor::new(&file)).unwrap_err(),
        DefragmentError::Gap { .. }
    ));
}

#[test]
fn a_changed_source_or_a_cancellation_stops_the_copy() {
    let file = av1_file();
    let plan = plan_defragment(&mut Cursor::new(&file)).unwrap();
    let mut longer = file.clone();
    longer.extend_from_slice(&[0; 8]);
    assert_eq!(
        write_defragmented(&plan, &mut Cursor::new(&longer), &mut Vec::new(), &|| false),
        Err(DefragmentError::Changed)
    );
    assert_eq!(
        write_defragmented(&plan, &mut Cursor::new(&file), &mut Vec::new(), &|| true),
        Err(DefragmentError::Cancelled)
    );
}

#[test]
fn a_duration_past_32_bits_moves_a_header_to_version_1() {
    // An mdhd of version 0: times, timescale 48,000, duration 0,
    // language and pre_defined.
    let mut mdhd = vec![0, 0, 0, 0];
    mdhd.extend_from_slice(&7_u32.to_be_bytes());
    mdhd.extend_from_slice(&8_u32.to_be_bytes());
    mdhd.extend_from_slice(&48_000_u32.to_be_bytes());
    mdhd.extend_from_slice(&0_u32.to_be_bytes());
    mdhd.extend_from_slice(&[0x55, 0xC4, 0, 0]);
    let short = with_duration(&mdhd, 4, 1_000).unwrap();
    assert_eq!(short.len(), mdhd.len());
    assert_eq!(header_times(&short), (48_000, 1_000));
    let long = with_duration(&mdhd, 4, 1 << 33).unwrap();
    assert_eq!(long[0], 1);
    assert_eq!(long.len(), mdhd.len() + 12);
    assert_eq!(header_times(&long), (48_000, 1 << 33));
    assert_eq!(u64_at(&long, 4).unwrap(), 7);
    assert_eq!(long[long.len() - 4..], [0x55, 0xC4, 0, 0]);
}

/// The runs and `mdat` payloads of a recording of `fragments` fragments
/// with a picture and six sound tracks, a run of `len` bytes each.
fn recording_of(fragments: u64, len: u64) -> (Vec<Run>, Vec<(u64, u64)>) {
    const TRACKS: u64 = 7;
    let (mut runs, mut mdats) = (Vec::new(), Vec::new());
    let mut at = 1_000;
    for _ in 0..fragments {
        // The moof, then the header of the mdat.
        let start = at + 900 + 8;
        at = start + TRACKS * len;
        mdats.push((start, at));
        runs.extend((0..TRACKS).map(|track| Run {
            track: usize::try_from(track).unwrap(),
            source: start + track * len,
            len,
            count: 1,
        }));
    }
    (runs, mdats)
}

/// The `mdat` of each run is found by halves: a day costs a few more looks
/// a run than an hour, not 24 times as many.
#[test]
fn the_runs_of_a_day_are_found_in_their_mdats_without_looking_at_them_all() {
    for hours in [1, 24] {
        // A fragment every two seconds, past 4 GiB in a day.
        let (mut runs, mdats) = recording_of(hours * 1_800, 20_000);
        // One look for each halving, and one at what is left.
        let most = u64::from(mdats.len().ilog2()) + 2;
        MDATS_LOOKED_AT.set(0);
        check_in_mdats(&runs, &mdats).unwrap();
        let looks = MDATS_LOOKED_AT.get();
        let runs_count = u64::try_from(runs.len()).unwrap();
        assert_eq!(runs_count, hours * 1_800 * 7);
        assert!(
            looks <= runs_count * most,
            "{hours} h: {looks} looks for {runs_count} runs"
        );
        // In any order, as another program may have written them.
        runs.reverse();
        check_in_mdats(&runs, &mdats).unwrap();
    }
}

#[test]
fn a_run_outside_every_mdat_is_refused() {
    let (runs, mdats) = recording_of(3, 100);
    let (start, stop) = mdats[1];
    let check = |source: u64, len: u64| {
        let run = Run {
            source,
            len,
            ..runs[0]
        };
        check_in_mdats(&[run], &mdats)
    };
    assert_eq!(check(start, stop - start), Ok(()));
    assert_eq!(check(stop, 0), Ok(()));
    let outside = Err(DefragmentError::Malformed("samples outside every mdat"));
    // Before the first, one byte before or past its box, in a moof, across
    // two boxes, after the last.
    for (source, len) in [
        (0, 1),
        (start - 1, 2),
        (start, stop - start + 1),
        (stop + 1, 1),
        (start, mdats[2].1 - start),
        (mdats[2].1, 1),
    ] {
        assert_eq!(check(source, len), outside, "{source}, {len} bytes");
    }
    assert_eq!(check_in_mdats(&runs, &[]), outside);
    assert_eq!(check_in_mdats(&[], &[]), Ok(()));
}

/// ffprobe counts the same packets, with the same duration, in the
/// remuxed file as in the classic writer's, when it is on the PATH.
#[test]
fn ffprobe_reads_the_remuxed_file_as_the_classic_one() {
    let present = Command::new("ffprobe")
        .arg("-version")
        .output()
        .is_ok_and(|output| output.status.success());
    if !present {
        println!("SKIPPED: ffprobe is not on the PATH");
        return;
    }
    let mut packets: Vec<(usize, EncodedPacket)> =
        (0..90).map(|i| (0, packet(i, i % 30 == 0))).collect();
    packets.extend((0..141).map(|k| (1, audio_packet(1, 0, 1024, k))));
    let packets = sorted(packets);
    let tracks = [av1(), audio(1024)];
    let (out, _) = remuxed(&fragmented(&tracks, &packets));
    let dir = std::env::temp_dir().join(format!("openrecord-remux-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let probe = |name: &str, bytes: &[u8]| {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        let output = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-count_packets",
                "-show_entries",
                "stream=codec_type,nb_read_packets,duration_ts,start_pts",
                "-of",
                "csv=p=0",
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert!(output.status.success(), "{name}");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    let found = probe("remuxed.mp4", &out);
    let expected = probe("classic.mp4", &classic(&tracks, &packets));
    println!("remuxed: {found}");
    assert_eq!(found, expected);
    assert!(found.contains("90"), "{found}");
    assert!(found.contains("141"), "{found}");
    std::fs::remove_dir_all(&dir).unwrap();
}
