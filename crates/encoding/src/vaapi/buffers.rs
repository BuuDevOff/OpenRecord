//! The parameters of a picture as libva's structures. Safe code: it only
//! fills them in.

use openrecord_media_core::FrameRate;

use super::gop::{poc_lsb, Picture, LOG2_MAX_FRAME_NUM, LOG2_MAX_POC_LSB};
use super::mapping::RatePlan;
use super::sys::{self, Plain, VAGenericID, VA_INVALID_ID};
use super::{h264, hevc};

/// The surfaces and the buffer of one picture.
#[derive(Debug, Clone, Copy)]
pub struct Targets {
    /// Where the encoder puts the picture as a decoder will see it.
    pub reconstructed: VAGenericID,
    /// The picture before, as a decoder sees it.
    pub reference: VAGenericID,
    /// Where the encoded picture goes.
    pub coded: VAGenericID,
}

/// How a picture is quantized: the parameter its headers count from, and
/// the difference of its slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quantizer {
    /// `pic_init_qp`.
    pub init: u8,
    /// `slice_qp_delta`.
    pub delta: i8,
}

impl Quantizer {
    /// For `qp`. Where the slice headers are ours, the picture parameter
    /// set keeps one value for the whole stream and the slice makes up the
    /// difference; elsewhere the driver writes both headers, and Mesa's up
    /// to version 22 reads the first value only.
    pub fn of(qp: u8, own_slice_headers: bool) -> Self {
        if own_slice_headers {
            Self {
                init: h264::INIT_QP,
                delta: i8::try_from(i16::from(qp) - i16::from(h264::INIT_QP)).unwrap_or(0),
            }
        } else {
            Self { init: qp, delta: 0 }
        }
    }
}

fn half(value: u32) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}

/// The H.264 sequence.
pub fn h264_sequence(
    stream: &h264::Stream,
    interval: u32,
    rate: &RatePlan,
) -> sys::VAEncSequenceParameterBufferH264 {
    let (width, height) = stream.macroblocks();
    let (right, bottom) = stream.crop();
    sys::VAEncSequenceParameterBufferH264 {
        level_idc: stream.level_idc(),
        intra_period: interval,
        intra_idr_period: interval,
        ip_period: 1,
        bits_per_second: rate.bits_per_second,
        max_num_ref_frames: 1,
        picture_width_in_mbs: half(width),
        picture_height_in_mbs: half(height),
        seq_fields: sys::H264_CHROMA_FORMAT
            | sys::H264_FRAME_MBS_ONLY
            | sys::H264_DIRECT_8X8
            | ((LOG2_MAX_FRAME_NUM - 4) * sys::H264_LOG2_FRAME_NUM)
            | ((LOG2_MAX_POC_LSB - 4) * sys::H264_LOG2_POC_LSB),
        frame_cropping_flag: u8::from(right > 0 || bottom > 0),
        frame_crop_right_offset: right,
        frame_crop_bottom_offset: bottom,
        vui_parameters_present_flag: 1,
        vui_fields: sys::H264_VUI_ASPECT
            | sys::H264_VUI_TIMING
            | sys::H264_VUI_RESTRICTION
            | (15 * sys::H264_VUI_MV_HORIZONTAL)
            | (15 * sys::H264_VUI_MV_VERTICAL)
            | sys::H264_VUI_MV_OUTSIDE,
        aspect_ratio_idc: 1,
        sar_width: 1,
        sar_height: 1,
        num_units_in_tick: stream.frame_rate.den,
        time_scale: stream.frame_rate.num.saturating_mul(2),
        ..Plain::zeroed()
    }
}

fn no_h264_picture() -> sys::VAPictureH264 {
    sys::VAPictureH264 {
        picture_id: VA_INVALID_ID,
        flags: sys::VA_PICTURE_H264_INVALID,
        ..Plain::zeroed()
    }
}

/// `picture`, or the one before it, in `surface`.
fn h264_picture(surface: VAGenericID, picture: Picture, before: bool) -> sys::VAPictureH264 {
    let number = picture.number.saturating_sub(u32::from(before));
    let shown = Picture { number, ..picture };
    sys::VAPictureH264 {
        picture_id: surface,
        frame_idx: shown.frame_num(),
        flags: if before {
            sys::VA_PICTURE_H264_SHORT_TERM_REFERENCE
        } else {
            0
        },
        TopFieldOrderCnt: shown.h264_poc(),
        BottomFieldOrderCnt: shown.h264_poc(),
        ..Plain::zeroed()
    }
}

/// An H.264 picture.
pub fn h264_picture_parameters(
    stream: &h264::Stream,
    picture: Picture,
    targets: Targets,
    qp: Quantizer,
) -> sys::VAEncPictureParameterBufferH264 {
    let mut references = [no_h264_picture(); 16];
    if !picture.idr {
        references[0] = h264_picture(targets.reference, picture, true);
    }
    let flag = |on: bool, bit: u32| if on { bit } else { 0 };
    sys::VAEncPictureParameterBufferH264 {
        CurrPic: h264_picture(targets.reconstructed, picture, false),
        ReferenceFrames: references,
        coded_buf: targets.coded,
        frame_num: half(picture.frame_num()),
        pic_init_qp: qp.init,
        pic_fields: flag(picture.idr, sys::H264_IDR)
            | sys::H264_REFERENCE
            | flag(stream.profile.cabac(), sys::H264_CABAC)
            | flag(stream.profile.transform_8x8(), sys::H264_TRANSFORM_8X8)
            | sys::H264_DEBLOCKING_CONTROL,
        ..Plain::zeroed()
    }
}

/// The only slice of an H.264 picture.
pub fn h264_slice(
    stream: &h264::Stream,
    picture: Picture,
    targets: Targets,
    qp: Quantizer,
) -> sys::VAEncSliceParameterBufferH264 {
    let (width, height) = stream.macroblocks();
    let mut list = [no_h264_picture(); 32];
    if !picture.idr {
        list[0] = h264_picture(targets.reference, picture, true);
    }
    sys::VAEncSliceParameterBufferH264 {
        num_macroblocks: width * height,
        macroblock_info: VA_INVALID_ID,
        slice_type: if picture.idr { 2 } else { 0 },
        idr_pic_id: picture.idr_pic_id,
        pic_order_cnt_lsb: half(poc_lsb(picture.h264_poc())),
        RefPicList0: list,
        RefPicList1: [no_h264_picture(); 32],
        slice_qp_delta: qp.delta,
        ..Plain::zeroed()
    }
}

/// The HEVC sequence.
pub fn hevc_sequence(
    stream: &hevc::Stream,
    interval: u32,
    rate: &RatePlan,
) -> sys::VAEncSequenceParameterBufferHEVC {
    let tools = &stream.tools;
    let (width, height) = stream.coded_size();
    let flag = |on: bool, bit: u32| if on { bit } else { 0 };
    sys::VAEncSequenceParameterBufferHEVC {
        general_profile_idc: 1,
        general_level_idc: stream.level_idc(),
        intra_period: interval,
        intra_idr_period: interval,
        ip_period: 1,
        bits_per_second: rate.bits_per_second,
        pic_width_in_luma_samples: half(width),
        pic_height_in_luma_samples: half(height),
        seq_fields: sys::HEVC_CHROMA_FORMAT
            | flag(tools.strong_intra, sys::HEVC_STRONG_INTRA)
            | flag(tools.amp, sys::HEVC_AMP)
            | flag(tools.sao, sys::HEVC_SAO)
            | flag(tools.temporal_mvp, sys::HEVC_TEMPORAL_MVP)
            | sys::HEVC_LOW_DELAY,
        log2_min_luma_coding_block_size_minus3: tools.log2_min_cb - 3,
        log2_diff_max_min_luma_coding_block_size: tools.log2_ctb.saturating_sub(tools.log2_min_cb),
        log2_min_transform_block_size_minus2: tools.log2_min_tb - 2,
        log2_diff_max_min_transform_block_size: tools.log2_max_tb.saturating_sub(tools.log2_min_tb),
        max_transform_hierarchy_depth_inter: tools.depth_inter,
        max_transform_hierarchy_depth_intra: tools.depth_intra,
        vui_parameters_present_flag: 1,
        vui_fields: sys::HEVC_VUI_ASPECT | sys::HEVC_VUI_TIMING,
        aspect_ratio_idc: 1,
        sar_width: 1,
        sar_height: 1,
        vui_num_units_in_tick: stream.frame_rate.den,
        vui_time_scale: stream.frame_rate.num,
        ..Plain::zeroed()
    }
}

fn no_hevc_picture() -> sys::VAPictureHEVC {
    sys::VAPictureHEVC {
        picture_id: VA_INVALID_ID,
        flags: sys::VA_PICTURE_HEVC_INVALID,
        ..Plain::zeroed()
    }
}

/// The picture before `picture`, in `surface`.
fn hevc_reference(surface: VAGenericID, picture: Picture) -> sys::VAPictureHEVC {
    sys::VAPictureHEVC {
        picture_id: surface,
        pic_order_cnt: picture.hevc_poc() - 1,
        flags: sys::VA_PICTURE_HEVC_RPS_ST_CURR_BEFORE,
        ..Plain::zeroed()
    }
}

/// An HEVC picture.
pub fn hevc_picture_parameters(
    stream: &hevc::Stream,
    picture: Picture,
    targets: Targets,
    qp: Quantizer,
) -> sys::VAEncPictureParameterBufferHEVC {
    let mut references = [no_hevc_picture(); 15];
    if !picture.idr {
        references[0] = hevc_reference(targets.reference, picture);
    }
    let flag = |on: bool, bit: u32| if on { bit } else { 0 };
    sys::VAEncPictureParameterBufferHEVC {
        decoded_curr_pic: sys::VAPictureHEVC {
            picture_id: targets.reconstructed,
            pic_order_cnt: picture.hevc_poc(),
            ..Plain::zeroed()
        },
        reference_frames: references,
        coded_buf: targets.coded,
        // No picture gives motion vectors to an IDR picture.
        collocated_ref_pic_index: if stream.tools.temporal_mvp && !picture.idr {
            0
        } else {
            0xFF
        },
        pic_init_qp: qp.init,
        diff_cu_qp_delta_depth: stream.qp_delta_depth(),
        nal_unit_type: if picture.idr {
            hevc::NAL_IDR
        } else {
            hevc::NAL_TRAIL
        },
        pic_fields: flag(picture.idr, sys::HEVC_IDR)
            | if picture.idr {
                sys::HEVC_CODING_TYPE
            } else {
                2 * sys::HEVC_CODING_TYPE
            }
            | sys::HEVC_REFERENCE
            | flag(stream.tools.sign_hiding, sys::HEVC_SIGN_HIDING)
            | flag(stream.tools.transform_skip, sys::HEVC_TRANSFORM_SKIP)
            | sys::HEVC_CU_QP_DELTA,
        ..Plain::zeroed()
    }
}

/// The only slice of an HEVC picture.
pub fn hevc_slice(
    stream: &hevc::Stream,
    picture: Picture,
    targets: Targets,
    qp: Quantizer,
) -> sys::VAEncSliceParameterBufferHEVC {
    let mut first = [no_hevc_picture(); 15];
    let mut second = first;
    if !picture.idr {
        first[0] = hevc_reference(targets.reference, picture);
        if stream.both_lists {
            second[0] = first[0];
        }
    }
    let flag = |on: bool, bit: u32| if on { bit } else { 0 };
    sys::VAEncSliceParameterBufferHEVC {
        num_ctu_in_slice: stream.tree_blocks(),
        slice_type: stream.slice_type(picture),
        ref_pic_list0: first,
        ref_pic_list1: second,
        max_num_merge_cand: hevc::MERGE_CANDIDATES,
        slice_qp_delta: qp.delta,
        slice_fields: sys::HEVC_LAST_SLICE
            | flag(
                stream.tools.temporal_mvp && !picture.idr,
                sys::HEVC_SLICE_TEMPORAL_MVP,
            )
            | flag(
                stream.tools.sao,
                sys::HEVC_SLICE_SAO_LUMA | sys::HEVC_SLICE_SAO_CHROMA,
            )
            | sys::HEVC_COLLOCATED_L0,
        ..Plain::zeroed()
    }
}

/// The bitrate or the quality of `rate`; `changed` when it takes over from
/// another in a running stream.
pub fn rate_control(rate: &RatePlan, changed: bool) -> sys::VAEncMiscParameterRateControl {
    sys::VAEncMiscParameterRateControl {
        bits_per_second: rate.bits_per_second,
        target_percentage: rate.target_percentage,
        window_size: rate.window_ms,
        // No empty data to fill the bitrate up, no picture left out.
        rc_flags: sys::RC_NO_FRAME_SKIP
            | sys::RC_NO_STUFFING
            | if changed { sys::RC_RESET } else { 0 },
        ICQ_quality_factor: rate.quality,
        quality_factor: rate.quality,
        ..Plain::zeroed()
    }
}

/// The decoder buffer of `rate`, three quarters full at the start.
pub fn buffering(rate: &RatePlan) -> sys::VAEncMiscParameterHRD {
    sys::VAEncMiscParameterHRD {
        initial_buffer_fullness: rate.buffer_bits / 4 * 3,
        buffer_size: rate.buffer_bits,
        ..Plain::zeroed()
    }
}

/// The frame rate, its two halves within 16 bits.
pub fn frame_rate(rate: FrameRate) -> sys::VAEncMiscParameterFrameRate {
    let (mut num, mut den) = (rate.num, rate.den.max(1));
    while num > 0xFFFF || den > 0xFFFF {
        num = num.div_ceil(2);
        den = den.div_ceil(2);
    }
    sys::VAEncMiscParameterFrameRate {
        framerate: num | den << 16,
        ..Plain::zeroed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quantizer_leaves_our_parameter_sets_alone() {
        assert_eq!(
            Quantizer::of(20, true),
            Quantizer {
                init: 26,
                delta: -6
            }
        );
        assert_eq!(
            Quantizer::of(51, true),
            Quantizer {
                init: 26,
                delta: 25
            }
        );
        assert_eq!(Quantizer::of(20, false), Quantizer { init: 20, delta: 0 });
    }

    #[test]
    fn a_frame_rate_fits_two_halves() {
        let packed = |num, den| {
            let halves = frame_rate(FrameRate { num, den }).framerate;
            (halves & 0xFFFF, halves >> 16)
        };
        assert_eq!(packed(60_000, 1_001), (60_000, 1_001));
        assert_eq!(packed(120_000, 1_001), (60_000, 501));
        assert_eq!(packed(30, 1), (30, 1));
    }
}
