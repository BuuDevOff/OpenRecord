//! The packet store over synthetic packets: records come back exactly,
//! the capacity holds, positions wrap, the oldest records leave, a
//! stalled cursor is told it was overrun, gaps and epochs are reported,
//! the keyframe index never gives a newer keyframe, and a damaged record
//! is refused.

mod concurrent;
mod fuzz;
mod hand_off;
mod moving;
mod random;
mod retention;

use std::sync::Arc;

use openrecord_media_core::{ColorSpace, FrameRate};

use super::record::Crc32;
use super::*;
use crate::ports::encoding::AudioCodec;
use crate::ports::muxing::{AudioTrackConfig, VideoTrackConfig};

/// Frames per GOP: 2 s at 30 fps, as the desktop stream settings.
pub(super) const GOP: i64 = 60;
/// One frame at 30 fps, in nanoseconds.
pub(super) const FRAME_NS: i64 = 33_333_333;

pub(super) fn video_track() -> TrackConfig {
    TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::H264,
        width: 16,
        height: 16,
        frame_rate: FrameRate::FPS_30,
        timescale: 90_000,
        codec_config: Some(Bytes::from_static(&[1, 0x64, 0, 0x1f])),
        color_space: ColorSpace::BT709_SDR,
    })
}

pub(super) fn audio_track() -> TrackConfig {
    TrackConfig::Audio(AudioTrackConfig {
        codec: AudioCodec::Aac,
        sample_rate: 48_000,
        channels: 2,
        timescale: 48_000,
        codec_config: Some(Bytes::from_static(&[0x11, 0x90])),
        priming_samples: 0,
        frame_samples: 1024,
        name: "Program".into(),
        language: *b"und",
        default: true,
        avg_bitrate: 160_000,
        max_bitrate: 160_000,
    })
}

/// The payload of packet `index`: `size` bytes that name it, so a read
/// of the wrong bytes shows.
pub(super) fn payload(index: i64, size: usize) -> Vec<u8> {
    let seed = index.to_le_bytes();
    (0..size)
        .map(|at| seed[at % 8] ^ u8::try_from(at % 251).unwrap_or(0))
        .collect()
}

/// Video frame `index` at 30 fps with `size` bytes; a keyframe every
/// [`GOP`] frames.
pub(super) fn frame(index: i64, size: usize) -> EncodedPacket {
    EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::LengthPrefixed4,
        data: Bytes::from(payload(index, size)),
        pts: Timestamp::new(index * 3000 + 6000, 90_000),
        dts: Timestamp::new(index * 3000, 90_000),
        is_keyframe: index % GOP == 0,
    }
}

/// The capture time of frame `index`, from a media clock that started
/// at 5 s.
pub(super) fn captured(index: i64) -> Timestamp {
    Timestamp::from_nanos(5_000_000_000 + index * FRAME_NS)
}

/// AAC packet `index` at 48 kHz.
pub(super) fn aac(index: i64) -> EncodedPacket {
    let at = Timestamp::new(index * 1024, 48_000);
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: Bytes::from(payload(-index - 1, 32)),
        pts: at,
        dts: at,
        is_keyframe: true,
    }
}

pub(super) fn store(capacity: u64, segment: usize) -> (PacketStore, StoreWriter) {
    PacketStore::new(
        Box::new(MemoryMedium::with_segment(capacity, segment)),
        StoreSettings::default(),
    )
}

pub(super) fn delay(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).expect("within the limit")
}

/// Read the next record that is not an epoch change.
pub(super) fn next_record(cursor: &mut Cursor, buf: &mut Vec<u8>) -> Result<Read, StoreError> {
    loop {
        match cursor.next(buf)? {
            Read::Epoch(_) => {}
            read => return Ok(read),
        }
    }
}

fn record_size(packet: &EncodedPacket) -> u64 {
    HEADER_LEN as u64 + packet.data.len() as u64
}

#[test]
fn the_checksum_is_crc_32_of_ieee_802_3() {
    assert_eq!(Crc32::new().update(b"123456789").finish(), 0xCBF4_3926);
    assert_eq!(Crc32::new().finish(), 0);
    // Whatever the length and wherever it is cut, the same as one bit at a
    // time.
    let bytes: Vec<u8> = (0_u32..75)
        .map(|i| (i * 151 + 7).to_le_bytes()[0])
        .collect();
    for end in 0..=bytes.len() {
        let slow = bytes[..end].iter().fold(!0_u32, |crc, &byte| {
            (0..8).fold(crc ^ u32::from(byte), |crc, _| {
                (crc >> 1) ^ (0xEDB8_8320 * (crc & 1))
            })
        });
        let (head, tail) = bytes[..end].split_at(end / 3);
        assert_eq!(Crc32::new().update(&bytes[..end]).finish(), !slow);
        assert_eq!(Crc32::new().update(head).update(tail).finish(), !slow);
    }
    let whole = Crc32::new().update(b"hello world").finish();
    let split = Crc32::new().update(b"hello").update(b" world").finish();
    assert_eq!(whole, split);
}

#[test]
fn a_header_decodes_to_what_was_encoded() {
    let header = Header {
        kind: Kind::Packet,
        keyframe: true,
        track: 3,
        video_codec: Some(VideoCodec::Av1),
        framing: PacketFraming::Obu,
        epoch: 7,
        length: 1234,
        checksum: 0xDEAD_BEEF,
        pts: Timestamp::new(-5, 48_000),
        dts: Timestamp::new(i64::MAX, 90_000),
        dropped: 9,
        capture: i64::MIN,
    };
    let raw = header.encode();
    assert_eq!(Header::decode(&raw), Some(header));
    for at in [0, 1, 2, 3, 5, 6, 7] {
        let mut damaged = raw;
        damaged[at] = 0xFF;
        assert_eq!(Header::decode(&damaged), None, "byte {at}");
    }
}

#[test]
fn a_packet_comes_back_exactly_after_its_epoch() {
    let (store, mut writer) = store(64 * 1024, 4096);
    let mut cursor = store.open_cursor(StreamDelay::OFF).expect("cursor");
    let mut buf = Vec::new();
    assert_eq!(cursor.next(&mut buf), Ok(Read::Pending));
    let epoch = writer
        .begin_epoch(vec![video_track(), audio_track()])
        .expect("epoch");
    assert_eq!(epoch.get(), 1);
    let video = frame(0, 700);
    let audio = aac(3);
    let first = writer.append(0, &video, captured(0)).expect("video");
    let second = writer.append(1, &audio, captured(1)).expect("audio");
    assert_eq!(first, 0);
    assert_eq!(second, record_size(&video));

    assert_eq!(cursor.next(&mut buf), Ok(Read::Epoch(epoch)));
    let Ok(Read::Packet(read)) = cursor.next(&mut buf) else {
        panic!("a packet");
    };
    assert_eq!(read.position, first);
    assert_eq!(read.epoch, epoch);
    assert_eq!(read.track, 0);
    assert_eq!(read.capture, captured(0));
    assert_eq!(read.length, 700);
    let back = read.packet(Bytes::copy_from_slice(&buf));
    assert_eq!(back.data, video.data);
    assert_eq!(back.pts, video.pts);
    assert_eq!(back.dts, video.dts);
    assert_eq!(back.is_keyframe, video.is_keyframe);
    assert_eq!(back.video_codec, video.video_codec);
    assert_eq!(back.framing, video.framing);

    let Ok(Read::Packet(read)) = cursor.next(&mut buf) else {
        panic!("a packet");
    };
    assert_eq!(read.track, 1);
    let back = read.packet(Bytes::copy_from_slice(&buf));
    assert_eq!(back.data, audio.data);
    assert_eq!((back.pts, back.dts), (audio.pts, audio.dts));
    assert_eq!(back.video_codec, None);
    assert_eq!(back.framing, PacketFraming::Raw);
    assert_eq!(cursor.next(&mut buf), Ok(Read::Pending));
    assert_eq!(cursor.position(), second + record_size(&audio));

    let stats = store.stats();
    assert_eq!(stats.packets, 2);
    assert_eq!(stats.held_bytes, record_size(&video) + record_size(&audio));
    assert_eq!(stats.keyframes, 1, "audio packets are not indexed");
    assert_eq!(stats.allocated, 4096, "only the segment written");
}

#[test]
fn a_new_cursor_reads_only_what_comes_after_it_until_it_seeks() {
    let (store, mut writer) = store(64 * 1024, 4096);
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    writer
        .append(0, &frame(0, 10), captured(0))
        .expect("append");
    let mut cursor = store.open_cursor(StreamDelay::OFF).expect("cursor");
    let mut buf = Vec::new();
    assert_eq!(cursor.next(&mut buf), Ok(Read::Pending));
    writer
        .append(0, &frame(1, 10), captured(1))
        .expect("append");
    let Ok(Read::Packet(read)) = next_record(&mut cursor, &mut buf) else {
        panic!("a packet");
    };
    assert_eq!(read.capture, captured(1));
    cursor.seek_oldest();
    let Ok(Read::Packet(read)) = next_record(&mut cursor, &mut buf) else {
        panic!("a packet");
    };
    assert_eq!(read.capture, captured(0));
    cursor.seek_newest();
    assert_eq!(cursor.next(&mut buf), Ok(Read::Pending));
}

#[test]
fn appending_needs_an_epoch_a_known_track_and_a_fitting_record() {
    let (store, mut writer) = store(4096, 1024);
    assert_eq!(
        writer.append(0, &frame(0, 10), captured(0)),
        Err(StoreError::NoEpoch)
    );
    assert_eq!(writer.append_gap(1, captured(0)), Err(StoreError::NoEpoch));
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    assert_eq!(
        writer.append(1, &aac(0), captured(0)),
        Err(StoreError::Track(1))
    );
    let too_large = frame(0, 4096 - HEADER_LEN + 1);
    assert_eq!(
        writer.append(0, &too_large, captured(0)),
        Err(StoreError::TooLarge {
            size: 4097,
            capacity: 4096
        })
    );
    let exact = frame(0, 4096 - HEADER_LEN);
    assert_eq!(writer.append(0, &exact, captured(0)), Ok(0));
    assert_eq!(
        writer.append(0, &frame(1, 1), Timestamp::new(i64::MAX, 1)),
        Err(StoreError::Time)
    );
    assert_eq!(store.stats().packets, 1);
    assert!(writer
        .begin_epoch(vec![audio_track(); 257])
        .is_err_and(|error| error == StoreError::Track(257)));
}

#[test]
fn the_capacity_holds_and_positions_wrap_around() {
    // 10 KiB in segments of 1000 bytes: records straddle segments and the
    // end of the medium.
    let capacity = 10 * 1024;
    let (store, mut writer) = store(capacity, 1000);
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    let mut cursor = store.open_cursor(StreamDelay::OFF).expect("cursor");
    let mut buf = Vec::new();
    for index in 0..500 {
        let size = usize::try_from(index * 37 % 900).unwrap();
        writer
            .append(0, &frame(index, size), captured(index))
            .expect("append");
        let stats = store.stats();
        assert!(stats.held_bytes <= capacity, "{stats:?}");
        // A cursor that keeps up reads every record, wrapped or not.
        let Ok(Read::Packet(read)) = next_record(&mut cursor, &mut buf) else {
            panic!("packet {index}");
        };
        assert_eq!(read.capture, captured(index));
        assert_eq!(buf, payload(index, size), "packet {index}");
    }
    let stats = store.stats();
    assert!(
        stats.newest > 10 * capacity,
        "the medium wrapped many times"
    );
    assert!(stats.pushed_out_bytes > 0);
    assert_eq!(stats.allocated, capacity);
}

#[test]
fn a_stalled_cursor_is_overrun_and_can_seek_again() {
    let (store, mut writer) = store(8 * 1024, 1024);
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    let mut stalled = store.open_cursor(StreamDelay::OFF).expect("cursor");
    let mut buf = Vec::new();
    for index in 0..200 {
        writer
            .append(0, &frame(index, 500), captured(index))
            .expect("append");
    }
    let status = stalled.status();
    assert!(status.overrun);
    assert_eq!(status.behind_bytes, 0);
    let oldest = store.stats().oldest;
    assert_eq!(
        stalled.next(&mut buf),
        Err(StoreError::Overrun {
            position: 0,
            oldest
        })
    );
    assert_eq!(stalled.position(), 0, "an overrun cursor stays");
    assert_eq!(stalled.status().overruns, 1);
    assert_eq!(store.stats().overruns, 1);
    stalled.seek_oldest();
    assert!(!stalled.status().overrun);
    assert!(matches!(
        next_record(&mut stalled, &mut buf),
        Ok(Read::Packet(_))
    ));
    drop(stalled);
    assert_eq!(store.stats().overruns, 1, "closed cursors still count");
    assert_eq!(store.stats().cursors, 0);
}

#[test]
fn a_gap_is_read_where_it_was_written() {
    let (store, mut writer) = store(64 * 1024, 4096);
    let epoch = writer.begin_epoch(vec![video_track()]).expect("epoch");
    let mut cursor = store.open_cursor(StreamDelay::OFF).expect("cursor");
    let mut buf = Vec::new();
    writer
        .append(0, &frame(0, 10), captured(0))
        .expect("append");
    let at = writer.append_gap(4, captured(1)).expect("gap");
    writer
        .append(0, &frame(5, 10), captured(5))
        .expect("append");
    assert!(matches!(
        next_record(&mut cursor, &mut buf),
        Ok(Read::Packet(_))
    ));
    assert_eq!(
        next_record(&mut cursor, &mut buf),
        Ok(Read::Gap(StoredGap {
            position: at,
            epoch,
            dropped: 4,
            capture: captured(1)
        }))
    );
    let Ok(Read::Packet(read)) = next_record(&mut cursor, &mut buf) else {
        panic!("a packet");
    };
    assert_eq!(read.capture, captured(5));
    let stats = store.stats();
    assert_eq!((stats.gaps, stats.dropped, stats.packets), (1, 4, 2));
}

#[test]
fn epochs_are_reported_and_their_tracks_kept_while_known() {
    let medium = Box::new(MemoryMedium::with_segment(64 * 1024, 4096));
    let settings = StoreSettings::new(StoreSettings::DEFAULT_GOP_MARGIN, 64, 4, 2).expect("ok");
    let (store, mut writer) = PacketStore::new(medium, settings);
    let mut cursor = store.open_cursor(StreamDelay::OFF).expect("cursor");
    let mut buf = Vec::new();
    let first = writer.begin_epoch(vec![video_track()]).expect("epoch");
    writer
        .append(0, &frame(0, 10), captured(0))
        .expect("append");
    writer
        .append(0, &frame(1, 10), captured(1))
        .expect("append");
    let second = writer
        .begin_epoch(vec![video_track(), audio_track()])
        .expect("epoch");
    assert!(second > first);
    writer.append(1, &aac(0), captured(2)).expect("append");

    assert_eq!(cursor.next(&mut buf), Ok(Read::Epoch(first)));
    assert!(matches!(cursor.next(&mut buf), Ok(Read::Packet(p)) if p.epoch == first));
    assert!(matches!(cursor.next(&mut buf), Ok(Read::Packet(p)) if p.epoch == first));
    assert_eq!(cursor.next(&mut buf), Ok(Read::Epoch(second)));
    assert!(
        matches!(cursor.next(&mut buf), Ok(Read::Packet(p)) if p.epoch == second && p.track == 1)
    );
    assert_eq!(store.epoch_tracks(first).map(|t| t.len()), Some(1));
    assert_eq!(store.epoch_tracks(second).map(|t| t.len()), Some(2));
    let third = writer.begin_epoch(vec![video_track()]).expect("epoch");
    assert!(store.epoch_tracks(first).is_none(), "at most two kept");
    assert!(store.epoch_tracks(third).is_some());
    // Seeking reports the epoch again.
    cursor.seek_oldest();
    assert_eq!(cursor.next(&mut buf), Ok(Read::Epoch(first)));
}

#[test]
fn the_keyframe_index_never_gives_a_newer_keyframe() {
    let (store, mut writer) = store(1024 * 1024, DEFAULT_SEGMENT);
    // A minute of retention keeps every keyframe of these 10 s.
    let _keeper = store.open_cursor(delay(60)).expect("cursor");
    let first = writer.begin_epoch(vec![video_track()]).expect("epoch");
    for index in 0..(3 * GOP) {
        writer
            .append(0, &frame(index, 8), captured(index))
            .expect("append");
    }
    let second = writer.begin_epoch(vec![video_track()]).expect("epoch");
    for index in (3 * GOP)..(5 * GOP) {
        writer
            .append(0, &frame(index, 8), captured(index))
            .expect("append");
    }
    assert_eq!(store.stats().keyframes, 5);
    let before_any = Timestamp::from_nanos(captured(0).ticks - 1);
    assert_eq!(store.keyframe_at_or_before(before_any, None), None);
    for target in 0..(5 * GOP) {
        let entry = store
            .keyframe_at_or_before(captured(target), None)
            .expect("a keyframe");
        assert!(entry.capture.ticks <= captured(target).ticks, "never newer");
        assert_eq!(
            entry.capture,
            captured(target - target % GOP),
            "the latest one"
        );
        assert_eq!(entry.epoch, if target < 3 * GOP { first } else { second });
    }
    // Restricted to the first epoch, the latest keyframe of it.
    let entry = store
        .keyframe_at_or_before(captured(5 * GOP), Some(first))
        .expect("a keyframe");
    assert_eq!(entry.capture, captured(2 * GOP));

    let mut cursor = store.open_cursor(StreamDelay::OFF).expect("cursor");
    let mut buf = Vec::new();
    let entry = cursor
        .seek_keyframe(captured(GOP + 7), None)
        .expect("a keyframe");
    assert_eq!(cursor.position(), entry.position);
    assert_eq!(cursor.next(&mut buf), Ok(Read::Epoch(first)));
    let Ok(Read::Packet(read)) = cursor.next(&mut buf) else {
        panic!("a packet");
    };
    assert!(read.is_keyframe);
    assert_eq!(read.capture, captured(GOP));
    let before = cursor.position();
    assert_eq!(cursor.seek_keyframe(before_any, None), None);
    assert_eq!(cursor.position(), before, "no keyframe: the cursor stays");
}

#[test]
fn a_full_index_lets_its_oldest_entry_go() {
    let medium = Box::new(MemoryMedium::new(1024 * 1024));
    let settings = StoreSettings::new(StoreSettings::DEFAULT_GOP_MARGIN, 3, 4, 4).expect("ok");
    let (store, mut writer) = PacketStore::new(medium, settings);
    let _keeper = store.open_cursor(delay(60)).expect("cursor");
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    for index in 0..(5 * GOP) {
        writer
            .append(0, &frame(index, 8), captured(index))
            .expect("append");
    }
    let stats = store.stats();
    assert_eq!(stats.keyframes, 3);
    assert_eq!(stats.index_overflows, 2);
    assert_eq!(
        store
            .keyframe_at_or_before(captured(GOP), None)
            .map(|entry| entry.capture),
        None,
        "the first two keyframes are no longer indexed"
    );
}

/// A memory medium whose bytes a test can damage.
#[derive(Debug)]
struct Damageable(Arc<MemoryMedium>);

impl PacketMedium for Damageable {
    fn capacity(&self) -> u64 {
        self.0.capacity()
    }
    fn allocated(&self) -> u64 {
        self.0.allocated()
    }
    fn write_at(&self, position: u64, bytes: &[u8]) -> Result<(), MediumError> {
        self.0.write_at(position, bytes)
    }
    fn read_at(&self, position: u64, out: &mut [u8]) -> Result<(), MediumError> {
        self.0.read_at(position, out)
    }
}

#[test]
fn a_damaged_record_is_refused_not_read() {
    let medium = Arc::new(MemoryMedium::with_segment(4096, 512));
    let (store, mut writer) = PacketStore::new(
        Box::new(Damageable(Arc::clone(&medium))),
        StoreSettings::default(),
    );
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    let mut cursor = store.open_cursor(StreamDelay::OFF).expect("cursor");
    let mut buf = Vec::new();
    writer
        .append(0, &frame(0, 100), captured(0))
        .expect("append");
    writer
        .append(0, &frame(1, 100), captured(1))
        .expect("append");
    // A flipped payload byte of the first record.
    let mut byte = [0_u8];
    medium
        .read_at(HEADER_LEN as u64 + 10, &mut byte)
        .expect("read");
    medium
        .write_at(HEADER_LEN as u64 + 10, &[byte[0] ^ 1])
        .expect("write");
    assert_eq!(cursor.next(&mut buf), Ok(Read::Epoch(Epoch(1))));
    assert_eq!(
        cursor.next(&mut buf),
        Err(StoreError::Corrupt { position: 0 })
    );
    // A damaged header of the second.
    let second = record_size(&frame(0, 100));
    medium.write_at(second, b"XX").expect("write");
    let mut other = store.open_cursor(StreamDelay::OFF).expect("cursor");
    other.seek_oldest();
    other.move_to(second);
    assert_eq!(
        other.next(&mut buf),
        Err(StoreError::Corrupt { position: second })
    );
}

#[test]
fn a_damaged_oldest_record_does_not_wedge_the_writer() {
    let capacity = 8 * 1024;
    let medium = Arc::new(MemoryMedium::with_segment(capacity, 512));
    let (store, mut writer) = PacketStore::new(
        Box::new(Damageable(Arc::clone(&medium))),
        StoreSettings::default(),
    );
    let _keeper = store.open_cursor(delay(60)).expect("cursor");
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    let mut reader = store.open_cursor(StreamDelay::OFF).expect("cursor");
    let mut buf = Vec::new();
    let size = 400;
    let record = (HEADER_LEN + size) as u64;
    // Fill the medium, then damage the oldest header in two ways: one
    // that no longer decodes, then one whose length is a lie.
    let mut index = 0;
    while store.stats().held_bytes + record <= capacity {
        writer
            .append(0, &frame(index, size), captured(index))
            .expect("append");
        index += 1;
    }
    medium.write_at(0, b"XX").expect("damage");
    for _ in 0..3 {
        writer
            .append(0, &frame(index, size), captured(index))
            .expect("append");
        index += 1;
    }
    let stats = store.stats();
    assert_eq!(stats.damaged, 1);
    assert!(stats.held_bytes <= capacity);
    let oldest = stats.oldest;
    let mut lie = [0_u8; HEADER_LEN];
    medium.read_at(oldest, &mut lie).expect("read");
    lie[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
    medium.write_at(oldest, &lie).expect("damage");
    for _ in 0..40 {
        writer
            .append(0, &frame(index, size), captured(index))
            .expect("append");
        index += 1;
        let stats = store.stats();
        assert!(stats.held_bytes <= capacity, "{stats:?}");
        assert!(stats.oldest <= stats.newest);
    }
    assert_eq!(store.stats().damaged, 2);
    // A reader starting over reads whole records again.
    reader.seek_oldest();
    let Ok(Read::Packet(read)) = next_record(&mut reader, &mut buf) else {
        panic!("a packet");
    };
    assert_eq!(read.length as usize, size);
}

#[test]
fn the_store_reports_every_open_cursor() {
    let (store, mut writer) = store(64 * 1024, 4096);
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    let mut first = store.open_cursor(delay(15)).expect("cursor");
    let second = store.open_cursor(delay(90)).expect("cursor");
    let mut buf = Vec::new();
    writer
        .append(0, &frame(0, 100), captured(0))
        .expect("append");
    assert!(matches!(
        next_record(&mut first, &mut buf),
        Ok(Read::Packet(_))
    ));
    let statuses = store.cursors();
    assert_eq!(statuses, [first.status(), second.status()]);
    assert_eq!(statuses[0].behind_bytes, 0);
    assert_eq!(statuses[1].behind_bytes, (HEADER_LEN + 100) as u64);
    assert_eq!(statuses[1].delay, delay(90));
    drop(first);
    assert_eq!(store.cursors(), [second.status()]);
}

#[test]
fn cursors_are_bounded_and_free_their_slot() {
    let medium = Box::new(MemoryMedium::new(4096));
    let settings = StoreSettings::new(Duration::ZERO, 8, 2, 1).expect("ok");
    let (store, _writer) = PacketStore::new(medium, settings);
    let first = store.open_cursor(StreamDelay::OFF).expect("cursor");
    let _second = store.open_cursor(StreamDelay::OFF).expect("cursor");
    assert!(matches!(
        store.open_cursor(StreamDelay::OFF),
        Err(StoreError::NoCursor)
    ));
    drop(first);
    assert!(store.open_cursor(StreamDelay::OFF).is_ok());
}

#[test]
fn settings_are_bounded() {
    assert!(StoreSettings::new(StoreSettings::MAX_GOP_MARGIN, 1, 1, 1).is_ok());
    assert!(matches!(
        StoreSettings::new(
            StoreSettings::MAX_GOP_MARGIN + Duration::from_nanos(1),
            1,
            1,
            1
        ),
        Err(StoreError::Settings(_))
    ));
    for (keyframes, cursors, epochs) in [(0, 1, 1), (1, 0, 1), (1, 1, 0)] {
        assert!(StoreSettings::new(Duration::ZERO, keyframes, cursors, epochs).is_err());
    }
    let defaults = StoreSettings::default();
    assert_eq!(defaults.gop_margin(), StoreSettings::DEFAULT_GOP_MARGIN);
    assert_eq!(
        defaults.max_keyframes(),
        StoreSettings::DEFAULT_MAX_KEYFRAMES
    );
    assert_eq!(defaults.max_cursors(), StoreSettings::DEFAULT_MAX_CURSORS);
    assert_eq!(defaults.max_epochs(), StoreSettings::DEFAULT_MAX_EPOCHS);
}

#[test]
fn the_memory_medium_takes_memory_only_as_it_is_written() {
    let medium = MemoryMedium::with_segment(10_000, 4096);
    assert_eq!(medium.allocated(), 0);
    let mut out = [7_u8; 16];
    medium.read_at(9_990, &mut out).expect("read");
    assert_eq!(out, [0; 16], "never written reads as zero");
    medium.write_at(9_995, &[1; 10]).expect("write");
    // The last segment (1808 bytes) and the first.
    assert_eq!(medium.allocated(), 1808 + 4096);
    medium.read_at(19_995, &mut out[..10]).expect("read");
    assert_eq!(out[..10], [1; 10], "positions wrap at the capacity");
    assert_eq!(
        medium.write_at(0, &[0; 10_001]),
        Err(MediumError::TooLong {
            length: 10_001,
            capacity: 10_000
        })
    );
    assert!(medium.read_at(0, &mut [0; 10_001]).is_err());
}

#[test]
fn a_segment_no_longer_held_gives_its_memory_to_the_next_one() {
    let medium = MemoryMedium::with_segment(1000, 100);
    medium.write_at(0, &[1; 250]).expect("write");
    assert_eq!(medium.allocated(), 300);
    // The third segment is still held in part.
    medium.release(210, 250);
    medium.write_at(250, &[2; 250]).expect("write");
    assert_eq!(medium.allocated(), 300, "two segments served again");
    let mut out = [0; 290];
    medium.read_at(210, &mut out).expect("read");
    assert_eq!(out[..40], [1; 40]);
    assert_eq!(out[40..], [2; 250]);
    // A store that moved here is several turns further, and has already
    // written past the end again: what it holds stays.
    let moved = MemoryMedium::with_segment(1000, 100);
    moved.write_at(5_900, &[3; 600]).expect("write");
    moved.release(5_900, 6_500);
    let mut out = [0; 600];
    moved.read_at(5_900, &mut out).expect("read");
    assert_eq!(out, [3; 600]);
    moved.release(6_500, 6_500);
    moved.write_at(6_500, &[4; 600]).expect("write");
    assert_eq!(moved.allocated(), 600);
}

#[test]
fn a_frozen_medium_keeps_what_it_read_and_costs_what_is_written_since() {
    let medium = MemoryMedium::with_segment(1000, 100);
    medium.write_at(0, &[1; 250]).expect("write");
    let frozen = medium.freeze().expect("in memory");
    assert_eq!((medium.allocated(), frozen.allocated()), (300, 300));
    // The third segment goes on, and the first two are let go of.
    medium.write_at(250, &[2; 20]).expect("write");
    medium.release(200, 270);
    assert_eq!(medium.allocated(), 100, "the others are the frozen one's");
    medium.write_at(270, &[3; 830]).expect("write");
    let mut out = [9; 300];
    frozen.read_at(0, &mut out).expect("read");
    assert_eq!((&out[..250], &out[250..]), (&[1; 250][..], &[0; 50][..]));
    medium.read_at(200, &mut out).expect("read");
    assert_eq!((&out[..50], &out[50..70]), (&[1; 50][..], &[2; 20][..]));
    assert_eq!(out[70..], [3; 230]);
    drop(frozen);
    // Its memory is its own to give back, and the medium's is used again.
    medium.release(1_100, 1_100);
    medium.write_at(1_100, &[4; 900]).expect("write");
    assert_eq!(medium.allocated(), 900);
}

/// The replay's cap is what it may take, not what it takes: fifteen
/// seconds of a light video leave most of it to the rest of the computer.
#[test]
fn a_store_takes_the_memory_of_what_it_holds_not_its_capacity() {
    let (store, mut writer) = store(1024 * 1024, 4096);
    let _keeper = store.open_cursor(delay(1)).expect("cursor");
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    for index in 0..(40 * GOP) {
        writer
            .append(0, &frame(index, 2_000), captured(index))
            .expect("append");
    }
    let stats = store.stats();
    assert!(stats.expired_bytes > 2 * 1024 * 1024, "{stats:?}");
    let group = u64::try_from(GOP).unwrap() * 2_100;
    assert!(
        stats.allocated <= stats.held_bytes + 2 * group + 4 * 4096,
        "{stats:?}"
    );
}

/// Frame `index` of a scene whose frames take `data`.
fn sized(index: i64, data: &Bytes) -> EncodedPacket {
    EncodedPacket {
        data: data.clone(),
        ..frame(index, 0)
    }
}

#[test]
fn the_memory_of_a_busy_scene_goes_back_once_a_calm_one_took_its_place() {
    let (store, mut writer) = store(256 * 1024 * 1024, DEFAULT_SEGMENT);
    let mut cursor = store.open_cursor(delay(4)).expect("cursor");
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    // 24 Mbit/s: a group of pictures takes more than what is always kept.
    let busy = Bytes::from(vec![7; 100_000]);
    let mut warm = None;
    for index in 0..12 * GOP {
        let packet = sized(index, &busy);
        writer.append(0, &packet, captured(index)).expect("append");
        if index >= 7 * GOP {
            let allocated = store.stats().allocated;
            assert_eq!(*warm.get_or_insert(allocated), allocated, "at {index}");
        }
    }
    let peak = store.stats().allocated;
    assert!(peak > 24 * 1024 * 1024, "{peak}");
    let calm = Bytes::from(vec![9; 4_000]);
    for index in 12 * GOP..24 * GOP {
        let packet = sized(index, &calm);
        writer.append(0, &packet, captured(index)).expect("append");
    }
    let stats = store.stats();
    let kept = 4 * 1024 * 1024 + 2 * DEFAULT_SEGMENT as u64;
    assert!(stats.allocated <= stats.held_bytes + kept, "{stats:?}");
    // What is held reads as it was written.
    cursor.seek_oldest();
    let mut buf = Vec::new();
    while let Read::Packet(_) = next_record(&mut cursor, &mut buf).expect("read") {
        assert_eq!(buf, calm);
    }
}

#[test]
fn a_reader_finds_the_oldest_keyframe_from_a_position_and_steps_over_payloads() {
    let (store, mut writer) = store(1024 * 1024, DEFAULT_SEGMENT);
    let _keeper = store.open_cursor(delay(60)).expect("cursor");
    let first = writer.begin_epoch(vec![video_track()]).expect("epoch");
    let mut positions = Vec::new();
    for index in 0..(2 * GOP) {
        positions.push(
            writer
                .append(0, &frame(index, 40), captured(index))
                .expect("append"),
        );
    }
    let second = writer.begin_epoch(vec![video_track()]).expect("epoch");
    for index in (2 * GOP)..(3 * GOP) {
        positions.push(
            writer
                .append(0, &frame(index, 40), captured(index))
                .expect("append"),
        );
    }
    let gop = usize::try_from(GOP).unwrap();
    // From a keyframe's own position, that keyframe; from just after it,
    // the next one; restricted to an epoch, that epoch's.
    let entry = store.keyframe_from(positions[0], None).expect("a keyframe");
    assert_eq!(entry.position, positions[0]);
    let entry = store
        .keyframe_from(positions[0] + 1, None)
        .expect("a keyframe");
    assert_eq!(entry.position, positions[gop]);
    let entry = store
        .keyframe_from(positions[1], Some(second))
        .expect("a keyframe");
    assert_eq!((entry.position, entry.epoch), (positions[2 * gop], second));
    assert_eq!(store.keyframe_from(positions[gop] + 1, Some(first)), None);
    assert_eq!(store.keyframe_from(positions[2 * gop] + 1, None), None);

    let mut cursor = store.open_cursor(StreamDelay::OFF).expect("cursor");
    let before = cursor.position();
    assert_eq!(
        cursor.seek_keyframe_from(positions[2 * gop] + 1, None),
        None
    );
    assert_eq!(cursor.position(), before, "no keyframe: the cursor stays");
    let entry = cursor
        .seek_keyframe_from(positions[3], None)
        .expect("a keyframe");
    assert_eq!(cursor.position(), entry.position);
    assert_eq!(entry.position, positions[gop]);

    // Skipping reads the header alone: the same record as a full read,
    // and the caller's buffer is left as it was.
    assert_eq!(cursor.skip(), Ok(Read::Epoch(first)));
    let Ok(Read::Packet(skipped)) = cursor.skip() else {
        panic!("a packet");
    };
    assert_eq!(skipped.position, positions[gop]);
    assert!(skipped.is_keyframe);
    assert_eq!(skipped.length, 40);
    assert_eq!(cursor.position(), positions[gop + 1]);
    let mut buf = vec![9_u8; 3];
    cursor.seek_keyframe_from(positions[gop], None);
    let Ok(Read::Packet(read)) = next_record(&mut cursor, &mut buf) else {
        panic!("a packet");
    };
    assert_eq!(read, skipped);
    assert_eq!(buf, payload(GOP, 40));
}

#[test]
fn a_keyframe_let_go_is_not_found_from_a_position() {
    let (store, mut writer) = store(16 * 1024, 4096);
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    let mut positions = Vec::new();
    for index in 0..(3 * GOP) {
        positions.push(
            writer
                .append(0, &frame(index, 100), captured(index))
                .expect("append"),
        );
    }
    let oldest = store.stats().oldest;
    assert!(oldest > positions[0], "the capacity pushed the start out");
    // The first keyframe is gone: from position zero, the oldest held one.
    let entry = store.keyframe_from(0, None).expect("a keyframe");
    assert!(entry.position >= oldest);
    assert_eq!(
        Some(entry),
        store.keyframe_at_or_before(entry.capture, None),
        "the same entry either way"
    );
}
