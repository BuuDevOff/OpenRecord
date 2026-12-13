//! The fragmented MP4 writers allocate almost nothing per packet once warm
//! (ADR-0051): samples are kept as they arrive and the fragment buffers
//! are reused.
//!
//! - `Fmp4Writer`: 1440 H.264 packets with 4-byte NAL unit lengths, 60
//!   per second, a keyframe (with its SPS and PPS in band) every two
//!   seconds, sizes from 300 bytes to 60 KB.
//! - `Fmp4MultitrackWriter`: 1440 AV1 packets at 60 per second and the
//!   AAC frames of the same 24 seconds, in time order.
//!
//! Packets are slices of one shared buffer, as the NVENC arenas make them,
//! and are built before counting. The sink keeps nothing. A counting
//! allocator counts the allocations of the writing thread over the last
//! 1200 video packets (after two fragments of warm-up): at most 0.05 per
//! packet. Small samples go out with their fragment header, so the AAC
//! frames of a fragment do not take one write call each.

#![warn(clippy::undocumented_unsafe_blocks)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::io::{self, Write};
use std::time::Duration;

use bytes::{BufMut, Bytes, BytesMut};
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, ContainerWriter, SyncWrite, TrackConfig, VideoTrackConfig,
};
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};
use openrecord_muxing::{Fmp4MultitrackWriter, Fmp4Writer};

struct CountingAllocator;

thread_local! {
    // Const-initialised and without a destructor: using them never
    // allocates, so the allocator can.
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

fn note() {
    if COUNTING.try_with(Cell::get).unwrap_or(false) {
        let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
    }
}

// SAFETY: every method forwards to the system allocator with the same
// arguments, so its contract is the system allocator's. Counting only
// touches const thread-locals, which never allocate.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note();
        // SAFETY: forwarded unchanged; the caller upholds `alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note();
        // SAFETY: forwarded unchanged; the caller upholds the contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from this allocator, which got it from
        // `System` with the same layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note();
        // SAFETY: `ptr` came from `System` with `layout`; the caller
        // upholds `realloc`'s contract for `new_size`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

/// Allocations of this thread while `f` runs.
fn count(f: impl FnOnce()) -> u64 {
    ALLOCATIONS.set(0);
    COUNTING.set(true);
    f();
    COUNTING.set(false);
    ALLOCATIONS.get()
}

/// A sink that keeps nothing: it counts its write calls and hashes the
/// bytes (FNV-1a), so two writers can be compared.
#[derive(Debug)]
struct Discard {
    writes: u64,
    bytes: u64,
    hash: u64,
}

impl Default for Discard {
    fn default() -> Self {
        Self {
            writes: 0,
            bytes: 0,
            hash: 0xCBF2_9CE4_8422_2325,
        }
    }
}

impl Write for Discard {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writes += 1;
        self.bytes += buf.len() as u64;
        for &byte in buf {
            self.hash = (self.hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl SyncWrite for Discard {
    fn sync_data(&mut self) -> io::Result<()> {
        Ok(())
    }
}

const RATE: FrameRate = FrameRate::FPS_60;
const PACKETS: usize = 1_440;
/// Packets written before counting: two fragments.
const WARM_UP: usize = 240;
const GOP: usize = 120;
const SPS: [u8; 4] = [0x67, 0x64, 0x00, 0x1F];
const PPS: [u8; 3] = [0x68, 0xEE, 0x3C];
const AV1C: [u8; 4] = [0x81, 0x00, 0x0C, 0x00];
const ASC: [u8; 2] = [0x11, 0x90];
/// Most allocations per hundred counted video packets.
const BUDGET_PER_HUNDRED: u64 = 5;

/// Payload size of video packet `index`: 300 bytes to 60 KB, about one
/// in sixteen under 4 KB.
fn size(index: usize) -> usize {
    300 + (index * 7_919) % 60_000
}

/// One buffer the packets are slices of, like an NVENC arena.
struct Arena(BytesMut);

impl Arena {
    fn new() -> Self {
        Self(BytesMut::with_capacity(64 << 20))
    }

    fn packet(&mut self, write: impl FnOnce(&mut BytesMut)) -> Bytes {
        write(&mut self.0);
        self.0.split().freeze()
    }
}

fn h264_packets() -> Vec<EncodedPacket> {
    let mut arena = Arena::new();
    (0..PACKETS)
        .map(|index| {
            let keyframe = index % GOP == 0;
            let data = arena.packet(|out| {
                if keyframe {
                    for set in [&SPS[..], &PPS[..]] {
                        out.put_u32(u32::try_from(set.len()).unwrap());
                        out.extend_from_slice(set);
                    }
                }
                let len = size(index);
                out.put_u32(u32::try_from(len).unwrap());
                out.put_u8(if keyframe { 0x65 } else { 0x41 });
                out.put_bytes(0xAB, len - 1);
            });
            let pts = RATE.pts(i64::try_from(index).unwrap());
            EncodedPacket {
                video_codec: Some(VideoCodec::H264),
                framing: PacketFraming::LengthPrefixed4,
                data,
                pts,
                dts: pts,
                is_keyframe: keyframe,
            }
        })
        .collect()
}

/// An OBU with a size field.
fn put_obu(out: &mut BytesMut, kind: u8, len: usize) {
    out.put_u8((kind << 3) | 0x02);
    let mut size = len;
    loop {
        let byte = u8::try_from(size & 0x7F).unwrap();
        size >>= 7;
        if size == 0 {
            out.put_u8(byte);
            break;
        }
        out.put_u8(byte | 0x80);
    }
    out.put_bytes(0x5A, len);
}

/// AV1 packets and the AAC frames of the same time span, in time order,
/// with their track, and the position of video packet [`WARM_UP`].
fn av_packets() -> (Vec<(usize, EncodedPacket)>, usize) {
    let mut arena = Arena::new();
    let mut packets = Vec::new();
    let mut warm_up = 0;
    let mut audio = 0_i64;
    for index in 0..PACKETS {
        let frame = i64::try_from(index).unwrap();
        let pts = RATE.pts(frame);
        // The AAC frames that start before this picture: 1024 samples at
        // 48 kHz against 1/60 s.
        while 1_024 * audio * 60 < frame * 48_000 {
            let at = Timestamp::new(1_024 * audio, 48_000);
            let data = arena.packet(|out| out.put_bytes(0xA5, 360));
            packets.push((
                1,
                EncodedPacket {
                    video_codec: None,
                    framing: PacketFraming::Raw,
                    data,
                    pts: at,
                    dts: at,
                    is_keyframe: true,
                },
            ));
            audio += 1;
        }
        if index == WARM_UP {
            warm_up = packets.len();
        }
        let keyframe = index % GOP == 0;
        let data = arena.packet(|out| {
            out.extend_from_slice(&[0x12, 0x00]); // temporal delimiter
            if keyframe {
                put_obu(out, 1, 12); // sequence header
            }
            put_obu(out, 6, size(index)); // frame
        });
        packets.push((
            0,
            EncodedPacket {
                video_codec: Some(VideoCodec::Av1),
                framing: PacketFraming::Obu,
                data,
                pts,
                dts: pts,
                is_keyframe: keyframe,
            },
        ));
    }
    (packets, warm_up)
}

fn video_track(codec: VideoCodec, codec_config: Bytes) -> VideoTrackConfig {
    VideoTrackConfig {
        codec,
        width: 1920,
        height: 1080,
        frame_rate: RATE,
        timescale: 60,
        codec_config: Some(codec_config),
        color_space: ColorSpace::BT709_SDR,
    }
}

fn avcc() -> Bytes {
    let mut out = vec![1, 0x64, 0x00, 0x1F, 0xFF, 0xE1, 0, 4];
    out.extend_from_slice(&SPS);
    out.extend_from_slice(&[1, 0, 3]);
    out.extend_from_slice(&PPS);
    out.extend_from_slice(&[0xFD, 0xF8, 0xF8, 0]);
    Bytes::from(out)
}

/// Print the counts; whether `allocations` stays within the budget for
/// `packets` counted packets.
fn within_budget(
    name: &str,
    allocations: u64,
    packets: usize,
    sink: &Discard,
    fragments: u64,
) -> bool {
    let per_packet =
        f64::from(u32::try_from(allocations).unwrap()) / f64::from(u32::try_from(packets).unwrap());
    println!(
        "{name}: {allocations} allocations over {packets} counted video packets \
         ({per_packet:.4} per packet); {} write calls for {fragments} fragments, {} bytes, \
         FNV-1a {:016x}",
        sink.writes, sink.bytes, sink.hash
    );
    allocations * 100 <= BUDGET_PER_HUNDRED * packets as u64
}

#[test]
fn the_single_track_writer_allocates_almost_nothing_per_packet() {
    let packets = h264_packets();
    let mut sink = Discard::default();
    let mut writer = Fmp4Writer::new(
        &mut sink,
        video_track(VideoCodec::H264, avcc()),
        Duration::from_secs(2),
    )
    .unwrap();
    for packet in &packets[..WARM_UP] {
        writer.write_packet(0, packet).unwrap();
    }
    let allocations = count(|| {
        for packet in &packets[WARM_UP..] {
            writer.write_packet(0, packet).unwrap();
        }
    });
    let summary = writer.finish().unwrap();
    drop(writer);
    assert_eq!(summary.samples, PACKETS as u64);
    assert_eq!(summary.bytes_written, sink.bytes);
    assert!(within_budget(
        "Fmp4Writer",
        allocations,
        PACKETS - WARM_UP,
        &sink,
        summary.fragments,
    ));
}

#[test]
fn the_multitrack_writer_allocates_almost_nothing_per_packet() {
    let (packets, warm_up) = av_packets();
    let mut sink = Discard::default();
    let mut writer = Fmp4MultitrackWriter::new(
        &mut sink,
        vec![
            TrackConfig::Video(video_track(VideoCodec::Av1, Bytes::from_static(&AV1C))),
            TrackConfig::Audio(AudioTrackConfig {
                codec: AudioCodec::Aac,
                sample_rate: 48_000,
                channels: 2,
                timescale: 48_000,
                codec_config: Some(Bytes::from_static(&ASC)),
                priming_samples: 0,
                frame_samples: 1_024,
                name: "Audio".into(),
                language: *b"und",
                default: true,
                avg_bitrate: 128_000,
                max_bitrate: 128_000,
            }),
        ],
        Duration::from_secs(2),
    )
    .unwrap();
    for (track, packet) in &packets[..warm_up] {
        writer.write_packet(*track, packet).unwrap();
    }
    let allocations = count(|| {
        for (track, packet) in &packets[warm_up..] {
            writer.write_packet(*track, packet).unwrap();
        }
    });
    let summary = writer.finish().unwrap();
    drop(writer);
    assert_eq!(summary.samples, packets.len() as u64);
    assert_eq!(summary.bytes_written, sink.bytes);
    assert!(within_budget(
        "Fmp4MultitrackWriter",
        allocations,
        PACKETS - WARM_UP,
        &sink,
        summary.fragments,
    ));
    let audio = packets.len() - PACKETS;
    assert!(
        sink.writes < (PACKETS + audio / 2) as u64,
        "the {audio} AAC frames go out with the fragment headers: {} writes for {} packets",
        sink.writes,
        packets.len()
    );
}
