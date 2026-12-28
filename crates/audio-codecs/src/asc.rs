//! AAC `AudioSpecificConfig` (ISO/IEC 14496-3 §1.6.2.1) and the ways
//! Media Foundation and AudioToolbox carry it.
//!
//! AudioToolbox calls it the magic cookie, and puts it in an elementary
//! stream descriptor (ISO/IEC 14496-1 §7.2.6.5), the content of the `esds`
//! box of an MP4 file.
//!
//! Media Foundation stores the configuration of an AAC stream in
//! `MF_MT_USER_DATA` as the part of `HEAACWAVEINFO` that follows its
//! `WAVEFORMATEX` (12 bytes: payload type, profile and level, structure
//! type, two reserved fields) and then the `AudioSpecificConfig`:
//! <https://learn.microsoft.com/en-us/windows/win32/medfound/aac-encoder>
//! and <https://learn.microsoft.com/en-us/windows/win32/medfound/aac-decoder>.

use std::fmt;

/// Bytes of `HEAACWAVEINFO` that precede the `AudioSpecificConfig` in
/// `MF_MT_USER_DATA`.
pub const HEAACWAVEINFO_TAIL: usize = 12;

/// Audio object type of AAC-LC.
pub const AAC_LC: u8 = 2;

/// Sampling frequencies by `samplingFrequencyIndex`.
const RATES: [u32; 13] = [
    96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000,
    7_350,
];

/// A malformed configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AscError(&'static str);

impl fmt::Display for AscError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for AscError {}

/// The fields of an `AudioSpecificConfig` this project reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioSpecificConfig {
    /// Audio object type: 2 for AAC-LC.
    pub object_type: u8,
    /// Sampling frequency in hertz.
    pub sample_rate: u32,
    /// `channelConfiguration`: 1 mono, 2 stereo, 6 for 5.1, 7 for 7.1.
    pub channel_configuration: u8,
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn read(&mut self, count: usize) -> Result<u32, AscError> {
        let mut value = 0_u32;
        for _ in 0..count {
            let byte = self
                .data
                .get(self.at / 8)
                .ok_or(AscError("AudioSpecificConfig is truncated"))?;
            value = (value << 1) | u32::from((byte >> (7 - self.at % 8)) & 1);
            self.at += 1;
        }
        Ok(value)
    }
}

/// Read the object type, sampling frequency and channel configuration.
pub fn parse(asc: &[u8]) -> Result<AudioSpecificConfig, AscError> {
    let mut bits = Bits { data: asc, at: 0 };
    let mut object_type = bits.read(5)?;
    if object_type == 31 {
        object_type = 32 + bits.read(6)?;
    }
    let index = bits.read(4)?;
    let sample_rate = if index == 0x0F {
        bits.read(24)?
    } else {
        *RATES
            .get(index as usize)
            .ok_or(AscError("reserved sampling frequency index"))?
    };
    let channel_configuration = u8::try_from(bits.read(4)?).unwrap_or(0);
    Ok(AudioSpecificConfig {
        object_type: u8::try_from(object_type).unwrap_or(u8::MAX),
        sample_rate,
        channel_configuration,
    })
}

/// `channelConfiguration` for a channel count with a standard layout.
#[must_use]
pub fn channel_configuration(channels: u8) -> Option<u8> {
    match channels {
        1 => Some(1),
        2 => Some(2),
        6 => Some(6),
        8 => Some(7),
        _ => None,
    }
}

/// The two-byte AAC-LC `AudioSpecificConfig` of a standard rate and
/// layout.
#[must_use]
pub fn aac_lc(sample_rate: u32, channels: u8) -> Option<[u8; 2]> {
    let index = u16::try_from(RATES.iter().position(|&rate| rate == sample_rate)?).ok()?;
    let channels = u16::from(channel_configuration(channels)?);
    let packed = (u16::from(AAC_LC) << 11) | (index << 7) | (channels << 3);
    Some(packed.to_be_bytes())
}

/// The `AudioSpecificConfig` inside a Media Foundation `MF_MT_USER_DATA`.
pub fn from_user_data(user_data: &[u8]) -> Result<&[u8], AscError> {
    match user_data.get(HEAACWAVEINFO_TAIL..) {
        Some(asc) if !asc.is_empty() => Ok(asc),
        _ => Err(AscError("MF_MT_USER_DATA holds no AudioSpecificConfig")),
    }
}

/// `MF_MT_USER_DATA` for raw AAC (payload type 0) with `asc`.
#[must_use]
pub fn user_data(asc: &[u8], profile_level: u8) -> Vec<u8> {
    let mut out = vec![0; HEAACWAVEINFO_TAIL];
    // wPayloadType = 0 (raw), wAudioProfileLevelIndication, then
    // wStructType, wReserved1 and dwReserved2, all 0. Little-endian.
    out[2] = profile_level;
    out.extend_from_slice(asc);
    out
}

/// Tags of ISO/IEC 14496-1: `ES_Descriptor`, `DecoderConfigDescriptor`,
/// `DecoderSpecificInfo` and `SLConfigDescriptor`.
const ES: u8 = 3;
const DECODER_CONFIG: u8 = 4;
const DECODER_SPECIFIC: u8 = 5;
const SL_CONFIG: u8 = 6;

/// The content of the descriptor `tag` that `data` starts with.
fn descriptor(data: &[u8], tag: u8) -> Option<&[u8]> {
    let (&first, mut rest) = data.split_first()?;
    if first != tag {
        return None;
    }
    let mut len = 0_usize;
    for _ in 0..4 {
        let (&byte, after) = rest.split_first()?;
        rest = after;
        len = (len << 7) | usize::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            break;
        }
    }
    rest.get(..len)
}

/// The `AudioSpecificConfig` inside an AudioToolbox magic cookie: that of
/// its elementary stream descriptor, or the cookie itself when it is no
/// descriptor.
pub fn from_cookie(cookie: &[u8]) -> Result<&[u8], AscError> {
    let error = AscError("the magic cookie holds no AudioSpecificConfig");
    let found = if cookie.first() == Some(&ES) {
        let inside = descriptor(cookie, ES).ok_or(error)?;
        // ES_ID, then flags that announce up to three optional fields.
        let flags = *inside.get(2).ok_or(error)?;
        let mut at = 3;
        if flags & 0x80 != 0 {
            at += 2;
        }
        if flags & 0x40 != 0 {
            at += 1 + usize::from(*inside.get(at).ok_or(error)?);
        }
        if flags & 0x20 != 0 {
            at += 2;
        }
        let config = inside
            .get(at..)
            .and_then(|rest| descriptor(rest, DECODER_CONFIG))
            .ok_or(error)?;
        config
            .get(13..)
            .and_then(|rest| descriptor(rest, DECODER_SPECIFIC))
            .ok_or(error)?
    } else {
        cookie
    };
    parse(found).map(|_| found)
}

/// The magic cookie AudioToolbox decodes a stream with, for `asc`; `None`
/// when it is longer than any real one.
#[must_use]
pub fn cookie(asc: &[u8]) -> Option<Vec<u8>> {
    let len = u8::try_from(asc.len()).ok().filter(|&len| len <= 64)?;
    let mut out = vec![ES, 3 + 2 + 13 + 2 + len + 3, 0, 0, 0];
    out.extend([DECODER_CONFIG, 13 + 2 + len]);
    // MPEG-4 audio, an audio stream, and no buffer size or bitrate said.
    out.extend([0x40, 0x15]);
    out.extend([0; 11]);
    out.extend([DECODER_SPECIFIC, len]);
    out.extend(asc);
    out.extend([SL_CONFIG, 1, 2]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magic_cookies_wrap_the_config() {
        let made = cookie(&[0x11, 0x90]).unwrap();
        assert_eq!(usize::from(made[1]) + 2, made.len());
        assert_eq!(from_cookie(&made).unwrap(), [0x11, 0x90]);
        // Four-byte lengths, as encoders write them, and optional fields.
        let long = [
            0x03, 0x80, 0x80, 0x80, 0x24, 0, 0, 0xA0, 1, 2, 3, 4, 0x04, 0x80, 0x80, 0x80, 0x14,
            0x40, 0x15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x05, 0x80, 0x80, 0x80, 0x02, 0x11, 0xB0,
            0x06, 0x80, 0x80, 0x80, 0x01, 0x02,
        ];
        assert_eq!(from_cookie(&long[..41]).unwrap(), [0x11, 0xB0]);
        assert_eq!(from_cookie(&[0x12, 0x10]).unwrap(), [0x12, 0x10], "bare");
        assert!(from_cookie(&long[..20]).is_err());
        assert!(from_cookie(&[]).is_err());
        assert!(cookie(&[0; 65]).is_none());
    }

    #[test]
    fn standard_configurations_round_trip() {
        // Published examples: 48 kHz stereo is 0x11 0x90, 48 kHz 5.1 is
        // 0x11 0xB0 (the Media Foundation AAC decoder page).
        assert_eq!(aac_lc(48_000, 2), Some([0x11, 0x90]));
        assert_eq!(aac_lc(48_000, 6), Some([0x11, 0xB0]));
        assert_eq!(aac_lc(44_100, 1), Some([0x12, 0x08]));
        assert_eq!(aac_lc(48_000, 3), None);
        assert_eq!(aac_lc(47_999, 2), None);
        for (rate, channels) in [(48_000, 1), (48_000, 2), (44_100, 6), (48_000, 8)] {
            let parsed = parse(&aac_lc(rate, channels).unwrap()).unwrap();
            assert_eq!(parsed.object_type, AAC_LC);
            assert_eq!(parsed.sample_rate, rate);
            assert_eq!(
                parsed.channel_configuration,
                channel_configuration(channels).unwrap()
            );
        }
    }

    #[test]
    fn escapes_and_truncation_are_handled() {
        // Object type 31 + 6 bits (escape to 32 + 1 = 33), explicit rate
        // 0x00BB80 (48000), channel configuration 2.
        let mut bits = 0_u64;
        let mut len = 0;
        for (value, width) in [(31, 5), (1, 6), (0x0F, 4), (48_000, 24), (2, 4)] {
            bits = (bits << width) | value;
            len += width;
        }
        bits <<= 48 - len;
        let bytes = &bits.to_be_bytes()[2..];
        let parsed = parse(bytes).unwrap();
        assert_eq!(
            parsed,
            AudioSpecificConfig {
                object_type: 33,
                sample_rate: 48_000,
                channel_configuration: 2
            }
        );
        assert!(parse(&[0x11]).is_err());
        assert!(parse(&[0x17, 0x80]).is_err(), "index 15 needs 24 more bits");
    }

    #[test]
    fn media_foundation_user_data_wraps_the_config() {
        let data = user_data(&[0x11, 0xB0], 0x2A);
        assert_eq!(
            data,
            [0, 0, 0x2A, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x11, 0xB0],
            "the example of the Media Foundation AAC decoder page"
        );
        assert_eq!(from_user_data(&data).unwrap(), &[0x11, 0xB0]);
        assert!(from_user_data(&data[..12]).is_err());
    }
}
