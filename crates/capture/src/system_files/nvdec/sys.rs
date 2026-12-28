//! The part of the NVIDIA driver's video decoding (NVCUVID) and of CUDA
//! used here (ADR-0407).
//!
//! Types and fields keep their C names. What is not used is folded into the
//! `Reserved` around it, or keeps its name where that shows the layout.
//!
//! # Sources
//!
//! Read on docs.rs, as pages of its documentation. None of these crates is
//! a dependency, and no NVIDIA header was read.
//!
//! - The structures, their sizes and offsets, the values and the signatures
//!   of `cuvid…`: the `bindgen` output of `nvidia-video-codec-sdk` 0.4.0
//!   (MIT) for Linux, with its layout assertions, made from the API 12.1:
//!   <https://docs.rs/nvidia-video-codec-sdk/0.4.0/src/nvidia_video_codec_sdk/sys/linux_sys/cuviddec.rs.html>
//!   and `nvcuvid.rs.html` beside it.
//! - The same against `mini-nvcodec` 0.2.1, written for the API 13.1:
//!   <https://docs.rs/crate/mini-nvcodec/0.2.1/source/src/cuvid_sys.rs>.
//!   The two agree on every field used. The later one names a few that the
//!   other reserves; here they are reserved, and zero.
//! - CUDA: `cust_raw` 0.11.3 (MIT OR Apache-2.0), as in `openrecord-nvenc`
//!   (ADR-0401): <https://docs.rs/cust_raw/0.11.3/cust_raw/>.
//!
//! The parameters of a picture are the parser's to write and the decoder's
//! to read: only their start is declared, never made here.
//!
//! # `nvidia-video-codec-sdk` 0.4.0 license notice
//!
//! > Copyright 2023 Viliam Vadocz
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

#![allow(non_snake_case, clippy::upper_case_acronyms)]

use std::ffi::{
    c_int, c_longlong, c_short, c_uchar, c_uint, c_ulong, c_ulonglong, c_ushort, c_void,
};
use std::mem::{align_of, offset_of, size_of};

/// `CUresult`.
pub(super) type Status = c_int;
/// `CUdevice`.
pub(super) type RawDevice = c_int;
/// `CUcontext`, `CUvideodecoder` and `CUvideoparser`.
pub(super) type Handle = *mut c_void;
/// `CUdeviceptr`.
pub(super) type DevicePtr = c_ulonglong;

/// `CUDA_SUCCESS`.
pub(super) const SUCCESS: Status = 0;
/// `CU_CTX_SCHED_BLOCKING_SYNC`: a thread that waits for the card sleeps.
pub(super) const SCHED_BLOCKING_SYNC: c_uint = 4;

/// `cudaVideoCodec_H264`.
pub(super) const CODEC_H264: c_int = 4;
/// `cudaVideoCodec_HEVC`.
pub(super) const CODEC_HEVC: c_int = 8;
/// `cudaVideoChromaFormat_420`.
pub(super) const CHROMA_420: c_int = 1;
/// `cudaVideoSurfaceFormat_NV12`.
pub(super) const SURFACE_NV12: c_int = 0;
/// `cudaVideoSurfaceFormat_P016`.
pub(super) const SURFACE_P016: c_int = 1;
/// `cudaVideoDeinterlaceMode_Weave`.
pub(super) const DEINTERLACE_WEAVE: c_int = 0;
/// `cudaVideoCreate_PreferCUVID`: the card's decoder, not its programs.
pub(super) const PREFER_CUVID: c_ulong = 4;

/// `CUVID_PKT_ENDOFSTREAM`.
pub(super) const PKT_ENDOFSTREAM: c_ulong = 1;
/// `CUVID_PKT_TIMESTAMP`.
pub(super) const PKT_TIMESTAMP: c_ulong = 2;
/// `CUVID_PKT_ENDOFPICTURE`: the packet ends a picture.
pub(super) const PKT_ENDOFPICTURE: c_ulong = 8;

/// All zero, for the structures below.
///
/// # Safety
///
/// Zero bytes must be a value of the type.
pub(super) unsafe trait Plain: Sized {
    fn zeroed() -> Self {
        // SAFETY: by the contract of this trait.
        unsafe { std::mem::zeroed() }
    }
}

macro_rules! plain {
    ($($(#[$about:meta])* $name:ident, $size:literal, $align:literal {
        $($field:ident: $type:ty = $offset:literal,)*
    })*) => {
        $(
            $(#[$about])*
            #[repr(C)]
            #[derive(Debug, Clone, Copy)]
            pub(super) struct $name {
                $(pub(super) $field: $type,)*
            }

            // SAFETY: whole numbers, raw pointers, and optional functions,
            // for which zero is `None`.
            unsafe impl Plain for $name {}

            const _: () = {
                assert!(size_of::<$name>() == $size);
                assert!(align_of::<$name>() == $align);
                $(assert!(offset_of!($name, $field) == $offset);)*
            };
        )*
    };
}

plain! {
    /// `CUVIDDECODECAPS`: what is asked, then what a card says of it.
    CUVIDDECODECAPS, 88, 4 {
        eCodecType: c_int = 0,
        eChromaFormat: c_int = 4,
        nBitDepthMinus8: c_uint = 8,
        reserved1: [c_uint; 3] = 12,
        bIsSupported: c_uchar = 24,
        nNumNVDECs: c_uchar = 25,
        nOutputFormatMask: c_ushort = 26,
        nMaxWidth: c_uint = 28,
        nMaxHeight: c_uint = 32,
        nMaxMBCount: c_uint = 36,
        nMinWidth: c_ushort = 40,
        nMinHeight: c_ushort = 42,
        reserved3: [c_uint; 11] = 44,
    }

    /// The rectangles of [`CUVIDDECODECREATEINFO`].
    ShortRect, 8, 2 {
        left: c_short = 0,
        top: c_short = 2,
        right: c_short = 4,
        bottom: c_short = 6,
    }

    /// `CUVIDDECODECREATEINFO`.
    CUVIDDECODECREATEINFO, 176, 8 {
        ulWidth: c_ulong = 0,
        ulHeight: c_ulong = 8,
        ulNumDecodeSurfaces: c_ulong = 16,
        CodecType: c_int = 24,
        ChromaFormat: c_int = 28,
        ulCreationFlags: c_ulong = 32,
        bitDepthMinus8: c_ulong = 40,
        ulIntraDecodeOnly: c_ulong = 48,
        ulMaxWidth: c_ulong = 56,
        ulMaxHeight: c_ulong = 64,
        Reserved1: c_ulong = 72,
        display_area: ShortRect = 80,
        OutputFormat: c_int = 88,
        DeinterlaceMode: c_int = 92,
        ulTargetWidth: c_ulong = 96,
        ulTargetHeight: c_ulong = 104,
        ulNumOutputSurfaces: c_ulong = 112,
        vidLock: *mut c_void = 120,
        target_rect: ShortRect = 128,
        enableHistogram: c_ulong = 136,
        Reserved2: [c_ulong; 4] = 144,
    }

    /// `CUVIDPROCPARAMS`: how a picture is brought out of the decoder.
    CUVIDPROCPARAMS, 264, 8 {
        progressive_frame: c_int = 0,
        second_field: c_int = 4,
        top_field_first: c_int = 8,
        unpaired_field: c_int = 12,
        reserved_flags: [c_uint; 2] = 16,
        raw_input_dptr: c_ulonglong = 24,
        raw_input_pitch: c_uint = 32,
        raw_input_format: c_uint = 36,
        raw_output_dptr: c_ulonglong = 40,
        raw_output_pitch: c_uint = 48,
        Reserved1: c_uint = 52,
        output_stream: *mut c_void = 56,
        Reserved: [c_uint; 46] = 64,
        Reserved2: [*mut c_void; 2] = 248,
    }

    /// `display_area` of [`CUVIDEOFORMAT`].
    Rect, 16, 4 {
        left: c_int = 0,
        top: c_int = 4,
        right: c_int = 8,
        bottom: c_int = 12,
    }

    /// `CUVIDEOFORMAT`: what the parser says of a stream.
    CUVIDEOFORMAT, 64, 4 {
        codec: c_int = 0,
        frame_rate: [c_uint; 2] = 4,
        progressive_sequence: c_uchar = 12,
        bit_depth_luma_minus8: c_uchar = 13,
        bit_depth_chroma_minus8: c_uchar = 14,
        min_num_decode_surfaces: c_uchar = 15,
        coded_width: c_uint = 16,
        coded_height: c_uint = 20,
        display_area: Rect = 24,
        chroma_format: c_int = 40,
        bitrate: c_uint = 44,
        display_aspect_ratio: [c_int; 2] = 48,
        // `video_signal_description`; the first byte holds bit fields, the
        // range of the samples in its bit 3.
        signal_bits: u8 = 56,
        color_primaries: c_uchar = 57,
        transfer_characteristics: c_uchar = 58,
        matrix_coefficients: c_uchar = 59,
        seqhdr_data_length: c_uint = 60,
    }

    /// The start of `CUVIDPICPARAMS`. The parser gives a whole one.
    PictureStart, 12, 4 {
        PicWidthInMbs: c_int = 0,
        FrameHeightInMbs: c_int = 4,
        CurrPicIdx: c_int = 8,
    }

    /// `CUVIDPARSERDISPINFO`: a picture whose turn it is.
    CUVIDPARSERDISPINFO, 24, 8 {
        picture_index: c_int = 0,
        progressive_frame: c_int = 4,
        top_field_first: c_int = 8,
        repeat_first_field: c_int = 12,
        timestamp: c_longlong = 16,
    }

    /// `CUVIDPARSERPARAMS`.
    CUVIDPARSERPARAMS, 136, 8 {
        CodecType: c_int = 0,
        ulMaxNumDecodeSurfaces: c_uint = 4,
        ulClockRate: c_uint = 8,
        ulErrorThreshold: c_uint = 12,
        ulMaxDisplayDelay: c_uint = 16,
        flags: c_uint = 20,
        uReserved1: [c_uint; 4] = 24,
        pUserData: *mut c_void = 40,
        pfnSequenceCallback: Option<Callback<CUVIDEOFORMAT>> = 48,
        pfnDecodePicture: Option<Callback<PictureStart>> = 56,
        pfnDisplayPicture: Option<Callback<CUVIDPARSERDISPINFO>> = 64,
        pvReserved: [*mut c_void; 8] = 72,
    }

    /// `CUVIDSOURCEDATAPACKET`.
    CUVIDSOURCEDATAPACKET, 32, 8 {
        flags: c_ulong = 0,
        payload_size: c_ulong = 8,
        payload: *const c_uchar = 16,
        timestamp: c_longlong = 24,
    }
}

/// What the parser calls: its user data, then what it says.
pub(super) type Callback<T> = unsafe extern "C" fn(*mut c_void, *mut T) -> c_int;
