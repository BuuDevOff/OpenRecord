//! The part of libva's interface this backend uses, written from its MIT
//! headers (`va.h`, `va_drm.h`, `va_enc_h264.h`, `va_enc_hevc.h`,
//! interface 1.x, soname `libva.so.2`).
//!
//! Types and fields keep their C names. Unions of bit fields are the `u32`
//! of their `value` member, with one constant per field used. The tests
//! compile a C program against the installed headers and compare every size,
//! offset and bit with these.

#![allow(unsafe_code)]
#![allow(
    missing_docs,
    non_snake_case,
    non_upper_case_globals,
    non_camel_case_types
)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::{c_char, c_int, c_uint, c_void};

/// `VADisplay`.
pub type VADisplay = *mut c_void;
/// `VAStatus`.
pub type VAStatus = c_int;
/// `VAProfile`, `VAEntrypoint` and the other enumerations.
pub type VAEnum = c_int;
/// Every identifier: configs, contexts, surfaces, buffers and images.
pub type VAGenericID = c_uint;
/// `VAMessageCallback`.
pub type VAMessageCallback = Option<unsafe extern "C" fn(*mut c_void, *const c_char)>;

pub const VA_STATUS_SUCCESS: VAStatus = 0;
pub const VA_INVALID_ID: VAGenericID = 0xffff_ffff;
pub const VA_ATTRIB_NOT_SUPPORTED: u32 = 0x8000_0000;

pub const VAProfileH264Main: VAEnum = 6;
pub const VAProfileH264High: VAEnum = 7;
pub const VAProfileH264ConstrainedBaseline: VAEnum = 13;
pub const VAProfileHEVCMain: VAEnum = 17;

pub const VAEntrypointEncSlice: VAEnum = 6;
pub const VAEntrypointEncSliceLP: VAEnum = 8;

pub const VAConfigAttribRTFormat: VAEnum = 0;
pub const VAConfigAttribRateControl: VAEnum = 5;
pub const VAConfigAttribEncPackedHeaders: VAEnum = 10;
pub const VAConfigAttribEncMaxRefFrames: VAEnum = 13;
pub const VAConfigAttribMaxPictureWidth: VAEnum = 18;
pub const VAConfigAttribMaxPictureHeight: VAEnum = 19;
pub const VAConfigAttribEncQualityRange: VAEnum = 21;
pub const VAConfigAttribPredictionDirection: VAEnum = 39;
pub const VAConfigAttribEncHEVCFeatures: VAEnum = 50;
pub const VAConfigAttribEncHEVCBlockSizes: VAEnum = 51;

pub const VA_RT_FORMAT_YUV420: u32 = 1;
pub const VA_PREDICTION_DIRECTION_BI_NOT_EMPTY: u32 = 4;
pub const VA_ENC_PACKED_HEADER_SEQUENCE: u32 = 1;
pub const VA_ENC_PACKED_HEADER_PICTURE: u32 = 2;
pub const VA_ENC_PACKED_HEADER_SLICE: u32 = 4;
pub const VA_PROGRESSIVE: c_int = 1;
pub const VA_FOURCC_NV12: u32 = 0x3231_564E;

pub const VASurfaceAttribPixelFormat: VAEnum = 1;
pub const VA_SURFACE_ATTRIB_SETTABLE: u32 = 2;
pub const VAGenericValueTypeInteger: VAEnum = 1;
pub const VASurfaceReady: VAEnum = 4;

pub const VAEncCodedBufferType: VAEnum = 21;
pub const VAEncSequenceParameterBufferType: VAEnum = 22;
pub const VAEncPictureParameterBufferType: VAEnum = 23;
pub const VAEncSliceParameterBufferType: VAEnum = 24;
pub const VAEncPackedHeaderParameterBufferType: VAEnum = 25;
pub const VAEncPackedHeaderDataBufferType: VAEnum = 26;
pub const VAEncMiscParameterBufferType: VAEnum = 27;

pub const VAEncPackedHeaderSequence: u32 = 1;
pub const VAEncPackedHeaderPicture: u32 = 2;
pub const VAEncPackedHeaderSlice: u32 = 3;

pub const VAEncMiscParameterTypeFrameRate: VAEnum = 0;
pub const VAEncMiscParameterTypeRateControl: VAEnum = 1;
pub const VAEncMiscParameterTypeHRD: VAEnum = 5;
pub const VAEncMiscParameterTypeQualityLevel: VAEnum = 6;

pub const VA_CODED_BUF_STATUS_SLICE_OVERFLOW_MASK: u32 = 0x200;
pub const VA_CODED_BUF_STATUS_BAD_BITSTREAM: u32 = 0x8000;

pub const VA_PICTURE_H264_INVALID: u32 = 1;
pub const VA_PICTURE_H264_SHORT_TERM_REFERENCE: u32 = 8;
pub const VA_PICTURE_HEVC_INVALID: u32 = 1;
pub const VA_PICTURE_HEVC_RPS_ST_CURR_BEFORE: u32 = 0x10;

/// Plain C data: any bytes, all zero included, are a value of the type.
///
/// # Safety
///
/// Only for `repr(C)` types of integers and raw pointers.
pub unsafe trait Plain: Copy {
    /// The value whose bytes are all zero.
    fn zeroed() -> Self {
        // SAFETY: the trait's contract: all zero bytes are a value.
        unsafe { std::mem::zeroed() }
    }
}

macro_rules! structures {
    ($($(#[$doc:meta])* struct $name:ident { $($field:ident: $kind:ty,)* })*) => {
        $(
            $(#[$doc])*
            #[repr(C)]
            #[derive(Debug, Clone, Copy)]
            pub struct $name { $(pub $field: $kind,)* }
            // SAFETY: `repr(C)`, integers and raw pointers only.
            unsafe impl Plain for $name {}
        )*

        /// The name and size of every structure, then the name, offset and
        /// size of each of its fields.
        #[cfg(test)]
        pub fn layout() -> Vec<(&'static str, Vec<(&'static str, usize)>)> {
            vec![$((
                stringify!($name),
                vec![
                    ("", size_of::<$name>()),
                    $((stringify!($field), std::mem::offset_of!($name, $field)),)*
                ],
            ),)*]
        }
    };
}

structures! {
    /// One attribute of a config.
    struct VAConfigAttrib {
        r#type: VAEnum,
        value: u32,
    }

    /// One attribute of surfaces to create.
    struct VASurfaceAttrib {
        r#type: VAEnum,
        flags: u32,
        value: VAGenericValue,
    }

    /// The layout of an image.
    struct VAImageFormat {
        fourcc: u32,
        byte_order: u32,
        bits_per_pixel: u32,
        depth: u32,
        red_mask: u32,
        green_mask: u32,
        blue_mask: u32,
        alpha_mask: u32,
        va_reserved: [u32; 4],
    }

    /// Pixels the processor can reach.
    struct VAImage {
        image_id: VAGenericID,
        format: VAImageFormat,
        buf: VAGenericID,
        width: u16,
        height: u16,
        data_size: u32,
        num_planes: u32,
        pitches: [u32; 3],
        offsets: [u32; 3],
        num_palette_entries: i32,
        entry_bytes: i32,
        component_order: [i8; 4],
        va_reserved: [u32; 4],
    }

    /// One piece of an encoded picture, in a list.
    struct VACodedBufferSegment {
        size: u32,
        bit_offset: u32,
        status: u32,
        reserved: u32,
        buf: *mut c_void,
        next: *mut c_void,
        va_reserved: [u32; 4],
    }

    /// Describes the header bytes of the buffer that follows.
    struct VAEncPackedHeaderParameterBuffer {
        r#type: u32,
        bit_length: u32,
        has_emulation_bytes: u8,
        va_reserved: [u32; 4],
    }

    /// The bitrate, or the quality.
    struct VAEncMiscParameterRateControl {
        bits_per_second: u32,
        target_percentage: u32,
        window_size: u32,
        initial_qp: u32,
        min_qp: u32,
        basic_unit_size: u32,
        rc_flags: u32,
        ICQ_quality_factor: u32,
        max_qp: u32,
        quality_factor: u32,
        target_frame_size: u32,
        va_reserved: [u32; 4],
    }

    /// The frame rate: numerator, then denominator in the high half.
    struct VAEncMiscParameterFrameRate {
        framerate: u32,
        framerate_flags: u32,
        va_reserved: [u32; 4],
    }

    /// The decoder's buffer.
    struct VAEncMiscParameterHRD {
        initial_buffer_fullness: u32,
        buffer_size: u32,
        va_reserved: [u32; 4],
    }

    /// Quality against speed.
    struct VAEncMiscParameterBufferQualityLevel {
        quality_level: u32,
        va_reserved: [u32; 4],
    }

    /// An H.264 picture in the decoded picture buffer.
    struct VAPictureH264 {
        picture_id: VAGenericID,
        frame_idx: u32,
        flags: u32,
        TopFieldOrderCnt: i32,
        BottomFieldOrderCnt: i32,
        va_reserved: [u32; 4],
    }

    /// What an H.264 sequence parameter set says.
    struct VAEncSequenceParameterBufferH264 {
        seq_parameter_set_id: u8,
        level_idc: u8,
        intra_period: u32,
        intra_idr_period: u32,
        ip_period: u32,
        bits_per_second: u32,
        max_num_ref_frames: u32,
        picture_width_in_mbs: u16,
        picture_height_in_mbs: u16,
        seq_fields: u32,
        bit_depth_luma_minus8: u8,
        bit_depth_chroma_minus8: u8,
        num_ref_frames_in_pic_order_cnt_cycle: u8,
        offset_for_non_ref_pic: i32,
        offset_for_top_to_bottom_field: i32,
        offset_for_ref_frame: [i32; 256],
        frame_cropping_flag: u8,
        frame_crop_left_offset: u32,
        frame_crop_right_offset: u32,
        frame_crop_top_offset: u32,
        frame_crop_bottom_offset: u32,
        vui_parameters_present_flag: u8,
        vui_fields: u32,
        aspect_ratio_idc: u8,
        sar_width: u32,
        sar_height: u32,
        num_units_in_tick: u32,
        time_scale: u32,
        va_reserved: [u32; 4],
    }

    /// What an H.264 picture parameter set says, and the picture's surfaces.
    struct VAEncPictureParameterBufferH264 {
        CurrPic: VAPictureH264,
        ReferenceFrames: [VAPictureH264; 16],
        coded_buf: VAGenericID,
        pic_parameter_set_id: u8,
        seq_parameter_set_id: u8,
        last_picture: u8,
        frame_num: u16,
        pic_init_qp: u8,
        num_ref_idx_l0_active_minus1: u8,
        num_ref_idx_l1_active_minus1: u8,
        chroma_qp_index_offset: i8,
        second_chroma_qp_index_offset: i8,
        pic_fields: u32,
        va_reserved: [u32; 4],
    }

    /// What an H.264 slice header says.
    struct VAEncSliceParameterBufferH264 {
        macroblock_address: u32,
        num_macroblocks: u32,
        macroblock_info: VAGenericID,
        slice_type: u8,
        pic_parameter_set_id: u8,
        idr_pic_id: u16,
        pic_order_cnt_lsb: u16,
        delta_pic_order_cnt_bottom: i32,
        delta_pic_order_cnt: [i32; 2],
        direct_spatial_mv_pred_flag: u8,
        num_ref_idx_active_override_flag: u8,
        num_ref_idx_l0_active_minus1: u8,
        num_ref_idx_l1_active_minus1: u8,
        RefPicList0: [VAPictureH264; 32],
        RefPicList1: [VAPictureH264; 32],
        luma_log2_weight_denom: u8,
        chroma_log2_weight_denom: u8,
        luma_weight_l0_flag: u8,
        luma_weight_l0: [i16; 32],
        luma_offset_l0: [i16; 32],
        chroma_weight_l0_flag: u8,
        chroma_weight_l0: [[i16; 2]; 32],
        chroma_offset_l0: [[i16; 2]; 32],
        luma_weight_l1_flag: u8,
        luma_weight_l1: [i16; 32],
        luma_offset_l1: [i16; 32],
        chroma_weight_l1_flag: u8,
        chroma_weight_l1: [[i16; 2]; 32],
        chroma_offset_l1: [[i16; 2]; 32],
        cabac_init_idc: u8,
        slice_qp_delta: i8,
        disable_deblocking_filter_idc: u8,
        slice_alpha_c0_offset_div2: i8,
        slice_beta_offset_div2: i8,
        va_reserved: [u32; 4],
    }

    /// An HEVC picture in the decoded picture buffer.
    struct VAPictureHEVC {
        picture_id: VAGenericID,
        pic_order_cnt: i32,
        flags: u32,
        va_reserved: [u32; 4],
    }

    /// What an HEVC sequence parameter set says.
    struct VAEncSequenceParameterBufferHEVC {
        general_profile_idc: u8,
        general_level_idc: u8,
        general_tier_flag: u8,
        intra_period: u32,
        intra_idr_period: u32,
        ip_period: u32,
        bits_per_second: u32,
        pic_width_in_luma_samples: u16,
        pic_height_in_luma_samples: u16,
        seq_fields: u32,
        log2_min_luma_coding_block_size_minus3: u8,
        log2_diff_max_min_luma_coding_block_size: u8,
        log2_min_transform_block_size_minus2: u8,
        log2_diff_max_min_transform_block_size: u8,
        max_transform_hierarchy_depth_inter: u8,
        max_transform_hierarchy_depth_intra: u8,
        pcm_sample_bit_depth_luma_minus1: u32,
        pcm_sample_bit_depth_chroma_minus1: u32,
        log2_min_pcm_luma_coding_block_size_minus3: u32,
        log2_max_pcm_luma_coding_block_size_minus3: u32,
        vui_parameters_present_flag: u8,
        vui_fields: u32,
        aspect_ratio_idc: u8,
        sar_width: u32,
        sar_height: u32,
        vui_num_units_in_tick: u32,
        vui_time_scale: u32,
        min_spatial_segmentation_idc: u16,
        max_bytes_per_pic_denom: u8,
        max_bits_per_min_cu_denom: u8,
        scc_fields: u32,
        va_reserved: [u32; 7],
    }

    /// What an HEVC picture parameter set says, and the picture's surfaces.
    struct VAEncPictureParameterBufferHEVC {
        decoded_curr_pic: VAPictureHEVC,
        reference_frames: [VAPictureHEVC; 15],
        coded_buf: VAGenericID,
        collocated_ref_pic_index: u8,
        last_picture: u8,
        pic_init_qp: u8,
        diff_cu_qp_delta_depth: u8,
        pps_cb_qp_offset: i8,
        pps_cr_qp_offset: i8,
        num_tile_columns_minus1: u8,
        num_tile_rows_minus1: u8,
        column_width_minus1: [u8; 19],
        row_height_minus1: [u8; 21],
        log2_parallel_merge_level_minus2: u8,
        ctu_max_bitsize_allowed: u8,
        num_ref_idx_l0_default_active_minus1: u8,
        num_ref_idx_l1_default_active_minus1: u8,
        slice_pic_parameter_set_id: u8,
        nal_unit_type: u8,
        pic_fields: u32,
        hierarchical_level_plus1: u8,
        va_byte_reserved: u8,
        scc_fields: u16,
        va_reserved: [u32; 15],
    }

    /// What an HEVC slice header says.
    struct VAEncSliceParameterBufferHEVC {
        slice_segment_address: u32,
        num_ctu_in_slice: u32,
        slice_type: u8,
        slice_pic_parameter_set_id: u8,
        num_ref_idx_l0_active_minus1: u8,
        num_ref_idx_l1_active_minus1: u8,
        ref_pic_list0: [VAPictureHEVC; 15],
        ref_pic_list1: [VAPictureHEVC; 15],
        luma_log2_weight_denom: u8,
        delta_chroma_log2_weight_denom: i8,
        delta_luma_weight_l0: [i8; 15],
        luma_offset_l0: [i8; 15],
        delta_chroma_weight_l0: [[i8; 2]; 15],
        chroma_offset_l0: [[i8; 2]; 15],
        delta_luma_weight_l1: [i8; 15],
        luma_offset_l1: [i8; 15],
        delta_chroma_weight_l1: [[i8; 2]; 15],
        chroma_offset_l1: [[i8; 2]; 15],
        max_num_merge_cand: u8,
        slice_qp_delta: i8,
        slice_cb_qp_offset: i8,
        slice_cr_qp_offset: i8,
        slice_beta_offset_div2: i8,
        slice_tc_offset_div2: i8,
        slice_fields: u32,
        pred_weight_table_bit_offset: u32,
        pred_weight_table_bit_length: u32,
        va_reserved: [u32; 6],
    }
}

/// `VAGenericValue`: a type, then a union as wide as a pointer, here its
/// integer member.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct VAGenericValue {
    pub r#type: VAEnum,
    pub value: VAGenericUnion,
}

/// The union of [`VAGenericValue`], little endian.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct VAGenericUnion {
    pub i: i32,
    padding: [u32; size_of::<usize>() / 4 - 1],
    alignment: [usize; 0],
}

impl VAGenericValue {
    /// An integer.
    pub const fn integer(i: i32) -> Self {
        Self {
            r#type: VAGenericValueTypeInteger,
            value: VAGenericUnion {
                i,
                padding: [0; size_of::<usize>() / 4 - 1],
                alignment: [],
            },
        }
    }
}

macro_rules! bits {
    ($($name:ident = $structure:ident . $union:ident . $field:ident << $shift:literal;)*) => {
        $(
            #[doc = concat!("`", stringify!($structure), ".", stringify!($union), ".bits.", stringify!($field), "` set to 1.")]
            pub const $name: u32 = 1 << $shift;
        )*

        /// Every constant above: the structure, the union, the field and
        /// the value.
        #[cfg(test)]
        pub const BITS: &[(&str, &str, &str, u32)] = &[$((
            stringify!($structure),
            stringify!($union),
            stringify!($field),
            $name,
        ),)*];
    };
}

bits! {
    H264_CHROMA_FORMAT = VAEncSequenceParameterBufferH264.seq_fields.chroma_format_idc << 0;
    H264_FRAME_MBS_ONLY = VAEncSequenceParameterBufferH264.seq_fields.frame_mbs_only_flag << 2;
    H264_DIRECT_8X8 = VAEncSequenceParameterBufferH264.seq_fields.direct_8x8_inference_flag << 5;
    H264_LOG2_FRAME_NUM = VAEncSequenceParameterBufferH264.seq_fields.log2_max_frame_num_minus4 << 6;
    H264_LOG2_POC_LSB = VAEncSequenceParameterBufferH264.seq_fields.log2_max_pic_order_cnt_lsb_minus4 << 12;
    H264_VUI_ASPECT = VAEncSequenceParameterBufferH264.vui_fields.aspect_ratio_info_present_flag << 0;
    H264_VUI_TIMING = VAEncSequenceParameterBufferH264.vui_fields.timing_info_present_flag << 1;
    H264_VUI_RESTRICTION = VAEncSequenceParameterBufferH264.vui_fields.bitstream_restriction_flag << 2;
    H264_VUI_MV_HORIZONTAL = VAEncSequenceParameterBufferH264.vui_fields.log2_max_mv_length_horizontal << 3;
    H264_VUI_MV_VERTICAL = VAEncSequenceParameterBufferH264.vui_fields.log2_max_mv_length_vertical << 8;
    H264_VUI_MV_OUTSIDE = VAEncSequenceParameterBufferH264.vui_fields.motion_vectors_over_pic_boundaries_flag << 15;
    H264_IDR = VAEncPictureParameterBufferH264.pic_fields.idr_pic_flag << 0;
    H264_REFERENCE = VAEncPictureParameterBufferH264.pic_fields.reference_pic_flag << 1;
    H264_CABAC = VAEncPictureParameterBufferH264.pic_fields.entropy_coding_mode_flag << 3;
    H264_TRANSFORM_8X8 = VAEncPictureParameterBufferH264.pic_fields.transform_8x8_mode_flag << 8;
    H264_DEBLOCKING_CONTROL = VAEncPictureParameterBufferH264.pic_fields.deblocking_filter_control_present_flag << 9;
    HEVC_CHROMA_FORMAT = VAEncSequenceParameterBufferHEVC.seq_fields.chroma_format_idc << 0;
    HEVC_STRONG_INTRA = VAEncSequenceParameterBufferHEVC.seq_fields.strong_intra_smoothing_enabled_flag << 10;
    HEVC_AMP = VAEncSequenceParameterBufferHEVC.seq_fields.amp_enabled_flag << 11;
    HEVC_SAO = VAEncSequenceParameterBufferHEVC.seq_fields.sample_adaptive_offset_enabled_flag << 12;
    HEVC_TEMPORAL_MVP = VAEncSequenceParameterBufferHEVC.seq_fields.sps_temporal_mvp_enabled_flag << 15;
    HEVC_LOW_DELAY = VAEncSequenceParameterBufferHEVC.seq_fields.low_delay_seq << 16;
    HEVC_VUI_ASPECT = VAEncSequenceParameterBufferHEVC.vui_fields.aspect_ratio_info_present_flag << 0;
    HEVC_VUI_TIMING = VAEncSequenceParameterBufferHEVC.vui_fields.vui_timing_info_present_flag << 3;
    HEVC_IDR = VAEncPictureParameterBufferHEVC.pic_fields.idr_pic_flag << 0;
    HEVC_CODING_TYPE = VAEncPictureParameterBufferHEVC.pic_fields.coding_type << 1;
    HEVC_REFERENCE = VAEncPictureParameterBufferHEVC.pic_fields.reference_pic_flag << 4;
    HEVC_SIGN_HIDING = VAEncPictureParameterBufferHEVC.pic_fields.sign_data_hiding_enabled_flag << 6;
    HEVC_TRANSFORM_SKIP = VAEncPictureParameterBufferHEVC.pic_fields.transform_skip_enabled_flag << 8;
    HEVC_CU_QP_DELTA = VAEncPictureParameterBufferHEVC.pic_fields.cu_qp_delta_enabled_flag << 9;
    HEVC_LAST_SLICE = VAEncSliceParameterBufferHEVC.slice_fields.last_slice_of_pic_flag << 0;
    HEVC_SLICE_TEMPORAL_MVP = VAEncSliceParameterBufferHEVC.slice_fields.slice_temporal_mvp_enabled_flag << 4;
    HEVC_SLICE_SAO_LUMA = VAEncSliceParameterBufferHEVC.slice_fields.slice_sao_luma_flag << 5;
    HEVC_SLICE_SAO_CHROMA = VAEncSliceParameterBufferHEVC.slice_fields.slice_sao_chroma_flag << 6;
    HEVC_COLLOCATED_L0 = VAEncSliceParameterBufferHEVC.slice_fields.collocated_from_l0_flag << 13;
    RC_RESET = VAEncMiscParameterRateControl.rc_flags.reset << 0;
    RC_NO_FRAME_SKIP = VAEncMiscParameterRateControl.rc_flags.disable_frame_skip << 1;
    RC_NO_STUFFING = VAEncMiscParameterRateControl.rc_flags.disable_bit_stuffing << 2;
}

macro_rules! functions {
    ($($name:ident($($argument:ty),*) -> $result:ty;)*) => {
        $(
            #[doc = concat!("`", stringify!($name), "`.")]
            pub type $name = unsafe extern "C" fn($($argument),*) -> $result;
        )*
    };
}

functions! {
    vaGetDisplayDRM(c_int) -> VADisplay;
    vaSetErrorCallback(VADisplay, VAMessageCallback, *mut c_void) -> VAMessageCallback;
    vaSetInfoCallback(VADisplay, VAMessageCallback, *mut c_void) -> VAMessageCallback;
    vaInitialize(VADisplay, *mut c_int, *mut c_int) -> VAStatus;
    vaTerminate(VADisplay) -> VAStatus;
    vaErrorStr(VAStatus) -> *const c_char;
    vaQueryVendorString(VADisplay) -> *const c_char;
    vaMaxNumProfiles(VADisplay) -> c_int;
    vaMaxNumEntrypoints(VADisplay) -> c_int;
    vaMaxNumImageFormats(VADisplay) -> c_int;
    vaQueryConfigProfiles(VADisplay, *mut VAEnum, *mut c_int) -> VAStatus;
    vaQueryConfigEntrypoints(VADisplay, VAEnum, *mut VAEnum, *mut c_int) -> VAStatus;
    vaGetConfigAttributes(VADisplay, VAEnum, VAEnum, *mut VAConfigAttrib, c_int) -> VAStatus;
    vaCreateConfig(VADisplay, VAEnum, VAEnum, *mut VAConfigAttrib, c_int, *mut VAGenericID) -> VAStatus;
    vaDestroyConfig(VADisplay, VAGenericID) -> VAStatus;
    vaCreateSurfaces(VADisplay, c_uint, c_uint, c_uint, *mut VAGenericID, c_uint, *mut VASurfaceAttrib, c_uint) -> VAStatus;
    vaDestroySurfaces(VADisplay, *mut VAGenericID, c_int) -> VAStatus;
    vaCreateContext(VADisplay, VAGenericID, c_int, c_int, c_int, *mut VAGenericID, c_int, *mut VAGenericID) -> VAStatus;
    vaDestroyContext(VADisplay, VAGenericID) -> VAStatus;
    vaCreateBuffer(VADisplay, VAGenericID, VAEnum, c_uint, c_uint, *mut c_void, *mut VAGenericID) -> VAStatus;
    vaDestroyBuffer(VADisplay, VAGenericID) -> VAStatus;
    vaMapBuffer(VADisplay, VAGenericID, *mut *mut c_void) -> VAStatus;
    vaUnmapBuffer(VADisplay, VAGenericID) -> VAStatus;
    vaBeginPicture(VADisplay, VAGenericID, VAGenericID) -> VAStatus;
    vaRenderPicture(VADisplay, VAGenericID, *mut VAGenericID, c_int) -> VAStatus;
    vaEndPicture(VADisplay, VAGenericID) -> VAStatus;
    vaSyncSurface(VADisplay, VAGenericID) -> VAStatus;
    vaQuerySurfaceStatus(VADisplay, VAGenericID, *mut VAEnum) -> VAStatus;
    vaQueryImageFormats(VADisplay, *mut VAImageFormat, *mut c_int) -> VAStatus;
    vaCreateImage(VADisplay, *mut VAImageFormat, c_int, c_int, *mut VAImage) -> VAStatus;
    vaDeriveImage(VADisplay, VAGenericID, *mut VAImage) -> VAStatus;
    vaDestroyImage(VADisplay, VAGenericID) -> VAStatus;
    vaPutImage(VADisplay, VAGenericID, VAGenericID, c_int, c_int, c_uint, c_uint, c_int, c_int, c_uint, c_uint) -> VAStatus;
}

#[cfg(test)]
#[path = "sys_tests.rs"]
mod tests;
