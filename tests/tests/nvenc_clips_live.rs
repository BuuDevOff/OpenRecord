//! Clips encoded by NVENC decode to the pictures that went in (ADR-0018).
//!
//! A white bar moves across a dark canvas for 60 frames. Each frame is a
//! CPU image that the Direct3D 11 compositor turns into an NV12 texture.
//! NVENC encodes it, the fragmented MP4 writer stores it, and Media
//! Foundation decodes the file. Every decoded picture must have the
//! canvas size, and the bar where that frame put it, in display order.
//! Frame 20 re-submits frame 19's texture, which the encoder may still
//! hold, so the repeated-texture path is decoded too.
//!
//! Runs only where an NVIDIA GPU with NVENC is present, and prints
//! SKIPPED elsewhere. `write_fixtures` (ignored; run it by name) writes the
//! committed 10-frame clips that `hw_codec_fixtures` checks on every
//! platform. `cbr_spends_the_configured_bitrate_on_noise` checks that the
//! rate control reaches the driver: on noise, CBR spends what it is given.
//! `nvenc_video_and_aac_share_one_file` writes the clips next to an AAC
//! track from Media Foundation's encoder in one fragmented MP4.

#![cfg(windows)]

#[path = "common/media_foundation.rs"]
mod media_foundation;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use futures::executor::block_on;
use openrecord_application::ports::compositor::{CanvasFormat, FrameConverter};
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendId, EncodedPacket, EncodingPort,
    GopConfig, LatencyMode, PacketFraming, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Container, ContainerWriter, MuxingPort, TrackConfig, VideoTrackConfig,
};
use openrecord_audio_codecs::MfAacEncoder;
use openrecord_compositor::D3d11Compositor;
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device, NVIDIA_VENDOR_ID};
use openrecord_media_core::{
    AudioFrame, ChannelLayout, ColorSpace, FrameRate, PixelFormat, SampleFormat, Timestamp,
    VideoFrame,
};
use openrecord_muxing::{scan_fragmented_mp4, Fmp4Writer, Muxer};
use openrecord_nvenc::{bitstream, NvencBackend, NVENC_BACKEND_ID};
use openrecord_tests::fmp4;

const FRAMES: i64 = 60;
const RATE: FrameRate = FrameRate::FPS_30;
/// The frame that re-submits the previous frame's texture.
const REPEATED: i64 = 20;
const BACKGROUND: u8 = 16;

/// The NVIDIA device and its NVENC backend, or `None` (and a SKIPPED line).
fn nvenc() -> Option<(Arc<D3d11Device>, NvencBackend)> {
    let device = match D3d11Device::create(AdapterPreference::Vendor(NVIDIA_VENDOR_ID)) {
        Ok(device) => device,
        Err(error) => {
            println!("SKIPPED: no NVIDIA adapter: {error}");
            return None;
        }
    };
    let backend = NvencBackend::new(Arc::clone(&device));
    match backend.probe() {
        Ok(_) => Some((device, backend)),
        Err(error) => {
            println!("SKIPPED: {error}");
            None
        }
    }
}

fn bar_width(width: u32) -> u32 {
    (width / 16) & !1
}

/// Left edge of the bar in frame `index` of `count` (even, so chroma
/// subsampling never splits it).
fn bar_left(width: u32, index: i64, count: i64) -> u32 {
    let index = if index == REPEATED { index - 1 } else { index };
    let travel = i64::from(width - bar_width(width));
    u32::try_from(index * travel / (count - 1)).unwrap() & !1
}

/// A BGRA frame: dark background, white bar.
fn picture(width: u32, height: u32, index: i64, count: i64) -> VideoFrame {
    let left = bar_left(width, index, count);
    let right = left + bar_width(width);
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for _ in 0..height {
        for x in 0..width {
            let value = if (left..right).contains(&x) {
                255
            } else {
                BACKGROUND
            };
            data.extend_from_slice(&[value, value, value, 255]);
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: RATE.pts(index),
    }
}

fn encoder_config(
    codec: VideoCodec,
    (width, height): (u32, u32),
    b_frames: u8,
) -> VideoEncoderConfig {
    let pixels = u64::from(width) * u64::from(height);
    VideoEncoderConfig {
        codec,
        input_pixel_format: PixelFormat::Nv12,
        width,
        height,
        frame_rate: RATE,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantBitrate {
            bitrate_kbps: u32::try_from((pixels / 150).clamp(1_500, 15_000)).unwrap(),
            buffer_ms: 1_000,
        },
        gop: GopConfig {
            keyframe_interval_frames: 30,
            max_b_frames: b_frames,
            scene_cut_detection: false,
        },
        preset: QualityPreset::Balanced,
        latency: if b_frames == 0 {
            LatencyMode::LowLatency
        } else {
            LatencyMode::HighQuality
        },
    }
}

/// Compose, encode and mux `count` frames into `path`.
fn record(
    device: &Arc<D3d11Device>,
    backend: &NvencBackend,
    codec: VideoCodec,
    size: (u32, u32),
    b_frames: u8,
    count: i64,
    path: &Path,
) -> (Vec<EncodedPacket>, Bytes) {
    let (width, height) = size;
    let mut compositor = D3d11Compositor::new(
        Arc::clone(device),
        CanvasFormat {
            width,
            height,
            pixel_format: PixelFormat::Nv12,
            color_space: ColorSpace::BT709_SDR,
        },
    )
    .expect("compositor");
    let mut encoder = block_on(backend.open_video_encoder(
        &BackendId::new(NVENC_BACKEND_ID),
        encoder_config(codec, size, b_frames),
    ))
    .unwrap_or_else(|error| panic!("{codec:?} {width}x{height}: {error}"));
    let mut packets = Vec::new();
    let mut previous: Option<VideoFrame> = None;
    for index in 0..count {
        let frame = match (&previous, index == REPEATED) {
            (
                Some(VideoFrame::Gpu {
                    format,
                    width,
                    height,
                    handle,
                    color_space,
                    ..
                }),
                true,
            ) => VideoFrame::Gpu {
                format: *format,
                width: *width,
                height: *height,
                handle: handle.clone(),
                color_space: *color_space,
                pts: RATE.pts(index),
            },
            _ => compositor
                .convert(&picture(width, height, index, count))
                .expect("compose"),
        };
        encoder.feed(&frame).expect("feed");
        encoder.drain(&mut packets).expect("drain");
        previous = Some(frame);
    }
    drop(previous);
    encoder.flush(&mut packets).expect("flush");
    assert_eq!(packets.len(), usize::try_from(count).unwrap());
    let in_display_order = packets
        .windows(2)
        .all(|pair| pair[0].pts.ticks < pair[1].pts.ticks);
    assert_eq!(
        in_display_order,
        b_frames == 0,
        "packets leave display order exactly when B-frames are on"
    );

    let track = VideoTrackConfig {
        codec,
        width,
        height,
        frame_rate: RATE,
        timescale: RATE.num,
        codec_config: encoder.codec_config(),
        color_space: ColorSpace::BT709_SDR,
    };
    let file = std::fs::File::create(path).expect("output file");
    let mut writer = Fmp4Writer::new(file, track.clone(), Duration::from_secs(2)).expect("writer");
    for packet in &packets {
        assert_eq!(packet.framing, PacketFraming::LengthPrefixed4);
        writer.write_packet(0, packet).expect("write packet");
    }
    writer.finish().expect("finish");
    drop(writer);
    let bytes = std::fs::read(path).unwrap();
    let scan = scan_fragmented_mp4(&bytes).expect("scan");
    assert_eq!(scan.readable_len, bytes.len() as u64, "{scan:?}");
    assert_eq!(scan.samples, u64::try_from(count).unwrap(), "{scan:?}");

    // The same pictures with Annex B start codes give the same file: the
    // muxer stores length-prefixed packets as they are (ADR-0051).
    let mut again = Vec::new();
    let mut writer = Fmp4Writer::new(&mut again, track, Duration::from_secs(2)).expect("writer");
    for packet in &packets {
        writer
            .write_packet(0, &as_annex_b(packet))
            .expect("write Annex B packet");
    }
    writer.finish().expect("finish");
    drop(writer);
    assert!(
        again == bytes,
        "{codec:?} {width}x{height}: Annex B input changed the file"
    );
    (packets, encoder.codec_config().expect("codec record"))
}

/// `packet` with each NAL unit behind a 4-byte start code instead of its
/// length, as NVENC writes it.
fn as_annex_b(packet: &EncodedPacket) -> EncodedPacket {
    let mut data = Vec::with_capacity(packet.data.len());
    for unit in bitstream::split_length_prefixed(&packet.data).expect("length-prefixed packet") {
        data.extend_from_slice(&[0, 0, 0, 1]);
        data.extend_from_slice(unit);
    }
    EncodedPacket {
        framing: PacketFraming::AnnexB,
        data: Bytes::from(data),
        ..packet.clone()
    }
}

/// First and last column of row `y` brighter than mid-grey.
fn bright_span(row: &[u8]) -> Option<(u32, u32)> {
    let first = row.iter().position(|&luma| luma > 128)?;
    let last = row.iter().rposition(|&luma| luma > 128)?;
    Some((u32::try_from(first).unwrap(), u32::try_from(last).unwrap()))
}

fn check_decoded(path: &Path, codec: VideoCodec, (width, height): (u32, u32), count: i64) {
    let decoded = media_foundation::decode(path)
        .unwrap_or_else(|error| panic!("Media Foundation could not decode {codec:?}: {error}"));
    assert_eq!((decoded.width, decoded.height), (width, height));
    assert_eq!(decoded.pictures.len(), usize::try_from(count).unwrap());
    let tolerance = (width / 256).max(2);
    let mut worst = 0;
    // The first picture may start after zero (the B-frame delay); every
    // later one follows it by exactly one frame.
    let start = decoded.pictures[0].time_100ns;
    for (index, picture) in decoded.pictures.iter().enumerate() {
        let frame = i64::try_from(index).unwrap();
        let expected_time = start + frame * 10_000_000 / i64::from(RATE.num);
        assert!(
            (picture.time_100ns - expected_time).abs() <= 10,
            "picture {index} at {} (100 ns), expected {expected_time}",
            picture.time_100ns
        );
        let left = bar_left(width, frame, count);
        let right = left + bar_width(width) - 1;
        for y in [height / 4, height / 2, height * 3 / 4] {
            let span = bright_span(decoded.luma_row(index, y));
            let Some((first, last)) = span else {
                panic!("picture {index} row {y}: no bar, expected {left}..={right}");
            };
            let error = first.abs_diff(left).max(last.abs_diff(right));
            worst = worst.max(error);
            assert!(
                error <= tolerance,
                "picture {index} row {y}: bar at {first}..={last}, expected {left}..={right}"
            );
        }
        let background =
            decoded.luma_row(index, height / 2)[if left > 8 { 0 } else { (right + 8) as usize }];
        assert!(
            background < 64,
            "picture {index}: background luma {background}"
        );
    }
    println!(
        "{codec:?} {width}x{height}: {} pictures decoded by Media Foundation, \
         bar edges within {worst} px (tolerance {tolerance})",
        decoded.pictures.len()
    );
}

fn output_dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("nvenc_clips");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn clips_decode_to_the_pictures_that_went_in() {
    let Some((device, backend)) = nvenc() else {
        return;
    };
    let dir = output_dir();
    let cases = [
        (VideoCodec::H264, (256, 144), 0),
        (VideoCodec::H264, (1920, 1080), 2),
        (VideoCodec::Hevc, (256, 144), 2),
        (VideoCodec::Hevc, (1920, 1080), 0),
    ];
    for (codec, size, b_frames) in cases {
        let path = dir.join(format!("{codec:?}_{}x{}_b{b_frames}.mp4", size.0, size.1));
        let (packets, _) = record(&device, &backend, codec, size, b_frames, FRAMES, &path);
        let keyframes = packets.iter().filter(|packet| packet.is_keyframe).count();
        let bytes = std::fs::metadata(&path).unwrap().len();
        println!(
            "{codec:?} {}x{} with {b_frames} B-frames: {} packets, {keyframes} keyframes, \
             {bytes} bytes",
            size.0,
            size.1,
            packets.len()
        );
        assert!(keyframes >= 2, "a keyframe every 30 frames");
        check_decoded(&path, codec, size, FRAMES);
    }
}

/// A BGRA frame of pseudo-random noise, different for every `index`:
/// content no bit budget can describe fully, so a CBR encoder spends all
/// of it.
fn noise(width: u32, height: u32, index: i64) -> VideoFrame {
    let mut state =
        0x9E37_79B9_7F4A_7C15_u64 ^ index.unsigned_abs().wrapping_mul(0xD6E8_FEB8_6659_FD93);
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for _ in 0..width * height {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let [b, g, r, ..] = state.to_le_bytes();
        data.extend_from_slice(&[b, g, r, 255]);
    }
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: RATE.pts(index),
    }
}

/// Frames and buffer of the CBR check: 6 s at 30 fps, a 250 ms buffer.
const CBR_FRAMES: i64 = 180;
const CBR_BUFFER_MS: u32 = 250;

/// Bitrate NVENC achieves on noise with CBR at `kbps`, in kb/s.
fn achieved_kbps(
    device: &Arc<D3d11Device>,
    backend: &NvencBackend,
    codec: VideoCodec,
    kbps: u32,
) -> f64 {
    const SIZE: (u32, u32) = (640, 360);
    const COUNT: i64 = CBR_FRAMES;
    let mut compositor = D3d11Compositor::new(
        Arc::clone(device),
        CanvasFormat {
            width: SIZE.0,
            height: SIZE.1,
            pixel_format: PixelFormat::Nv12,
            color_space: ColorSpace::BT709_SDR,
        },
    )
    .unwrap();
    let mut config = encoder_config(codec, SIZE, 0);
    config.rate_control = RateControlMode::ConstantBitrate {
        bitrate_kbps: kbps,
        buffer_ms: CBR_BUFFER_MS,
    };
    let mut encoder =
        block_on(backend.open_video_encoder(&BackendId::new(NVENC_BACKEND_ID), config)).unwrap();
    let mut packets = Vec::new();
    for index in 0..COUNT {
        let frame = compositor.convert(&noise(SIZE.0, SIZE.1, index)).unwrap();
        encoder.feed(&frame).unwrap();
        encoder.drain(&mut packets).unwrap();
    }
    encoder.flush(&mut packets).unwrap();
    let bits: usize = packets.iter().map(|packet| packet.data.len() * 8).sum();
    let seconds = f64::from(u32::try_from(COUNT).unwrap()) / f64::from(RATE.num);
    f64::from(u32::try_from(bits).unwrap()) / seconds / 1000.0
}

#[test]
fn cbr_spends_the_configured_bitrate_on_noise() {
    let Some((device, backend)) = nvenc() else {
        return;
    };
    for codec in [VideoCodec::H264, VideoCodec::Hevc] {
        let low = achieved_kbps(&device, &backend, codec, 1_000);
        let high = achieved_kbps(&device, &backend, codec, 4_000);
        println!("{codec:?} CBR on noise: 1000 kb/s gives {low:.0}, 4000 kb/s gives {high:.0}");
        // CBR keeps the bits sent within one buffer of target x duration
        // (the HRD model), so over 6 s with a 250 ms buffer the average
        // may differ from the target by 250/6000 of it, plus the last
        // frame's bits, which the buffer has not yet drained.
        let seconds = f64::from(u32::try_from(CBR_FRAMES).unwrap()) / f64::from(RATE.num);
        let slack = (f64::from(CBR_BUFFER_MS) / 1000.0 + 1.0 / f64::from(RATE.num)) / seconds;
        for (target, achieved) in [(1_000.0, low), (4_000.0, high)] {
            assert!(
                ((1.0 - slack) * target..=(1.0 + slack) * target).contains(&achieved),
                "{codec:?}: {achieved:.0} kb/s for a {target} kb/s target (allowed {:.1} %)",
                slack * 100.0
            );
        }
        assert!(
            high / low > 3.0,
            "{codec:?}: the bitrate follows the setting"
        );
    }
}

/// Write the committed fixtures `tests/fixtures/nvenc/*.mp4` (10 frames,
/// 256x144). Run by name on a machine with NVENC.
#[test]
#[ignore = "writes the committed NVENC fixtures; run by name on an NVIDIA machine"]
fn write_fixtures() {
    let Some((device, backend)) = nvenc() else {
        return;
    };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/nvenc");
    std::fs::create_dir_all(&dir).unwrap();
    for (codec, name) in [(VideoCodec::H264, "h264"), (VideoCodec::Hevc, "hevc")] {
        let path = dir.join(format!("{name}_256x144_10f.mp4"));
        record(&device, &backend, codec, (256, 144), 0, 10, &path);
        check_decoded(&path, codec, (256, 144), 10);
        println!("wrote {}", path.display());
    }
}

const AUDIO_RATE: u32 = 48_000;

/// A 440 Hz tone from `start` for `seconds`, through Media Foundation's
/// AAC encoder: its track and its packets.
fn aac_track(start: Timestamp, seconds: u32) -> (AudioTrackConfig, Vec<EncodedPacket>) {
    let mut encoder = MfAacEncoder::open(AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate: AUDIO_RATE,
        channels: 1,
        bitrate_kbps: 96,
    })
    .expect("Media Foundation AAC encoder");
    let first = start.rescale(AUDIO_RATE).expect("audio start").ticks;
    let total = AUDIO_RATE * seconds;
    let mut packets = Vec::new();
    for block in 0..total / 480 {
        let data: Vec<u8> = (0..480)
            .flat_map(|i| {
                let at = f64::from(block * 480 + i) / f64::from(AUDIO_RATE);
                #[allow(clippy::cast_possible_truncation)]
                let sample = (0.25 * (std::f64::consts::TAU * 440.0 * at).sin()) as f32;
                sample.to_le_bytes()
            })
            .collect();
        let frame = AudioFrame {
            format: SampleFormat::F32Interleaved,
            layout: ChannelLayout::Mono,
            sample_rate: AUDIO_RATE,
            samples_per_channel: 480,
            data: Arc::from(data),
            pts: Timestamp::new(first + i64::from(block * 480), AUDIO_RATE),
        };
        encoder.feed(&frame).expect("feed audio");
        encoder.drain(&mut packets).expect("drain audio");
    }
    encoder.flush(&mut packets).expect("flush audio");
    let track = AudioTrackConfig {
        codec: AudioCodec::Aac,
        sample_rate: AUDIO_RATE,
        channels: 1,
        timescale: AUDIO_RATE,
        codec_config: encoder.codec_config(),
        priming_samples: encoder.delay_samples(),
        frame_samples: 1024,
        name: "Tone".into(),
        language: *b"und",
        default: true,
        avg_bitrate: 96_000,
        max_bitrate: 96_000,
    };
    (track, packets)
}

/// NVENC H.264 and HEVC, with and without B-frames, next to an AAC track
/// in one fragmented MP4: both tracks read back, both edit lists start at
/// the first picture, and Media Foundation decodes every picture where it
/// was drawn.
#[test]
fn nvenc_video_and_aac_share_one_file() {
    let Some((device, backend)) = nvenc() else {
        return;
    };
    let size = (640, 360);
    let seconds = u32::try_from(FRAMES / i64::from(RATE.num)).unwrap();
    for codec in [VideoCodec::H264, VideoCodec::Hevc] {
        for b_frames in [0, 2] {
            let alone = output_dir().join(format!("{codec:?}-b{b_frames}-alone.mp4"));
            let (video, video_record) =
                record(&device, &backend, codec, size, b_frames, FRAMES, &alone);
            let (audio_track, audio) = aac_track(video[0].pts, seconds);
            let priming = i64::from(audio_track.priming_samples);
            let audio_count = audio.len();
            let tracks = vec![
                TrackConfig::Video(VideoTrackConfig {
                    codec,
                    width: size.0,
                    height: size.1,
                    frame_rate: RATE,
                    timescale: RATE.num,
                    codec_config: Some(video_record),
                    color_space: ColorSpace::BT709_SDR,
                }),
                TrackConfig::Audio(audio_track),
            ];
            let mut packets: Vec<(usize, EncodedPacket)> = video
                .iter()
                .cloned()
                .map(|packet| (0, packet))
                .chain(audio.into_iter().map(|packet| (1, packet)))
                .collect();
            // Interleaved by decoding time, as a mux thread receives them.
            packets.sort_by_key(|(_, packet)| packet.dts.as_nanos().unwrap());
            let path = output_dir().join(format!("{codec:?}-b{b_frames}-aac.mp4"));
            let file = std::fs::File::create(&path).unwrap();
            let mut writer = Muxer::new(Duration::from_secs(2))
                .open(Container::FMp4, tracks, Box::new(file))
                .expect("multitrack writer");
            for (track, packet) in &packets {
                writer.write_packet(*track, packet).expect("write packet");
            }
            let summary = writer.finish().expect("finish");
            drop(writer);

            let bytes = std::fs::read(&path).unwrap();
            let movie = fmp4::read(&bytes).expect("read back");
            assert_eq!(movie.tracks.len(), 2);
            let (picture, sound) = (&movie.tracks[0], &movie.tracks[1]);
            let entry = if codec == VideoCodec::H264 {
                b"avc1"
            } else {
                b"hvc1"
            };
            assert_eq!(&picture.entry, entry);
            assert_eq!(&sound.entry, b"mp4a");
            assert_eq!(picture.samples.len(), usize::try_from(FRAMES).unwrap());
            assert_eq!(sound.samples.len(), audio_count, "no audio packet dropped");
            // The B-frame delay of the first picture, in video ticks.
            let delay = video[0].pts.ticks - video[0].dts.ticks;
            assert_eq!(picture.edit_media_time, (delay > 0).then_some(delay));
            let delay_audio = delay * i64::from(AUDIO_RATE) / i64::from(RATE.num);
            let audio_edit = priming + delay_audio;
            assert_eq!(
                sound.edit_media_time,
                (audio_edit > 0).then_some(audio_edit)
            );

            check_decoded(&path, codec, size, FRAMES);
            let first = media_foundation::decode(&path).unwrap().pictures[0].time_100ns;
            let first_alone = media_foundation::decode(&alone).unwrap().pictures[0].time_100ns;
            println!(
                "{codec:?} B{b_frames} + AAC: {} pictures, {audio_count} AAC packets, \
                 video edit {:?}, audio edit {:?} (priming {priming}); Media Foundation's \
                 first picture at {first} x 100 ns ({first_alone} alone); {} bytes, {:?}",
                picture.samples.len(),
                picture.edit_media_time,
                sound.edit_media_time,
                bytes.len(),
                summary.duration
            );
        }
    }
}
