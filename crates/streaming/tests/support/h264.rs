//! A tiny H.264 Constrained Baseline encoder for the receiver test
//! (ADR-0023): 64x64 pictures, 30 fps, no codec library.
//!
//! - Keyframes are IDR pictures of 16 I_PCM macroblocks: raw samples,
//!   so the picture is exact and needs no transform or entropy coding of
//!   residuals.
//! - Other frames are P pictures that skip every macroblock (one
//!   `mb_skip_run` of 16), copying the previous picture.
//! - Access units are Annex B: an access unit delimiter, then SPS, PPS
//!   and the IDR slice for keyframes, or the P slice.
//!
//! Syntax order follows ITU-T H.264 sections 7.3.2.1.1 (SPS), 7.3.2.2
//! (PPS), 7.3.3 (slice header), 7.3.4 (slice data) and 7.3.5 (macroblock
//! layer), cross-checked against the order FFmpeg parses in
//! `libavcodec/cbs_h264_syntax_template.c`
//! (<https://raw.githubusercontent.com/FFmpeg/FFmpeg/master/libavcodec/cbs_h264_syntax_template.c>).
//! - Marked pictures ([`marked_access_unit`]) carry a number in their
//!   samples: every macroblock is I_PCM, in IDR and P pictures alike, and
//!   is light or dark for one bit. A test reads it back from a decoded
//!   picture ([`mark_of`]).
//!
//! This file is compiled by `receiver_e2e.rs` and
//! `instant_delay_privacy.rs`, not by every test binary.
#![allow(dead_code)]

/// Picture width in pixels.
pub const WIDTH: u32 = 64;
/// Picture height in pixels.
pub const HEIGHT: u32 = 64;

const MBS_WIDE: u32 = WIDTH / 16;
const MBS_HIGH: u32 = HEIGHT / 16;
const MACROBLOCKS: u32 = MBS_WIDE * MBS_HIGH;
/// Luma samples, then Cb and Cr samples (4:2:0, 8 bits) of one I_PCM
/// macroblock.
const PCM_LUMA: usize = 256;
const PCM_CHROMA: usize = 2 * 8 * 8;
/// `log2_max_frame_num_minus4` = 0: `frame_num` has 4 bits.
const FRAME_NUM_BITS: u32 = 4;

const NAL_SLICE: u8 = 1;
const NAL_IDR: u8 = 5;
const NAL_SPS: u8 = 7;
const NAL_PPS: u8 = 8;
const NAL_AUD: u8 = 9;

/// `mb_type` of I_PCM in an I slice (Table 7-11).
const MB_TYPE_I_PCM: u32 = 25;
/// `mb_type` of I_PCM in a P slice: after the five P types (Table 7-13).
const MB_TYPE_P_I_PCM: u32 = 5 + MB_TYPE_I_PCM;
/// `slice_type` values meaning "every slice of the picture has this
/// type" (Table 7-6).
const SLICE_TYPE_P_ALL: u32 = 5;
const SLICE_TYPE_I_ALL: u32 = 7;

/// Writes bits most significant first.
#[derive(Debug, Default)]
pub struct BitWriter {
    bytes: Vec<u8>,
    bits: usize,
}

impl BitWriter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bit(&mut self, one: bool) {
        if self.bits.is_multiple_of(8) {
            self.bytes.push(0);
        }
        if one {
            let last = self.bytes.last_mut().expect("a byte was pushed");
            *last |= 0x80 >> (self.bits % 8);
        }
        self.bits += 1;
    }

    /// The `count` low bits of `value`, `u(n)`.
    pub fn bits(&mut self, value: u32, count: u32) {
        for shift in (0..count).rev() {
            self.bit((value >> shift) & 1 == 1);
        }
    }

    pub fn byte(&mut self, value: u8) {
        self.bits(u32::from(value), 8);
    }

    /// Unsigned Exp-Golomb, `ue(v)` (section 9.1).
    pub fn ue(&mut self, value: u32) {
        let code = u64::from(value) + 1;
        let length = 64 - code.leading_zeros();
        for _ in 1..length {
            self.bit(false);
        }
        for shift in (0..length).rev() {
            self.bit((code >> shift) & 1 == 1);
        }
    }

    /// Signed Exp-Golomb, `se(v)` (section 9.1.1): k > 0 maps to 2k - 1,
    /// k <= 0 to -2k.
    pub fn se(&mut self, value: i32) {
        let magnitude = value.unsigned_abs();
        self.ue(if value > 0 {
            2 * magnitude - 1
        } else {
            2 * magnitude
        });
    }

    pub fn is_byte_aligned(&self) -> bool {
        self.bits.is_multiple_of(8)
    }

    /// Zero bits up to the next byte boundary (`pcm_alignment_zero_bit`).
    pub fn align_with_zeros(&mut self) {
        while !self.is_byte_aligned() {
            self.bit(false);
        }
    }

    /// `rbsp_trailing_bits()`: a one, then zeros to the byte boundary.
    pub fn trailing_bits(&mut self) {
        self.bit(true);
        self.align_with_zeros();
    }

    pub fn bit_len(&self) -> usize {
        self.bits
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

/// Insert `emulation_prevention_three_byte` after every two zero bytes
/// followed by a byte of 0 to 3 (section 7.4.1).
pub fn emulation_prevention(rbsp: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rbsp.len() + rbsp.len() / 64);
    let mut zeros = 0;
    for &byte in rbsp {
        if zeros >= 2 && byte <= 3 {
            out.push(3);
            zeros = 0;
        }
        out.push(byte);
        zeros = if byte == 0 { zeros + 1 } else { 0 };
    }
    out
}

/// A NAL unit: its one-byte header, then the escaped payload.
fn nal_unit(nal_ref_idc: u8, nal_unit_type: u8, rbsp: &[u8]) -> Vec<u8> {
    let mut out = vec![(nal_ref_idc << 5) | nal_unit_type];
    out.extend(emulation_prevention(rbsp));
    out
}

/// The sequence parameter set: Constrained Baseline, level 3.0, picture
/// order = decoding order, one reference frame, no VUI.
pub fn sps() -> Vec<u8> {
    let mut w = BitWriter::new();
    w.bits(66, 8); // profile_idc: Baseline
    w.bits(0b1100_0000, 8); // constraint_set0 and 1 (Constrained Baseline), reserved zeros
    w.bits(30, 8); // level_idc: 3.0
    w.ue(0); // seq_parameter_set_id
    w.ue(FRAME_NUM_BITS - 4); // log2_max_frame_num_minus4
    w.ue(2); // pic_order_cnt_type: output order is decoding order
    w.ue(1); // max_num_ref_frames
    w.bit(false); // gaps_in_frame_num_value_allowed_flag
    w.ue(MBS_WIDE - 1); // pic_width_in_mbs_minus1
    w.ue(MBS_HIGH - 1); // pic_height_in_map_units_minus1
    w.bit(true); // frame_mbs_only_flag
    w.bit(true); // direct_8x8_inference_flag
    w.bit(false); // frame_cropping_flag
    w.bit(false); // vui_parameters_present_flag
    w.trailing_bits();
    nal_unit(3, NAL_SPS, &w.into_bytes())
}

/// The picture parameter set: CAVLC, one slice group, deblocking control
/// in the slice header.
pub fn pps() -> Vec<u8> {
    let mut w = BitWriter::new();
    w.ue(0); // pic_parameter_set_id
    w.ue(0); // seq_parameter_set_id
    w.bit(false); // entropy_coding_mode_flag: CAVLC
    w.bit(false); // bottom_field_pic_order_in_frame_present_flag
    w.ue(0); // num_slice_groups_minus1
    w.ue(0); // num_ref_idx_l0_default_active_minus1
    w.ue(0); // num_ref_idx_l1_default_active_minus1
    w.bit(false); // weighted_pred_flag
    w.bits(0, 2); // weighted_bipred_idc
    w.se(0); // pic_init_qp_minus26
    w.se(0); // pic_init_qs_minus26
    w.se(0); // chroma_qp_index_offset
    w.bit(true); // deblocking_filter_control_present_flag
    w.bit(false); // constrained_intra_pred_flag
    w.bit(false); // redundant_pic_cnt_present_flag
    w.trailing_bits();
    nal_unit(3, NAL_PPS, &w.into_bytes())
}

/// The luma sample at (`x`, `y`) of picture `shade`: a diagonal ramp,
/// always within 16..=235, so no sample is a zero byte.
fn luma(x: u32, y: u32, shade: u32) -> u8 {
    u8::try_from(16 + (x + y + shade) % 220).expect("below 236")
}

/// An IDR slice of 16 I_PCM macroblocks covering the whole picture.
pub fn idr_slice(idr_pic_id: u32, shade: u32) -> Vec<u8> {
    let mut w = BitWriter::new();
    w.ue(0); // first_mb_in_slice
    w.ue(SLICE_TYPE_I_ALL); // slice_type
    w.ue(0); // pic_parameter_set_id
    w.bits(0, FRAME_NUM_BITS); // frame_num: 0 for an IDR picture
    w.ue(idr_pic_id);
    // dec_ref_pic_marking() of an IDR picture (nal_ref_idc != 0).
    w.bit(false); // no_output_of_prior_pics_flag
    w.bit(false); // long_term_reference_flag
    w.se(0); // slice_qp_delta
    w.ue(1); // disable_deblocking_filter_idc: no deblocking
    for mb in 0..MACROBLOCKS {
        let (mb_x, mb_y) = (mb % MBS_WIDE, mb / MBS_WIDE);
        w.ue(MB_TYPE_I_PCM);
        w.align_with_zeros(); // pcm_alignment_zero_bit
        for y in 0..16 {
            for x in 0..16 {
                w.byte(luma(mb_x * 16 + x, mb_y * 16 + y, shade));
            }
        }
        for _ in 0..PCM_CHROMA {
            w.byte(128); // Cb and Cr: neutral grey
        }
    }
    w.trailing_bits();
    nal_unit(3, NAL_IDR, &w.into_bytes())
}

/// A P slice that skips every macroblock: the picture repeats the
/// previous one.
pub fn p_skip_slice(frame_num: u32) -> Vec<u8> {
    let mut w = BitWriter::new();
    w.ue(0); // first_mb_in_slice
    w.ue(SLICE_TYPE_P_ALL); // slice_type
    w.ue(0); // pic_parameter_set_id
    w.bits(frame_num % (1 << FRAME_NUM_BITS), FRAME_NUM_BITS); // frame_num
    w.bit(false); // num_ref_idx_active_override_flag
    w.bit(false); // ref_pic_list_modification_flag_l0
    w.bit(false); // adaptive_ref_pic_marking_mode_flag: sliding window
    w.se(0); // slice_qp_delta
    w.ue(1); // disable_deblocking_filter_idc: no deblocking
    w.ue(MACROBLOCKS); // mb_skip_run: every macroblock
    w.trailing_bits();
    nal_unit(2, NAL_SLICE, &w.into_bytes())
}

/// Luma of a macroblock whose bit of the mark is set, and unset.
const MARK_LUMA: [u8; 2] = [48, 208];

/// The slice of a marked picture: 16 I_PCM macroblocks, macroblock `i`
/// flat and light when bit `i` of `mark` is set. An IDR slice at
/// `position` 0 of its GOP, a P slice after it.
fn marked_slice(position: u32, idr_pic_id: u32, mark: u16) -> Vec<u8> {
    let keyframe = position == 0;
    let mut w = BitWriter::new();
    w.ue(0); // first_mb_in_slice
    w.ue(if keyframe {
        SLICE_TYPE_I_ALL
    } else {
        SLICE_TYPE_P_ALL
    });
    w.ue(0); // pic_parameter_set_id
    w.bits(position % (1 << FRAME_NUM_BITS), FRAME_NUM_BITS); // frame_num
    if keyframe {
        w.ue(idr_pic_id);
        w.bit(false); // no_output_of_prior_pics_flag
        w.bit(false); // long_term_reference_flag
    } else {
        w.bit(false); // num_ref_idx_active_override_flag
        w.bit(false); // ref_pic_list_modification_flag_l0
        w.bit(false); // adaptive_ref_pic_marking_mode_flag: sliding window
    }
    w.se(0); // slice_qp_delta
    w.ue(1); // disable_deblocking_filter_idc: no deblocking
    for mb in 0..MACROBLOCKS {
        if keyframe {
            w.ue(MB_TYPE_I_PCM);
        } else {
            w.ue(0); // mb_skip_run: none skipped
            w.ue(MB_TYPE_P_I_PCM);
        }
        w.align_with_zeros(); // pcm_alignment_zero_bit
        let luma = MARK_LUMA[usize::from(mark >> mb & 1)];
        for _ in 0..PCM_LUMA {
            w.byte(luma);
        }
        for _ in 0..PCM_CHROMA {
            w.byte(128); // Cb and Cr: neutral grey
        }
    }
    w.trailing_bits();
    if keyframe {
        nal_unit(3, NAL_IDR, &w.into_bytes())
    } else {
        nal_unit(2, NAL_SLICE, &w.into_bytes())
    }
}

/// Picture `index` of a stream with a keyframe every `gop` pictures, in
/// Annex B, carrying `mark` in its samples.
pub fn marked_access_unit(index: u32, gop: u32, mark: u16) -> Vec<u8> {
    let position = index % gop;
    let slice = marked_slice(position, index / gop % 2, mark);
    let units = if position == 0 {
        vec![sps(), pps(), slice]
    } else {
        vec![slice]
    };
    let mut annex_b = Vec::new();
    for unit in units {
        annex_b.extend_from_slice(&[0, 0, 0, 1]);
        annex_b.extend(unit);
    }
    annex_b
}

/// The mark of a decoded picture, from its luma samples ([`WIDTH`] by
/// [`HEIGHT`], no padding).
pub fn mark_of(luma: &[u8]) -> u16 {
    assert_eq!(luma.len(), (WIDTH * HEIGHT) as usize, "one luma plane");
    (0..MACROBLOCKS).fold(0, |mark, mb| {
        let (x, y) = (mb % MBS_WIDE * 16 + 8, mb / MBS_WIDE * 16 + 8);
        let sample = luma[(y * WIDTH + x) as usize];
        assert!(MARK_LUMA.contains(&sample), "sample {sample} of a mark");
        mark | u16::from(sample == MARK_LUMA[1]) << mb
    })
}

/// An access unit delimiter (section 7.3.2.4): `primary_pic_type` 0 for
/// I slices only, 1 for I and P slices.
fn access_unit_delimiter(keyframe: bool) -> Vec<u8> {
    let mut w = BitWriter::new();
    w.bits(u32::from(!keyframe), 3);
    w.trailing_bits();
    nal_unit(0, NAL_AUD, &w.into_bytes())
}

/// The `AVCDecoderConfigurationRecord` (ISO/IEC 14496-15 5.3.3.1) of
/// [`sps`] and [`pps`], with 4-byte NAL unit lengths.
pub fn avcc() -> Vec<u8> {
    let (sps, pps) = (sps(), pps());
    let mut out = vec![1, sps[1], sps[2], sps[3], 0xFC | 3, 0xE0 | 1];
    out.extend_from_slice(&u16::try_from(sps.len()).unwrap().to_be_bytes());
    out.extend_from_slice(&sps);
    out.push(1);
    out.extend_from_slice(&u16::try_from(pps.len()).unwrap().to_be_bytes());
    out.extend_from_slice(&pps);
    out
}

/// One coded picture.
#[derive(Debug, Clone)]
pub struct AccessUnit {
    pub keyframe: bool,
    /// Its NAL units without the access unit delimiter, as an RTMP client
    /// must send them.
    pub nal_units: Vec<Vec<u8>>,
    /// The whole access unit in Annex B, as an encoder would deliver it.
    pub annex_b: Vec<u8>,
}

/// Picture `index` of a stream with a keyframe every `gop` pictures.
/// The delimiter has a 4-byte start code, the other NAL units 3-byte
/// ones; both are valid Annex B.
pub fn access_unit(index: u32, gop: u32) -> AccessUnit {
    let position = index % gop;
    let keyframe = position == 0;
    let nal_units = if keyframe {
        let picture = index / gop;
        vec![sps(), pps(), idr_slice(picture % 2, picture * 37)]
    } else {
        vec![p_skip_slice(position)]
    };
    let mut annex_b = vec![0, 0, 0, 1];
    annex_b.extend(access_unit_delimiter(keyframe));
    for unit in &nal_units {
        annex_b.extend_from_slice(&[0, 0, 1]);
        annex_b.extend_from_slice(unit);
    }
    AccessUnit {
        keyframe,
        nal_units,
        annex_b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bit_string(write: impl FnOnce(&mut BitWriter)) -> String {
        let mut w = BitWriter::new();
        write(&mut w);
        let len = w.bit_len();
        let bytes = w.into_bytes();
        (0..len)
            .map(|i| {
                if bytes[i / 8] & (0x80 >> (i % 8)) == 0 {
                    '0'
                } else {
                    '1'
                }
            })
            .collect()
    }

    #[test]
    fn exp_golomb_codes_match_the_specification_table() {
        // Table 9-2 and 9-3 of H.264.
        for (value, code) in [
            (0, "1"),
            (1, "010"),
            (2, "011"),
            (3, "00100"),
            (16, "000010001"),
            (25, "000011010"),
        ] {
            assert_eq!(bit_string(|w| w.ue(value)), code, "ue({value})");
        }
        for (value, code) in [
            (0, "1"),
            (1, "010"),
            (-1, "011"),
            (2, "00100"),
            (-2, "00101"),
        ] {
            assert_eq!(bit_string(|w| w.se(value)), code, "se({value})");
        }
        assert_eq!(bit_string(|w| w.bits(0b101, 3)), "101");
        assert_eq!(
            bit_string(|w| {
                w.bit(true);
                w.trailing_bits();
            }),
            "11000000"
        );
    }

    #[test]
    fn emulation_prevention_escapes_two_zeros_before_a_small_byte() {
        assert_eq!(emulation_prevention(&[0, 0, 0]), [0, 0, 3, 0]);
        assert_eq!(emulation_prevention(&[0, 0, 1]), [0, 0, 3, 1]);
        assert_eq!(emulation_prevention(&[0, 0, 2]), [0, 0, 3, 2]);
        assert_eq!(emulation_prevention(&[0, 0, 3]), [0, 0, 3, 3]);
        assert_eq!(emulation_prevention(&[0, 0, 4]), [0, 0, 4]);
        assert_eq!(emulation_prevention(&[0, 0, 0, 0]), [0, 0, 3, 0, 0]);
        assert_eq!(
            emulation_prevention(&[5, 0, 0, 1, 0, 0, 2]),
            [5, 0, 0, 3, 1, 0, 0, 3, 2]
        );
    }

    // The byte vectors below were derived by hand from the syntax tables,
    // one field at a time (see the comments in `sps`, `pps` and the
    // slices).

    #[test]
    fn parameter_sets_have_the_hand_derived_bytes() {
        // 1 | 1 | 011 | 010 | 0 | 00100 | 00100 | 1 | 1 | 0 | 0 | 1
        assert_eq!(sps(), [0x67, 0x42, 0xC0, 0x1E, 0xDA, 0x10, 0x99]);
        // 1 1 0 0 1 1 1 0 | 00 1 1 1 1 0 0 | 1
        assert_eq!(pps(), [0x68, 0xCE, 0x3C, 0x80]);
    }

    #[test]
    fn p_skip_slices_have_the_hand_derived_bytes() {
        // 1 | 00110 | 1 | frame_num | 0 0 0 | 1 | 010 | 000010001 | 1
        assert_eq!(p_skip_slice(1), [0x41, 0x9A, 0x22, 0x82, 0x30]);
        assert_eq!(p_skip_slice(8), [0x41, 0x9B, 0x02, 0x82, 0x30]);
        assert_eq!(p_skip_slice(17), p_skip_slice(1), "frame_num wraps at 16");
    }

    #[test]
    fn idr_slices_carry_sixteen_pcm_macroblocks() {
        let idr = idr_slice(0, 0);
        // NAL header; 20 header bits + the first mb_type (9 bits) + 3
        // alignment bits = 4 bytes; 15 more mb_type (9 bits) + 7
        // alignment bits = 2 bytes each; 16 x 384 samples; the stop bit.
        assert_eq!(idr.len(), 1 + 4 + 15 * 2 + 16 * (PCM_LUMA + PCM_CHROMA) + 1);
        assert_eq!(idr[..5], [0x65, 0x88, 0x84, 0xA0, 0xD0]);
        let second = 5 + PCM_LUMA + PCM_CHROMA;
        assert_eq!(idr[second..second + 2], [0x0D, 0x00]);
        assert_eq!(idr.last(), Some(&0x80));
        // idr_pic_id 1 takes two more bits and the same length.
        let other = idr_slice(1, 0);
        assert_eq!(other.len(), idr.len());
        assert_eq!(other[..5], [0x65, 0x88, 0x82, 0x28, 0x34]);
        // Samples start at the first byte boundary after mb_type.
        assert_eq!(idr[5], luma(0, 0, 0));
        assert_eq!(idr[5 + 17], luma(1, 1, 0));
    }

    #[test]
    fn delimiters_and_the_decoder_record_have_the_hand_derived_bytes() {
        assert_eq!(access_unit_delimiter(true), [0x09, 0x10]);
        assert_eq!(access_unit_delimiter(false), [0x09, 0x30]);
        assert_eq!(
            avcc(),
            [
                0x01, 0x42, 0xC0, 0x1E, 0xFF, 0xE1, 0x00, 0x07, 0x67, 0x42, 0xC0, 0x1E, 0xDA, 0x10,
                0x99, 0x01, 0x00, 0x04, 0x68, 0xCE, 0x3C, 0x80
            ]
        );
    }

    #[test]
    fn access_units_follow_the_group_of_pictures() {
        let first = access_unit(0, 30);
        assert!(first.keyframe);
        assert_eq!(first.nal_units, [sps(), pps(), idr_slice(0, 0)]);
        let mut expected = vec![0, 0, 0, 1, 0x09, 0x10];
        for unit in &first.nal_units {
            expected.extend_from_slice(&[0, 0, 1]);
            expected.extend_from_slice(unit);
        }
        assert_eq!(first.annex_b, expected);

        let inter = access_unit(31, 30);
        assert!(!inter.keyframe);
        assert_eq!(inter.nal_units, [p_skip_slice(1)]);
        assert_eq!(
            inter.annex_b,
            [0, 0, 0, 1, 0x09, 0x30, 0, 0, 1, 0x41, 0x9A, 0x22, 0x82, 0x30]
        );
        let second_key = access_unit(30, 30);
        assert!(second_key.keyframe);
        assert_eq!(second_key.nal_units[2], idr_slice(1, 37));
    }

    /// Reads an RBSP back, in the order FFmpeg's parser does, to check
    /// that every NAL unit ends exactly at its stop bit.
    struct BitReader {
        rbsp: Vec<u8>,
        at: usize,
    }

    impl BitReader {
        /// Strip the NAL header and the emulation prevention bytes.
        fn new(nal: &[u8]) -> Self {
            let mut rbsp = Vec::new();
            let mut zeros = 0;
            for &byte in &nal[1..] {
                if zeros >= 2 && byte == 3 {
                    zeros = 0;
                    continue;
                }
                rbsp.push(byte);
                zeros = if byte == 0 { zeros + 1 } else { 0 };
            }
            Self { rbsp, at: 0 }
        }

        fn bit(&mut self) -> u32 {
            let bit = (self.rbsp[self.at / 8] >> (7 - self.at % 8)) & 1;
            self.at += 1;
            u32::from(bit)
        }

        fn u(&mut self, count: u32) -> u32 {
            (0..count).fold(0, |value, _| (value << 1) | self.bit())
        }

        fn ue(&mut self) -> u32 {
            let mut zeros = 0;
            while self.bit() == 0 {
                zeros += 1;
            }
            (1 << zeros) - 1 + self.u(zeros)
        }

        fn se(&mut self) -> i32 {
            let code = i32::try_from(self.ue()).unwrap();
            if code % 2 == 1 {
                (code + 1) / 2
            } else {
                -code / 2
            }
        }

        /// `rbsp_trailing_bits()` and nothing after them.
        fn assert_trailing_bits_end_the_unit(&mut self) {
            assert_eq!(self.bit(), 1, "rbsp_stop_one_bit");
            while !self.at.is_multiple_of(8) {
                assert_eq!(self.bit(), 0, "rbsp_alignment_zero_bit");
            }
            assert_eq!(self.at, self.rbsp.len() * 8, "bytes after the stop bit");
        }
    }

    #[test]
    fn every_nal_unit_parses_back_to_its_stop_bit() {
        let sps = sps();
        assert_eq!(sps[0] & 0x1F, NAL_SPS);
        let mut r = BitReader::new(&sps);
        assert_eq!(
            [r.u(8), r.u(8), r.u(8), r.ue()],
            [66, 0b1100_0000, 30, 0],
            "profile, constraints, level, id"
        );
        let (log2_max_frame_num_minus4, poc_type) = (r.ue(), r.ue());
        assert_eq!([log2_max_frame_num_minus4, poc_type], [0, 2]);
        assert_eq!([r.ue(), r.u(1)], [1, 0], "max_num_ref_frames, gaps");
        let (width_mbs, height_mbs) = (r.ue() + 1, r.ue() + 1);
        assert_eq!(
            [
                width_mbs * 16,
                height_mbs * 16,
                r.u(1),
                r.u(1),
                r.u(1),
                r.u(1)
            ],
            [WIDTH, HEIGHT, 1, 1, 0, 0],
            "size, frame_mbs_only, direct_8x8, cropping, vui"
        );
        r.assert_trailing_bits_end_the_unit();

        let mut r = BitReader::new(&pps());
        assert_eq!([r.ue(), r.ue(), r.u(1), r.u(1), r.ue()], [0, 0, 0, 0, 0]);
        assert_eq!([r.ue(), r.ue(), r.u(1), r.u(2)], [0, 0, 0, 0]);
        assert_eq!([r.se(), r.se(), r.se()], [0, 0, 0]);
        assert_eq!([r.u(1), r.u(1), r.u(1)], [1, 0, 0], "deblocking control");
        r.assert_trailing_bits_end_the_unit();

        for idr_pic_id in [0, 1] {
            let idr = idr_slice(idr_pic_id, 5);
            assert_eq!(idr[0], 0x65, "nal_ref_idc 3, IDR");
            let mut r = BitReader::new(&idr);
            assert_eq!([r.ue(), r.ue(), r.ue(), r.u(4)], [0, 7, 0, 0]);
            assert_eq!(r.ue(), idr_pic_id);
            assert_eq!([r.u(1), r.u(1)], [0, 0], "dec_ref_pic_marking");
            assert_eq!(r.se(), 0, "slice_qp_delta");
            assert_eq!(r.ue(), 1, "disable_deblocking_filter_idc");
            for mb in 0..MACROBLOCKS {
                assert_eq!(r.ue(), MB_TYPE_I_PCM, "macroblock {mb}");
                while !r.at.is_multiple_of(8) {
                    assert_eq!(r.bit(), 0, "pcm_alignment_zero_bit");
                }
                let samples = &r.rbsp[r.at / 8..r.at / 8 + PCM_LUMA + PCM_CHROMA];
                assert!(samples.iter().all(|&s| (16..=235).contains(&s)));
                r.at += (PCM_LUMA + PCM_CHROMA) * 8;
            }
            r.assert_trailing_bits_end_the_unit();
        }

        for frame_num in [1, 15, 16, 29] {
            let slice = p_skip_slice(frame_num);
            assert_eq!(slice[0], 0x41, "nal_ref_idc 2, non-IDR slice");
            let mut r = BitReader::new(&slice);
            assert_eq!([r.ue(), r.ue(), r.ue()], [0, 5, 0]);
            assert_eq!(r.u(4), frame_num % 16);
            assert_eq!([r.u(1), r.u(1), r.u(1)], [0, 0, 0]);
            assert_eq!([r.se(), i32::try_from(r.ue()).unwrap()], [0, 1]);
            assert_eq!(r.ue(), MACROBLOCKS, "mb_skip_run");
            r.assert_trailing_bits_end_the_unit();
        }
    }
}
