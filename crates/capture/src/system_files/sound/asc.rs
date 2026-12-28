//! The `AudioSpecificConfig` of AAC-LC tracks whose container gives none
//! (ISO/IEC 14496-3 1.6.2.1).

use super::super::containers::AdtsHeader;

/// The configuration of a track of object type `object`.
fn config(object: u8, rate_index: u8, channels: u8) -> Vec<u8> {
    vec![
        object << 3 | rate_index >> 1,
        (rate_index & 1) << 7 | channels << 3,
    ]
}

/// The one an ADTS header stands for.
pub(crate) fn of_header(header: &AdtsHeader) -> Vec<u8> {
    config(header.object, header.rate_index, header.channels)
}

/// The one of an AAC-LC track of `channels` channels at `rate`; `None`
/// when no such track is.
pub(crate) fn low_complexity(rate: u32, channels: u16) -> Option<Vec<u8>> {
    let index = AdtsHeader::RATES.iter().position(|&known| known == rate)?;
    let channels = match channels {
        1..=6 => u8::try_from(channels).ok()?,
        8 => 7,
        _ => return None,
    };
    Some(config(2, u8::try_from(index).ok()?, channels))
}

#[cfg(test)]
mod tests {
    use super::low_complexity;

    #[test]
    fn stereo_at_48_khz_is_the_usual_two_bytes() {
        assert_eq!(low_complexity(48_000, 2).unwrap(), [0x11, 0x90]);
        assert_eq!(low_complexity(44_100, 2).unwrap(), [0x12, 0x10]);
        assert_eq!(low_complexity(47_000, 2), None);
    }
}
