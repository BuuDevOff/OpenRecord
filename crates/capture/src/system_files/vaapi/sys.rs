//! The part of libva's interface decoding uses, written from its MIT
//! headers (`va.h`, `va_drm.h`, `va_dec_hevc.h`, interface 1.x, soname
//! `libva.so.2`).
//!
//! Types and fields keep their C names. Unions of bit fields are the `u32`
//! of their `value` member. The tests compile a C program against the
//! installed headers and compare every size, offset, constant and bit.

#![allow(
    non_snake_case,
    non_upper_case_globals,
    non_camel_case_types,
    clippy::upper_case_acronyms
)]

use std::ffi::{c_char, c_int, c_uint, c_void};

pub(super) type VADisplay = *mut c_void;
pub(super) type VAStatus = c_int;
/// `VAProfile`, `VAEntrypoint` and the other enumerations.
pub(super) type VAEnum = c_int;
/// Every identifier: configs, contexts, surfaces, buffers and images.
pub(super) type VAGenericID = c_uint;
pub(super) type VAMessageCallback = Option<unsafe extern "C" fn(*mut c_void, *const c_char)>;

macro_rules! constants {
    ($($name:ident: $kind:ty = $value:expr;)*) => {
        $(pub(super) const $name: $kind = $value;)*

        /// Every constant and its value.
        #[cfg(test)]
        pub(super) fn constants() -> Vec<(&'static str, i64)> {
            vec![$((stringify!($name), i64::from($name)),)*]
        }
    };
}

constants! {
    VA_STATUS_SUCCESS: VAStatus = 0;
    VA_STATUS_ERROR_DECODING_ERROR: VAStatus = 0x17;
    VA_INVALID_ID: VAGenericID = 0xffff_ffff;
    VA_ATTRIB_NOT_SUPPORTED: u32 = 0x8000_0000;

    VAProfileH264Main: VAEnum = 6;
    VAProfileH264High: VAEnum = 7;
    VAProfileH264ConstrainedBaseline: VAEnum = 13;
    VAProfileHEVCMain: VAEnum = 17;
    VAProfileHEVCMain10: VAEnum = 18;
    VAEntrypointVLD: VAEnum = 1;

    VAConfigAttribRTFormat: VAEnum = 0;
    VAConfigAttribMaxPictureWidth: VAEnum = 18;
    VAConfigAttribMaxPictureHeight: VAEnum = 19;
    VA_RT_FORMAT_YUV420: u32 = 1;
    VA_RT_FORMAT_YUV420_10: u32 = 0x100;
    VA_PROGRESSIVE: c_int = 1;
    VA_FOURCC_NV12: u32 = 0x3231_564E;
    VA_FOURCC_P010: u32 = 0x3031_3050;

    VASurfaceAttribPixelFormat: VAEnum = 1;
    VA_SURFACE_ATTRIB_SETTABLE: u32 = 2;
    VAGenericValueTypeInteger: VAEnum = 1;

    VAPictureParameterBufferType: VAEnum = 0;
    VAIQMatrixBufferType: VAEnum = 1;
    VASliceParameterBufferType: VAEnum = 4;
    VASliceDataBufferType: VAEnum = 5;

    VA_PICTURE_H264_INVALID: u32 = 1;
    VA_PICTURE_H264_SHORT_TERM_REFERENCE: u32 = 8;
    VA_PICTURE_H264_LONG_TERM_REFERENCE: u32 = 0x10;
    VA_PICTURE_HEVC_INVALID: u32 = 1;
    VA_PICTURE_HEVC_LONG_TERM_REFERENCE: u32 = 8;
    VA_PICTURE_HEVC_RPS_ST_CURR_BEFORE: u32 = 0x10;
    VA_PICTURE_HEVC_RPS_ST_CURR_AFTER: u32 = 0x20;
    VA_PICTURE_HEVC_RPS_LT_CURR: u32 = 0x40;
}

/// Plain C data: any bytes, all zero included, are a value of the type.
///
/// # Safety
///
/// Only for `repr(C)` types of integers and raw pointers.
pub(super) unsafe trait Plain: Copy {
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
            pub(super) struct $name { $(pub(super) $field: $kind,)* }
            // SAFETY: `repr(C)`, integers and raw pointers only.
            unsafe impl Plain for $name {}
        )*

        /// The name and size of every structure, then the name and offset
        /// of each of its fields.
        #[cfg(test)]
        pub(super) fn layout() -> Vec<(&'static str, Vec<(&'static str, usize)>)> {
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

    /// A value of any type: a pointer's worth of bytes, here an integer.
    struct VAGenericValue {
        r#type: VAEnum,
        value: VAValue,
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

    /// An H.264 picture kept to predict others from.
    struct VAPictureH264 {
        picture_id: VAGenericID,
        frame_idx: u32,
        flags: u32,
        TopFieldOrderCnt: i32,
        BottomFieldOrderCnt: i32,
        va_reserved: [u32; 4],
    }

    /// What an H.264 picture is decoded with.
    struct VAPictureParameterBufferH264 {
        CurrPic: VAPictureH264,
        ReferenceFrames: [VAPictureH264; 16],
        picture_width_in_mbs_minus1: u16,
        picture_height_in_mbs_minus1: u16,
        bit_depth_luma_minus8: u8,
        bit_depth_chroma_minus8: u8,
        num_ref_frames: u8,
        seq_fields: u32,
        num_slice_groups_minus1: u8,
        slice_group_map_type: u8,
        slice_group_change_rate_minus1: u16,
        pic_init_qp_minus26: i8,
        pic_init_qs_minus26: i8,
        chroma_qp_index_offset: i8,
        second_chroma_qp_index_offset: i8,
        pic_fields: u32,
        frame_num: u16,
        va_reserved: [u32; 8],
    }

    /// The weights of H.264's coefficients, in rows.
    struct VAIQMatrixBufferH264 {
        ScalingList4x4: [[u8; 16]; 6],
        ScalingList8x8: [[u8; 64]; 2],
        va_reserved: [u32; 4],
    }

    /// What an H.264 slice is decoded with.
    struct VASliceParameterBufferH264 {
        slice_data_size: u32,
        slice_data_offset: u32,
        slice_data_flag: u32,
        slice_data_bit_offset: u16,
        first_mb_in_slice: u16,
        slice_type: u8,
        direct_spatial_mv_pred_flag: u8,
        num_ref_idx_l0_active_minus1: u8,
        num_ref_idx_l1_active_minus1: u8,
        cabac_init_idc: u8,
        slice_qp_delta: i8,
        disable_deblocking_filter_idc: u8,
        slice_alpha_c0_offset_div2: i8,
        slice_beta_offset_div2: i8,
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
        va_reserved: [u32; 4],
    }

    /// An HEVC picture kept to predict others from.
    struct VAPictureHEVC {
        picture_id: VAGenericID,
        pic_order_cnt: i32,
        flags: u32,
        va_reserved: [u32; 4],
    }

    /// What an HEVC picture is decoded with.
    struct VAPictureParameterBufferHEVC {
        CurrPic: VAPictureHEVC,
        ReferenceFrames: [VAPictureHEVC; 15],
        pic_width_in_luma_samples: u16,
        pic_height_in_luma_samples: u16,
        pic_fields: u32,
        sps_max_dec_pic_buffering_minus1: u8,
        bit_depth_luma_minus8: u8,
        bit_depth_chroma_minus8: u8,
        pcm_sample_bit_depth_luma_minus1: u8,
        pcm_sample_bit_depth_chroma_minus1: u8,
        log2_min_luma_coding_block_size_minus3: u8,
        log2_diff_max_min_luma_coding_block_size: u8,
        log2_min_transform_block_size_minus2: u8,
        log2_diff_max_min_transform_block_size: u8,
        log2_min_pcm_luma_coding_block_size_minus3: u8,
        log2_diff_max_min_pcm_luma_coding_block_size: u8,
        max_transform_hierarchy_depth_intra: u8,
        max_transform_hierarchy_depth_inter: u8,
        init_qp_minus26: i8,
        diff_cu_qp_delta_depth: u8,
        pps_cb_qp_offset: i8,
        pps_cr_qp_offset: i8,
        log2_parallel_merge_level_minus2: u8,
        num_tile_columns_minus1: u8,
        num_tile_rows_minus1: u8,
        column_width_minus1: [u16; 19],
        row_height_minus1: [u16; 21],
        slice_parsing_fields: u32,
        log2_max_pic_order_cnt_lsb_minus4: u8,
        num_short_term_ref_pic_sets: u8,
        num_long_term_ref_pic_sps: u8,
        num_ref_idx_l0_default_active_minus1: u8,
        num_ref_idx_l1_default_active_minus1: u8,
        pps_beta_offset_div2: i8,
        pps_tc_offset_div2: i8,
        num_extra_slice_header_bits: u8,
        st_rps_bits: u32,
        va_reserved: [u32; 8],
    }

    /// The weights of HEVC's coefficients, in the order of the stream.
    struct VAIQMatrixBufferHEVC {
        ScalingList4x4: [[u8; 16]; 6],
        ScalingList8x8: [[u8; 64]; 6],
        ScalingList16x16: [[u8; 64]; 6],
        ScalingList32x32: [[u8; 64]; 2],
        ScalingListDC16x16: [u8; 6],
        ScalingListDC32x32: [u8; 2],
        va_reserved: [u32; 4],
    }

    /// What an HEVC slice is decoded with.
    struct VASliceParameterBufferHEVC {
        slice_data_size: u32,
        slice_data_offset: u32,
        slice_data_flag: u32,
        slice_data_byte_offset: u32,
        slice_segment_address: u32,
        RefPicList: [[u8; 15]; 2],
        LongSliceFlags: u32,
        collocated_ref_idx: u8,
        num_ref_idx_l0_active_minus1: u8,
        num_ref_idx_l1_active_minus1: u8,
        slice_qp_delta: i8,
        slice_cb_qp_offset: i8,
        slice_cr_qp_offset: i8,
        slice_beta_offset_div2: i8,
        slice_tc_offset_div2: i8,
        luma_log2_weight_denom: u8,
        delta_chroma_log2_weight_denom: i8,
        delta_luma_weight_l0: [i8; 15],
        luma_offset_l0: [i8; 15],
        delta_chroma_weight_l0: [[i8; 2]; 15],
        ChromaOffsetL0: [[i8; 2]; 15],
        delta_luma_weight_l1: [i8; 15],
        luma_offset_l1: [i8; 15],
        delta_chroma_weight_l1: [[i8; 2]; 15],
        ChromaOffsetL1: [[i8; 2]; 15],
        five_minus_max_num_merge_cand: u8,
        num_entry_point_offsets: u16,
        entry_offset_to_subset_array: u16,
        slice_data_num_emu_prevn_bytes: u16,
        va_reserved: [u32; 2],
    }
}

/// The value of a [`VAGenericValue`]: a union with a pointer in it, of
/// which the integer comes first.
#[repr(C, align(8))]
#[derive(Debug, Clone, Copy)]
pub(super) struct VAValue {
    pub(super) i: i32,
    pub(super) rest: u32,
}
// SAFETY: `repr(C)`, integers only.
unsafe impl Plain for VAValue {}

macro_rules! functions {
    ($($name:ident($($argument:ty),*) -> $result:ty;)*) => {
        $(pub(super) type $name = unsafe extern "C" fn($($argument),*) -> $result;)*
    };
}

functions! {
    vaGetDisplayDRM(c_int) -> VADisplay;
    vaSetErrorCallback(VADisplay, VAMessageCallback, *mut c_void) -> VAMessageCallback;
    vaSetInfoCallback(VADisplay, VAMessageCallback, *mut c_void) -> VAMessageCallback;
    vaInitialize(VADisplay, *mut c_int, *mut c_int) -> VAStatus;
    vaErrorStr(VAStatus) -> *const c_char;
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
    vaQueryImageFormats(VADisplay, *mut VAImageFormat, *mut c_int) -> VAStatus;
    vaCreateImage(VADisplay, *mut VAImageFormat, c_int, c_int, *mut VAImage) -> VAStatus;
    vaDeriveImage(VADisplay, VAGenericID, *mut VAImage) -> VAStatus;
    vaDestroyImage(VADisplay, VAGenericID) -> VAStatus;
    vaGetImage(VADisplay, VAGenericID, c_int, c_int, c_uint, c_uint, VAGenericID) -> VAStatus;
}

#[cfg(test)]
#[path = "sys_tests.rs"]
mod tests;
