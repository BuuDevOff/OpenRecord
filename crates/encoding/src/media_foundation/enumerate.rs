//! The encoder MFTs the system registers (Windows), listed with
//! `MFTEnumEx` and described from their activation objects' attributes.
//! Listing activates nothing: no MFT is loaded or opened here.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use openrecord_application::ports::encoding::VideoCodec;
use windows::core::{GUID, HRESULT, PWSTR};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, MFCreateAttributes, MFMediaType_Video, MFTEnum2, MFTEnumEx,
    MFT_ENUM_HARDWARE_VENDOR_ID_Attribute, MFT_FRIENDLY_NAME_Attribute,
    MFT_TRANSFORM_CLSID_Attribute, MFVideoFormat_H264, MFVideoFormat_HEVC, MFVideoFormat_NV12,
    MFVideoFormat_VP80, MFVideoFormat_VP90, MF_TRANSFORM_FLAGS_Attribute,
    MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_ADAPTER_LUID, MFT_ENUM_FLAG_ASYNCMFT,
    MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_LOCALMFT, MFT_ENUM_FLAG_SORTANDFILTER,
    MFT_ENUM_FLAG_SYNCMFT, MFT_REGISTER_TYPE_INFO,
};
use windows::Win32::System::Com::CoTaskMemFree;

use super::choice::{parse_vendor_id, MftEntry};

/// One listed MFT and the activation object that creates it.
pub struct Listed {
    /// What its attributes say.
    pub entry: MftEntry,
    /// Its activation object.
    pub activate: IMFActivate,
}

impl std::fmt::Debug for Listed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Listed")
            .field("entry", &self.entry)
            .finish_non_exhaustive()
    }
}

/// The output subtype of `codec`, for the codecs Media Foundation encodes
/// here.
#[must_use]
pub fn subtype(codec: VideoCodec) -> Option<GUID> {
    match codec {
        VideoCodec::H264 => Some(MFVideoFormat_H264),
        VideoCodec::Hevc => Some(MFVideoFormat_HEVC),
        VideoCodec::Vp8 => Some(MFVideoFormat_VP80),
        VideoCodec::Vp9 => Some(MFVideoFormat_VP90),
        VideoCodec::Av1 => None,
    }
}

/// Every encoder MFT, hardware and software, that turns NV12 into
/// `codec`, by merit. Needs the MTA and a started Media Foundation.
pub fn list(codec: VideoCodec) -> windows::core::Result<Vec<Listed>> {
    let flags = MFT_ENUM_FLAG_SYNCMFT
        | MFT_ENUM_FLAG_ASYNCMFT
        | MFT_ENUM_FLAG_HARDWARE
        | MFT_ENUM_FLAG_LOCALMFT
        | MFT_ENUM_FLAG_SORTANDFILTER;
    enumerate(codec, |input, output, array, count| {
        // SAFETY: the type descriptions live across the call; the array
        // and the count are out-parameters of [`enumerate`].
        unsafe {
            MFTEnumEx(
                MFT_CATEGORY_VIDEO_ENCODER,
                flags,
                Some(input),
                Some(output),
                array,
                count,
            )
        }
    })
}

/// `DXGI_ERROR_NOT_FOUND`: no adapter has the identifier asked for.
const NO_ADAPTER: HRESULT = HRESULT(0x887A_0002_u32.cast_signed());

/// The hardware encoder MFTs of the adapter `luid` that turn NV12 into
/// `codec`, by merit: two adapters of one vendor are told apart
/// (`MFT_ENUM_ADAPTER_LUID`, Windows 10 1703). None when the adapter is
/// gone. Needs the MTA and a started Media Foundation; activates nothing.
pub fn list_on_adapter(codec: VideoCodec, luid: i64) -> windows::core::Result<Vec<Listed>> {
    let mut adapter = None;
    // SAFETY: a factory call with an out-parameter owned here, then a
    // copy of the eight bytes of the identifier (a `LUID` is its low part
    // then its high part, the bytes of a little-endian 64-bit number).
    let adapter: IMFAttributes = unsafe {
        MFCreateAttributes(&raw mut adapter, 1)?;
        let adapter: IMFAttributes = adapter.ok_or_else(windows::core::Error::empty)?;
        adapter.SetBlob(&MFT_ENUM_ADAPTER_LUID, &luid.to_le_bytes())?;
        adapter
    };
    let listed = enumerate(codec, |input, output, array, count| {
        // SAFETY: as in [`list`], with a live attribute store.
        unsafe {
            MFTEnum2(
                MFT_CATEGORY_VIDEO_ENCODER,
                MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
                Some(input),
                Some(output),
                &adapter,
                array,
                count,
            )
        }
    });
    let mut listed = match listed {
        Err(error) if error.code() == NO_ADAPTER => return Ok(Vec::new()),
        listed => listed?,
    };
    listed.retain(|item| item.entry.hardware);
    Ok(listed)
}

/// What `call`, one of Media Foundation's enumerations, lists for NV12
/// into `codec`.
fn enumerate(
    codec: VideoCodec,
    call: impl FnOnce(
        *const MFT_REGISTER_TYPE_INFO,
        *const MFT_REGISTER_TYPE_INFO,
        *mut *mut Option<IMFActivate>,
        *mut u32,
    ) -> windows::core::Result<()>,
) -> windows::core::Result<Vec<Listed>> {
    let Some(output) = subtype(codec) else {
        return Ok(Vec::new());
    };
    let input_type = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_NV12,
    };
    let output_type = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: output,
    };
    let mut array: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count = 0_u32;
    // On success the function hands over an array of `count` activation
    // objects, taken apart and freed below.
    call(
        &raw const input_type,
        &raw const output_type,
        &raw mut array,
        &raw mut count,
    )?;
    let mut listed = Vec::new();
    if array.is_null() {
        return Ok(listed);
    }
    for index in 0..count as usize {
        // SAFETY: `index < count`, each element read once and moved out,
        // so every reference is released exactly once.
        let activate = unsafe { std::ptr::read(array.add(index)) };
        if let Some(activate) = activate {
            listed.push(Listed {
                entry: describe(codec, &activate),
                activate,
            });
        }
    }
    // SAFETY: the array the function allocated with the COM allocator,
    // its elements already moved out.
    unsafe { CoTaskMemFree(Some(array.cast_const().cast())) };
    Ok(listed)
}

fn describe(codec: VideoCodec, activate: &IMFActivate) -> MftEntry {
    // SAFETY: attribute reads on a live activation object, with GUID
    // pointers to constants.
    let (clsid, flags) = unsafe {
        (
            activate
                .GetGUID(&MFT_TRANSFORM_CLSID_Attribute)
                .map_or(0, |guid| guid.to_u128()),
            activate
                .GetUINT32(&MF_TRANSFORM_FLAGS_Attribute)
                .unwrap_or(0),
        )
    };
    let hardware = flags & bits(MFT_ENUM_FLAG_HARDWARE.0) != 0;
    MftEntry {
        codec,
        clsid,
        name: string(activate, &MFT_FRIENDLY_NAME_Attribute).unwrap_or_default(),
        hardware,
        asynchronous: hardware || flags & bits(MFT_ENUM_FLAG_ASYNCMFT.0) != 0,
        vendor_id: string(activate, &MFT_ENUM_HARDWARE_VENDOR_ID_Attribute)
            .as_deref()
            .and_then(parse_vendor_id),
    }
}

fn bits(flag: i32) -> u32 {
    u32::try_from(flag).unwrap_or(0)
}

/// A string attribute, `None` when absent.
fn string(activate: &IMFActivate, key: &GUID) -> Option<String> {
    let mut value = PWSTR::null();
    let mut len = 0_u32;
    // SAFETY: on success the attribute store allocates a NUL-terminated
    // copy with the COM allocator; it is read, then freed once.
    unsafe {
        activate
            .GetAllocatedString(key, &raw mut value, &raw mut len)
            .ok()?;
        let text = value.to_string().ok();
        CoTaskMemFree(Some(value.0.cast_const().cast()));
        text
    }
}
