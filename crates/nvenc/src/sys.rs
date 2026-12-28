//! The NVENC API 13.0 declarations the backend uses (ADR-0018).
//!
//! Only the structures, constants, GUIDs and entry points the session calls
//! are declared. Field names follow the C header in snake case; fields the
//! backend never touches are folded into `reserved` arrays of the same size.
//!
//! # Sources
//!
//! - Field order, structure versions, GUIDs and the function table: the
//!   crate `nvenc` 0.1.0 (MIT), which targets API 13.0, read on docs.rs:
//!   <https://docs.rs/crate/nvenc/0.1.0/source/src/sys/structs.rs>,
//!   <https://docs.rs/crate/nvenc/0.1.0/source/src/sys/version.rs>,
//!   <https://docs.rs/crate/nvenc/0.1.0/source/src/sys/function_table.rs>,
//!   <https://docs.rs/crate/nvenc/0.1.0/source/src/sys/guids.rs>.
//! - Sizes, field offsets and enum values: the `bindgen` layout assertions
//!   of `nvidia-video-codec-sdk` 0.4.0 (MIT), generated from the API 12.1
//!   header, read on docs.rs:
//!   <https://docs.rs/crate/nvidia-video-codec-sdk/0.4.0/source/src/sys/windows_sys/nvEncodeAPI.rs>.
//! - Bit positions of the bit fields ([`rc_flag`]) and the later
//!   `NV_ENC_CAPS` values: the `bindgen` accessors of the same crate
//!   (`_bitfield_1.get(offset, width)`) and its `_NV_ENC_CAPS` enum, read
//!   on the source view of its Linux bindings, generated from the same
//!   header: <https://docs.rs/nvidia-video-codec-sdk/0.4.0/src/nvidia_video_codec_sdk/sys/linux_sys/nvEncodeAPI.rs.html>.
//!   The multi-pass values come from `nvenc` 0.1.0's `enums.rs`:
//!   <https://docs.rs/crate/nvenc/0.1.0/source/src/sys/enums.rs>.
//!
//! - [`ConfigAv1`] and [`av1_flag`] (ADR-0360): the same pages. The two
//!   sources agree on every offset used but `filmGrainParams`: `nvenc`
//!   0.1.0 holds the structure where `bindgen` asserts a pointer, and the
//!   asserted size, 1552 bytes, only holds with the pointer. No GPU here
//!   encodes AV1, so these were never read back from a driver.
//!
//! - [`CreateInputBuffer`] and [`LockInputBuffer`] with their versions, the
//!   signatures of their four entry points and [`DEVICE_TYPE_CUDA`]
//!   (ADR-0401): `nvenc` 0.1.0 alone, its `structs.rs`, `function_table.rs`
//!   and `enums.rs`. A driver accepts them under the canary of the live
//!   tests.
//!
//! [`ReconfigureParams`] (ADR-0090) embeds [`InitializeParams`], so its
//! size shows where the two sources differ: `nvenc` 0.1.0 (API 13.0) gives
//! `NV_ENC_INITIALIZE_PARAMS` a `reserved1[284]` tail, 1800 bytes in all,
//! where the 12.1 `bindgen` test asserts 1808. The 13.0 layout is followed
//! (the flags word at 1808, not 1816), and the hardware confirms it: the
//! reset bit written at 1808 changes the rate control, at 1816 it changes
//! nothing (`a_switch_to_cbr_on_the_fly_spends_the_target_on_noise`). Field
//! order is `nvenc` 0.1.0's (a `reserved` word after `version`).
//! `nvenc` 0.1.0's function table declares `nvEncReconfigureEncoder` with
//! the encoder alone; `bindgen`'s, followed here, also passes the
//! parameters, as NVIDIA's programming guide describes. Neither source
//! read shows the bit positions of the flags; the reset's bit 0 is the
//! measured one, and `forceIDR` is not used.
//!
//! The two agree on every field declared here. Where they differ, the
//! second wins: `nvenc` 0.1.0 omits two `NV_ENC_CAPS` values (so its later
//! values are one or two too low) and orders two `NVENCSTATUS` codes
//! differently in its two enums. API 13.0 changed some reserved tails
//! after the fields used here; every structure handed to the driver is
//! therefore followed by [`Guarded`]'s zeroed slack, and the live smoke
//! test checks that the driver writes nothing there.
//!
//! # `nvenc` 0.1.0 license notice
//!
//! The layouts are transcribed from the `nvenc` crate
//! (<https://github.com/AlsoSylv/nvenc>), distributed under the MIT
//! License:
//!
//! > Copyright 2025 AlsoSylv
//! >
//! > Permission is hereby granted, free of charge, to any person obtaining
//! > a copy of this software and associated documentation files (the
//! > "Software"), to deal in the Software without restriction, including
//! > without limitation the rights to use, copy, modify, merge, publish,
//! > distribute, sublicense, and/or sell copies of the Software, and to
//! > permit persons to whom the Software is furnished to do so, subject to
//! > the following conditions:
//! >
//! > The above copyright notice and this permission notice shall be
//! > included in all copies or substantial portions of the Software.
//! >
//! > THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
//! > EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
//! > MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.
//! > IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
//! > CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT,
//! > TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE
//! > SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
//!
//! The same notice covers the layout facts taken from
//! `nvidia-video-codec-sdk` 0.4.0. `NOTICE` lists both crates.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]
// Every field is part of the ABI, read by the driver or not.
#![allow(dead_code)]

use std::ffi::{c_char, c_void};
use std::mem::{align_of, offset_of, size_of};

use crate::guid::Guid;

/// `NVENCAPI_MAJOR_VERSION`.
pub const API_MAJOR: u32 = 13;
/// `NVENCAPI_MINOR_VERSION`.
pub const API_MINOR: u32 = 0;
/// `NVENCAPI_VERSION`: `major | (minor << 24)`.
pub const API_VERSION: u32 = API_MAJOR | (API_MINOR << 24);

/// `NVENCAPI_STRUCT_VERSION(ver)`: `NVENCAPI_VERSION | (ver << 16) | (7 << 28)`.
#[must_use]
pub const fn struct_version(version: u32) -> u32 {
    API_VERSION | (version << 16) | (0x7 << 28)
}

/// Bit 31, set on the versions of the structures that grew a second
/// layout in the same API version.
const LAYOUT_V2: u32 = 1 << 31;

/// Structure versions for API 13.0 (`nvenc` 0.1.0 `version.rs`).
pub mod version {
    use super::{struct_version, LAYOUT_V2};

    /// `NV_ENCODE_API_FUNCTION_LIST_VER`.
    pub const FUNCTION_LIST: u32 = struct_version(2);
    /// `NV_ENC_OPEN_ENCODE_SESSION_EX_PARAMS_VER`.
    pub const OPEN_SESSION: u32 = struct_version(1);
    /// `NV_ENC_CAPS_PARAM_VER`.
    pub const CAPS_PARAM: u32 = struct_version(1);
    /// `NV_ENC_RC_PARAMS_VER`.
    pub const RC_PARAMS: u32 = struct_version(1);
    /// `NV_ENC_CONFIG_VER`.
    pub const CONFIG: u32 = struct_version(9) | LAYOUT_V2;
    /// `NV_ENC_PRESET_CONFIG_VER`.
    pub const PRESET_CONFIG: u32 = struct_version(5) | LAYOUT_V2;
    /// `NV_ENC_INITIALIZE_PARAMS_VER`.
    pub const INITIALIZE_PARAMS: u32 = struct_version(7) | LAYOUT_V2;
    /// `NV_ENC_RECONFIGURE_PARAMS_VER`.
    pub const RECONFIGURE_PARAMS: u32 = struct_version(2) | LAYOUT_V2;
    /// `NV_ENC_CREATE_BITSTREAM_BUFFER_VER`.
    pub const CREATE_BITSTREAM_BUFFER: u32 = struct_version(1);
    /// `NV_ENC_CREATE_INPUT_BUFFER_VER`.
    pub const CREATE_INPUT_BUFFER: u32 = struct_version(2);
    /// `NV_ENC_LOCK_INPUT_BUFFER_VER`.
    pub const LOCK_INPUT_BUFFER: u32 = struct_version(1);
    /// `NV_ENC_REGISTER_RESOURCE_VER`.
    pub const REGISTER_RESOURCE: u32 = struct_version(5);
    /// `NV_ENC_MAP_INPUT_RESOURCE_VER`.
    pub const MAP_INPUT_RESOURCE: u32 = struct_version(4);
    /// `NV_ENC_PIC_PARAMS_VER`.
    pub const PIC_PARAMS: u32 = struct_version(7) | LAYOUT_V2;
    /// `NV_ENC_LOCK_BITSTREAM_VER`.
    pub const LOCK_BITSTREAM: u32 = struct_version(2) | LAYOUT_V2;
    /// `NV_ENC_SEQUENCE_PARAM_PAYLOAD_VER`.
    pub const SEQUENCE_PARAM_PAYLOAD: u32 = struct_version(1);
}

/// Codec, profile and preset GUIDs.
pub mod guid {
    use crate::guid::Guid;

    /// `NV_ENC_CODEC_H264_GUID`.
    pub const CODEC_H264: Guid = Guid::from_u128(0x6bc8_2762_4e63_4ca4_aa85_1e50_f321_f6bf);
    /// `NV_ENC_CODEC_HEVC_GUID`.
    pub const CODEC_HEVC: Guid = Guid::from_u128(0x790c_dc88_4522_4d7b_9425_bda9_975f_7603);
    /// `NV_ENC_CODEC_AV1_GUID`.
    pub const CODEC_AV1: Guid = Guid::from_u128(0x0a35_2289_0aa7_4759_862d_5d15_cd16_d254);
    /// `NV_ENC_CODEC_PROFILE_AUTOSELECT_GUID`.
    pub const PROFILE_AUTOSELECT: Guid = Guid::from_u128(0xbfd6_f8e7_233c_4341_8b3e_4818_5238_03f4);
    /// `NV_ENC_H264_PROFILE_HIGH_GUID`.
    pub const H264_PROFILE_HIGH: Guid = Guid::from_u128(0xe7cb_c309_4f7a_4b89_af2a_d537_c92b_e310);
    /// `NV_ENC_HEVC_PROFILE_MAIN_GUID`.
    pub const HEVC_PROFILE_MAIN: Guid = Guid::from_u128(0xb514_c39a_b55b_40fa_878f_f125_3b4d_fdec);
    /// `NV_ENC_AV1_PROFILE_MAIN_GUID`.
    pub const AV1_PROFILE_MAIN: Guid = Guid::from_u128(0x5f2a_39f5_f14e_4f95_9a9e_b76d_568f_cf97);
    /// `NV_ENC_PRESET_P1_GUID` to `NV_ENC_PRESET_P7_GUID`, fastest first.
    pub const PRESETS: [Guid; 7] = [
        Guid::from_u128(0xfc0a_8d3e_45f8_4cf8_80c7_2988_7159_0ebf),
        Guid::from_u128(0xf581_cfb8_88d6_4381_93f0_df13_f9c2_7dab),
        Guid::from_u128(0x3685_0110_3a07_441f_94d5_3670_631f_91f6),
        Guid::from_u128(0x90a7_b826_df06_4862_b9d2_cd6d_73a0_8681),
        Guid::from_u128(0x21c6_e6b4_297a_4cba_998f_b6cb_de72_ade3),
        Guid::from_u128(0x8e75_c279_6299_4ab6_8302_0b21_5a33_5cf5),
        Guid::from_u128(0x8484_8c12_6f71_4c13_931b_53e2_83f5_7974),
    ];
}

/// `NV_ENC_CAPS` values (12.1 header; 13.0 appends after them).
pub mod caps {
    /// `NV_ENC_CAPS_NUM_MAX_BFRAMES`.
    pub const NUM_MAX_BFRAMES: u32 = 0;
    /// `NV_ENC_CAPS_SUPPORTED_RATECONTROL_MODES`.
    pub const SUPPORTED_RATECONTROL_MODES: u32 = 1;
    /// `NV_ENC_CAPS_LEVEL_MAX`.
    pub const LEVEL_MAX: u32 = 13;
    /// `NV_ENC_CAPS_WIDTH_MAX`.
    pub const WIDTH_MAX: u32 = 16;
    /// `NV_ENC_CAPS_HEIGHT_MAX`.
    pub const HEIGHT_MAX: u32 = 17;
    /// `NV_ENC_CAPS_ASYNC_ENCODE_SUPPORT`.
    pub const ASYNC_ENCODE_SUPPORT: u32 = 30;
    /// `NV_ENC_CAPS_SUPPORT_LOOKAHEAD`.
    pub const SUPPORT_LOOKAHEAD: u32 = 37;
    /// `NV_ENC_CAPS_SUPPORT_TEMPORAL_AQ`.
    pub const SUPPORT_TEMPORAL_AQ: u32 = 38;
    /// `NV_ENC_CAPS_SUPPORT_10BIT_ENCODE`.
    pub const SUPPORT_10BIT_ENCODE: u32 = 39;
    /// `NV_ENC_CAPS_SUPPORT_BFRAME_REF_MODE`.
    pub const SUPPORT_BFRAME_REF_MODE: u32 = 43;
    /// `NV_ENC_CAPS_WIDTH_MIN`.
    pub const WIDTH_MIN: u32 = 45;
    /// `NV_ENC_CAPS_HEIGHT_MIN`.
    pub const HEIGHT_MIN: u32 = 46;
    /// `NV_ENC_CAPS_NUM_ENCODER_ENGINES`.
    pub const NUM_ENCODER_ENGINES: u32 = 49;
}

/// `NV_ENC_PARAMS_RC_MODE`.
pub mod rc_mode {
    /// `NV_ENC_PARAMS_RC_CONSTQP`.
    pub const CONSTQP: u32 = 0;
    /// `NV_ENC_PARAMS_RC_VBR`.
    pub const VBR: u32 = 1;
    /// `NV_ENC_PARAMS_RC_CBR`.
    pub const CBR: u32 = 2;
}

/// The bit fields of `NV_ENC_RC_PARAMS`, as bits of [`RcParams::flags`]:
/// `bindgen` reads field `n` as bit `n` of the little-endian word.
pub mod rc_flag {
    /// `enableMinQP`.
    pub const ENABLE_MIN_QP: u32 = 1 << 0;
    /// `enableMaxQP`.
    pub const ENABLE_MAX_QP: u32 = 1 << 1;
    /// `enableInitialRCQP`.
    pub const ENABLE_INITIAL_RC_QP: u32 = 1 << 2;
    /// `enableAQ`: spatial adaptive quantization.
    pub const ENABLE_AQ: u32 = 1 << 3;
    /// `enableLookahead`.
    pub const ENABLE_LOOKAHEAD: u32 = 1 << 5;
    /// `disableIadapt`.
    pub const DISABLE_IADAPT: u32 = 1 << 6;
    /// `disableBadapt`.
    pub const DISABLE_BADAPT: u32 = 1 << 7;
    /// `enableTemporalAQ`.
    pub const ENABLE_TEMPORAL_AQ: u32 = 1 << 8;
    /// `zeroReorderDelay`.
    pub const ZERO_REORDER_DELAY: u32 = 1 << 9;
    /// `enableNonRefP`.
    pub const ENABLE_NON_REF_P: u32 = 1 << 10;
    /// `strictGOPTarget`.
    pub const STRICT_GOP_TARGET: u32 = 1 << 11;
    /// `aqStrength`, four bits from bit 12.
    pub const AQ_STRENGTH: u32 = 0xF << 12;
    /// `enableExtLookahead`.
    pub const ENABLE_EXT_LOOKAHEAD: u32 = 1 << 16;
}

/// `NV_ENC_MULTI_PASS`.
pub mod multi_pass {
    /// `NV_ENC_MULTI_PASS_DISABLED`.
    pub const DISABLED: u32 = 0;
    /// `NV_ENC_TWO_PASS_QUARTER_RESOLUTION`.
    pub const QUARTER_RESOLUTION: u32 = 1;
    /// `NV_ENC_TWO_PASS_FULL_RESOLUTION`.
    pub const FULL_RESOLUTION: u32 = 2;
}

/// `NV_ENC_TUNING_INFO`.
pub mod tuning {
    /// `NV_ENC_TUNING_INFO_HIGH_QUALITY`.
    pub const HIGH_QUALITY: u32 = 1;
    /// `NV_ENC_TUNING_INFO_LOW_LATENCY`.
    pub const LOW_LATENCY: u32 = 2;
    /// `NV_ENC_TUNING_INFO_ULTRA_LOW_LATENCY`.
    pub const ULTRA_LOW_LATENCY: u32 = 3;
}

/// `NV_ENC_PIC_TYPE`.
pub mod pic_type {
    /// `NV_ENC_PIC_TYPE_P`.
    pub const P: u32 = 0;
    /// `NV_ENC_PIC_TYPE_B`.
    pub const B: u32 = 1;
    /// `NV_ENC_PIC_TYPE_I`.
    pub const I: u32 = 2;
    /// `NV_ENC_PIC_TYPE_IDR`.
    pub const IDR: u32 = 3;
}

/// `NV_ENC_PIC_FLAGS`.
pub mod pic_flag {
    /// `NV_ENC_PIC_FLAG_FORCEINTRA`.
    pub const FORCEINTRA: u32 = 0x1;
    /// `NV_ENC_PIC_FLAG_FORCEIDR`.
    pub const FORCEIDR: u32 = 0x2;
    /// `NV_ENC_PIC_FLAG_OUTPUT_SPSPPS`.
    pub const OUTPUT_SPSPPS: u32 = 0x4;
    /// `NV_ENC_PIC_FLAG_EOS`.
    pub const EOS: u32 = 0x8;
}

/// `NV_ENC_BUFFER_FORMAT_NV12`.
pub const BUFFER_FORMAT_NV12: u32 = 1;
/// `NV_ENC_DEVICE_TYPE_DIRECTX`.
pub const DEVICE_TYPE_DIRECTX: u32 = 0;
/// `NV_ENC_DEVICE_TYPE_CUDA`.
pub const DEVICE_TYPE_CUDA: u32 = 1;
/// `NV_ENC_INPUT_RESOURCE_TYPE_DIRECTX`.
pub const INPUT_RESOURCE_TYPE_DIRECTX: u32 = 0;
/// `NV_ENC_INPUT_IMAGE` (`NV_ENC_BUFFER_USAGE`).
pub const BUFFER_USAGE_INPUT_IMAGE: u32 = 0;
/// `NV_ENC_PIC_STRUCT_FRAME`.
pub const PIC_STRUCT_FRAME: u32 = 1;
/// `NV_ENC_MEMORY_HEAP_AUTOSELECT`.
pub const MEMORY_HEAP_AUTOSELECT: u32 = 0;
/// `NV_ENC_BFRAME_REF_MODE_DISABLED`.
pub const BFRAME_REF_MODE_DISABLED: u32 = 0;
/// `NV_ENC_VUI_VIDEO_FORMAT_UNSPECIFIED`.
pub const VUI_VIDEO_FORMAT_UNSPECIFIED: u32 = 5;
/// `resetEncoder`, bit 0 of `NV_ENC_RECONFIGURE_PARAMS`'s bit fields:
/// start the rate control afresh. Measured, not read: with it a session
/// switched from constant quality to CBR spends its target from the first
/// second, without it half of it for seconds (ADR-0090).
pub const RECONFIGURE_RESET_ENCODER: u32 = 0x1;
/// `doNotWait`, bit 0 of `NV_ENC_LOCK_BITSTREAM`'s bit fields.
pub const LOCK_DO_NOT_WAIT: u32 = 0x1;

/// Plain data: all-zero bytes are a valid value.
///
/// # Safety
///
/// Implement only for `repr(C)` types made of integers, raw pointers,
/// optional function pointers, GUIDs, and arrays and unions of those.
pub unsafe trait Plain: Copy + Sized {
    /// The all-zero value, which is how the C API initializes structures.
    #[must_use]
    fn zeroed() -> Self {
        // SAFETY: implementors are plain data, for which all-zero bytes are
        // valid (the trait's contract).
        unsafe { std::mem::zeroed() }
    }
}

/// `NV_ENC_CAPS_PARAM`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CapsParam {
    /// `version`.
    pub version: u32,
    /// `capsToQuery`: an `NV_ENC_CAPS` value.
    pub caps_to_query: u32,
    /// `reserved[62]`.
    pub reserved: [u32; 62],
}

/// `NV_ENC_QP`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Qp {
    /// `qpInterP`.
    pub inter_p: u32,
    /// `qpInterB`.
    pub inter_b: u32,
    /// `qpIntra`.
    pub intra: u32,
}

/// `NV_ENC_RC_PARAMS`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RcParams {
    /// `version`.
    pub version: u32,
    /// `rateControlMode`: an [`rc_mode`] value.
    pub rate_control_mode: u32,
    /// `constQP`.
    pub const_qp: Qp,
    /// `averageBitRate`, bits per second.
    pub average_bit_rate: u32,
    /// `maxBitRate`, bits per second.
    pub max_bit_rate: u32,
    /// `vbvBufferSize`, bits.
    pub vbv_buffer_size: u32,
    /// `vbvInitialDelay`, bits.
    pub vbv_initial_delay: u32,
    /// `enableMinQP` to `strictGOPTarget` and `aqStrength` bit fields.
    pub flags: u32,
    /// `minQP`.
    pub min_qp: Qp,
    /// `maxQP`.
    pub max_qp: Qp,
    /// `initialRCQP`.
    pub initial_rc_qp: Qp,
    /// `temporallayerIdxMask`.
    pub temporal_layer_idx_mask: u32,
    /// `temporalLayerQP[8]`.
    pub temporal_layer_qp: [u8; 8],
    /// `targetQuality`: 0 to 51, 0 meaning automatic.
    pub target_quality: u8,
    /// `targetQualityLSB`.
    pub target_quality_lsb: u8,
    /// `lookaheadDepth`.
    pub lookahead_depth: u16,
    /// `lowDelayKeyFrameScale`.
    pub low_delay_key_frame_scale: u8,
    /// `yDcQPIndexOffset`, `uDcQPIndexOffset`, `vDcQPIndexOffset`.
    pub dc_qp_index_offsets: [i8; 3],
    /// `qpMapMode`.
    pub qp_map_mode: u32,
    /// `multiPass`.
    pub multi_pass: u32,
    /// `alphaLayerBitrateRatio`.
    pub alpha_layer_bitrate_ratio: u32,
    /// `cbQPIndexOffset`, `crQPIndexOffset`.
    pub chroma_qp_index_offsets: [i8; 2],
    /// `reserved2`.
    pub reserved2: u16,
    /// 13.0: `lookaheadLevel`, `viewBitrateRatios[7]`, `reserved3`,
    /// `reserved1`. Kept as the preset sets them.
    pub reserved: [u32; 4],
}

/// `NV_ENC_CONFIG_H264_VUI_PARAMETERS`, also used for HEVC.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct VuiParameters {
    /// `overscanInfoPresentFlag`.
    pub overscan_info_present_flag: u32,
    /// `overscanInfo`.
    pub overscan_info: u32,
    /// `videoSignalTypePresentFlag`.
    pub video_signal_type_present_flag: u32,
    /// `videoFormat`.
    pub video_format: u32,
    /// `videoFullRangeFlag`.
    pub video_full_range_flag: u32,
    /// `colourDescriptionPresentFlag`.
    pub colour_description_present_flag: u32,
    /// `colourPrimaries` (ITU-T H.273).
    pub colour_primaries: u32,
    /// `transferCharacteristics` (ITU-T H.273).
    pub transfer_characteristics: u32,
    /// `colourMatrix` (ITU-T H.273).
    pub colour_matrix: u32,
    /// `chromaSampleLocationFlag`.
    pub chroma_sample_location_flag: u32,
    /// `chromaSampleLocationTop`.
    pub chroma_sample_location_top: u32,
    /// `chromaSampleLocationBot`.
    pub chroma_sample_location_bot: u32,
    /// `bitstreamRestrictionFlag`.
    pub bitstream_restriction_flag: u32,
    /// `timingInfoPresentFlag`.
    pub timing_info_present_flag: u32,
    /// `numUnitInTicks`.
    pub num_unit_in_ticks: u32,
    /// `timeScale`.
    pub time_scale: u32,
    /// `reserved[12]`.
    pub reserved: [u32; 12],
}

/// `NV_ENC_CONFIG_H264`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ConfigH264 {
    /// `enableTemporalSVC` to `enableTimeCode` bit fields.
    pub flags: u32,
    /// `level`.
    pub level: u32,
    /// `idrPeriod`.
    pub idr_period: u32,
    /// `separateColourPlaneFlag` to `maxNumRefFrames`, `sliceMode` and
    /// `sliceModeData`: fifteen fields kept as the preset sets them.
    pub fields: [u32; 15],
    /// `h264VUIParameters`.
    pub vui: VuiParameters,
    /// `ltrNumFrames`.
    pub ltr_num_frames: u32,
    /// `ltrTrustMode`.
    pub ltr_trust_mode: u32,
    /// `chromaFormatIDC`.
    pub chroma_format_idc: u32,
    /// `maxTemporalLayers`.
    pub max_temporal_layers: u32,
    /// `useBFramesAsRef`.
    pub use_bframes_as_ref: u32,
    /// `numRefL0`.
    pub num_ref_l0: u32,
    /// `numRefL1`.
    pub num_ref_l1: u32,
    /// 13.0: `outputBitDepth`, `inputBitDepth`, `tfLevel`, then
    /// `reserved1`. Kept as the preset sets them.
    pub reserved1: [u32; 267],
    /// `reserved2[64]`.
    pub reserved2: [*mut c_void; 64],
}

/// `NV_ENC_CONFIG_HEVC`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ConfigHevc {
    /// `level`.
    pub level: u32,
    /// `tier`.
    pub tier: u32,
    /// `minCUSize`.
    pub min_cu_size: u32,
    /// `maxCUSize`.
    pub max_cu_size: u32,
    /// `useConstrainedIntraPred` to `outputMasteringDisplay` bit fields.
    pub flags: u32,
    /// `idrPeriod`.
    pub idr_period: u32,
    /// `intraRefreshPeriod` to `maxTemporalLayersMinus1`: ten fields kept
    /// as the preset sets them.
    pub fields: [u32; 10],
    /// `hevcVUIParameters`.
    pub vui: VuiParameters,
    /// `ltrTrustMode`.
    pub ltr_trust_mode: u32,
    /// `useBFramesAsRef`.
    pub use_bframes_as_ref: u32,
    /// `numRefL0`.
    pub num_ref_l0: u32,
    /// `numRefL1`.
    pub num_ref_l1: u32,
    /// 13.0: `tfLevel` to `numViews`, then `reserved1`. Kept as the preset
    /// sets them.
    pub reserved1: [u32; 214],
    /// `reserved2[64]`.
    pub reserved2: [*mut c_void; 64],
}

/// `NV_ENC_CONFIG_AV1`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ConfigAv1 {
    /// `level`.
    pub level: u32,
    /// `tier`.
    pub tier: u32,
    /// `minPartSize`.
    pub min_part_size: u32,
    /// `maxPartSize`.
    pub max_part_size: u32,
    /// `outputAnnexBFormat` to `enableFilmGrainParams` bit fields
    /// ([`av1_flag`]), then the input and output bit depths of 12.1, which
    /// are kept as the preset sets them.
    pub flags: u32,
    /// `idrPeriod`.
    pub idr_period: u32,
    /// `intraRefreshPeriod` to `numTileRows`: five fields kept as the
    /// preset sets them.
    pub fields: [u32; 5],
    /// Alignment padding before the pointers (`reserved2` in 13.0).
    pub padding: u32,
    /// `tileWidths`.
    pub tile_widths: *mut u32,
    /// `tileHeights`.
    pub tile_heights: *mut u32,
    /// `maxTemporalLayersMinus1`.
    pub max_temporal_layers_minus1: u32,
    /// `colorPrimaries` (ITU-T H.273).
    pub color_primaries: u32,
    /// `transferCharacteristics` (ITU-T H.273).
    pub transfer_characteristics: u32,
    /// `matrixCoefficients` (ITU-T H.273).
    pub matrix_coefficients: u32,
    /// `colorRange`: 1 for the full range.
    pub color_range: u32,
    /// `chromaSamplePosition`: 0 for unknown.
    pub chroma_sample_position: u32,
    /// `useBFramesAsRef`.
    pub use_bframes_as_ref: u32,
    /// Alignment padding before the pointer.
    pub padding2: u32,
    /// `filmGrainParams`.
    pub film_grain_params: *mut c_void,
    /// `numFwdRefs`.
    pub num_fwd_refs: u32,
    /// `numBwdRefs`.
    pub num_bwd_refs: u32,
    /// 13.0: the bit depths ([`AV1_BIT_DEPTHS`]) to `tfLevel`, then
    /// `reserved1`. Kept as the preset sets them, but for depths of 0.
    pub reserved1: [u32; 235],
    /// Alignment padding before the pointers.
    pub padding3: u32,
    /// `reserved2[62]`.
    pub reserved2: [*mut c_void; 62],
}

/// `NV_ENC_BIT_DEPTH_8` of API 13.0, from `enums.rs` of `nvenc` 0.1.0.
pub const BIT_DEPTH_8: u32 = 8;

/// Where API 13.0 has `outputBitDepth` and `inputBitDepth` in the
/// `reserved1` of [`ConfigH264`].
pub const H264_BIT_DEPTHS: usize = 0;

/// The same in [`ConfigHevc`], after `tfLevel` and
/// `disableDeblockingFilterIDC`.
pub const HEVC_BIT_DEPTHS: usize = 2;

/// The same in [`ConfigAv1`]. `nvenc` 0.1.0 names `inputBitDepth` alone,
/// and is then one word shorter than the asserted size: the output's is
/// taken to come before it, as in the two others. Not cross-checked.
pub const AV1_BIT_DEPTHS: usize = 0;

/// Bits of [`ConfigAv1::flags`].
pub mod av1_flag {
    /// `outputAnnexBFormat`: the length-delimited format of the AV1
    /// specification's annex B instead of the low-overhead one.
    pub const OUTPUT_ANNEX_B: u32 = 1;
    /// `disableSeqHdr`.
    pub const DISABLE_SEQ_HDR: u32 = 1 << 4;
    /// `repeatSeqHdr`: a sequence header with every key frame.
    pub const REPEAT_SEQ_HDR: u32 = 1 << 5;
    /// `chromaFormatIDC`, two bits.
    pub const CHROMA_FORMAT: u32 = 3 << 7;
    /// `chromaFormatIDC` of 4:2:0.
    pub const CHROMA_420: u32 = 1 << 7;
}

/// `NV_ENC_CODEC_CONFIG`.
#[repr(C)]
#[derive(Clone, Copy)]
pub union CodecConfig {
    /// `h264Config`.
    pub h264: ConfigH264,
    /// `hevcConfig`.
    pub hevc: ConfigHevc,
    /// `av1Config`.
    pub av1: ConfigAv1,
    /// `reserved[320]`.
    pub reserved: [u32; 320],
}

impl std::fmt::Debug for CodecConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CodecConfig { .. }")
    }
}

/// `NV_ENC_CONFIG`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct EncodeConfig {
    /// `version`.
    pub version: u32,
    /// `profileGUID`.
    pub profile_guid: Guid,
    /// `gopLength`.
    pub gop_length: u32,
    /// `frameIntervalP`.
    pub frame_interval_p: i32,
    /// `monoChromeEncoding`.
    pub mono_chrome_encoding: u32,
    /// `frameFieldMode`.
    pub frame_field_mode: u32,
    /// `mvPrecision`.
    pub mv_precision: u32,
    /// `rcParams`.
    pub rc_params: RcParams,
    /// `encodeCodecConfig`.
    pub codec_config: CodecConfig,
    /// `reserved[278]`.
    pub reserved: [u32; 278],
    /// `reserved2[64]`.
    pub reserved2: [*mut c_void; 64],
}

/// `NV_ENC_PRESET_CONFIG`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PresetConfig {
    /// `version`.
    pub version: u32,
    /// `reserved`.
    pub reserved: u32,
    /// `presetCfg`: its `version` must be set before the call.
    pub preset_cfg: EncodeConfig,
    /// `reserved1[256]`.
    pub reserved1: [u32; 256],
    /// `reserved2[64]`.
    pub reserved2: [*mut c_void; 64],
}

/// `NV_ENC_INITIALIZE_PARAMS`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct InitializeParams {
    /// `version`.
    pub version: u32,
    /// `encodeGUID`.
    pub encode_guid: Guid,
    /// `presetGUID`.
    pub preset_guid: Guid,
    /// `encodeWidth`.
    pub encode_width: u32,
    /// `encodeHeight`.
    pub encode_height: u32,
    /// `darWidth`.
    pub dar_width: u32,
    /// `darHeight`.
    pub dar_height: u32,
    /// `frameRateNum`.
    pub frame_rate_num: u32,
    /// `frameRateDen`.
    pub frame_rate_den: u32,
    /// `enableEncodeAsync`.
    pub enable_encode_async: u32,
    /// `enablePTD`: the encoder decides picture types.
    pub enable_ptd: u32,
    /// `reportSliceOffsets` to `enableUniDirectionalB` bit fields.
    pub flags: u32,
    /// `privDataSize`.
    pub priv_data_size: u32,
    /// `reserved`.
    pub reserved: u32,
    /// `privData`.
    pub priv_data: *mut c_void,
    /// `encodeConfig`.
    pub encode_config: *mut EncodeConfig,
    /// `maxEncodeWidth`.
    pub max_encode_width: u32,
    /// `maxEncodeHeight`.
    pub max_encode_height: u32,
    /// `maxMEHintCountsPerBlock[2]`.
    pub max_me_hint_counts_per_block: [[u32; 4]; 2],
    /// `tuningInfo`: a [`tuning`] value.
    pub tuning_info: u32,
    /// `bufferFormat`.
    pub buffer_format: u32,
    /// `numStateBuffers`.
    pub num_state_buffers: u32,
    /// `outputStatsLevel`.
    pub output_stats_level: u32,
    /// `reserved1[284]`: API 13.0's tail (`nvenc` 0.1.0), eight bytes
    /// shorter than 12.1's, which shows in [`ReconfigureParams`].
    pub reserved1: [u32; 284],
    /// `reserved2[64]`.
    pub reserved2: [*mut c_void; 64],
}

/// `NV_ENC_RECONFIGURE_PARAMS`: new initialization parameters for a
/// running session (ADR-0090).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ReconfigureParams {
    /// `version`.
    pub version: u32,
    /// `reserved`.
    pub reserved: u32,
    /// `reInitEncodeParams`.
    pub re_init_encode_params: InitializeParams,
    /// `resetEncoder` (bit 0, [`RECONFIGURE_RESET_ENCODER`]), `forceIDR`
    /// and `reserved1` bit fields. The backend sets only the reset; a
    /// keyframe is asked for through the picture's own flags.
    pub flags: u32,
    /// `reserved2`.
    pub reserved2: u32,
}

/// `NV_ENC_CREATE_BITSTREAM_BUFFER`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CreateBitstreamBuffer {
    /// `version`.
    pub version: u32,
    /// `size` (deprecated).
    pub size: u32,
    /// `memoryHeap` (deprecated).
    pub memory_heap: u32,
    /// `reserved`.
    pub reserved: u32,
    /// `bitstreamBuffer`: written by the driver.
    pub bitstream_buffer: *mut c_void,
    /// `bitstreamBufferPtr` (reserved).
    pub bitstream_buffer_ptr: *mut c_void,
    /// `reserved1[58]`.
    pub reserved1: [u32; 58],
    /// `reserved2[64]`.
    pub reserved2: [*mut c_void; 64],
}

/// `NV_ENC_CREATE_INPUT_BUFFER`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CreateInputBuffer {
    /// `version`.
    pub version: u32,
    /// `width`.
    pub width: u32,
    /// `height`.
    pub height: u32,
    /// `memoryHeap` (deprecated).
    pub memory_heap: u32,
    /// `bufferFmt`.
    pub buffer_fmt: u32,
    /// `reserved`.
    pub reserved: u32,
    /// `inputBuffer`: written by the driver.
    pub input_buffer: *mut c_void,
    /// `pSysMemBuffer`.
    pub sys_mem_buffer: *mut c_void,
    /// `reserved1[58]`.
    pub reserved1: [u32; 58],
    /// `reserved2[63]`.
    pub reserved2: [*mut c_void; 63],
}

/// `NV_ENC_LOCK_INPUT_BUFFER`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct LockInputBuffer {
    /// `version`.
    pub version: u32,
    /// `doNotWait` and reserved bit fields.
    pub flags: u32,
    /// `inputBuffer`.
    pub input_buffer: *mut c_void,
    /// `bufferDataPtr`: written by the driver.
    pub buffer_data_ptr: *mut c_void,
    /// `pitch`: written by the driver.
    pub pitch: u32,
    /// `reserved1[251]`.
    pub reserved1: [u32; 251],
    /// `reserved2[64]`.
    pub reserved2: [*mut c_void; 64],
}

/// `NV_ENC_REGISTER_RESOURCE`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RegisterResource {
    /// `version`.
    pub version: u32,
    /// `resourceType`.
    pub resource_type: u32,
    /// `width`.
    pub width: u32,
    /// `height`.
    pub height: u32,
    /// `pitch`: 0 for Direct3D textures.
    pub pitch: u32,
    /// `subResourceIndex`.
    pub sub_resource_index: u32,
    /// `resourceToRegister`: the `ID3D11Texture2D`.
    pub resource_to_register: *mut c_void,
    /// `registeredResource`: written by the driver.
    pub registered_resource: *mut c_void,
    /// `bufferFormat`.
    pub buffer_format: u32,
    /// `bufferUsage`.
    pub buffer_usage: u32,
    /// `pInputFencePoint`.
    pub input_fence_point: *mut c_void,
    /// 13.0: `chromaOffset[2]`, `chromaOffsetIn[2]`, then `reserved1`.
    pub reserved1: [u32; 248],
    /// `reserved2[61]`.
    pub reserved2: [*mut c_void; 61],
}

/// `NV_ENC_MAP_INPUT_RESOURCE`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MapInputResource {
    /// `version`.
    pub version: u32,
    /// `subResourceIndex` (deprecated).
    pub sub_resource_index: u32,
    /// `inputResource` (deprecated).
    pub input_resource: *mut c_void,
    /// `registeredResource`.
    pub registered_resource: *mut c_void,
    /// `mappedResource`: written by the driver.
    pub mapped_resource: *mut c_void,
    /// `mappedBufferFmt`: written by the driver.
    pub mapped_buffer_fmt: u32,
    /// `reserved1[251]`.
    pub reserved1: [u32; 251],
    /// `reserved2[63]`.
    pub reserved2: [*mut c_void; 63],
}

/// `NV_ENC_PIC_PARAMS`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PicParams {
    /// `version`.
    pub version: u32,
    /// `inputWidth`.
    pub input_width: u32,
    /// `inputHeight`.
    pub input_height: u32,
    /// `inputPitch`.
    pub input_pitch: u32,
    /// `encodePicFlags`: [`pic_flag`] bits.
    pub encode_pic_flags: u32,
    /// `frameIdx`.
    pub frame_idx: u32,
    /// `inputTimeStamp`: returned as the packet's `outputTimeStamp`.
    pub input_time_stamp: u64,
    /// `inputDuration`.
    pub input_duration: u64,
    /// `inputBuffer`: a mapped resource.
    pub input_buffer: *mut c_void,
    /// `outputBitstream`.
    pub output_bitstream: *mut c_void,
    /// `completionEvent`: null in synchronous mode.
    pub completion_event: *mut c_void,
    /// `bufferFmt`.
    pub buffer_fmt: u32,
    /// `pictureStruct`.
    pub picture_struct: u32,
    /// `pictureType`: only read when `enablePTD` is 0.
    pub picture_type: u32,
    /// Alignment padding before the pointer-aligned union.
    pub padding: u32,
    /// `codecPicParams` (union, 1552 bytes) and everything after it,
    /// zero: no per-picture codec settings, hints or QP maps.
    pub reserved: [u64; 410],
}

/// `NV_ENC_LOCK_BITSTREAM`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct LockBitstream {
    /// `version`.
    pub version: u32,
    /// `doNotWait`, `ltrFrame`, `getRCStats` bit fields.
    pub flags: u32,
    /// `outputBitstream`.
    pub output_bitstream: *mut c_void,
    /// `sliceOffsets`.
    pub slice_offsets: *mut u32,
    /// `frameIdx`.
    pub frame_idx: u32,
    /// `hwEncodeStatus`.
    pub hw_encode_status: u32,
    /// `numSlices`.
    pub num_slices: u32,
    /// `bitstreamSizeInBytes`.
    pub bitstream_size_in_bytes: u32,
    /// `outputTimeStamp`.
    pub output_time_stamp: u64,
    /// `outputDuration`.
    pub output_duration: u64,
    /// `bitstreamBufferPtr`.
    pub bitstream_buffer_ptr: *mut c_void,
    /// `pictureType`.
    pub picture_type: u32,
    /// `pictureStruct`.
    pub picture_struct: u32,
    /// `frameAvgQP`.
    pub frame_avg_qp: u32,
    /// `frameSatd`.
    pub frame_satd: u32,
    /// `ltrFrameIdx`, `ltrFrameBitmap`, `temporalId`, `intraMBCount`,
    /// `interMBCount`, `averageMVX`, `averageMVY`,
    /// `alphaLayerSizeInBytes`, `outputStatsPtrSize`, `reserved`.
    pub stats: [u32; 10],
    /// `outputStatsPtr`.
    pub output_stats_ptr: *mut c_void,
    /// `frameIdxDisplay`.
    pub frame_idx_display: u32,
    /// `reserved1`.
    pub reserved1: [u32; 221],
    /// `reserved2[63]`.
    pub reserved2: [*mut c_void; 63],
    /// `reservedInternal[8]`.
    pub reserved_internal: [u32; 8],
}

/// `NV_ENC_SEQUENCE_PARAM_PAYLOAD`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct SequenceParamPayload {
    /// `version`.
    pub version: u32,
    /// `inBufferSize`.
    pub in_buffer_size: u32,
    /// `spsId`.
    pub sps_id: u32,
    /// `ppsId`.
    pub pps_id: u32,
    /// `spsppsBuffer`.
    pub spspps_buffer: *mut c_void,
    /// `outSPSPPSPayloadSize`.
    pub out_spspps_payload_size: *mut u32,
    /// `reserved[250]`.
    pub reserved: [u32; 250],
    /// `reserved2[64]`.
    pub reserved2: [*mut c_void; 64],
}

/// `NV_ENC_OPEN_ENCODE_SESSION_EX_PARAMS`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct OpenSessionParams {
    /// `version`.
    pub version: u32,
    /// `deviceType`.
    pub device_type: u32,
    /// `device`: the `ID3D11Device` or the CUDA context.
    pub device: *mut c_void,
    /// `reserved`.
    pub reserved: *mut c_void,
    /// `apiVersion`: [`API_VERSION`].
    pub api_version: u32,
    /// `reserved1[253]`.
    pub reserved1: [u32; 253],
    /// `reserved2[64]`.
    pub reserved2: [*mut c_void; 64],
}

/// An encoder session handle.
pub type Encoder = *mut c_void;
/// An `NVENCSTATUS`.
pub type Status = i32;

type Unused = *mut c_void;

/// `NV_ENCODE_API_FUNCTION_LIST`. Entry points the backend does not call
/// are untyped.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FunctionList {
    /// `version`.
    pub version: u32,
    /// `reserved`.
    pub reserved: u32,
    /// `nvEncOpenEncodeSession`.
    pub open_encode_session: Unused,
    /// `nvEncGetEncodeGUIDCount`.
    pub get_encode_guid_count:
        Option<unsafe extern "system" fn(Encoder, count: *mut u32) -> Status>,
    /// `nvEncGetEncodeProfileGUIDCount`.
    pub get_encode_profile_guid_count:
        Option<unsafe extern "system" fn(Encoder, codec: Guid, count: *mut u32) -> Status>,
    /// `nvEncGetEncodeProfileGUIDs`.
    pub get_encode_profile_guids: Option<
        unsafe extern "system" fn(
            Encoder,
            codec: Guid,
            guids: *mut Guid,
            capacity: u32,
            count: *mut u32,
        ) -> Status,
    >,
    /// `nvEncGetEncodeGUIDs`.
    pub get_encode_guids: Option<
        unsafe extern "system" fn(
            Encoder,
            guids: *mut Guid,
            capacity: u32,
            count: *mut u32,
        ) -> Status,
    >,
    /// `nvEncGetInputFormatCount`.
    pub get_input_format_count:
        Option<unsafe extern "system" fn(Encoder, codec: Guid, count: *mut u32) -> Status>,
    /// `nvEncGetInputFormats`.
    pub get_input_formats: Option<
        unsafe extern "system" fn(
            Encoder,
            codec: Guid,
            formats: *mut u32,
            capacity: u32,
            count: *mut u32,
        ) -> Status,
    >,
    /// `nvEncGetEncodeCaps`.
    pub get_encode_caps: Option<
        unsafe extern "system" fn(
            Encoder,
            codec: Guid,
            param: *mut CapsParam,
            value: *mut i32,
        ) -> Status,
    >,
    /// `nvEncGetEncodePresetCount`.
    pub get_encode_preset_count:
        Option<unsafe extern "system" fn(Encoder, codec: Guid, count: *mut u32) -> Status>,
    /// `nvEncGetEncodePresetGUIDs`.
    pub get_encode_preset_guids: Option<
        unsafe extern "system" fn(
            Encoder,
            codec: Guid,
            guids: *mut Guid,
            capacity: u32,
            count: *mut u32,
        ) -> Status,
    >,
    /// `nvEncGetEncodePresetConfig` (deprecated: no tuning).
    pub get_encode_preset_config: Unused,
    /// `nvEncInitializeEncoder`.
    pub initialize_encoder:
        Option<unsafe extern "system" fn(Encoder, params: *mut InitializeParams) -> Status>,
    /// `nvEncCreateInputBuffer`.
    pub create_input_buffer:
        Option<unsafe extern "system" fn(Encoder, params: *mut CreateInputBuffer) -> Status>,
    /// `nvEncDestroyInputBuffer`.
    pub destroy_input_buffer:
        Option<unsafe extern "system" fn(Encoder, buffer: *mut c_void) -> Status>,
    /// `nvEncCreateBitstreamBuffer`.
    pub create_bitstream_buffer:
        Option<unsafe extern "system" fn(Encoder, params: *mut CreateBitstreamBuffer) -> Status>,
    /// `nvEncDestroyBitstreamBuffer`.
    pub destroy_bitstream_buffer:
        Option<unsafe extern "system" fn(Encoder, buffer: *mut c_void) -> Status>,
    /// `nvEncEncodePicture`.
    pub encode_picture:
        Option<unsafe extern "system" fn(Encoder, params: *mut PicParams) -> Status>,
    /// `nvEncLockBitstream`.
    pub lock_bitstream:
        Option<unsafe extern "system" fn(Encoder, params: *mut LockBitstream) -> Status>,
    /// `nvEncUnlockBitstream`.
    pub unlock_bitstream: Option<unsafe extern "system" fn(Encoder, buffer: *mut c_void) -> Status>,
    /// `nvEncLockInputBuffer`.
    pub lock_input_buffer:
        Option<unsafe extern "system" fn(Encoder, params: *mut LockInputBuffer) -> Status>,
    /// `nvEncUnlockInputBuffer`.
    pub unlock_input_buffer:
        Option<unsafe extern "system" fn(Encoder, buffer: *mut c_void) -> Status>,
    /// `nvEncGetEncodeStats`.
    pub get_encode_stats: Unused,
    /// `nvEncGetSequenceParams`.
    pub get_sequence_params:
        Option<unsafe extern "system" fn(Encoder, payload: *mut SequenceParamPayload) -> Status>,
    /// `nvEncRegisterAsyncEvent`.
    pub register_async_event: Unused,
    /// `nvEncUnregisterAsyncEvent`.
    pub unregister_async_event: Unused,
    /// `nvEncMapInputResource`.
    pub map_input_resource:
        Option<unsafe extern "system" fn(Encoder, params: *mut MapInputResource) -> Status>,
    /// `nvEncUnmapInputResource`.
    pub unmap_input_resource:
        Option<unsafe extern "system" fn(Encoder, mapped: *mut c_void) -> Status>,
    /// `nvEncDestroyEncoder`.
    pub destroy_encoder: Option<unsafe extern "system" fn(Encoder) -> Status>,
    /// `nvEncInvalidateRefFrames`.
    pub invalidate_ref_frames: Unused,
    /// `nvEncOpenEncodeSessionEx`.
    pub open_encode_session_ex: Option<
        unsafe extern "system" fn(params: *mut OpenSessionParams, encoder: *mut Encoder) -> Status,
    >,
    /// `nvEncRegisterResource`.
    pub register_resource:
        Option<unsafe extern "system" fn(Encoder, params: *mut RegisterResource) -> Status>,
    /// `nvEncUnregisterResource`.
    pub unregister_resource:
        Option<unsafe extern "system" fn(Encoder, registered: *mut c_void) -> Status>,
    /// `nvEncReconfigureEncoder`.
    pub reconfigure_encoder:
        Option<unsafe extern "system" fn(Encoder, params: *mut ReconfigureParams) -> Status>,
    /// `reserved1`.
    pub reserved1: Unused,
    /// `nvEncCreateMVBuffer`.
    pub create_mv_buffer: Unused,
    /// `nvEncDestroyMVBuffer`.
    pub destroy_mv_buffer: Unused,
    /// `nvEncRunMotionEstimationOnly`.
    pub run_motion_estimation_only: Unused,
    /// `nvEncGetLastErrorString`.
    pub get_last_error_string: Option<unsafe extern "system" fn(Encoder) -> *const c_char>,
    /// `nvEncSetIOCudaStreams`.
    pub set_io_cuda_streams: Unused,
    /// `nvEncGetEncodePresetConfigEx`.
    pub get_encode_preset_config_ex: Option<
        unsafe extern "system" fn(
            Encoder,
            codec: Guid,
            preset: Guid,
            tuning: u32,
            config: *mut PresetConfig,
        ) -> Status,
    >,
    /// `nvEncGetSequenceParamEx`.
    pub get_sequence_param_ex: Unused,
    /// `nvEncRestoreEncoderState` (13.0).
    pub restore_encoder_state: Unused,
    /// `nvEncLookaheadPicture` (13.0).
    pub lookahead_picture: Unused,
    /// `reserved2[275]`.
    pub reserved2: [*mut c_void; 275],
}

/// `NvEncodeAPICreateInstance`.
pub type CreateInstanceFn = unsafe extern "system" fn(list: *mut FunctionList) -> Status;

// SAFETY (all impls below): each type is `repr(C)` and made only of
// integers, raw pointers, optional function pointers (whose all-zero value
// is `None`), GUIDs, and arrays and unions of those.
macro_rules! plain {
    ($($t:ty),* $(,)?) => {
        $(
            // SAFETY: see the comment above the macro.
            unsafe impl Plain for $t {}
        )*
    };
}

plain!(
    CapsParam,
    Qp,
    RcParams,
    VuiParameters,
    ConfigH264,
    ConfigHevc,
    CodecConfig,
    EncodeConfig,
    PresetConfig,
    InitializeParams,
    ReconfigureParams,
    CreateBitstreamBuffer,
    CreateInputBuffer,
    LockInputBuffer,
    RegisterResource,
    MapInputResource,
    PicParams,
    LockBitstream,
    SequenceParamPayload,
    OpenSessionParams,
    FunctionList,
);

/// Bytes of slack after every structure handed to the driver.
pub const GUARD_BYTES: usize = 256;

/// A structure followed by [`GUARD_BYTES`] bytes the driver must not
/// write: room for a driver whose layout is longer than the one declared
/// here, and a canary that shows it.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Guarded<T: Plain> {
    /// The structure.
    pub value: T,
    tail: [u8; GUARD_BYTES],
}

impl<T: Plain> std::fmt::Debug for Guarded<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Guarded")
            .field("tail_intact", &self.tail_intact())
            .finish_non_exhaustive()
    }
}

impl<T: Plain> Guarded<T> {
    /// `value` followed by zeroed slack, for production calls: a driver
    /// that reads past the declared layout reads zeros, as for its own
    /// reserved fields.
    #[must_use]
    pub fn new(value: T) -> Self {
        Self::with_fill(value, 0)
    }

    /// `value` followed by slack filled with `fill`, for the smoke test: a
    /// non-zero pattern also shows writes of zeros.
    #[must_use]
    pub fn with_fill(value: T, fill: u8) -> Self {
        Self {
            value,
            tail: [fill; GUARD_BYTES],
        }
    }

    /// Whether the slack still holds the bytes it was made with.
    #[must_use]
    pub fn tail_intact(&self) -> bool {
        let fill = self.tail[0];
        self.tail.iter().all(|byte| *byte == fill)
    }

    /// A pointer to the structure for the driver.
    pub fn as_mut_ptr(&mut self) -> *mut T {
        &raw mut self.value
    }
}

// Layouts: sizes and offsets from the 12.1 `bindgen` assertions, which the
// 13.0 field order of `nvenc` 0.1.0 matches for every field declared here.
macro_rules! layout {
    ($t:ty, size $size:expr, align $align:expr $(, $field:ident @ $offset:expr)* $(,)?) => {
        const _: () = assert!(size_of::<$t>() == $size);
        const _: () = assert!(align_of::<$t>() == $align);
        $(const _: () = assert!(offset_of!($t, $field) == $offset);)*
    };
}

layout!(Guid, size 16, align 4);
layout!(CapsParam, size 256, align 4, caps_to_query @ 4, reserved @ 8);
layout!(Qp, size 12, align 4);
layout!(
    RcParams, size 128, align 4,
    rate_control_mode @ 4, const_qp @ 8, average_bit_rate @ 20, max_bit_rate @ 24,
    vbv_buffer_size @ 28, vbv_initial_delay @ 32, flags @ 36, min_qp @ 40, max_qp @ 52,
    initial_rc_qp @ 64, temporal_layer_idx_mask @ 76, temporal_layer_qp @ 80,
    target_quality @ 88, target_quality_lsb @ 89, lookahead_depth @ 90,
    low_delay_key_frame_scale @ 92, dc_qp_index_offsets @ 93, qp_map_mode @ 96,
    multi_pass @ 100, alpha_layer_bitrate_ratio @ 104, chroma_qp_index_offsets @ 108,
    reserved2 @ 110, reserved @ 112,
);
layout!(
    VuiParameters, size 112, align 4,
    video_signal_type_present_flag @ 8, video_format @ 12, video_full_range_flag @ 16,
    colour_description_present_flag @ 20, colour_primaries @ 24,
    transfer_characteristics @ 28, colour_matrix @ 32, timing_info_present_flag @ 52,
    reserved @ 64,
);
layout!(
    ConfigH264, size 1792, align 8,
    level @ 4, idr_period @ 8, fields @ 12, vui @ 72, ltr_num_frames @ 184,
    chroma_format_idc @ 192, use_bframes_as_ref @ 200, num_ref_l0 @ 204, num_ref_l1 @ 208,
    reserved1 @ 212, reserved2 @ 1280,
);
layout!(
    ConfigHevc, size 1560, align 8,
    tier @ 4, min_cu_size @ 8, max_cu_size @ 12, flags @ 16, idr_period @ 20, fields @ 24,
    vui @ 64, ltr_trust_mode @ 176, use_bframes_as_ref @ 180, num_ref_l0 @ 184,
    num_ref_l1 @ 188, reserved1 @ 192, reserved2 @ 1048,
);
layout!(
    ConfigAv1, size 1552, align 8,
    level @ 0, tier @ 4, min_part_size @ 8, max_part_size @ 12, flags @ 16, idr_period @ 20,
    fields @ 24, tile_widths @ 48, tile_heights @ 56, max_temporal_layers_minus1 @ 64,
    color_primaries @ 68, transfer_characteristics @ 72, matrix_coefficients @ 76,
    color_range @ 80, chroma_sample_position @ 84, use_bframes_as_ref @ 88,
    film_grain_params @ 96, num_fwd_refs @ 104, num_bwd_refs @ 108, reserved1 @ 112,
    reserved2 @ 1056,
);
layout!(CodecConfig, size 1792, align 8);
layout!(
    EncodeConfig, size 3584, align 8,
    profile_guid @ 4, gop_length @ 20, frame_interval_p @ 24, mono_chrome_encoding @ 28,
    frame_field_mode @ 32, mv_precision @ 36, rc_params @ 40, codec_config @ 168,
    reserved @ 1960, reserved2 @ 3072,
);
layout!(
    PresetConfig, size 5128, align 8,
    preset_cfg @ 8, reserved1 @ 3592, reserved2 @ 4616,
);
layout!(
    ReconfigureParams, size 1816, align 8,
    reserved @ 4, re_init_encode_params @ 8, flags @ 1808, reserved2 @ 1812,
);
layout!(
    InitializeParams, size 1800, align 8,
    encode_guid @ 4, preset_guid @ 20, encode_width @ 36, encode_height @ 40,
    dar_width @ 44, dar_height @ 48, frame_rate_num @ 52, frame_rate_den @ 56,
    enable_encode_async @ 60, enable_ptd @ 64, flags @ 68, priv_data_size @ 72,
    priv_data @ 80, encode_config @ 88, max_encode_width @ 96, max_encode_height @ 100,
    max_me_hint_counts_per_block @ 104, tuning_info @ 136, buffer_format @ 140,
    num_state_buffers @ 144, output_stats_level @ 148, reserved1 @ 152, reserved2 @ 1288,
);
layout!(
    CreateBitstreamBuffer, size 776, align 8,
    size @ 4, memory_heap @ 8, bitstream_buffer @ 16, bitstream_buffer_ptr @ 24,
    reserved1 @ 32, reserved2 @ 264,
);
layout!(
    CreateInputBuffer, size 776, align 8,
    width @ 4, height @ 8, memory_heap @ 12, buffer_fmt @ 16, input_buffer @ 24,
    sys_mem_buffer @ 32, reserved1 @ 40, reserved2 @ 272,
);
layout!(
    LockInputBuffer, size 1544, align 8,
    flags @ 4, input_buffer @ 8, buffer_data_ptr @ 16, pitch @ 24, reserved1 @ 28,
    reserved2 @ 1032,
);
layout!(
    RegisterResource, size 1536, align 8,
    resource_type @ 4, width @ 8, height @ 12, pitch @ 16, sub_resource_index @ 20,
    resource_to_register @ 24, registered_resource @ 32, buffer_format @ 40,
    buffer_usage @ 44, input_fence_point @ 48, reserved1 @ 56, reserved2 @ 1048,
);
layout!(
    MapInputResource, size 1544, align 8,
    sub_resource_index @ 4, input_resource @ 8, registered_resource @ 16,
    mapped_resource @ 24, mapped_buffer_fmt @ 32, reserved1 @ 36, reserved2 @ 1040,
);
layout!(
    PicParams, size 3360, align 8,
    input_width @ 4, input_height @ 8, input_pitch @ 12, encode_pic_flags @ 16,
    frame_idx @ 20, input_time_stamp @ 24, input_duration @ 32, input_buffer @ 40,
    output_bitstream @ 48, completion_event @ 56, buffer_fmt @ 64, picture_struct @ 68,
    picture_type @ 72, reserved @ 80,
);
layout!(
    LockBitstream, size 1552, align 8,
    flags @ 4, output_bitstream @ 8, slice_offsets @ 16, frame_idx @ 24,
    hw_encode_status @ 28, num_slices @ 32, bitstream_size_in_bytes @ 36,
    output_time_stamp @ 40, output_duration @ 48, bitstream_buffer_ptr @ 56,
    picture_type @ 64, picture_struct @ 68, frame_avg_qp @ 72, frame_satd @ 76,
    stats @ 80, output_stats_ptr @ 120, frame_idx_display @ 128, reserved1 @ 132,
    reserved2 @ 1016, reserved_internal @ 1520,
);
layout!(
    SequenceParamPayload, size 1544, align 8,
    in_buffer_size @ 4, sps_id @ 8, pps_id @ 12, spspps_buffer @ 16,
    out_spspps_payload_size @ 24, reserved @ 32, reserved2 @ 1032,
);
layout!(
    OpenSessionParams, size 1552, align 8,
    device_type @ 4, device @ 8, reserved @ 16, api_version @ 24, reserved1 @ 28,
    reserved2 @ 1040,
);
layout!(
    FunctionList, size 2552, align 8,
    open_encode_session @ 8, get_encode_guid_count @ 16,
    get_encode_profile_guid_count @ 24, get_encode_profile_guids @ 32,
    get_encode_guids @ 40, get_input_format_count @ 48, get_input_formats @ 56,
    get_encode_caps @ 64, get_encode_preset_count @ 72, get_encode_preset_guids @ 80,
    get_encode_preset_config @ 88, initialize_encoder @ 96, create_input_buffer @ 104,
    destroy_input_buffer @ 112, create_bitstream_buffer @ 120,
    destroy_bitstream_buffer @ 128, encode_picture @ 136, lock_bitstream @ 144,
    unlock_bitstream @ 152, lock_input_buffer @ 160, unlock_input_buffer @ 168,
    get_encode_stats @ 176, get_sequence_params @ 184, register_async_event @ 192,
    unregister_async_event @ 200, map_input_resource @ 208, unmap_input_resource @ 216,
    destroy_encoder @ 224, invalidate_ref_frames @ 232, open_encode_session_ex @ 240,
    register_resource @ 248, unregister_resource @ 256, reconfigure_encoder @ 264,
    reserved1 @ 272, create_mv_buffer @ 280, destroy_mv_buffer @ 288,
    run_motion_estimation_only @ 296, get_last_error_string @ 304,
    set_io_cuda_streams @ 312, get_encode_preset_config_ex @ 320,
    get_sequence_param_ex @ 328, restore_encoder_state @ 336, lookahead_picture @ 344,
    reserved2 @ 352,
);
const _: () = assert!(size_of::<Guarded<PresetConfig>>() == 5128 + GUARD_BYTES);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn struct_versions_follow_the_header_macro() {
        assert_eq!(API_VERSION, 13);
        assert_eq!(struct_version(1), 0x7001_000D);
        assert_eq!(version::FUNCTION_LIST, 0x7002_000D);
        assert_eq!(version::CONFIG, 0xF009_000D);
        assert_eq!(version::INITIALIZE_PARAMS, 0xF007_000D);
        assert_eq!(version::RECONFIGURE_PARAMS, 0xF002_000D);
        assert_eq!(version::PRESET_CONFIG, 0xF005_000D);
        assert_eq!(version::PIC_PARAMS, 0xF007_000D);
        assert_eq!(version::LOCK_BITSTREAM, 0xF002_000D);
        assert_eq!(version::CREATE_INPUT_BUFFER, 0x7002_000D);
        assert_eq!(version::LOCK_INPUT_BUFFER, 0x7001_000D);
        assert_eq!(version::REGISTER_RESOURCE, 0x7005_000D);
        assert_eq!(version::MAP_INPUT_RESOURCE, 0x7004_000D);
    }

    #[test]
    fn guids_keep_the_header_byte_order() {
        let h264 = guid::CODEC_H264;
        assert_eq!(h264.data1, 0x6bc8_2762);
        assert_eq!(h264.data2, 0x4e63);
        assert_eq!(h264.data3, 0x4ca4);
        assert_eq!(h264.data4, [0xaa, 0x85, 0x1e, 0x50, 0xf3, 0x21, 0xf6, 0xbf]);
        assert_eq!(
            format!("{:?}", guid::PRESETS[3]),
            "90A7B826-DF06-4862-B9D2-CD6D73A08681"
        );
    }

    #[test]
    fn zeroed_structures_and_guards() {
        let list = FunctionList::zeroed();
        assert!(list.open_encode_session_ex.is_none());
        let mut guarded = Guarded::with_fill(CapsParam::zeroed(), 0xA5);
        assert!(guarded.tail_intact());
        guarded.tail[GUARD_BYTES - 1] = 0;
        assert!(!guarded.tail_intact());
        assert!(Guarded::new(PicParams::zeroed()).tail_intact());
    }
}
