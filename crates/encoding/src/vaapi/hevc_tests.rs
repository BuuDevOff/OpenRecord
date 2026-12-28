//! The HEVC headers read back by the workspace's own parser and field by
//! field by ffmpeg.

use openrecord_media_core::bitstream::{hevc_decoder_configuration, parse_hevc_sps, split_annex_b};

use super::super::gop::Gop;
use super::super::testing::{ffmpeg_present, traced, values};
use super::*;

fn stream(size: (u32, u32), fps: u32) -> Stream {
    Stream {
        tools: Tools::of(None, None),
        width: size.0,
        height: size.1,
        frame_rate: FrameRate { num: fps, den: 1 },
        color: ColorSpace::BT709_SDR,
        both_lists: false,
    }
}

#[test]
fn the_level_follows_the_size_and_the_frame_rate() {
    assert_eq!(stream((1280, 720), 30).level_idc(), 120);
    assert_eq!(stream((1920, 1080), 60).level_idc(), 123);
    assert_eq!(stream((1080, 1920), 60).level_idc(), 123);
    assert_eq!(stream((3840, 2160), 30).level_idc(), 150);
    assert_eq!(stream((3840, 2160), 60).level_idc(), 153);
}

#[test]
fn the_tools_follow_what_the_driver_answers() {
    // SAO, temporal prediction and strong smoothing supported, transform
    // skip required.
    let features = 1 << 6 | 1 << 10 | 1 << 12 | 2 << 20;
    // 64 x 64 tree blocks, 8 x 8 coding blocks, transforms from 4 to 32.
    let blocks = 3 | 3 << 6 | 2 << 10 | 1 << 14;
    let tools = Tools::of(Some(features), Some(blocks));
    assert_eq!((tools.log2_ctb, tools.log2_min_cb), (6, 3));
    assert_eq!((tools.log2_max_tb, tools.log2_min_tb), (5, 2));
    assert_eq!((tools.depth_inter, tools.depth_intra), (2, 1));
    assert!(!tools.amp && tools.sao && tools.temporal_mvp && tools.strong_intra);
    assert!(!tools.sign_hiding && tools.transform_skip);
}

fn read_back(stream: &Stream) -> Vec<(String, i64)> {
    let sets = [stream.vps().bytes, stream.sps().bytes, stream.pps(26).bytes].concat();
    let units = split_annex_b(&sets).unwrap();
    let sps = parse_hevc_sps(units[1]).unwrap();
    assert_eq!((sps.width, sps.height), (stream.width, stream.height));
    assert_eq!(sps.profile_idc(), 1);
    hevc_decoder_configuration(&sets).unwrap();
    let mut gop = Gop::new(60);
    let mut bytes = sets;
    for keyframe in [true, false, false, true] {
        let picture = gop.peek(keyframe);
        gop.submitted(picture);
        let header = stream.slice_header(picture, 4);
        assert_eq!(header.bit_length, header.bytes.len() * 8, "aligned");
        bytes.extend(header.bytes);
        bytes.extend([0x5A; 32]);
    }
    traced("hevc", &bytes)
}

#[test]
fn ffmpeg_reads_every_field_of_the_headers() {
    if !ffmpeg_present("ffmpeg_reads_every_field_of_the_headers") {
        return;
    }
    for (both_lists, features) in [(false, None), (true, Some(0xFFFF_FFFF)), (true, Some(0))] {
        let mut stream = stream((1920, 1080), 60);
        stream.both_lists = both_lists;
        stream.tools = Tools::of(features, None);
        let fields = read_back(&stream);
        let first = |name: &str| values(&fields, name).first().copied();
        for (name, value) in [
            ("general_level_idc", 123),
            ("pic_width_in_luma_samples", 1920),
            ("pic_height_in_luma_samples", 1088),
            ("conf_win_bottom_offset", 4),
            ("vui_time_scale", 60),
            ("vps_time_scale", 60),
            ("cu_qp_delta_enabled_flag", 1),
            ("diff_cu_qp_delta_depth", 2),
        ] {
            assert_eq!(first(name), Some(value), "{name}");
        }
        let tail = |name: &str, count: usize| {
            let mut all = values(&fields, name);
            all.split_off(all.len() - count)
        };
        let predicted = i64::from(!both_lists);
        assert_eq!(tail("slice_type", 4), [2, predicted, predicted, 2]);
        assert_eq!(tail("slice_pic_order_cnt_lsb", 2), [1, 2]);
        assert_eq!(tail("num_negative_pics", 2), [1, 1]);
        assert_eq!(tail("five_minus_max_num_merge_cand", 2), [0, 0]);
        assert_eq!(tail("slice_qp_delta", 4), [4; 4]);
        assert_eq!(
            values(&fields, "slice_sao_luma_flag").len(),
            if stream.tools.sao { 4 } else { 0 }
        );
    }
}
