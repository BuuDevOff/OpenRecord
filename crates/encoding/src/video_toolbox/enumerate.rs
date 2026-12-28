//! The encoders VideoToolbox lists, and what each can be told (macOS,
//! ADR-0386).

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ptr::NonNull;

use objc2_core_foundation::{CFArray, CFBoolean, CFNumber, CFRetained, CFString};
use objc2_video_toolbox::{
    kVTCompressionPropertyKey_AverageBitRate, kVTCompressionPropertyKey_DataRateLimits,
    kVTCompressionPropertyKey_Quality, kVTVideoEncoderList_CodecType,
    kVTVideoEncoderList_DisplayName, kVTVideoEncoderList_IsHardwareAccelerated,
    VTCopySupportedPropertyDictionaryForEncoder, VTCopyVideoEncoderList,
};
use openrecord_application::ports::encoding::VideoCodec;

use super::choice::{VtEntry, VtRates, VT_CODECS};
use super::framework::{
    codec_type, constant_bitrate_key, created, frame_qp_keys, specification, value, Properties,
};

/// The picture size an encoder is asked about.
const ASKED: (i32, i32) = (1920, 1080);

/// Every H.264 and HEVC encoder of this Mac, one of each codec and kind.
///
/// # Errors
///
/// VideoToolbox's status.
pub fn list() -> Result<Vec<VtEntry>, i32> {
    let mut raw = std::ptr::null();
    // SAFETY: no options; the list is written on success.
    let status = unsafe { VTCopyVideoEncoderList(None, NonNull::from(&mut raw)) };
    if status != 0 {
        return Err(status);
    }
    // SAFETY: the function returned a list this call owns.
    let Some(encoders) = (unsafe { created(raw) }) else {
        return Ok(Vec::new());
    };
    // SAFETY: VideoToolbox documents an array of dictionaries whose keys
    // are its string constants.
    let encoders = unsafe { CFRetained::cast_unchecked::<CFArray<Properties>>(encoders) };
    let mut entries: Vec<VtEntry> = Vec::new();
    for encoder in encoders.iter() {
        let Some((codec, name, hardware)) = described(&encoder) else {
            continue;
        };
        let known = entries
            .iter()
            .any(|entry| entry.codec == codec && entry.hardware == hardware);
        if !known {
            entries.push(VtEntry {
                codec,
                name,
                hardware,
                rates: rates(codec, hardware),
            });
        }
    }
    Ok(entries)
}

/// The codec, name and kind of a listed encoder, for the codecs this
/// backend knows.
fn described(encoder: &Properties) -> Option<(VideoCodec, String, bool)> {
    // SAFETY: reads of constants VideoToolbox defines since macOS 10.8.
    let (codec_key, name_key, hardware_key) = unsafe {
        (
            kVTVideoEncoderList_CodecType,
            kVTVideoEncoderList_DisplayName,
            kVTVideoEncoderList_IsHardwareAccelerated,
        )
    };
    let kind = value::<CFNumber>(encoder, codec_key)?.as_i64()?;
    let codec = VT_CODECS
        .into_iter()
        .find(|&codec| codec_type(codec).is_some_and(|kept| i64::from(kept) == kind))?;
    let name = value::<CFString>(encoder, name_key)
        .map_or_else(|| "encoder".to_owned(), |name| name.to_string());
    let hardware =
        value::<CFBoolean>(encoder, hardware_key).is_some_and(|hardware| hardware.as_bool());
    Some((codec, name, hardware))
}

/// The rate properties the encoder of `codec` supports.
fn rates(codec: VideoCodec, hardware: bool) -> VtRates {
    let Some(kind) = codec_type(codec) else {
        return VtRates::default();
    };
    let mut raw = std::ptr::null();
    // SAFETY: the specification has string keys and booleans, as its keys
    // ask for; the dictionary is written on success.
    let status = unsafe {
        VTCopySupportedPropertyDictionaryForEncoder(
            ASKED.0,
            ASKED.1,
            kind,
            Some(specification(hardware).as_opaque()),
            std::ptr::null_mut(),
            &raw mut raw,
        )
    };
    // SAFETY: null, or a dictionary this call owns.
    let supported = unsafe { created(raw) };
    let Some(supported) = supported.filter(|_| status == 0) else {
        return VtRates::default();
    };
    // SAFETY: VideoToolbox documents a dictionary keyed by the names of
    // the properties.
    let supported = unsafe { CFRetained::cast_unchecked::<Properties>(supported) };
    let has = |key: &CFString| supported.contains_key(key);
    // SAFETY: reads of constants VideoToolbox defines since macOS 10.9.
    let (average, limits, quality) = unsafe {
        (
            kVTCompressionPropertyKey_AverageBitRate,
            kVTCompressionPropertyKey_DataRateLimits,
            kVTCompressionPropertyKey_Quality,
        )
    };
    VtRates {
        bitrate: has(average) && has(limits),
        constant_bitrate: constant_bitrate_key().is_some_and(has),
        quality: has(quality),
        frame_qp: frame_qp_keys().is_some_and(|(least, most)| has(least) && has(most)),
    }
}
