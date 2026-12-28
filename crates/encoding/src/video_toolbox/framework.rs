//! The few Core Foundation and VideoToolbox calls the sessions share
//! (macOS, ADR-0386).

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::CStr;
use std::ptr::NonNull;

use objc2_core_foundation::{CFBoolean, CFDictionary, CFRetained, CFString, CFType, ConcreteType};
use objc2_core_media::{kCMVideoCodecType_H264, kCMVideoCodecType_HEVC, CMVideoCodecType};
use objc2_video_toolbox::{
    kVTPropertyNotSupportedErr, kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder,
    kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder,
};
use openrecord_application::ports::encoding::{BackendId, EncoderError, VideoCodec};

/// A Core Foundation dictionary with string keys.
pub type Properties = CFDictionary<CFString, CFType>;

/// `status` of `context` on `backend`, as an error.
pub fn backend_error(backend: &str, context: &str, status: i32) -> EncoderError {
    EncoderError::BackendError {
        backend: BackendId::new(backend),
        message: format!("{context}: {}", status_text(status)),
    }
}

/// `status` with the name of the codes this backend meets.
pub fn status_text(status: i32) -> String {
    let name = match status {
        code if code == kVTPropertyNotSupportedErr => "not supported by this encoder",
        -12_902 => "bad parameter",
        -12_903 => "the session is no longer valid",
        -12_908 => "no such encoder on this Mac",
        -12_909 => "bad data",
        -12_911 | -12_912 => "the encoder does not work now",
        -12_915 => "the encoder is not available now",
        _ => return format!("VideoToolbox error {status}"),
    };
    format!("{name} (VideoToolbox error {status})")
}

/// The Core Media type of `codec`, when this backend encodes it.
pub const fn codec_type(codec: VideoCodec) -> Option<CMVideoCodecType> {
    match codec {
        VideoCodec::H264 => Some(kCMVideoCodecType_H264),
        VideoCodec::Hevc => Some(kCMVideoCodecType_HEVC),
        _ => None,
    }
}

/// A string constant of VideoToolbox that macOS 11, the oldest system the
/// program starts on, may not have: a link to it would keep the program
/// from starting there, so it is looked up. `None` where it is missing.
fn newer_constant(name: &CStr) -> Option<&'static CFString> {
    // SAFETY: a NUL-terminated name, looked up among the loaded images,
    // VideoToolbox included since this module links it.
    let symbol = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    let symbol = NonNull::new(symbol.cast::<Option<&'static CFString>>())?;
    // SAFETY: the callers name `const CFStringRef` constants, whose symbol
    // is the address of a pointer to an immortal string (or null).
    unsafe { *symbol.as_ptr() }
}

/// The encoder specification: the hardware encoder and no other, or the
/// software one and no other.
pub fn specification(hardware: bool) -> CFRetained<Properties> {
    // SAFETY: reads of constants the framework defines since macOS 10.9.
    let (key, value) = unsafe {
        if hardware {
            (
                kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder,
                true,
            )
        } else {
            (
                kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder,
                false,
            )
        }
    };
    let value: &CFType = CFBoolean::new(value);
    CFDictionary::from_slices(&[key], &[value])
}

/// The value of `key` in `dictionary` when it is a `T`.
pub fn value<T: ConcreteType>(dictionary: &Properties, key: &CFString) -> Option<CFRetained<T>> {
    dictionary.get(key)?.downcast::<T>().ok()
}

/// Take over an object a "Copy" or "Create" function returned.
///
/// # Safety
///
/// `raw` is null, or holds one reference that nothing else releases, to an
/// object of type `T`.
pub unsafe fn created<T: objc2_core_foundation::Type>(raw: *const T) -> Option<CFRetained<T>> {
    let raw = NonNull::new(raw.cast_mut())?;
    // SAFETY: the caller's contract.
    Some(unsafe { CFRetained::from_raw(raw) })
}

/// `kVTCompressionPropertyKey_ConstantBitRate`, of macOS 13.
pub fn constant_bitrate_key() -> Option<&'static CFString> {
    newer_constant(c"kVTCompressionPropertyKey_ConstantBitRate")
}

/// `kVTCompressionPropertyKey_MinAllowedFrameQP` and
/// `kVTCompressionPropertyKey_MaxAllowedFrameQP`, of macOS 13 and 12.
pub fn frame_qp_keys() -> Option<(&'static CFString, &'static CFString)> {
    Some((
        newer_constant(c"kVTCompressionPropertyKey_MinAllowedFrameQP")?,
        newer_constant(c"kVTCompressionPropertyKey_MaxAllowedFrameQP")?,
    ))
}

/// `kVTCompressionPropertyKey_PrioritizeEncodingSpeedOverQuality`, of
/// macOS 11.
pub fn speed_key() -> Option<&'static CFString> {
    newer_constant(c"kVTCompressionPropertyKey_PrioritizeEncodingSpeedOverQuality")
}
