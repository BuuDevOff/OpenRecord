//! Decode a video file with Media Foundation's source reader, through the
//! decoders installed on this Windows machine (ADR-0018).

use std::path::Path;

use windows::core::HSTRING;
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFSample, IMFSourceReader, MFCreateMediaType, MFCreateSourceReaderFromURL,
    MFMediaType_Video, MFShutdown, MFStartup, MFVideoFormat_NV12, MFSTARTUP_FULL, MF_MT_FRAME_SIZE,
    MF_MT_MAJOR_TYPE, MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_SUBTYPE,
    MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED, MF_SOURCE_READERF_ENDOFSTREAM,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

/// One decoded picture.
#[derive(Debug, Clone)]
pub struct Picture {
    /// Presentation time, 100 ns units.
    pub time_100ns: i64,
    /// The luma plane of the display area, `width` bytes per row.
    pub luma: Vec<u8>,
}

/// Every picture of a file's first video stream.
#[derive(Debug, Clone)]
pub struct Decoded {
    /// Display width.
    pub width: u32,
    /// Display height.
    pub height: u32,
    /// Pictures in presentation order.
    pub pictures: Vec<Picture>,
}

impl Decoded {
    /// Row `y` of the luma plane of picture `index`.
    pub fn luma_row(&self, index: usize, y: u32) -> &[u8] {
        let width = self.width as usize;
        let start = y as usize * width;
        &self.pictures[index].luma[start..start + width]
    }
}

/// Coded size, display area and row pitch of the decoder's NV12 output.
#[derive(Debug, Clone, Copy)]
struct Geometry {
    coded: (u32, u32),
    offset: (u32, u32),
    display: (u32, u32),
}

fn hr(call: &str) -> impl FnOnce(windows::core::Error) -> String + '_ {
    move |error| format!("{call}: {error}")
}

fn geometry(reader: &IMFSourceReader, stream: u32) -> Result<Geometry, String> {
    // SAFETY: the reader is live and the stream index names its first video
    // stream.
    let media_type =
        unsafe { reader.GetCurrentMediaType(stream) }.map_err(hr("GetCurrentMediaType"))?;
    // SAFETY: MF_MT_FRAME_SIZE is a UINT64 attribute of video media types.
    let size =
        unsafe { media_type.GetUINT64(&MF_MT_FRAME_SIZE) }.map_err(hr("MF_MT_FRAME_SIZE"))?;
    let coded = (
        u32::try_from(size >> 32).unwrap_or(0),
        u32::try_from(size & 0xFFFF_FFFF).unwrap_or(0),
    );
    let mut area = [0_u8; 16];
    // SAFETY: MF_MT_MINIMUM_DISPLAY_APERTURE is an MFVideoArea blob of 16
    // bytes; `area` has room for it.
    let aperture = unsafe { media_type.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None) };
    let (offset, display) = if aperture.is_ok() {
        // MFVideoArea: OffsetX {fract u16, value i16}, OffsetY, SIZE {cx, cy}.
        let field =
            |at: usize| i32::from_le_bytes([area[at], area[at + 1], area[at + 2], area[at + 3]]);
        let value = |at: usize| i16::from_le_bytes([area[at + 2], area[at + 3]]);
        (
            (
                u32::try_from(value(0)).unwrap_or(0),
                u32::try_from(value(4)).unwrap_or(0),
            ),
            (
                u32::try_from(field(8)).unwrap_or(0),
                u32::try_from(field(12)).unwrap_or(0),
            ),
        )
    } else {
        ((0, 0), coded)
    };
    Ok(Geometry {
        coded,
        offset,
        display,
    })
}

fn luma(sample: &IMFSample, geometry: Geometry) -> Result<Vec<u8>, String> {
    // SAFETY: a live sample from the reader.
    let buffer =
        unsafe { sample.ConvertToContiguousBuffer() }.map_err(hr("ConvertToContiguousBuffer"))?;
    let mut data = std::ptr::null_mut();
    let mut length = 0_u32;
    // SAFETY: valid out-parameters; the buffer stays locked until Unlock
    // below.
    unsafe { buffer.Lock(&raw mut data, None, Some(&raw mut length)) }.map_err(hr("Lock"))?;
    // SAFETY: a locked buffer exposes `length` bytes at `data` until Unlock.
    let bytes = unsafe { std::slice::from_raw_parts(data, length as usize) };
    let (coded_width, coded_height) = geometry.coded;
    let rows = coded_height as usize * 3 / 2;
    let pitch = if rows > 0 && bytes.len() % rows == 0 {
        bytes.len() / rows
    } else {
        coded_width as usize
    };
    let (x, y) = (geometry.offset.0 as usize, geometry.offset.1 as usize);
    let (width, height) = (geometry.display.0 as usize, geometry.display.1 as usize);
    let mut out = Vec::with_capacity(width * height);
    let mut short = false;
    for row in y..y + height {
        let start = row * pitch + x;
        match bytes.get(start..start + width) {
            Some(line) => out.extend_from_slice(line),
            None => short = true,
        }
    }
    // SAFETY: balances the Lock above.
    unsafe { buffer.Unlock() }.map_err(hr("Unlock"))?;
    if short {
        return Err(format!(
            "a {}-byte NV12 buffer is too small for {width}x{height} at pitch {pitch}",
            bytes.len()
        ));
    }
    Ok(out)
}

fn read_all(path: &Path) -> Result<Decoded, String> {
    let url = HSTRING::from(path.as_os_str());
    // SAFETY: `url` is a NUL-terminated path; no attributes.
    let reader = unsafe { MFCreateSourceReaderFromURL(&url, None::<&IMFAttributes>) }
        .map_err(hr("MFCreateSourceReaderFromURL"))?;
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned();
    // SAFETY: plain media type creation and attribute writes.
    let wanted = unsafe { MFCreateMediaType() }.map_err(hr("MFCreateMediaType"))?;
    // SAFETY: GUID attributes of a media type this thread owns.
    unsafe {
        wanted
            .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .map_err(hr("SetGUID"))?;
        wanted
            .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)
            .map_err(hr("SetGUID"))?;
    }
    // SAFETY: the reader is live; NV12 output of its first video stream.
    unsafe { reader.SetCurrentMediaType(stream, None, &wanted) }
        .map_err(hr("SetCurrentMediaType(NV12)"))?;
    let mut current = geometry(&reader, stream)?;
    let mut pictures = Vec::new();
    loop {
        let mut flags = 0_u32;
        let mut time = 0_i64;
        let mut sample: Option<IMFSample> = None;
        // SAFETY: valid out-parameters; synchronous mode (no callback).
        unsafe {
            reader.ReadSample(
                stream,
                0,
                None,
                Some(&raw mut flags),
                Some(&raw mut time),
                Some(&raw mut sample),
            )
        }
        .map_err(hr("ReadSample"))?;
        if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0.cast_unsigned() != 0 {
            current = geometry(&reader, stream)?;
        }
        if let Some(sample) = sample {
            pictures.push(Picture {
                time_100ns: time,
                luma: luma(&sample, current)?,
            });
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0.cast_unsigned() != 0 {
            break;
        }
    }
    Ok(Decoded {
        width: current.display.0,
        height: current.display.1,
        pictures,
    })
}

/// Decode every picture of `path` to NV12 and keep its luma.
pub fn decode(path: &Path) -> Result<Decoded, String> {
    // SAFETY: COM initialization for this thread, balanced below.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .map_err(hr("CoInitializeEx"))?;
    // SAFETY: Media Foundation start-up, balanced by MFShutdown below.
    let started = unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.map_err(hr("MFStartup"));
    let result = started.and_then(|()| read_all(path));
    // SAFETY: balances MFStartup (harmless if it failed) and
    // CoInitializeEx.
    unsafe {
        let _ = MFShutdown();
        CoUninitialize();
    }
    result
}
