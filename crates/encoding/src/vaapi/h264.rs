//! H.264 parameter sets and slice headers (ITU-T H.264, 7.3), for the
//! drivers that ask the application for them.
//!
//! One slice per picture, progressive 4:2:0 at 8 bits, one reference
//! picture, no B-frames.

use openrecord_media_core::{ColorRange, ColorSpace, FrameRate};

use super::bits::{BitWriter, Nal};
use super::gop::{poc_lsb, Picture, LOG2_MAX_FRAME_NUM, LOG2_MAX_POC_LSB};

/// An H.264 profile this backend encodes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// Constrained Baseline: no CABAC.
    ConstrainedBaseline,
    /// Main: CABAC.
    Main,
    /// High: CABAC and the 8x8 transform.
    High,
}

impl Profile {
    /// `profile_idc` and the byte of constraint flags.
    const fn idc(self) -> (u32, u32) {
        match self {
            Self::ConstrainedBaseline => (66, 0b1100_0000),
            Self::Main => (77, 0b0100_0000),
            Self::High => (100, 0),
        }
    }

    /// `entropy_coding_mode_flag`: CABAC.
    pub const fn cabac(self) -> bool {
        !matches!(self, Self::ConstrainedBaseline)
    }

    /// `transform_8x8_mode_flag`.
    pub const fn transform_8x8(self) -> bool {
        matches!(self, Self::High)
    }
}

/// The quantization parameter slices count from: `26 + pic_init_qp_minus26`.
/// Always the same, so that it does not tell one rate control from another.
pub const INIT_QP: u8 = 26;

/// What the headers say of the stream. None of it follows the rate control,
/// so the record of a stream stays valid when its rate changes (ADR-0090).
#[derive(Debug, Clone, Copy)]
pub struct Stream {
    /// The profile.
    pub profile: Profile,
    /// Width in pixels, even.
    pub width: u32,
    /// Height in pixels, even.
    pub height: u32,
    /// Frame rate.
    pub frame_rate: FrameRate,
    /// Colour, written in the video usability information.
    pub color: ColorSpace,
}

/// The level table A-1 of H.264: `level_idc`, macroblocks per second and
/// macroblocks per frame. Levels under 4 are left out: they limit the
/// bitrate to less than what a small canvas may be streamed at.
const LEVELS: [(u8, u64, u64); 9] = [
    (40, 245_760, 8_192),
    (42, 522_240, 8_704),
    (50, 589_824, 22_080),
    (51, 983_040, 36_864),
    (52, 2_073_600, 36_864),
    (60, 4_177_920, 139_264),
    (61, 8_355_840, 139_264),
    (62, 16_711_680, 139_264),
    (62, u64::MAX, u64::MAX),
];

impl Stream {
    /// Width and height in macroblocks.
    pub const fn macroblocks(&self) -> (u32, u32) {
        (self.width.div_ceil(16), self.height.div_ceil(16))
    }

    /// The columns and rows of the last macroblocks that are not shown, in
    /// `frame_crop_*_offset` units of two pixels.
    pub const fn crop(&self) -> (u32, u32) {
        let (width, height) = self.macroblocks();
        (
            (width * 16 - self.width) / 2,
            (height * 16 - self.height) / 2,
        )
    }

    /// `level_idc`: the lowest level the size and frame rate fit.
    pub fn level_idc(&self) -> u8 {
        let (width, height) = self.macroblocks();
        let (width, height) = (u64::from(width), u64::from(height));
        let frame = width * height;
        let rate = (frame * u64::from(self.frame_rate.num))
            .div_ceil(u64::from(self.frame_rate.den.max(1)));
        LEVELS
            .iter()
            .find(|&&(_, per_second, per_frame)| {
                let side = per_frame.saturating_mul(8);
                rate <= per_second
                    && frame <= per_frame
                    && width * width <= side
                    && height * height <= side
            })
            .map_or(62, |&(level, ..)| level)
    }

    /// The sequence parameter set.
    pub fn sps(&self) -> Nal {
        let mut w = BitWriter::default();
        let (profile_idc, constraints) = self.profile.idc();
        w.u(8, profile_idc);
        w.u(8, constraints);
        w.u(8, u32::from(self.level_idc()));
        w.ue(0); // seq_parameter_set_id
        if self.profile == Profile::High {
            w.ue(1); // chroma_format_idc: 4:2:0
            w.ue(0); // bit_depth_luma_minus8
            w.ue(0); // bit_depth_chroma_minus8
            w.flag(false); // qpprime_y_zero_transform_bypass_flag
            w.flag(false); // seq_scaling_matrix_present_flag
        }
        w.ue(LOG2_MAX_FRAME_NUM - 4);
        w.ue(0); // pic_order_cnt_type
        w.ue(LOG2_MAX_POC_LSB - 4);
        w.ue(1); // max_num_ref_frames
        w.flag(false); // gaps_in_frame_num_value_allowed_flag
        let (width, height) = self.macroblocks();
        w.ue(width - 1);
        w.ue(height - 1);
        w.flag(true); // frame_mbs_only_flag
        w.flag(true); // direct_8x8_inference_flag
        let (right, bottom) = self.crop();
        let cropped = right > 0 || bottom > 0;
        w.flag(cropped);
        if cropped {
            w.ue(0);
            w.ue(right);
            w.ue(0);
            w.ue(bottom);
        }
        w.flag(true); // vui_parameters_present_flag
        self.vui(&mut w);
        w.trailing();
        w.nal(&[0x67])
    }

    fn vui(&self, w: &mut BitWriter) {
        w.flag(true); // aspect_ratio_info_present_flag
        w.u(8, 1); // aspect_ratio_idc: square pixels
        w.flag(false); // overscan_info_present_flag
        write_colour(w, self.color);
        w.flag(false); // chroma_loc_info_present_flag
        w.flag(true); // timing_info_present_flag
        w.u(32, self.frame_rate.den);
        w.u(32, self.frame_rate.num.saturating_mul(2)); // two fields a frame
        w.flag(false); // fixed_frame_rate_flag
        w.flag(false); // nal_hrd_parameters_present_flag
        w.flag(false); // vcl_hrd_parameters_present_flag
        w.flag(false); // pic_struct_present_flag
        w.flag(true); // bitstream_restriction_flag
        w.flag(true); // motion_vectors_over_pic_boundaries_flag
        w.ue(0); // max_bytes_per_pic_denom: no limit
        w.ue(0); // max_bits_per_mb_denom: no limit
        w.ue(15); // log2_max_mv_length_horizontal
        w.ue(15); // log2_max_mv_length_vertical
        w.ue(0); // max_num_reorder_frames
        w.ue(1); // max_dec_frame_buffering
    }

    /// The picture parameter set.
    pub fn pps(&self, init_qp: u8) -> Nal {
        let mut w = BitWriter::default();
        w.ue(0); // pic_parameter_set_id
        w.ue(0); // seq_parameter_set_id
        w.flag(self.profile.cabac());
        w.flag(false); // bottom_field_pic_order_in_frame_present_flag
        w.ue(0); // num_slice_groups_minus1
        w.ue(0); // num_ref_idx_l0_default_active_minus1
        w.ue(0); // num_ref_idx_l1_default_active_minus1
        w.flag(false); // weighted_pred_flag
        w.u(2, 0); // weighted_bipred_idc
        w.se(i32::from(init_qp) - 26);
        w.se(0); // pic_init_qs_minus26
        w.se(0); // chroma_qp_index_offset
        w.flag(true); // deblocking_filter_control_present_flag
        w.flag(false); // constrained_intra_pred_flag
        w.flag(false); // redundant_pic_cnt_present_flag
        if self.profile.transform_8x8() {
            w.flag(true);
            w.flag(false); // pic_scaling_matrix_present_flag
            w.se(0); // second_chroma_qp_index_offset
        }
        w.trailing();
        w.nal(&[0x68])
    }

    /// The header of the only slice of `picture`, quantized `qp_delta` over
    /// [`INIT_QP`]. It ends inside a byte: the slice's data follows it bit
    /// by bit.
    pub fn slice_header(&self, picture: Picture, qp_delta: i8) -> Nal {
        let mut w = BitWriter::default();
        self.write_slice_header(&mut w, picture, qp_delta);
        w.nal(&[if picture.idr { 0x65 } else { 0x61 }])
    }

    fn write_slice_header(&self, w: &mut BitWriter, picture: Picture, qp_delta: i8) {
        w.ue(0); // first_mb_in_slice
        w.ue(if picture.idr { 7 } else { 5 }); // only I, or only P, slices
        w.ue(0); // pic_parameter_set_id
        w.u(LOG2_MAX_FRAME_NUM, picture.frame_num());
        if picture.idr {
            w.ue(u32::from(picture.idr_pic_id));
        }
        w.u(LOG2_MAX_POC_LSB, poc_lsb(picture.h264_poc()));
        if picture.idr {
            w.flag(false); // no_output_of_prior_pics_flag
            w.flag(false); // long_term_reference_flag
        } else {
            w.flag(false); // num_ref_idx_active_override_flag
            w.flag(false); // ref_pic_list_modification_flag_l0
            w.flag(false); // adaptive_ref_pic_marking_mode_flag
            if self.profile.cabac() {
                w.ue(0); // cabac_init_idc
            }
        }
        w.se(i32::from(qp_delta)); // slice_qp_delta
        w.ue(0); // disable_deblocking_filter_idc
        w.se(0); // slice_alpha_c0_offset_div2
        w.se(0); // slice_beta_offset_div2
    }
}

/// `video_signal_type` of the video usability information, which H.264 and
/// HEVC write alike.
pub fn write_colour(w: &mut BitWriter, color: ColorSpace) {
    w.flag(true); // video_signal_type_present_flag
    w.u(3, 5); // video_format: unspecified
    w.flag(color.range == ColorRange::Full);
    w.flag(true); // colour_description_present_flag
    w.u(8, u32::from(color.primaries.h273_code()));
    w.u(8, u32::from(color.transfer.h273_code()));
    w.u(8, u32::from(color.matrix.h273_code()));
}

#[cfg(test)]
#[path = "h264_tests.rs"]
mod tests;
