//! HEVC parameter sets and slice headers (ITU-T H.265, 7.3), for the
//! drivers that ask the application for them.
//!
//! One slice per picture, Main profile, one reference picture, no picture
//! shown out of order.

use openrecord_media_core::{ColorSpace, FrameRate};

use super::bits::{BitWriter, Nal};
use super::gop::{poc_lsb, Picture, LOG2_MAX_POC_LSB};
use super::h264::write_colour;

/// `nal_unit_type` of an IDR picture (`IDR_W_RADL`).
pub const NAL_IDR: u8 = 19;
/// `nal_unit_type` of a predicted picture (`TRAIL_R`).
pub const NAL_TRAIL: u8 = 1;
/// `five_minus_max_num_merge_cand` is 0.
pub const MERGE_CANDIDATES: u8 = 5;

/// The coding tools of a stream, as far as the driver has a say in them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)] // One for each flag of the standard.
pub struct Tools {
    /// log2 of the coding tree block's side.
    pub log2_ctb: u8,
    /// log2 of the smallest coding block's side.
    pub log2_min_cb: u8,
    /// log2 of the largest transform block's side.
    pub log2_max_tb: u8,
    /// log2 of the smallest transform block's side.
    pub log2_min_tb: u8,
    /// `max_transform_hierarchy_depth_inter`.
    pub depth_inter: u8,
    /// `max_transform_hierarchy_depth_intra`.
    pub depth_intra: u8,
    /// `amp_enabled_flag`.
    pub amp: bool,
    /// `sample_adaptive_offset_enabled_flag`.
    pub sao: bool,
    /// `sps_temporal_mvp_enabled_flag`.
    pub temporal_mvp: bool,
    /// `strong_intra_smoothing_enabled_flag`.
    pub strong_intra: bool,
    /// `sign_data_hiding_enabled_flag`.
    pub sign_hiding: bool,
    /// `transform_skip_enabled_flag`.
    pub transform_skip: bool,
}

impl Tools {
    /// The tools of a driver that answers `features`
    /// (`VAConfigAttribEncHEVCFeatures`) and `blocks`
    /// (`VAConfigAttribEncHEVCBlockSizes`), in fields of two bits. Drivers
    /// from before these attributes get 32 x 32 tree blocks down to 8 x 8,
    /// which Intel's and AMD's encoders of that time take.
    pub fn of(features: Option<u32>, blocks: Option<u32>) -> Self {
        let field =
            |value: u32, index: u32| u8::try_from((value >> (index * 2)) & 3).unwrap_or_default();
        let tool = |index: u32| features.is_some_and(|value| field(value, index) != 0);
        let required = |index: u32| features.is_some_and(|value| field(value, index) == 2);
        let mut tools = Self {
            log2_ctb: 5,
            log2_min_cb: 3,
            log2_max_tb: 5,
            log2_min_tb: 2,
            depth_inter: 3,
            depth_intra: 3,
            amp: features.is_none() || tool(2),
            sao: tool(3),
            temporal_mvp: tool(5),
            strong_intra: tool(6),
            sign_hiding: required(8),
            transform_skip: required(10),
        };
        if let Some(blocks) = blocks {
            tools.log2_ctb = field(blocks, 0) + 3;
            tools.log2_min_cb = field(blocks, 2) + 3;
            tools.log2_max_tb = field(blocks, 3) + 2;
            tools.log2_min_tb = field(blocks, 4) + 2;
            tools.depth_inter = field(blocks, 5);
            tools.depth_intra = field(blocks, 7);
        }
        tools
    }
}

/// What the headers say of the stream, none of it from the rate control
/// (ADR-0090): the quantization may always change inside a picture, as a
/// bitrate needs, also at a constant QP.
#[derive(Debug, Clone, Copy)]
pub struct Stream {
    /// The coding tools.
    pub tools: Tools,
    /// Width in pixels, even.
    pub width: u32,
    /// Height in pixels, even.
    pub height: u32,
    /// Frame rate.
    pub frame_rate: FrameRate,
    /// Colour, written in the video usability information.
    pub color: ColorSpace,
    /// Whether predicted pictures use both reference lists, the same
    /// picture in each: Intel's cards from generation 12 on have no P
    /// slices in HEVC.
    pub both_lists: bool,
}

/// The general tier and level limits of H.265, tables A.8 and A.9:
/// `general_level_idc`, luma samples per picture and per second. Levels
/// under 4 are left out, as for H.264.
const LEVELS: [(u8, u64, u64); 9] = [
    (120, 2_228_224, 66_846_720),
    (123, 2_228_224, 133_693_440),
    (150, 8_912_896, 267_386_880),
    (153, 8_912_896, 534_773_760),
    (156, 8_912_896, 1_069_547_520),
    (180, 35_651_584, 1_069_547_520),
    (183, 35_651_584, 2_139_095_040),
    (186, 35_651_584, 4_278_190_080),
    (186, u64::MAX, u64::MAX),
];

impl Stream {
    /// The coded size: whole blocks of 16 pixels, which every smallest
    /// coding block used here divides.
    pub const fn coded_size(&self) -> (u32, u32) {
        (
            self.width.next_multiple_of(16),
            self.height.next_multiple_of(16),
        )
    }

    /// Coding tree blocks in a picture.
    pub const fn tree_blocks(&self) -> u32 {
        let side = 1 << self.tools.log2_ctb;
        let (width, height) = self.coded_size();
        width.div_ceil(side) * height.div_ceil(side)
    }

    /// `general_level_idc`: the lowest level the size and frame rate fit.
    pub fn level_idc(&self) -> u8 {
        let (width, height) = self.coded_size();
        let (width, height) = (u64::from(width), u64::from(height));
        let picture = width * height;
        let rate = (picture * u64::from(self.frame_rate.num))
            .div_ceil(u64::from(self.frame_rate.den.max(1)));
        LEVELS
            .iter()
            .find(|&&(_, per_picture, per_second)| {
                let side = per_picture.saturating_mul(8);
                picture <= per_picture
                    && rate <= per_second
                    && width * width <= side
                    && height * height <= side
            })
            .map_or(186, |&(level, ..)| level)
    }

    fn profile_tier_level(&self, w: &mut BitWriter) {
        w.u(2, 0); // general_profile_space
        w.flag(false); // general_tier_flag: Main tier
        w.u(5, 1); // general_profile_idc: Main
        w.u(32, 0x6000_0000); // compatible with Main and Main 10
        w.flag(true); // general_progressive_source_flag
        w.flag(false); // general_interlaced_source_flag
        w.flag(true); // general_non_packed_constraint_flag
        w.flag(true); // general_frame_only_constraint_flag
        w.u(32, 0); // 43 reserved bits and general_inbld_flag
        w.u(12, 0);
        w.u(8, u32::from(self.level_idc()));
    }

    /// `sub_layer_ordering_info`: one reference picture, none reordered.
    fn ordering(w: &mut BitWriter) {
        w.flag(true);
        w.ue(1); // max_dec_pic_buffering_minus1
        w.ue(0); // max_num_reorder_pics
        w.ue(0); // max_latency_increase_plus1
    }

    fn timing(&self, w: &mut BitWriter) {
        w.flag(true); // timing_info_present_flag
        w.u(32, self.frame_rate.den);
        w.u(32, self.frame_rate.num);
        w.flag(true); // poc_proportional_to_timing_flag
        w.ue(0); // num_ticks_poc_diff_one_minus1
    }

    /// The video parameter set.
    pub fn vps(&self) -> Nal {
        let mut w = BitWriter::default();
        w.u(4, 0); // vps_video_parameter_set_id
        w.u(2, 3); // the base layer is in this stream
        w.u(6, 0); // vps_max_layers_minus1
        w.u(3, 0); // vps_max_sub_layers_minus1
        w.flag(true); // vps_temporal_id_nesting_flag
        w.u(16, 0xFFFF); // vps_reserved_0xffff_16bits
        self.profile_tier_level(&mut w);
        Self::ordering(&mut w);
        w.u(6, 0); // vps_max_layer_id
        w.ue(0); // vps_num_layer_sets_minus1
        self.timing(&mut w);
        w.ue(0); // vps_num_hrd_parameters
        w.flag(false); // vps_extension_flag
        w.trailing();
        w.nal(&[32 << 1, 1])
    }

    /// The sequence parameter set.
    pub fn sps(&self) -> Nal {
        let tools = &self.tools;
        let mut w = BitWriter::default();
        w.u(4, 0); // sps_video_parameter_set_id
        w.u(3, 0); // sps_max_sub_layers_minus1
        w.flag(true); // sps_temporal_id_nesting_flag
        self.profile_tier_level(&mut w);
        w.ue(0); // sps_seq_parameter_set_id
        w.ue(1); // chroma_format_idc: 4:2:0
        let (width, height) = self.coded_size();
        w.ue(width);
        w.ue(height);
        let cropped = (width, height) != (self.width, self.height);
        w.flag(cropped); // conformance_window_flag
        if cropped {
            w.ue(0);
            w.ue((width - self.width) / 2);
            w.ue(0);
            w.ue((height - self.height) / 2);
        }
        w.ue(0); // bit_depth_luma_minus8
        w.ue(0); // bit_depth_chroma_minus8
        w.ue(LOG2_MAX_POC_LSB - 4);
        Self::ordering(&mut w);
        w.ue(u32::from(tools.log2_min_cb) - 3);
        w.ue(u32::from(tools.log2_ctb.saturating_sub(tools.log2_min_cb)));
        w.ue(u32::from(tools.log2_min_tb) - 2);
        w.ue(u32::from(
            tools.log2_max_tb.saturating_sub(tools.log2_min_tb),
        ));
        w.ue(u32::from(tools.depth_inter));
        w.ue(u32::from(tools.depth_intra));
        w.flag(false); // scaling_list_enabled_flag
        w.flag(tools.amp);
        w.flag(tools.sao);
        w.flag(false); // pcm_enabled_flag
        w.ue(0); // num_short_term_ref_pic_sets: each slice writes its own
        w.flag(false); // long_term_ref_pics_present_flag
        w.flag(tools.temporal_mvp);
        w.flag(tools.strong_intra);
        w.flag(true); // vui_parameters_present_flag
        w.flag(true); // aspect_ratio_info_present_flag
        w.u(8, 1); // aspect_ratio_idc: square pixels
        w.flag(false); // overscan_info_present_flag
        write_colour(&mut w, self.color);
        w.flag(false); // chroma_loc_info_present_flag
        w.flag(false); // neutral_chroma_indication_flag
        w.flag(false); // field_seq_flag
        w.flag(false); // frame_field_info_present_flag
        w.flag(false); // default_display_window_flag
        self.timing(&mut w);
        w.flag(false); // vui_hrd_parameters_present_flag
        w.flag(false); // bitstream_restriction_flag
        w.flag(false); // sps_extension_present_flag
        w.trailing();
        w.nal(&[33 << 1, 1])
    }

    /// `diff_cu_qp_delta_depth`: down to the smallest coding block.
    pub const fn qp_delta_depth(&self) -> u8 {
        self.tools.log2_ctb.saturating_sub(self.tools.log2_min_cb)
    }

    /// The picture parameter set.
    pub fn pps(&self, init_qp: u8) -> Nal {
        let mut w = BitWriter::default();
        w.ue(0); // pps_pic_parameter_set_id
        w.ue(0); // pps_seq_parameter_set_id
        w.flag(false); // dependent_slice_segments_enabled_flag
        w.flag(false); // output_flag_present_flag
        w.u(3, 0); // num_extra_slice_header_bits
        w.flag(self.tools.sign_hiding);
        w.flag(false); // cabac_init_present_flag
        w.ue(0); // num_ref_idx_l0_default_active_minus1
        w.ue(0); // num_ref_idx_l1_default_active_minus1
        w.se(i32::from(init_qp) - 26);
        w.flag(false); // constrained_intra_pred_flag
        w.flag(self.tools.transform_skip);
        w.flag(true); // cu_qp_delta_enabled_flag
        w.ue(u32::from(self.qp_delta_depth()));
        w.se(0); // pps_cb_qp_offset
        w.se(0); // pps_cr_qp_offset
        w.flag(false); // pps_slice_chroma_qp_offsets_present_flag
        w.flag(false); // weighted_pred_flag
        w.flag(false); // weighted_bipred_flag
        w.flag(false); // transquant_bypass_enabled_flag
        w.flag(false); // tiles_enabled_flag
        w.flag(false); // entropy_coding_sync_enabled_flag
        w.flag(false); // pps_loop_filter_across_slices_enabled_flag
        w.flag(false); // deblocking_filter_control_present_flag
        w.flag(false); // pps_scaling_list_data_present_flag
        w.flag(false); // lists_modification_present_flag
        w.ue(0); // log2_parallel_merge_level_minus2
        w.flag(false); // slice_segment_header_extension_present_flag
        w.flag(false); // pps_extension_present_flag
        w.trailing();
        w.nal(&[34 << 1, 1])
    }

    /// The header of the only slice of `picture`, quantized `qp_delta` over
    /// [`INIT_QP`], up to the byte alignment that ends it.
    pub fn slice_header(&self, picture: Picture, qp_delta: i8) -> Nal {
        let mut w = BitWriter::default();
        w.flag(true); // first_slice_segment_in_pic_flag
        if picture.idr {
            w.flag(false); // no_output_of_prior_pics_flag
        }
        w.ue(0); // slice_pic_parameter_set_id
        w.ue(self.slice_type(picture).into());
        if !picture.idr {
            w.u(LOG2_MAX_POC_LSB, poc_lsb(picture.hevc_poc()));
            w.flag(false); // short_term_ref_pic_set_sps_flag
            w.ue(1); // num_negative_pics: the picture before
            w.ue(0); // num_positive_pics
            w.ue(0); // delta_poc_s0_minus1
            w.flag(true); // used_by_curr_pic_s0_flag
            if self.tools.temporal_mvp {
                w.flag(true); // slice_temporal_mvp_enabled_flag
            }
        }
        if self.tools.sao {
            w.flag(true); // slice_sao_luma_flag
            w.flag(true); // slice_sao_chroma_flag
        }
        if !picture.idr {
            w.flag(false); // num_ref_idx_active_override_flag
            if self.both_lists {
                w.flag(false); // mvd_l1_zero_flag
                if self.tools.temporal_mvp {
                    w.flag(true); // collocated_from_l0_flag
                }
            }
            w.ue(0); // five_minus_max_num_merge_cand
        }
        w.se(i32::from(qp_delta)); // slice_qp_delta
        w.trailing(); // byte_alignment()
        let kind = if picture.idr { NAL_IDR } else { NAL_TRAIL };
        w.nal(&[kind << 1, 1])
    }

    /// `slice_type`: 0 for B, 1 for P, 2 for I.
    pub const fn slice_type(&self, picture: Picture) -> u8 {
        if picture.idr {
            2
        } else if self.both_lists {
            0
        } else {
            1
        }
    }
}

#[cfg(test)]
#[path = "hevc_tests.rs"]
mod tests;
