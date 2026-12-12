//! Silent AAC-LC, mono, 48 kHz, for the receiver test (ADR-0023).
//!
//! - The `AudioSpecificConfig` follows ISO/IEC 14496-3 1.6.2.1 with a
//!   `GASpecificConfig` of three zero flags.
//! - The frame is one `raw_data_block()` (ISO/IEC 14496-3 4.4.2.1): a
//!   single channel element whose long window has `max_sfb` = 0, so it
//!   carries no spectral data and decodes to 1024 samples of silence,
//!   then the end element.
//!
//! This file is compiled only by `receiver_e2e.rs`, so its unit tests run
//! once.

/// Sample rate in Hertz.
pub const SAMPLE_RATE: u32 = 48_000;
/// One channel.
pub const CHANNELS: u8 = 1;
/// Samples per AAC frame.
pub const SAMPLES_PER_FRAME: u32 = 1_024;

/// Pack `(value, bit count)` fields most significant bit first, padding
/// the last byte with zeros.
fn pack(fields: &[(u32, u32)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut bits = 0_usize;
    for &(value, count) in fields {
        for shift in (0..count).rev() {
            if bits.is_multiple_of(8) {
                out.push(0);
            }
            if (value >> shift) & 1 == 1 {
                *out.last_mut().expect("a byte was pushed") |= 0x80 >> (bits % 8);
            }
            bits += 1;
        }
    }
    out
}

/// AAC-LC (object type 2), sampling frequency index 3 (48 kHz), channel
/// configuration 1 (mono), 1024-sample frames.
pub fn audio_specific_config() -> Vec<u8> {
    pack(&[
        (2, 5),                   // audioObjectType: AAC LC
        (3, 4),                   // samplingFrequencyIndex: 48000 Hz
        (u32::from(CHANNELS), 4), // channelConfiguration
        (0, 1),                   // frameLengthFlag: 1024 samples
        (0, 1),                   // dependsOnCoreCoder
        (0, 1),                   // extensionFlag
    ])
}

/// One frame of silence.
pub fn silent_frame() -> Vec<u8> {
    pack(&[
        (0, 3),   // id_syn_ele: ID_SCE
        (0, 4),   // element_instance_tag
        (160, 8), // global_gain (no spectral data uses it)
        (0, 1),   // ics_reserved_bit
        (0, 2),   // window_sequence: ONLY_LONG_SEQUENCE
        (1, 1),   // window_shape: KBD
        (0, 6),   // max_sfb: no scale factor band
        (0, 1),   // predictor_data_present
        // section_data() and scale_factor_data() are empty with max_sfb 0.
        (0, 1), // pulse_data_present
        (0, 1), // tns_data_present
        (0, 1), // gain_control_data_present
        // spectral_data() is empty.
        (7, 3), // id_syn_ele: ID_END
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_audio_specific_config_is_aac_lc_48_khz_mono() {
        // 00010 0011 0001 0 0 0
        assert_eq!(audio_specific_config(), [0x11, 0x88]);
    }

    #[test]
    fn the_silent_frame_has_the_hand_derived_bytes() {
        // 000 0000 10100000 0 00 1 000000 0 0 0 0 111: exactly 32 bits.
        assert_eq!(silent_frame(), [0x01, 0x40, 0x20, 0x07]);
    }

    #[test]
    fn fields_are_packed_most_significant_bit_first() {
        assert_eq!(pack(&[(1, 1)]), [0x80]);
        assert_eq!(pack(&[(0b101, 3), (0xFF, 8)]), [0xBF, 0xE0]);
        assert_eq!(pack(&[]), [0_u8; 0]);
    }
}
