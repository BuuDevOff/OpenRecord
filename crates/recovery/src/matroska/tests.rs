//! The Matroska walker and copy plan on files the muxing adapter's
//! `MatroskaWriter` writes: fake VP9 frames (the writer stores VP9 frames
//! as they are) and AAC-shaped audio, cut at every byte.

use std::io::Cursor;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, ContainerWriter, MuxSummary, SyncWrite, TrackConfig, VideoTrackConfig,
};
use openrecord_application::ports::recovery::{Content, Defect, TrackKind};
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};
use openrecord_muxing::{MatroskaFlavor, MatroskaWriter};

use super::*;
use crate::splice::{emit, EmitError, Plan};
use crate::walk::{walk_with, Keep, Walk, WalkLimits, WalkOptions, WalkOutcome};

/// A memory sink the test reads while the writer holds it.
#[derive(Debug, Clone)]
struct Shared {
    bytes: Arc<Mutex<Vec<u8>>>,
    rewrite: bool,
}

impl Shared {
    fn snapshot(&self) -> Vec<u8> {
        self.bytes.lock().unwrap().clone()
    }
}

impl std::io::Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.bytes.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl SyncWrite for Shared {
    fn sync_data(&mut self) -> std::io::Result<()> {
        Ok(())
    }

    fn can_rewrite(&self) -> bool {
        self.rewrite
    }

    fn rewrite_behind(&mut self, distance: u64, bytes: &[u8]) -> std::io::Result<()> {
        self.bytes.lock().unwrap().rewrite_behind(distance, bytes)
    }
}

/// A recording as the writer left it.
struct Written {
    /// The file before `finish`, as a crash leaves it.
    unfinished: Vec<u8>,
    /// The finished file.
    finished: Vec<u8>,
    /// What the writer had committed at each closed cluster.
    checkpoints: Vec<MuxSummary>,
    summary: MuxSummary,
}

fn video_track() -> TrackConfig {
    TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::Vp9,
        width: 64,
        height: 64,
        frame_rate: FrameRate::FPS_30,
        timescale: 30,
        codec_config: None,
        color_space: ColorSpace::BT709_SDR,
    })
}

fn audio_track() -> TrackConfig {
    TrackConfig::Audio(AudioTrackConfig {
        codec: AudioCodec::Aac,
        sample_rate: 48_000,
        channels: 2,
        timescale: 48_000,
        codec_config: Some(Bytes::from_static(&[0x11, 0x90])),
        priming_samples: 1024,
        frame_samples: 1024,
        name: "Mic".into(),
        language: *b"und",
        default: true,
        avg_bitrate: 128_000,
        max_bitrate: 128_000,
    })
}

/// When the recordings of these tests started: their `DateUTC`, so every
/// cut and copy goes through an `Info` that holds one (ADR-0227).
fn created() -> SystemTime {
    UNIX_EPOCH + Duration::from_hours(499_428)
}

/// 45 frames at 30 fps, a keyframe every 15, with audio packets of 1024
/// samples (1024 of priming) interleaved by time, in clusters of at most
/// 250 ms, so some clusters start without a keyframe.
fn record(flavor: MatroskaFlavor, rewrite: bool) -> Written {
    let sink = Shared {
        bytes: Arc::default(),
        rewrite,
    };
    let tracks = vec![video_track(), audio_track()];
    let mut writer = MatroskaWriter::new(sink.clone(), flavor, tracks, Duration::from_millis(250))
        .unwrap()
        .with_creation_time(created());
    let mut packets: Vec<(usize, EncodedPacket)> = (0..45)
        .map(|index: i64| {
            let at = Timestamp::new(index, 30);
            let data: Vec<u8> = (0..40 + index % 7)
                .map(|byte| u8::try_from((byte + index) % 251).unwrap())
                .collect();
            let packet = EncodedPacket {
                video_codec: Some(VideoCodec::Vp9),
                framing: PacketFraming::Raw,
                data: Bytes::from(data),
                pts: at,
                dts: at,
                is_keyframe: index % 15 == 0,
            };
            (0, packet)
        })
        .collect();
    for k in 0..70_i64 {
        let at = Timestamp::new(1024 * k - 1024, 48_000);
        let packet = EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::from(vec![0x21, u8::try_from(k % 256).unwrap(), 0x5A, 0x5A]),
            pts: at,
            dts: at,
            is_keyframe: true,
        };
        packets.push((1, packet));
    }
    packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
    let mut checkpoints = Vec::new();
    for (track, packet) in &packets {
        writer.write_packet(*track, packet).unwrap();
        let committed = writer.checkpoint().committed;
        if committed.fragments > checkpoints.len() as u64 {
            checkpoints.push(committed);
        }
    }
    let unfinished = sink.snapshot();
    let summary = writer.finish().unwrap();
    Written {
        unfinished,
        finished: sink.snapshot(),
        checkpoints,
        summary,
    }
}

fn walk_bytes(bytes: &[u8], keep: &[u64], collect: bool) -> WalkOutcome {
    let options = WalkOptions {
        collect,
        ..WalkOptions::keep(Keep::At(keep))
    };
    walk_with(
        &mut Cursor::new(bytes),
        bytes.len() as u64,
        &WalkLimits::default(),
        options,
    )
    .unwrap()
}

fn walked(bytes: &[u8], keep: &[u64]) -> Walk {
    match walk_bytes(bytes, keep, true) {
        WalkOutcome::Walked(walk) => walk,
        WalkOutcome::Header(failure) => panic!("header: {failure:?}"),
    }
}

/// The bytes of the copy `plan` describes.
fn emitted(bytes: &[u8], plan: &Plan) -> Vec<u8> {
    let mut out = Vec::new();
    let mut sink = |chunk: &[u8]| -> Result<bool, ()> {
        out.extend_from_slice(chunk);
        Ok(true)
    };
    match emit(
        &mut Cursor::new(bytes),
        plan,
        &WalkLimits::default(),
        &mut sink,
    ) {
        Ok(()) => out,
        Err(EmitError::Source(error)) => panic!("source: {error}"),
        Err(EmitError::Sink(())) => panic!("sink"),
    }
}

fn assert_matches(content: &Content, committed: &MuxSummary, tolerance: Duration) {
    assert_eq!(
        (content.bytes, content.fragments, content.samples),
        (
            committed.bytes_written,
            committed.fragments,
            committed.samples
        )
    );
    assert!(
        content.duration.abs_diff(committed.duration) <= tolerance,
        "{:?} read, {:?} written",
        content.duration,
        committed.duration
    );
}

#[test]
fn every_cut_keeps_exactly_the_closed_clusters() {
    let written = record(MatroskaFlavor::Matroska, true);
    let file = &written.unfinished;
    assert!(
        written.checkpoints.len() >= 5,
        "{}",
        written.checkpoints.len()
    );
    let header = match walk_bytes(file, &[], false) {
        WalkOutcome::Walked(walk) => walk.init.end,
        WalkOutcome::Header(failure) => panic!("{failure:?}"),
    };
    let (mut cut_stops, mut header_cuts) = (0, 0);
    for cut in 0..=file.len() {
        let bytes = &file[..cut];
        let outcome = walk_bytes(bytes, &[], false);
        let walk = match outcome {
            WalkOutcome::Walked(walk) => walk,
            WalkOutcome::Header(failure) => {
                assert!(
                    cut < usize::try_from(header).unwrap(),
                    "cut {cut}: {failure:?}"
                );
                header_cuts += 1;
                assert_eq!(failure, HeaderFailure::Incomplete, "cut {cut}");
                continue;
            }
        };
        let closed = written
            .checkpoints
            .iter()
            .rev()
            .find(|checkpoint| checkpoint.bytes_written <= cut as u64);
        let recovered = walk.recovered();
        match closed {
            Some(checkpoint) => {
                assert_matches(&recovered, checkpoint, walk.duration_tolerance());
            }
            None => assert_eq!(recovered.fragments, 0, "cut {cut}"),
        }
        let at_a_checkpoint = closed.is_some_and(|c| c.bytes_written == cut as u64);
        if at_a_checkpoint || cut as u64 == walk.init.end {
            assert_eq!(walk.stop, Stop::EndOfFile, "cut {cut}");
        } else {
            assert!(
                matches!(walk.stop, Stop::Cut { .. }),
                "cut {cut}: {:?}",
                walk.stop
            );
            cut_stops += 1;
        }
    }
    println!(
        "{} cuts of a {}-byte unfinished Matroska file: {header_cuts} in its {header}-byte \
         header, {} clusters closed, {cut_stops} cuts after the header and off a closed cluster",
        file.len() + 1,
        file.len(),
        written.checkpoints.len(),
    );
}

#[test]
fn a_finished_file_is_whole_with_its_index() {
    for flavor in [MatroskaFlavor::Matroska, MatroskaFlavor::WebM] {
        if flavor == MatroskaFlavor::WebM {
            // WebM takes no AAC: the video alone.
            let sink = Shared {
                bytes: Arc::default(),
                rewrite: true,
            };
            let mut writer = MatroskaWriter::new(
                sink.clone(),
                flavor,
                vec![video_track()],
                Duration::from_secs(1),
            )
            .unwrap();
            for index in 0..10 {
                let at = Timestamp::new(index, 30);
                let packet = EncodedPacket {
                    video_codec: Some(VideoCodec::Vp9),
                    framing: PacketFraming::Raw,
                    data: Bytes::from_static(&[0x82, 0x49, 0x83]),
                    pts: at,
                    dts: at,
                    is_keyframe: index == 0,
                };
                writer.write_packet(0, &packet).unwrap();
            }
            let summary = writer.finish().unwrap();
            let walk = walked(&sink.snapshot(), &[]);
            assert!(walk.matroska().unwrap().webm);
            assert_eq!(walk.stop, Stop::EndOfFile);
            assert_matches(
                &walk.recovered(),
                &MuxSummary {
                    bytes_written: walk.last().end,
                    ..summary
                },
                walk.duration_tolerance(),
            );
            continue;
        }
        let written = record(flavor, true);
        let walk = walked(&written.finished, &[]);
        let layout = walk.matroska().unwrap();
        assert!(layout.ours && !layout.webm);
        assert_eq!(walk.stop, Stop::EndOfFile);
        assert!(walk.has_index, "the Cues end the file");
        assert_eq!(walk.len, written.summary.bytes_written);
        let recovered = walk.recovered();
        assert_eq!(
            (recovered.fragments, recovered.samples),
            (written.summary.fragments, written.summary.samples)
        );
        let tracks: Vec<(u32, TrackKind, &str, u64)> = recovered
            .tracks
            .iter()
            .map(|track| {
                (
                    track.track_id,
                    track.kind,
                    track.codec.as_str(),
                    track.samples,
                )
            })
            .collect();
        assert_eq!(
            tracks,
            [
                (1, TrackKind::Video, "vp09", 45),
                (2, TrackKind::Audio, "mp4a", 70)
            ]
        );
        println!(
            "finished: {} bytes, {} clusters, {} blocks, {:?} read, {:?} written",
            walk.len,
            recovered.fragments,
            recovered.samples,
            recovered.duration,
            written.summary.duration
        );
        assert!(recovered.duration.abs_diff(written.summary.duration) <= walk.duration_tolerance());
    }
}

#[test]
fn a_copy_of_every_cluster_is_the_finished_file_but_its_duration() {
    let written = record(MatroskaFlavor::Matroska, true);
    // A crash in finish, after the last cluster closed and before the
    // Cues: every cluster, sizes as the writer left them.
    let finished_clusters = walked(&written.finished, &[]).last().end;
    assert!(finished_clusters < written.summary.bytes_written);
    let crash = &written.finished[..usize::try_from(finished_clusters).unwrap()];
    let walk = walked(crash, &[]);
    assert_eq!(walk.stop, Stop::EndOfFile);
    let target = walk.recovered();
    let plan = Plan::for_target(&walk, &target).unwrap();
    let copy = emitted(crash, &plan);
    assert_eq!(copy.len() as u64, plan.len());
    assert_eq!(copy.len(), written.finished.len());
    assert_eq!(
        openrecord_muxing::scan_matroska(&copy).unwrap().created,
        Some(created()),
        "the copy keeps the DateUTC"
    );
    let differing: Vec<usize> = (0..copy.len())
        .filter(|&at| copy[at] != written.finished[at])
        .collect();
    let layout = walk.matroska().unwrap();
    let (duration_at, _) = layout.duration_room.unwrap();
    let value = usize::try_from(duration_at).unwrap() + 3;
    assert!(
        differing.iter().all(|at| (value..value + 8).contains(at)),
        "bytes differ at {differing:?}, the Duration's value is at {value}"
    );
    println!(
        "copy of all {} clusters: {} bytes, equal to the finished file but {} bytes of the \
         Duration's value; {} clusters of the unfinished file closed",
        target.fragments,
        copy.len(),
        differing.len(),
        written.checkpoints.len()
    );
}

#[test]
fn copies_of_cut_files_are_whole_and_hold_what_was_cut() {
    for rewrite in [true, false] {
        let written = record(MatroskaFlavor::Matroska, rewrite);
        let file = &written.unfinished;
        let mut count = 0;
        for cut in (0..=file.len()).step_by(7) {
            let bytes = &file[..cut];
            let Some(checkpoint) = written
                .checkpoints
                .iter()
                .rev()
                .find(|checkpoint| checkpoint.bytes_written <= cut as u64)
            else {
                continue;
            };
            // As a scan with the journal's durable record at the last
            // closed cluster.
            let keep = [checkpoint.bytes_written];
            let walk = walked(bytes, &keep);
            let target = walk.recovered();
            assert_matches(&target, checkpoint, walk.duration_tolerance());
            let plan =
                Plan::for_target(&walk, &target).unwrap_or_else(|| panic!("cut {cut}: no plan"));
            let copy = emitted(bytes, &plan);
            let copied = walked(&copy, &[]);
            let layout = copied.matroska().unwrap();
            assert_eq!(copied.stop, Stop::EndOfFile, "cut {cut}");
            assert!(copied.has_index, "cut {cut}: the copy has Cues");
            assert!(
                layout.open_clusters.is_empty(),
                "cut {cut}: every size known"
            );
            assert_eq!(copied.recovered(), target, "cut {cut}");
            assert_eq!(
                &copy[..usize::try_from(layout.segment_data_start).unwrap() - 8],
                &bytes[..usize::try_from(layout.segment_data_start).unwrap() - 8]
            );
            // The cue points name the clusters that start on a keyframe,
            // at the offsets they have in the recording.
            let cues: Vec<(u64, u64)> = layout
                .cues
                .iter()
                .map(|cue| (cue.time, cue.cluster_at))
                .collect();
            let source: Vec<(u64, u64)> = walk
                .matroska()
                .unwrap()
                .cues
                .iter()
                .filter(|cue| cue.cluster_end <= target.bytes)
                .map(|cue| (cue.time, cue.cluster_at))
                .collect();
            assert_eq!(cues, source, "cut {cut}");
            count += 1;
        }
        println!(
            "{}: {count} cuts copied, every copy whole with its sizes and Cues",
            if rewrite {
                "sizes filled in"
            } else {
                "pipe layout"
            }
        );
        assert!(count > 20);
    }
}

#[test]
fn an_open_cluster_at_the_end_is_kept_only_when_vouched_for() {
    let written = record(MatroskaFlavor::Matroska, false);
    let checkpoint = written.checkpoints[2];
    let cut = &written.unfinished[..usize::try_from(checkpoint.bytes_written).unwrap()];
    let alone = walked(cut, &[]);
    assert!(matches!(
        alone.stop,
        Stop::Cut {
            cut_fragment: Some(_)
        }
    ));
    assert_eq!(alone.recovered().fragments, 2);
    let vouched = walked(cut, &[checkpoint.bytes_written]);
    assert_eq!(vouched.stop, Stop::EndOfFile);
    assert_matches(
        &vouched.recovered(),
        &checkpoint,
        vouched.duration_tolerance(),
    );
    // Cut 2 bytes into the next cluster's ID: still the same with the
    // journal's word, cut without it.
    let longer = &written.unfinished[..cut.len() + 2];
    let vouched = walked(longer, &[checkpoint.bytes_written]);
    assert!(matches!(vouched.stop, Stop::Cut { .. }));
    assert_eq!(vouched.recovered().fragments, 3);
    assert_eq!(walked(longer, &[]).recovered().fragments, 2);
}

/// `file` with the first occurrence of `from` replaced by `to`.
fn replaced(file: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let at = file
        .windows(from.len())
        .position(|window| window == from)
        .unwrap();
    let mut out = file.to_vec();
    out[at..at + to.len()].copy_from_slice(to);
    out
}

/// The last packet of an Opus track sits in a `BlockGroup`, which says how
/// much of it is not sound (ADR-0310): it is read as any other block, not
/// taken for damage.
#[test]
fn an_opus_track_is_read_to_its_last_packet() {
    let sink = Shared {
        bytes: Arc::default(),
        rewrite: true,
    };
    let TrackConfig::Audio(track) = audio_track() else {
        unreachable!("an audio track");
    };
    let mut head = b"OpusHead".to_vec();
    head.extend_from_slice(&[1, 2, 0x38, 0x01, 0x80, 0xBB, 0, 0, 0, 0, 0]);
    let opus = TrackConfig::Audio(AudioTrackConfig {
        codec: AudioCodec::Opus,
        codec_config: Some(Bytes::from(head)),
        priming_samples: 312,
        frame_samples: 960,
        ..track
    });
    let mut writer = MatroskaWriter::new(
        sink.clone(),
        MatroskaFlavor::WebM,
        vec![opus],
        Duration::from_millis(250),
    )
    .unwrap();
    let packet = |k: i64| {
        let at = Timestamp::new(960 * k - 312, 48_000);
        EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::from(vec![0xFC, 0x5A, 0x5A]),
            pts: at,
            dts: at,
            is_keyframe: true,
        }
    };
    for k in 0..49 {
        writer.write_packet(0, &packet(k)).unwrap();
    }
    let last = packet(49);
    let end = Timestamp::new(last.dts.ticks + 500, 48_000);
    writer
        .write_packet(0, &EncodedPacket::audio_end(last.dts, end))
        .unwrap();
    writer.write_packet(0, &last).unwrap();
    let summary = writer.finish().unwrap();
    assert_eq!(summary.samples, 50);
    let walk = walked(&sink.snapshot(), &[]);
    assert_eq!(walk.stop, Stop::EndOfFile);
    assert_eq!(walk.recovered().samples, 50);
}

#[test]
fn damage_stops_the_walk_at_its_cluster() {
    let written = record(MatroskaFlavor::Matroska, true);
    let file = &written.unfinished;
    let walk = walked(file, &[]);
    let third = written.checkpoints[1].bytes_written;
    let third_at = usize::try_from(third).unwrap();
    // The third cluster: ID, 8-byte size, Timestamp, then its first
    // SimpleBlock (A3, size, track, offset, flags).
    let (timestamp, size, header) = crate::ebml::element_header(&file[third_at + 12..]).unwrap();
    assert_eq!(timestamp, id::TIMESTAMP);
    let block = third_at + 12 + header + usize::try_from(size.unwrap()).unwrap();
    assert_eq!(file[block], 0xA3);
    let (size_len, _) = crate::ebml::vint(&file[block + 1..]).unwrap();
    let flags = block + 1 + size_len + 3;
    let damaged = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut bytes = file.clone();
        change(&mut bytes);
        walked(&bytes, &[]).stop
    };
    let at_third = |defect| Stop::Damaged {
        fragment: 3,
        defect,
    };
    assert_eq!(
        damaged(&|bytes| bytes[flags] |= 0x02),
        at_third(Defect::MalformedHeader),
        "laced"
    );
    assert_eq!(
        damaged(&|bytes| bytes[block + 1 + size_len] = 0x85),
        at_third(Defect::UnknownTrack)
    );
    assert_eq!(
        damaged(&|bytes| bytes[block] = 0xA0),
        at_third(Defect::BoxSize),
        "a BlockGroup that holds no block"
    );
    assert_eq!(
        damaged(&|bytes| bytes[third_at] = 0),
        Stop::Unwritten,
        "blank where the cluster starts"
    );
    assert_eq!(
        damaged(&|bytes| bytes[third_at..third_at + 4].copy_from_slice(&[0x1A, 0x45, 0xDF, 0xA3])),
        at_third(Defect::UnexpectedBox)
    );
    assert_eq!(walk.recovered().fragments, written.checkpoints.len() as u64);
}

#[test]
fn other_writers_and_other_documents_are_told_apart() {
    let written = record(MatroskaFlavor::Matroska, true);
    let other = replaced(&written.finished, b"Open Record", b"Other Write");
    let walk = walked(&other, &[]);
    assert!(!walk.matroska().unwrap().ours);
    assert_eq!(walk.stop, Stop::EndOfFile, "still read whole");
    let not_matroska = replaced(&written.finished, b"matroska", b"matrosky");
    assert_eq!(
        walk_bytes(&not_matroska, &[], false),
        WalkOutcome::Header(HeaderFailure::NotIsoBmff)
    );
}

#[test]
fn classic_files_without_their_movie_are_told_apart() {
    // ftyp, then the classic writer's mdat header (size 1, a 64-bit size
    // of 16 until finished), then sample data.
    let mut file = vec![0, 0, 0, 16];
    file.extend_from_slice(b"ftypisom");
    file.extend_from_slice(&[0, 0, 2, 0]);
    file.extend_from_slice(&[0, 0, 0, 1]);
    file.extend_from_slice(b"mdat");
    file.extend_from_slice(&16_u64.to_be_bytes());
    file.extend_from_slice(&[0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0, 0x11, 0x22]);
    for cut in 24..=file.len() {
        assert_eq!(
            walk_bytes(&file[..cut], &[], false),
            WalkOutcome::Header(HeaderFailure::MovieMissing),
            "cut {cut}"
        );
    }
    // A finished one: ftyp, mdat, moov.
    let mut finished = file[..16].to_vec();
    finished.extend_from_slice(&[0, 0, 0, 12]);
    finished.extend_from_slice(b"mdat");
    finished.extend_from_slice(&[1, 2, 3, 4]);
    finished.extend_from_slice(&[0, 0, 0, 8]);
    finished.extend_from_slice(b"moov");
    assert_eq!(
        walk_bytes(&finished, &[], false),
        WalkOutcome::Header(HeaderFailure::NotFragmented)
    );
}

#[test]
fn a_block_time_past_any_number_is_damage_not_an_overflow() {
    assert_eq!(block_time(2, -1, 1_000_000), Some(1_000_000));
    assert_eq!(block_time(0, -5, 1_000), Some(-5_000));
    assert!(block_time(u64::MAX, 0, 1 << 62).is_some());
    assert_eq!(block_time(u64::MAX, i16::MAX, u64::MAX), None);
}

#[test]
fn what_a_walk_collects_stops_at_its_limit() {
    assert_eq!(collect_limit(&WalkLimits::default()), 1 << 20);
    // A pipe's clusters keep their unknown sizes: both kinds are collected.
    let written = record(MatroskaFlavor::Matroska, false);
    let file = written.unfinished.as_slice();
    let whole = walked(file, &[]);
    let layout = whole.matroska().unwrap();
    let collected = (layout.cues.len() + layout.open_clusters.len()) as u64;
    assert!(collected >= 2, "{collected}");
    let walk_at = |collect, entries: u64| {
        let limits = WalkLimits {
            index: 16 * entries,
            ..WalkLimits::default()
        };
        let options = WalkOptions {
            collect,
            ..WalkOptions::keep(Keep::At(&[]))
        };
        match walk_with(&mut Cursor::new(file), file.len() as u64, &limits, options).unwrap() {
            WalkOutcome::Walked(walk) => walk,
            WalkOutcome::Header(failure) => panic!("header: {failure:?}"),
        }
    };
    // Exactly what the file needs: the same walk as without a limit.
    assert_eq!(walk_at(true, collected).recovered(), whole.recovered());
    // One short: the cluster that would pass it is not kept.
    let limited = walk_at(true, collected - 1);
    assert!(
        matches!(
            limited.stop,
            Stop::Damaged {
                defect: Defect::TooLarge,
                ..
            }
        ),
        "{:?}",
        limited.stop
    );
    assert!(limited.recovered().fragments < whole.recovered().fragments);
    // Collecting nothing, the same limit reads the file to its end.
    assert_eq!(walk_at(false, collected - 1).recovered(), whole.recovered());
}
