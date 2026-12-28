//! The H.264 headers read back by the workspace's own parser and by
//! ffmpeg: a stream of uncompressed and repeated macroblocks behind them
//! decodes to the pixels put in.

use openrecord_media_core::bitstream::{avc_decoder_configuration, parse_avc_sps, split_annex_b};
use openrecord_media_core::{ColorRange, FrameRate};

use super::super::gop::Gop;
use super::super::testing::{decoded, ffmpeg_present, traced, values};
use super::*;

fn stream(profile: Profile, (width, height): (u32, u32), frame_rate: FrameRate) -> Stream {
    Stream {
        profile,
        width,
        height,
        frame_rate,
        color: ColorSpace::BT709_SDR,
    }
}

fn level(size: (u32, u32), fps: u32) -> u8 {
    stream(Profile::High, size, FrameRate { num: fps, den: 1 }).level_idc()
}

#[test]
fn the_level_follows_the_size_and_the_frame_rate() {
    assert_eq!(level((640, 360), 30), 40, "never under 4");
    assert_eq!(level((1920, 1080), 30), 40);
    assert_eq!(level((1920, 1080), 60), 42);
    assert_eq!(level((1080, 1920), 60), 42, "the Mobile canvas");
    assert_eq!(level((2560, 1440), 60), 51);
    assert_eq!(level((3840, 2160), 30), 51);
    assert_eq!(level((3840, 2160), 60), 52);
    assert_eq!(level((4096, 4096), 60), 60);
}

#[test]
fn the_record_carries_the_profile_and_the_level() {
    for (profile, idc) in [
        (Profile::ConstrainedBaseline, 66),
        (Profile::Main, 77),
        (Profile::High, 100),
    ] {
        let stream = stream(profile, (1920, 1080), FrameRate::FPS_60);
        let sets = [stream.sps().bytes, stream.pps(26).bytes].concat();
        let units = split_annex_b(&sets).unwrap();
        let sps = parse_avc_sps(units[0]).unwrap();
        assert_eq!((sps.profile_idc, sps.level_idc), (idc, 42));
        avc_decoder_configuration(&sets).unwrap();
    }
}

/// The samples of a test picture at `(x, y)`: luma, then chroma.
fn sample(plane: u32, x: u32, y: u32) -> u8 {
    u8::try_from(16 + (x * 3 + y * 5 + plane * 40) % 200).unwrap()
}

/// `picture` as macroblocks written without compression, or as a repeat of
/// the picture before.
fn slice(stream: &Stream, picture: Picture) -> Vec<u8> {
    let (width, height) = stream.macroblocks();
    let mut w = BitWriter::default();
    stream.write_slice_header(&mut w, picture, 0);
    if picture.idr {
        for block in 0..width * height {
            let (left, top) = (block % width * 16, block / width * 16);
            w.ue(25); // I_PCM
            w.fill_byte(false);
            let luma: Vec<u8> = (0..256)
                .map(|index| sample(0, left + index % 16, top + index / 16))
                .collect();
            w.raw(&luma);
            for plane in 1..3 {
                let chroma: Vec<u8> = (0..64)
                    .map(|index| sample(plane, left / 2 + index % 8, top / 2 + index / 8))
                    .collect();
                w.raw(&chroma);
            }
        }
    } else {
        w.ue(width * height); // mb_skip_run
    }
    w.trailing();
    w.nal(&[if picture.idr { 0x65 } else { 0x61 }]).bytes
}

#[test]
fn a_stream_behind_these_headers_decodes_to_its_pixels() {
    if !ffmpeg_present("a_stream_behind_these_headers_decodes_to_its_pixels") {
        return;
    }
    // Neither side is a whole number of macroblocks.
    let (width, height) = (182, 98);
    let stream = stream(
        Profile::ConstrainedBaseline,
        (width, height),
        FrameRate::FPS_30,
    );
    // 300 pictures: past the wrap of frame_num and of the order count.
    let mut gop = Gop::new(280);
    let mut bytes = Vec::new();
    for _ in 0..300 {
        let picture = gop.peek(false);
        if picture.idr {
            bytes.extend(stream.sps().bytes);
            bytes.extend(stream.pps(26).bytes);
        }
        bytes.extend(slice(&stream, picture));
        gop.submitted(picture);
    }
    let mut expected = Vec::new();
    for (plane, w, h) in [
        (0, width, height),
        (1, width / 2, height / 2),
        (2, width / 2, height / 2),
    ] {
        for y in 0..h {
            expected.extend((0..w).map(|x| sample(plane, x, y)));
        }
    }
    let pixels = decoded("h264", &bytes);
    assert_eq!(pixels.len(), expected.len() * 300);
    // The deblocking filter leaves uncompressed macroblocks as they are.
    assert!(pixels
        .chunks_exact(expected.len())
        .all(|picture| picture == expected));
}

#[test]
fn ffmpeg_reads_every_field_of_a_high_profile_stream() {
    if !ffmpeg_present("ffmpeg_reads_every_field_of_a_high_profile_stream") {
        return;
    }
    let mut stream = stream(
        Profile::High,
        (1920, 1080),
        FrameRate {
            num: 60_000,
            den: 1_001,
        },
    );
    stream.color.range = ColorRange::Full;
    let mut gop = Gop::new(60);
    let mut bytes = [stream.sps().bytes, stream.pps(26).bytes].concat();
    for keyframe in [true, false, false, true] {
        let picture = gop.peek(keyframe);
        gop.submitted(picture);
        let mut w = BitWriter::default();
        stream.write_slice_header(&mut w, picture, -3);
        w.fill_byte(true); // cabac_alignment_one_bit
        w.raw(&[0x5A; 32]);
        bytes.extend(w.nal(&[if picture.idr { 0x65 } else { 0x61 }]).bytes);
    }
    let fields = traced("h264", &bytes);
    for (name, value) in [
        ("profile_idc", 100),
        ("level_idc", 42),
        ("pic_width_in_mbs_minus1", 119),
        ("pic_height_in_map_units_minus1", 67),
        ("frame_crop_bottom_offset", 4),
        ("video_full_range_flag", 1),
        ("colour_primaries", 1),
        ("num_units_in_tick", 1_001),
        ("time_scale", 120_000),
        ("max_num_reorder_frames", 0),
        ("max_dec_frame_buffering", 1),
        ("entropy_coding_mode_flag", 1),
        ("pic_init_qp_minus26", 0),
        ("transform_8x8_mode_flag", 1),
    ] {
        assert_eq!(values(&fields, name).first(), Some(&value), "{name}");
    }
    let last = |name: &str| {
        let mut all = values(&fields, name);
        all.split_off(all.len() - 4)
    };
    assert_eq!(last("slice_type"), [7, 5, 5, 7]);
    assert_eq!(last("frame_num"), [0, 1, 2, 0]);
    assert_eq!(last("pic_order_cnt_lsb"), [0, 2, 4, 0]);
    assert_eq!(last("slice_qp_delta"), [-3; 4]);
    assert_eq!(last("disable_deblocking_filter_idc"), [0; 4]);
}

#[test]
fn a_slice_header_ends_where_its_last_bit_does() {
    let stream = stream(Profile::High, (1920, 1080), FrameRate::FPS_60);
    let picture = Gop::new(60).peek(true);
    let header = stream.slice_header(picture, 0);
    // 1 + 7 + 1 + 8 + 1 + 8 + 2 bits, then four codes of one bit.
    assert_eq!(header.bit_length, (4 + 1) * 8 + 32);
}
