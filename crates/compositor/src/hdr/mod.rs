//! HDR and 10-bit video on the CPU: P010 frames, PQ and HLG, tone mapping
//! to SDR, gamut conversion and limited or full range (ADR-0105).
//!
//! This is the reference the Direct3D 11 pass (`D3d11HdrConverter`,
//! Windows) is tested against. It favours clarity over speed: every pixel
//! goes through `f64` arithmetic.
//!
//! Two directions, both resolved once into an [`HdrConversion`] that the
//! CPU and the GPU compute alike:
//!
//! - **Decode** ([`p010_to_rgb8`]): P010 (SDR, PQ or HLG; any primaries;
//!   limited or full range) to 8-bit BGRA or RGBA SDR BT.709. HDR is
//!   brought to display light, tone mapped with the BT.2390 EETF so the
//!   source peak lands on SDR white ([`HdrOptions::sdr_white_nits`]),
//!   converted to BT.709 primaries, clipped, and encoded with the inverse
//!   BT.1886 EOTF (gamma 1/2.4).
//! - **Encode** ([`rgb8_to_p010`]): 8-bit BGRA or RGBA (sRGB or BT.709
//!   transfer) to P010 in a target colour space. SDR white is placed at
//!   [`HdrOptions::sdr_white_nits`] of display light (BT.2408), converted
//!   to the target primaries and encoded with PQ or HLG. No inverse tone
//!   mapping: SDR content is not expanded.
//!
//! When both sides are SDR with the same primaries the R'G'B' values are
//! carried over unchanged, as the NV12 converter does (ADR-0011).
//!
//! P010 layout: 16-bit little-endian samples holding the 10-bit code in
//! their high bits (`code << 6`); the luma plane (`height` rows of `stride`
//! bytes) is followed by the interleaved Cb, Cr plane (`height / 2` rows
//! of the same stride). Width and height are even. Chroma samples are
//! taken as centred in their 2×2 block: encoding averages the block,
//! decoding repeats the sample over it.
//!
//! Static HDR metadata (ADR-0238): [`HdrOptions::with_metadata`] takes
//! the PQ source peak from a stream's mastering display and content light
//! level, and [`ContentLightMeter`] measures MaxCLL and MaxFALL on PQ
//! frames.

mod light_level;
mod p010;

pub use openrecord_media_core::hdr::{
    bt1886_eotf, bt1886_inverse_eotf, bt709_inverse_oetf, bt709_oetf, chromaticities, conversion,
    hlg_c, hlg_inverse_oetf, hlg_inverse_ootf, hlg_oetf, hlg_ootf, hlg_system_gamma,
    luminance_weights, multiply_vector, p010_side, pq_eotf, pq_inverse_eotf, rgb_to_xyz, srgb_eotf,
    srgb_inverse_eotf, Bt2390, Curve, Direction, HdrConversion, HdrError, HdrOptions, Matrix3,
    Quantizer, YcbcrMatrix, HDR_REFERENCE_WHITE_NITS, HLG_A, HLG_B, HLG_NOMINAL_PEAK_NITS,
    IDENTITY, PQ_PEAK_NITS,
};

pub use light_level::{frame_light, ContentLightMeter, FrameLight};
pub use p010::{p010_len, p010_to_rgb8, rgb8_to_p010};
