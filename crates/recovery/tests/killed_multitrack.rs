//! A recording with sound killed mid-way (TASK.md 6.1u; ADR-0025,
//! ADR-0073, ADR-0074).
//!
//! A child process (this test binary, run again) records in real time, as
//! the app does: the video and four AAC tracks of different layouts (mono,
//! stereo, 5.1 and 7.1, the last one starting a quarter of a second after
//! the others), each from its own packet stream, through the real
//! multitrack mux loop of `openrecord-application` (`run_multitrack_mux_loop`
//! with `SyncPolicy::EveryCheckpoint`) into the real fragmented MP4 or
//! Matroska writer of `openrecord-muxing`, on a real recording file made by
//! [`create_recording_file`], journaled by a real journal made by
//! [`create_journal_file`]. Once the journal confirms 8 fragments (or
//! clusters) on disk, the parent kills the child, as a crash or the task
//! manager would.
//!
//! What it left is then scanned (the folder must not change), repaired
//! twice (the confirmed part only, then every complete fragment) and each
//! copy validated. Each copy is read back with a reader of its own here,
//! not the recovery code: every track is there in order, each audio track
//! with its channel count and its `AudioSpecificConfig`, and each track
//! holds exactly the first packets it was given (the late track from its
//! first one), byte for byte, at the time they were stamped with relative
//! to the first picture, so audio and video stay in sync: exactly for
//! fragmented MP4, to the millisecond Matroska stores times in. The
//! confirmed copy holds every track up to the journal's last durable
//! checkpoint, and the whole copy at least that much.
//!
//! Not covered here: a real power cut (`faults.rs` simulates one), audio
//! that decodes (the AAC packets are synthetic bytes; nothing here
//! decodes), and the app's own recording path above the mux loop.

mod support;

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use bytes::Bytes;
use crossbeam_channel::{unbounded, Sender};
use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::encoding::{AudioCodec, EncodedPacket, PacketFraming};
use openrecord_application::ports::muxing::{AudioTrackConfig, ContainerWriter, TrackConfig};
use openrecord_application::ports::recovery::{
    Content, RecoveryPort, RepairExtent, SessionScan, TrackKind,
};
use openrecord_application::services::multitrack_mux::run_multitrack_mux_loop;
use openrecord_application::services::mux_loop::{Durability, SyncPolicy};
use openrecord_media_core::Timestamp;
use openrecord_muxing::{scan_matroska, Fmp4MultitrackWriter, MatroskaFlavor, MatroskaWriter};
use openrecord_recovery::{
    create_journal_file, create_recording_file, journal_path_for, read_journal, FileRecovery,
    JournalHeader, JournalState, RecoveryConfig,
};
use support::{assert_same, fresh_dir, packet_for_tests, snapshot, track_for_tests};

/// Set for the child process: the folder to record in.
const CHILD_DIR: &str = "OPENRECORD_KILLED_SOUND_DIR";
/// Set for the child process: `fmp4` or `mkv`.
const CHILD_CONTAINER: &str = "OPENRECORD_KILLED_SOUND_CONTAINER";
/// Seconds the child would record if never killed.
const CHILD_SECONDS: i64 = 60;
/// Fragments (or clusters) the journal must confirm before the kill.
const CONFIRMED: u64 = 8;

/// A keyframe every half second at 30 fps.
const GOP: i64 = 15;
/// Longest fragmented MP4 fragment.
const FRAGMENT: Duration = Duration::from_millis(100);
/// Longest Matroska cluster.
const CLUSTER: Duration = Duration::from_millis(250);

/// Where the first picture sits on the capture clock, in seconds.
const START: i64 = 7;
/// Sample rate of every audio track.
const RATE: i64 = 48_000;
/// Samples per AAC packet.
const AAC: i64 = 1024;
/// Encoder delay of every audio track: its first packet starts this many
/// samples before the first picture, as an AAC encoder stamps it.
const PRIMING: i64 = 1024;
/// The first packet of the late track ([`LAYOUTS`]' last): about 256 ms
/// after the others.
const LATE_FIRST: i64 = 12;

/// An audio track of the recording.
#[derive(Debug, Clone, Copy)]
struct Layout {
    name: &'static str,
    channels: u8,
    /// AAC-LC at 48 kHz with this layout's channel configuration.
    asc: [u8; 2],
    /// Its first packet.
    first: i64,
}

/// Mono, stereo, 5.1 and 7.1 (AAC channel configurations 1, 2, 6 and 7).
const LAYOUTS: [Layout; 4] = [
    Layout {
        name: "Mono",
        channels: 1,
        asc: [0x11, 0x88],
        first: 0,
    },
    Layout {
        name: "Stereo",
        channels: 2,
        asc: [0x11, 0x90],
        first: 0,
    },
    Layout {
        name: "Surround 5.1",
        channels: 6,
        asc: [0x11, 0xB0],
        first: 0,
    },
    Layout {
        name: "Surround 7.1",
        channels: 8,
        asc: [0x11, 0xB8],
        first: LATE_FIRST,
    },
];

/// The containers of the cases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Fmp4,
    Mkv,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Fmp4 => "fmp4",
            Self::Mkv => "mkv",
        }
    }

    fn from_label(label: &str) -> Self {
        match label {
            "fmp4" => Self::Fmp4,
            "mkv" => Self::Mkv,
            other => panic!("unknown container {other}"),
        }
    }

    fn media(self) -> &'static str {
        match self {
            Self::Fmp4 => "sound.mp4",
            Self::Mkv => "sound.mkv",
        }
    }

    /// How far a time read back may be from the one stamped, in
    /// nanoseconds: none in MP4, half a Matroska millisecond.
    fn tolerance_ns(self) -> i128 {
        match self {
            Self::Fmp4 => 0,
            Self::Mkv => 500_000,
        }
    }
}

fn audio_config(index: usize) -> AudioTrackConfig {
    let layout = LAYOUTS[index];
    AudioTrackConfig {
        codec: AudioCodec::Aac,
        sample_rate: 48_000,
        channels: layout.channels,
        timescale: 48_000,
        codec_config: Some(Bytes::copy_from_slice(&layout.asc)),
        priming_samples: u32::try_from(PRIMING).unwrap(),
        frame_samples: u32::try_from(AAC).unwrap(),
        name: layout.name.into(),
        language: *b"und",
        default: index == 0,
        avg_bitrate: 64_000 * u32::from(layout.channels),
        max_bitrate: 64_000 * u32::from(layout.channels),
    }
}

fn tracks() -> Vec<TrackConfig> {
    let mut tracks = vec![TrackConfig::Video(track_for_tests())];
    tracks.extend((0..LAYOUTS.len()).map(|index| TrackConfig::Audio(audio_config(index))));
    tracks
}

/// Frame `index`, on the capture clock.
fn video_packet(index: i64) -> EncodedPacket {
    let mut packet = packet_for_tests(index, index % GOP == 0);
    packet.pts = Timestamp::new(START * 30 + index, 30);
    packet.dts = packet.pts;
    packet
}

/// AAC packet `index` of audio track `track`: bytes that differ per
/// track, packet and position, so a packet of another track, another
/// index or cut short does not match. Longer with more channels, as AAC
/// packets are.
fn audio_packet(track: usize, index: i64) -> EncodedPacket {
    let channels = usize::from(LAYOUTS[track].channels);
    let index_bytes = usize::try_from(index).unwrap();
    let len = 16 * channels + (index_bytes + track) % 13 * 5;
    let data: Vec<u8> = (0..len)
        .map(|at| u8::try_from((track * 61 + index_bytes * 7 + at) & 0xFF).unwrap())
        .collect();
    let pts = Timestamp::new(START * RATE - PRIMING + index * AAC, 48_000);
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: Bytes::from(data),
        pts,
        dts: pts,
        is_keyframe: true,
    }
}

/// When packet `index` of a stream with packets of `period` ticks of
/// `scale` is ready, from the start of the recording.
fn due(index: i64, period: i64, scale: i64) -> Duration {
    let nanos = index * period * 1_000_000_000 / scale;
    Duration::from_nanos(u64::try_from(nanos).unwrap())
}

/// Send every packet when an encoder would have it: frame `i` at `i / 30`
/// s, audio packet `n` once its last sample was captured. Stops when the
/// loop is gone.
fn feed(video: &Sender<EncodedPacket>, audio: &[Sender<EncodedPacket>]) {
    let start = Instant::now();
    let frames = CHILD_SECONDS * 30;
    let (mut frame, mut packet) = (0_i64, 0_i64);
    while frame < frames {
        let video_due = due(frame, 1, 30);
        let audio_due = due(packet, AAC, RATE);
        let next = video_due.min(audio_due);
        if let Some(wait) = next.checked_sub(start.elapsed()) {
            std::thread::sleep(wait);
        }
        if video_due <= audio_due {
            if video.send(video_packet(frame)).is_err() {
                return;
            }
            frame += 1;
        } else {
            for (track, send) in audio.iter().enumerate() {
                if packet >= LAYOUTS[track].first && send.send(audio_packet(track, packet)).is_err()
                {
                    return;
                }
            }
            packet += 1;
        }
    }
}

/// The child of the killed-process tests: records with sound in real
/// time until it is killed. Does nothing in a normal run.
#[test]
fn child_records_with_sound_until_killed() {
    let Some(dir) = std::env::var_os(CHILD_DIR) else {
        return;
    };
    let kind = Kind::from_label(&std::env::var(CHILD_CONTAINER).unwrap());
    let media = Path::new(&dir).join(kind.media());
    let file = create_recording_file(&media).unwrap();
    let header = JournalHeader {
        session: 11,
        media: kind.media().into(),
        container: kind.label().into(),
    };
    let journal = create_journal_file(&media, &header).unwrap();
    let writer: Box<dyn ContainerWriter> = match kind {
        Kind::Fmp4 => Box::new(Fmp4MultitrackWriter::new(file, tracks(), FRAGMENT).unwrap()),
        Kind::Mkv => Box::new(
            MatroskaWriter::new(file, MatroskaFlavor::Matroska, tracks(), CLUSTER).unwrap(),
        ),
    };
    let (video, video_packets) = unbounded();
    let mut inputs = vec![(0, video_packets)];
    let mut audio = Vec::new();
    for track in 0..LAYOUTS.len() {
        let (send, packets) = unbounded();
        audio.push(send);
        inputs.push((track + 1, packets));
    }
    let feeder = std::thread::spawn(move || feed(&video, &audio));
    let (_canceller, cancel) = cancellation_pair();
    run_multitrack_mux_loop(
        writer,
        inputs,
        Durability {
            policy: SyncPolicy::EveryCheckpoint,
            journal: Some(Box::new(journal)),
        },
        &cancel,
    );
    feeder.join().unwrap();
}

/// Run the child for `kind` in `dir`, and kill it once its journal
/// confirms [`CONFIRMED`] fragments on disk.
fn record_and_kill(dir: &Path, kind: Kind) {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "child_records_with_sound_until_killed",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_DIR, dir)
        .env(CHILD_CONTAINER, kind.label())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let journal_path = journal_path_for(&dir.join(kind.media()));
    let deadline = Instant::now() + Duration::from_secs(CHILD_SECONDS.unsigned_abs());
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            panic!("the child stopped by itself: {status}");
        }
        let fragments = fs::read(&journal_path)
            .ok()
            .and_then(|data| read_journal(&data).ok())
            .and_then(|journal| journal.last_durable_checkpoint)
            .map_or(0, |checkpoint| checkpoint.committed.fragments);
        if fragments >= CONFIRMED {
            break;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the child journaled {fragments} fragments in {CHILD_SECONDS} s");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    child.kill().unwrap();
    let status = child.wait().unwrap();
    assert!(!status.success(), "the child was killed");
}

/// One track of a file, read back.
#[derive(Debug, Default)]
struct ReadTrack {
    /// Channels of an audio track.
    channels: Option<u64>,
    /// Its codec configuration: the `AudioSpecificConfig` of AAC.
    config: Option<Vec<u8>>,
    /// Its samples in order: when each is presented, in ticks of `scale`
    /// per second from the first picture, and its bytes.
    samples: Vec<(i128, Vec<u8>)>,
    /// Ticks per second of the sample times.
    scale: i128,
}

// ------------------------------------------------------------ fragmented MP4

fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(data[at..at + 4].try_into().unwrap())
}

fn u64_at(data: &[u8], at: usize) -> u64 {
    u64::from_be_bytes(data[at..at + 8].try_into().unwrap())
}

/// Every whole box of `data`: where it starts, its type and its payload.
/// A box cut short ends the list.
fn boxes(data: &[u8]) -> Vec<(usize, [u8; 4], &[u8])> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 8 <= data.len() {
        let size = u32_at(data, at) as usize;
        let kind: [u8; 4] = data[at + 4..at + 8].try_into().unwrap();
        let (header, size) = if size == 1 {
            (16, usize::try_from(u64_at(data, at + 8)).unwrap())
        } else {
            (8, size)
        };
        assert!(size >= header, "a box of {size} bytes");
        if at + size > data.len() {
            break;
        }
        out.push((at, kind, &data[at + header..at + size]));
        at += size;
    }
    out
}

fn child_box(body: &[u8], kind: [u8; 4]) -> &[u8] {
    find_box(body, kind).unwrap_or_else(|| panic!("no {} box", String::from_utf8_lossy(&kind)))
}

fn find_box(body: &[u8], kind: [u8; 4]) -> Option<&[u8]> {
    boxes(body)
        .into_iter()
        .find(|(_, found, _)| *found == kind)
        .map(|(_, _, body)| body)
}

/// A descriptor of an `esds` at `at`: its tag, and its body.
fn descriptor(data: &[u8], at: usize) -> (u8, &[u8]) {
    let tag = data[at];
    let mut len = 0_usize;
    let mut next = at + 1;
    loop {
        let byte = data[next];
        next += 1;
        len = (len << 7) | usize::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            break;
        }
    }
    (tag, &data[next..next + len])
}

/// The `AudioSpecificConfig` of an `esds` payload.
fn esds_config(esds: &[u8]) -> Vec<u8> {
    // Version and flags, then the ES_Descriptor: ES_ID and flags (no
    // optional fields), then the DecoderConfigDescriptor: object type,
    // stream type, buffer size and bitrates, then the
    // DecoderSpecificInfo.
    let (tag, es) = descriptor(esds, 4);
    assert_eq!(tag, 0x03);
    assert_eq!(es[2], 0, "no optional ES_Descriptor fields");
    let (tag, decoder) = descriptor(es, 3);
    assert_eq!(tag, 0x04);
    assert_eq!(decoder[0], 0x40, "MPEG-4 audio");
    let (tag, specific) = descriptor(decoder, 13);
    assert_eq!(tag, 0x05);
    specific.to_vec()
}

/// A track of the `moov`: its ID, timescale, where its edit list starts
/// presentation, and what its sample entry says.
fn read_trak(trak: &[u8]) -> (u32, ReadTrack, i128) {
    let tkhd = child_box(trak, *b"tkhd");
    let id = u32_at(tkhd, if tkhd[0] == 1 { 20 } else { 12 });
    let mdia = child_box(trak, *b"mdia");
    let mdhd = child_box(mdia, *b"mdhd");
    let scale = u32_at(mdhd, if mdhd[0] == 1 { 20 } else { 12 });
    let edit = find_box(trak, *b"edts").map_or(0, |edts| {
        let elst = child_box(edts, *b"elst");
        assert!(u32_at(elst, 4) >= 1, "an edit");
        if elst[0] == 1 {
            i128::from(i64::from_be_bytes(elst[16..24].try_into().unwrap()))
        } else {
            i128::from(i32::from_be_bytes(elst[12..16].try_into().unwrap()))
        }
    });
    let stbl = child_box(child_box(mdia, *b"minf"), *b"stbl");
    let stsd = child_box(stbl, *b"stsd");
    assert_eq!(u32_at(stsd, 4), 1, "one sample entry");
    let (_, entry, body) = boxes(&stsd[8..])[0];
    let mut read = ReadTrack {
        scale: i128::from(scale),
        ..ReadTrack::default()
    };
    if &entry == b"mp4a" {
        read.channels = Some(u64::from(u16::from_be_bytes([body[16], body[17]])));
        read.config = Some(esds_config(child_box(&body[28..], *b"esds")));
    }
    (id, read, edit)
}

/// Every track of a fragmented MP4 file, in track ID order, with the
/// samples of its whole fragments.
fn read_fmp4(data: &[u8]) -> Vec<ReadTrack> {
    let top = boxes(data);
    let moov = top
        .iter()
        .find(|(_, kind, _)| kind == b"moov")
        .expect("a moov")
        .2;
    let mut tracks = Vec::new();
    let mut edits = Vec::new();
    for (_, kind, body) in boxes(moov) {
        if &kind == b"trak" {
            let (id, track, edit) = read_trak(body);
            assert_eq!(id as usize, tracks.len() + 1, "track IDs in order");
            tracks.push(track);
            edits.push(edit);
        }
    }
    let mut next = vec![None::<i128>; tracks.len()];
    for (index, (at, kind, moof)) in top.iter().enumerate() {
        if kind != b"moof" {
            continue;
        }
        assert_eq!(&top[index + 1].1, b"mdat", "a moof and its mdat");
        for (_, kind, traf) in boxes(moof) {
            if &kind != b"traf" {
                continue;
            }
            let tfhd = child_box(traf, *b"tfhd");
            let track = u32_at(tfhd, 4) as usize - 1;
            assert_eq!(
                u32_at(tfhd, 0) & 0x00FF_FFFF,
                0x02_0000,
                "default-base-is-moof"
            );
            let tfdt = child_box(traf, *b"tfdt");
            let mut time = if tfdt[0] == 1 {
                i128::from(u64_at(tfdt, 4))
            } else {
                i128::from(u32_at(tfdt, 4))
            };
            if let Some(expected) = next[track] {
                assert_eq!(
                    time,
                    expected,
                    "track {}: a gap between fragments",
                    track + 1
                );
            }
            let trun = child_box(traf, *b"trun");
            let flags = u32_at(trun, 0) & 0x00FF_FFFF;
            assert_eq!(flags & 0x0705, 0x0701, "offset, duration, size, flags");
            let stride = if flags & 0x0800 == 0 { 12 } else { 16 };
            let count = u32_at(trun, 4) as usize;
            let mut offset = at + usize::try_from(u32_at(trun, 8)).unwrap();
            for sample in 0..count {
                let entry = 12 + sample * stride;
                let duration = i128::from(u32_at(trun, entry));
                let size = u32_at(trun, entry + 4) as usize;
                let presented = time - edits[track];
                let bytes = data[offset..offset + size].to_vec();
                tracks[track].samples.push((presented, bytes));
                offset += size;
                time += duration;
            }
            next[track] = Some(time);
        }
    }
    tracks
}

// ------------------------------------------------------------------ Matroska

/// Every track of a Matroska file, in file order, with the blocks of its
/// whole clusters, presented at their time minus the track's codec delay.
fn read_mkv(data: &[u8]) -> Vec<ReadTrack> {
    let scan = scan_matroska(data).unwrap();
    let scale = i128::from(scan.timestamp_scale_ns);
    scan.tracks
        .iter()
        .enumerate()
        .map(|(index, track)| {
            assert_eq!(track.number, index as u64 + 1, "track numbers in order");
            let delay = i128::from(track.codec_delay_ns);
            ReadTrack {
                channels: track.channels,
                config: (track.track_type == 2)
                    .then(|| track.codec_private.clone().unwrap_or_default()),
                samples: scan
                    .blocks
                    .iter()
                    .filter(|block| block.track == track.number)
                    .map(|block| {
                        (
                            i128::from(block.time) * scale - delay,
                            data[block.payload.clone()].to_vec(),
                        )
                    })
                    .collect(),
                scale: 1_000_000_000,
            }
        })
        .collect()
}

// -------------------------------------------------------------------- checks

/// `time` ticks of `scale` per second is `expected` ticks of
/// `expected_scale`, to within `tolerance_ns`.
fn same_time(
    (time, scale): (i128, i128),
    (expected, expected_scale): (i128, i128),
    tolerance_ns: i128,
) -> bool {
    let gap = (time * expected_scale - expected * scale).abs();
    gap * 1_000_000_000 <= tolerance_ns * scale * expected_scale
}

/// A copy read back holds every track of the recording in order, each
/// audio track with its layout, and exactly the first packets each track
/// was given, byte for byte, at their time from the first picture; as
/// many as `content` says.
fn check_copy(kind: Kind, tracks: &[ReadTrack], content: &Content) {
    assert_eq!(tracks.len(), 1 + LAYOUTS.len(), "every track");
    assert_eq!(content.tracks.len(), tracks.len());
    let tolerance = kind.tolerance_ns();
    let video = &tracks[0];
    assert_eq!((video.channels, &video.config), (None, &None));
    for (index, (time, bytes)) in video.samples.iter().enumerate() {
        let index = i64::try_from(index).unwrap();
        // Stored without its temporal delimiter, as the AV1 bindings of
        // both containers say.
        let sent = video_packet(index);
        assert_eq!(&sent.data[..2], &[0x12, 0x00]);
        assert!(*bytes == sent.data[2..], "{kind:?}: frame {index} differs");
        assert!(
            same_time((*time, video.scale), (i128::from(index), 30), tolerance),
            "{kind:?}: frame {index} at {time}/{}",
            video.scale
        );
    }
    for (track, layout) in LAYOUTS.iter().enumerate() {
        let read = &tracks[track + 1];
        let name = layout.name;
        assert_eq!(
            read.channels,
            Some(u64::from(layout.channels)),
            "{kind:?} {name}"
        );
        let config = read.config.as_deref().unwrap();
        assert_eq!(config, &layout.asc, "{kind:?} {name}");
        let channel_configuration = (config[1] >> 3) & 0x0F;
        let expected = if layout.channels == 8 {
            7
        } else {
            layout.channels
        };
        assert_eq!(channel_configuration, expected, "{kind:?} {name}");
        for (sample, (time, bytes)) in read.samples.iter().enumerate() {
            let packet = layout.first + i64::try_from(sample).unwrap();
            let sent = audio_packet(track, packet);
            assert!(
                *bytes == sent.data,
                "{kind:?} {name}: packet {packet} differs"
            );
            // Stamped `START + (packet * AAC - PRIMING) / RATE`: from the
            // first picture, `packet * AAC - PRIMING` samples.
            let expected = i128::from(packet * AAC - PRIMING);
            assert!(
                same_time((*time, read.scale), (expected, i128::from(RATE)), tolerance),
                "{kind:?} {name}: packet {packet} at {time}/{} instead of {expected}/{RATE}",
                read.scale
            );
        }
    }
    let counts: Vec<u64> = tracks
        .iter()
        .map(|track| track.samples.len() as u64)
        .collect();
    let held: Vec<u64> = content.tracks.iter().map(|track| track.samples).collect();
    assert_eq!(
        counts, held,
        "{kind:?}: the copy holds what the recovery says"
    );
}

/// `content` lists the video then every audio track, none empty, each
/// ending near the video: a fragment holds the audio its video covered
/// when it was cut, give or take the packets in flight: 300 ms at most.
fn check_content(kind: Kind, content: &Content, what: &str) {
    assert_eq!(content.tracks.len(), 1 + LAYOUTS.len(), "{kind:?} {what}");
    let video = &content.tracks[0];
    assert_eq!((video.track_id, video.kind), (1, TrackKind::Video));
    for (index, track) in content.tracks[1..].iter().enumerate() {
        assert_eq!(
            (track.track_id, track.kind, track.codec.as_str()),
            (u32::try_from(index).unwrap() + 2, TrackKind::Audio, "mp4a"),
            "{kind:?} {what}"
        );
        assert!(
            track.samples > 0,
            "{kind:?} {what}: track {} is empty",
            index + 2
        );
        let gap = track.duration.abs_diff(video.duration);
        assert!(
            gap <= CLUSTER + Duration::from_millis(50),
            "{kind:?} {what}: {:?} of {} for {:?} of video",
            track.duration,
            LAYOUTS[index].name,
            video.duration
        );
    }
    assert_eq!(
        content
            .tracks
            .iter()
            .map(|track| track.samples)
            .sum::<u64>(),
        content.samples
    );
}

fn journal_of(dir: &Path, kind: Kind) -> JournalState {
    read_journal(&fs::read(journal_path_for(&dir.join(kind.media()))).unwrap()).unwrap()
}

/// Scan `dir`, which must not change, and return the recording's session.
fn scan_session(recovery: &FileRecovery, dir: &Path, kind: Kind) -> SessionScan {
    let before = snapshot(dir);
    let found = recovery.scan(dir, &[]).unwrap();
    assert_same(&before, &snapshot(dir));
    found
        .sessions
        .into_iter()
        .find(|session| session.media_name() == kind.media())
        .expect("the recording is found")
}

/// Repair `session` as far as `extent` says, which must add only the copy
/// to `dir`, validate the copy and return what it holds and its bytes.
fn repair(
    recovery: &FileRecovery,
    dir: &Path,
    session: &SessionScan,
    extent: RepairExtent,
) -> (Content, Vec<u8>) {
    let (_canceller, cancel) = cancellation_pair();
    let before = snapshot(dir);
    let output = recovery.repair(session, extent, &cancel).unwrap();
    let mut after = snapshot(dir);
    let added = output.output.file_name().unwrap().to_str().unwrap();
    assert!(after.remove(added).is_some(), "the copy was not written");
    assert_same(&before, &after);
    let validation = recovery.validate(session, &output.output, &cancel).unwrap();
    assert!(validation.passed, "{validation}");
    assert_eq!(validation.found.as_ref(), Some(&output.content));
    (output.content, fs::read(&output.output).unwrap())
}

/// Per-track samples of `content`.
fn samples(content: &Content) -> Vec<u64> {
    content.tracks.iter().map(|track| track.samples).collect()
}

fn killed_with_sound(kind: Kind) {
    let dir = fresh_dir(&format!("killed_sound_{}", kind.label()));
    record_and_kill(&dir, kind);
    let media = fs::read(dir.join(kind.media())).unwrap();
    let journal = journal_of(&dir, kind);
    assert_eq!(journal.finalized, None);
    let durable = journal.last_durable_checkpoint.unwrap().committed;
    assert!(durable.fragments >= CONFIRMED);
    assert!(durable.bytes_written <= media.len() as u64);

    let recovery = FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    });
    let session = scan_session(&recovery, &dir, kind);
    assert!(session.status.is_repairable(), "{}", session.status);
    let confirmed = session.confirmed.clone().expect("a confirmed part");
    let held = session.recoverable.clone().unwrap();
    assert_eq!(
        (confirmed.bytes, confirmed.fragments, confirmed.samples),
        (durable.bytes_written, durable.fragments, durable.samples),
        "{kind:?}: the confirmed part is the journal's last durable checkpoint"
    );
    assert!(held.bytes >= confirmed.bytes && held.bytes <= media.len() as u64);
    check_content(kind, &confirmed, "confirmed");
    check_content(kind, &held, "recoverable");
    for (held, confirmed) in samples(&held).iter().zip(samples(&confirmed)) {
        assert!(
            *held >= confirmed,
            "{kind:?}: a track lost confirmed samples"
        );
    }

    let read = |copy: &[u8]| match kind {
        Kind::Fmp4 => read_fmp4(copy),
        Kind::Mkv => read_mkv(copy),
    };
    let (content, copy) = repair(&recovery, &dir, &session, RepairExtent::ConfirmedOnly);
    assert_eq!(content, confirmed, "{kind:?}: the confirmed copy");
    check_copy(kind, &read(&copy), &content);
    let (content, copy) = repair(&recovery, &dir, &session, RepairExtent::AllComplete);
    assert_eq!(content, held, "{kind:?}: the whole copy");
    check_copy(kind, &read(&copy), &content);
    if kind == Kind::Fmp4 {
        // A killed process loses nothing the OS took: the copy is the
        // start of the file, byte for byte.
        assert!(copy == media[..copy.len()]);
    }
    println!(
        "{kind:?}: killed at {} bytes; confirmed {} fragments, {:?} samples per track; \
         recovered {} fragments, {:?} samples per track, {:?}",
        media.len(),
        confirmed.fragments,
        samples(&confirmed),
        held.fragments,
        samples(&held),
        held.duration
    );
}

#[test]
fn a_killed_fragmented_mp4_recording_keeps_every_audio_track_in_sync() {
    killed_with_sound(Kind::Fmp4);
}

#[test]
fn a_killed_matroska_recording_keeps_every_audio_track_in_sync() {
    killed_with_sound(Kind::Mkv);
}
