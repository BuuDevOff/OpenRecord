//! Video files read through Media Foundation's source reader, for video
//! file sources (ADR-0193).
//!
//! The source reader opens MP4, MOV, Matroska and the other containers
//! Windows knows, and decodes the first video track with the decoders
//! installed on the system: H.264 and HEVC, AV1 and VP9 when their
//! extensions are installed. Only the video track is read; pictures are
//! asked for as NV12 and converted to BGRA here (`yuv`), or as
//! RGB32 from the reader's own converter when the decoder gives no NV12.
//! A track that says it is HDR (PQ or HLG) is asked for as P010 and tone
//! mapped to SDR here (`ten_bit`, ADR-0303). A file the system cannot decode is refused with a
//! sentence that names the format, never the path.
//!
//! The reader is created and read on the thread that calls
//! [`VideoFileReader::open`], which joins the process's multithreaded
//! COM apartment and starts Media Foundation for as long as the stream
//! lives.
//!
//! A file opened to be shown in some room is decoded and made to fit by
//! the graphics card (`on_the_card`, ADR-0357). One opened for a scene is
//! decoded there too where the pictures are plain NV12, and converted here
//! like the others (ADR-0432).
//!
//! COM and Media Foundation calls need `unsafe`; every block states why it
//! is sound.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use openrecord_application::ports::program::{
    VideoFileInfo, VideoFilePicture, VideoFileReader, VideoFileStream,
};
use openrecord_application::services::picture_fit::fit_size;
use openrecord_media_core::hdr::{P010Planes, P010ToBgra, PictureArea};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};
use tracing::{debug, warn};
use windows::core::{GUID, HRESULT, HSTRING};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SHARING_VIOLATION,
    E_ACCESSDENIED,
};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFMediaBuffer, IMFMediaType, IMFSample, IMFSourceReader, MFCreateAttributes,
    MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Video, MFNominalRange_0_255,
    MFShutdown, MFStartup, MFVideoFormat_AV1, MFVideoFormat_H264, MFVideoFormat_HEVC,
    MFVideoFormat_MP4V, MFVideoFormat_MPEG2, MFVideoFormat_NV12, MFVideoFormat_P010,
    MFVideoFormat_RGB32, MFVideoFormat_VP80, MFVideoFormat_VP90, MFVideoFormat_WMV3,
    MFVideoTransferMatrix_BT601, MFVideoTransferMatrix_BT709, MFSTARTUP_FULL, MFSTARTUP_LITE,
    MF_E_INVALIDMEDIATYPE, MF_E_INVALIDSTREAMNUMBER, MF_E_NO_MORE_TYPES, MF_E_TOPO_CODEC_NOT_FOUND,
    MF_E_UNSUPPORTED_BYTESTREAM_TYPE, MF_E_UNSUPPORTED_FORMAT, MF_MT_DEFAULT_STRIDE,
    MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_SUBTYPE,
    MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_YUV_MATRIX, MF_PD_DURATION,
    MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED, MF_SOURCE_READERF_ENDOFSTREAM,
    MF_SOURCE_READERF_ERROR, MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_CURRENT_TYPE_INDEX,
    MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE, MF_VERSION,
};
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{CoDecrementMTAUsage, CoIncrementMTAUsage, CO_MTA_USAGE_COOKIE};
use windows::Win32::System::Variant::{VT_I8, VT_UI8};

pub(crate) mod edits;
mod matroska;
mod on_the_card;
#[cfg(test)]
mod scene_tests;
mod ten_bit;
pub(crate) mod yuv;

use self::edits::Shifts;
use self::on_the_card::{Card, Fetched};
use self::yuv::{keep, nv12_to_bgra, opaque, Area, LetGo, Nv12, YuvMatrix};

/// Media Foundation's time unit, in nanoseconds.
const UNIT_NS: u64 = 100;

/// Opens video files with Media Foundation's source reader.
#[derive(Debug, Default, Clone, Copy)]
pub struct MediaFoundationVideoFiles;

impl MediaFoundationVideoFiles {
    /// A reader of video files.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl VideoFileReader for MediaFoundationVideoFiles {
    fn open(&self, path: &Path) -> Result<Box<dyn VideoFileStream>, String> {
        match std::fs::metadata(path) {
            Err(_) => return Err("The video file is missing.".to_owned()),
            Ok(meta) if meta.is_dir() => {
                return Err("This is a folder, not a video file.".to_owned())
            }
            Ok(_) => {}
        }
        let stream = MfVideoStream::open(path, None)?;
        Ok(Box::new(stream))
    }

    /// Decoded and made to fit by the graphics card, which costs the
    /// processor a small part of what whole pictures do; as
    /// [`open`](VideoFileReader::open) where the card cannot.
    fn open_for(&self, path: &Path, room: (u32, u32)) -> Result<Box<dyn VideoFileStream>, String> {
        if path.is_file() {
            if let Some(stream) = MfVideoStream::on_the_card(path, room) {
                return Ok(Box::new(stream));
            }
        }
        self.open(path)
    }

    /// Decoded by the graphics card, converted here; as
    /// [`open`](VideoFileReader::open) where the card cannot.
    fn open_for_scene(&self, path: &Path) -> Result<Box<dyn VideoFileStream>, String> {
        if path.is_file() {
            if let Some(stream) = MfVideoStream::whole_on_the_card(path) {
                return Ok(Box::new(stream));
            }
        }
        self.open(path)
    }
}

/// A share of Media Foundation and of the process MTA, released on drop.
pub(crate) struct MfRuntime {
    cookie: CO_MTA_USAGE_COOKIE,
}

impl MfRuntime {
    pub(crate) fn acquire() -> Result<Self, String> {
        Self::start(MFSTARTUP_LITE)
    }

    /// A share of Media Foundation with its network sources.
    pub(crate) fn acquire_network() -> Result<Self, String> {
        Self::start(MFSTARTUP_FULL)
    }

    fn start(flags: u32) -> Result<Self, String> {
        // SAFETY: no arguments; balanced by `CoDecrementMTAUsage` in drop.
        let cookie = unsafe { CoIncrementMTAUsage() }.map_err(|error| {
            warn!(code = %error.code(), "joining the COM MTA for a video file failed");
            "The video could not be opened.".to_owned()
        })?;
        // SAFETY: the SDK version constant and one of its two flags (the
        // lite one starts no sockets); balanced by `MFShutdown` in drop.
        if let Err(error) = unsafe { MFStartup(MF_VERSION, flags) } {
            // SAFETY: the cookie just returned, released once.
            let _ = unsafe { CoDecrementMTAUsage(cookie) };
            warn!(code = %error.code(), "starting Media Foundation for a video file failed");
            return Err("Media Foundation is not available on this system.".to_owned());
        }
        Ok(Self { cookie })
    }
}

impl Drop for MfRuntime {
    fn drop(&mut self) {
        // SAFETY: balances the successful `MFStartup` of `acquire`.
        let _ = unsafe { MFShutdown() };
        // SAFETY: the cookie of `acquire`, released once.
        let _ = unsafe { CoDecrementMTAUsage(self.cookie) };
    }
}

/// The pixels the reader hands over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Output {
    Nv12,
    /// 10-bit 4:2:0, HDR or SDR.
    P010,
    /// BGRX rows; `bottom_up` when the first row in memory is the last
    /// one of the picture.
    Rgb32 {
        bottom_up: bool,
    },
}

/// Where the picture is in the reader's buffers, and how to read it.
#[derive(Debug, Clone)]
pub(crate) struct Geometry {
    pub(crate) output: Output,
    /// Size of the decoded buffers.
    pub(crate) coded: (u32, u32),
    /// The part of them that shows.
    pub(crate) area: Area,
    pub(crate) matrix: YuvMatrix,
    pub(crate) full_range: bool,
    /// The way to BGRA of P010 buffers, `None` for the other formats.
    pub(crate) ten_bit: Option<Arc<P010ToBgra>>,
}

/// A sample read, not yet converted.
struct Raw {
    at_ns: u64,
    duration_ns: Option<u64>,
    sample: IMFSample,
    geometry: Geometry,
    /// The picture on its way back from the card that only decoded it.
    fetched: Option<Fetched>,
}

/// An open video file.
struct MfVideoStream {
    /// The file, opened again when its source cannot seek.
    path: PathBuf,
    reader: IMFSourceReader,
    info: VideoFileInfo,
    geometry: Geometry,
    /// What to add to the reader's times, in its units (ADR-0333).
    shift: i64,
    /// After a seek: the picture showing at this time is the next one.
    seek_to: Option<u64>,
    /// What was read ahead: while looking for the picture of a seek, or to
    /// have the card decode while a picture is converted.
    ahead: Option<Result<Option<Raw>, String>>,
    /// The time of the last picture given since the last seek.
    given: Option<u64>,
    /// The graphics card that decodes, and the room its pictures fit.
    card: Option<(Card, (u32, u32))>,
    /// The memory of its pictures, used again while it is open.
    _pictures: LetGo,
    // Dropped after the reader, which needs Media Foundation running.
    _runtime: MfRuntime,
}

fn stream_index() -> u32 {
    MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned()
}

fn is_win32(code: HRESULT, errors: &[windows::Win32::Foundation::WIN32_ERROR]) -> bool {
    errors.iter().any(|error| code == error.to_hresult())
}

/// The sentence for a file the reader could not open.
fn open_refusal(code: HRESULT) -> String {
    refusal(code, "video")
}

/// The sentence for a `kind` file ("video", "audio") the reader could not
/// open.
pub(crate) fn refusal(code: HRESULT, kind: &'static str) -> String {
    if is_win32(code, &[ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND]) {
        format!("The {kind} file is missing.")
    } else if code == E_ACCESSDENIED || is_win32(code, &[ERROR_ACCESS_DENIED]) {
        format!("The {kind} file cannot be read: access is denied.")
    } else if is_win32(code, &[ERROR_SHARING_VIOLATION]) {
        format!("The {kind} file is in use by another program.")
    } else if code == MF_E_UNSUPPORTED_BYTESTREAM_TYPE || code == MF_E_UNSUPPORTED_FORMAT {
        "This system cannot read this kind of file.".to_owned()
    } else {
        warn!(%code, kind, "Media Foundation could not open a file");
        format!("The {kind} file could not be opened.")
    }
}

/// The name of a compressed video format, for the user.
fn format_name(subtype: GUID) -> Option<&'static str> {
    [
        (MFVideoFormat_H264, "H.264"),
        (MFVideoFormat_HEVC, "HEVC"),
        (MFVideoFormat_AV1, "AV1"),
        (MFVideoFormat_VP90, "VP9"),
        (MFVideoFormat_VP80, "VP8"),
        (MFVideoFormat_MPEG2, "MPEG-2"),
        (MFVideoFormat_MP4V, "MPEG-4 Part 2"),
        (MFVideoFormat_WMV3, "Windows Media Video 9"),
    ]
    .into_iter()
    .find(|(known, _)| *known == subtype)
    .map(|(_, name)| name)
}

/// The sentence for a video track no decoder of the system takes.
fn no_decoder(native: Option<&IMFMediaType>) -> String {
    // SAFETY: a GUID attribute of a media type the reader returned.
    let subtype = native.and_then(|native| unsafe { native.GetGUID(&MF_MT_SUBTYPE) }.ok());
    match subtype.and_then(format_name) {
        Some(name) => format!("This system has no decoder for this video's format ({name})."),
        None => "This system has no decoder for this video's format.".to_owned(),
    }
}

/// A source reader opened on the first video track of a file.
struct Opened {
    reader: IMFSourceReader,
    info: VideoFileInfo,
    geometry: Geometry,
}

/// Open `path` and set its video track's output.
fn open_reader(path: &Path, card: Option<&Card>) -> Result<Opened, String> {
    open_url(&HSTRING::from(path.as_os_str()), open_refusal, card)
}

/// Open the file or the address `url` and set its video track's output;
/// `refused` says why it does not open. On `card`, it decodes there.
fn open_url(
    url: &HSTRING,
    refused: fn(HRESULT) -> String,
    card: Option<&Card>,
) -> Result<Opened, String> {
    let mut attributes: Option<IMFAttributes> = None;
    // SAFETY: the out pointer is a local; three attributes at most.
    unsafe { MFCreateAttributes(&raw mut attributes, 3) }
        .map_err(|_| "The video could not be opened.".to_owned())?;
    let attributes = attributes.ok_or("The video could not be opened.")?;
    match card {
        Some(card) => card.ask(&attributes),
        // SAFETY: a UINT32 attribute of the attribute store just created.
        // The reader's own converter gives RGB32 from what no NV12 comes
        // out of (10-bit video).
        None => unsafe { attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1) },
    }
    .map_err(|_| "The video could not be opened.".to_owned())?;
    // SAFETY: `url` is NUL-terminated; the attributes are live.
    let reader = unsafe { MFCreateSourceReaderFromURL(url, &attributes) }
        .map_err(|error| refused(error.code()))?;
    let stream = stream_index();
    // SAFETY: the reader is live; the stream constants are valid for every
    // reader.
    unsafe {
        let _ = reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0.cast_unsigned(), false);
        reader.SetStreamSelection(stream, true)
    }
    .map_err(|error| {
        if error.code() == MF_E_INVALIDSTREAMNUMBER {
            "This file has no video.".to_owned()
        } else {
            warn!(code = %error.code(), "selecting a video file's video track failed");
            "The video file could not be opened.".to_owned()
        }
    })?;
    // SAFETY: the reader is live; the first native type of its video
    // track, if it has one.
    let native = unsafe { reader.GetNativeMediaType(stream, 0) }.ok();
    if native.is_none() {
        return Err("This file has no video.".to_owned());
    }
    if card.is_some_and(Card::is_whole) && !native.as_ref().is_some_and(is_exact) {
        return Err(no_decoder(native.as_ref()));
    }
    let audio = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0.cast_unsigned();
    // SAFETY: the reader is live; asking for a type selects nothing.
    let has_audio = unsafe { reader.GetNativeMediaType(audio, 0) }.is_ok();
    choose_output(&reader, native.as_ref())?;
    let geometry = geometry(&reader)?;
    if !gives(card, &geometry) {
        return Err(no_decoder(native.as_ref()));
    }
    let info = VideoFileInfo {
        width: geometry.area.width,
        height: geometry.area.height,
        duration_ns: duration_ns(&reader),
        has_audio,
    };
    Ok(Opened {
        reader,
        info,
        geometry,
    })
}

/// Whether pictures of `geometry` are the ones wanted of `card`: for a
/// scene, only plain NV12, which is converted here as the processor's is.
fn gives(card: Option<&Card>, geometry: &Geometry) -> bool {
    !card.is_some_and(Card::is_whole) || geometry.output == Output::Nv12
}

/// Whether every decoder gives the same bytes for a video of the type
/// `native`: these formats leave nothing to round, where MPEG-2 and the
/// older ones do.
fn is_exact(native: &IMFMediaType) -> bool {
    // SAFETY: a GUID attribute of a media type the reader returned.
    let subtype = unsafe { native.GetGUID(&MF_MT_SUBTYPE) }.ok();
    subtype.is_some_and(|subtype| {
        [
            MFVideoFormat_H264,
            MFVideoFormat_HEVC,
            MFVideoFormat_VP90,
            MFVideoFormat_AV1,
        ]
        .contains(&subtype)
    })
}

/// Whether the video of `path` is of a type the card may decode for a
/// scene. Reads the file's header, and loads no decoder.
fn may_be_whole(path: &Path) -> bool {
    let url = HSTRING::from(path.as_os_str());
    // SAFETY: `url` is NUL-terminated and outlives the call; no attributes.
    let reader = unsafe { MFCreateSourceReaderFromURL(&url, None) };
    // SAFETY: the reader is live; the first native type of its video track,
    // if it has one.
    let native = reader.and_then(|reader| unsafe { reader.GetNativeMediaType(stream_index(), 0) });
    native.is_ok_and(|native| is_exact(&native) && !ten_bit::is_hdr(&native))
}

/// Open the video at the network address `address`, read from what the
/// server sends now; `refused` says why it does not open.
pub(crate) fn open_address(
    address: &str,
    refused: fn(HRESULT) -> String,
) -> Result<Box<dyn VideoFileStream>, String> {
    let runtime = MfRuntime::acquire_network()?;
    let Opened {
        reader,
        info,
        geometry,
    } = open_url(&HSTRING::from(address), refused, None)?;
    Ok(Box::new(MfVideoStream {
        // Never opened again: a stream of the network is not sought.
        path: PathBuf::new(),
        reader,
        info,
        geometry,
        // Its sound is not read, so nothing is to be in time with it.
        shift: 0,
        seek_to: None,
        ahead: None,
        given: None,
        card: None,
        _pictures: LetGo,
        _runtime: runtime,
    }))
}

impl MfVideoStream {
    fn open(path: &Path, card: Option<Card>) -> Result<Self, String> {
        let runtime = MfRuntime::acquire()?;
        let Opened {
            reader,
            info,
            geometry,
        } = open_reader(path, card.as_ref())?;
        Ok(Self {
            path: path.to_owned(),
            reader,
            info,
            geometry,
            shift: Shifts::of(path).video,
            seek_to: None,
            ahead: None,
            given: None,
            card: card.map(|card| (card, (0, 0))),
            _pictures: LetGo,
            _runtime: runtime,
        })
    }

    /// `path` decoded by the graphics card, its pictures made to fit
    /// `room`; `None` where it cannot be, and for HDR video, whose tone
    /// mapping is made here.
    fn on_the_card(path: &Path, room: (u32, u32)) -> Option<Self> {
        let _runtime = MfRuntime::acquire().ok()?;
        let mut stream = Self::open(path, Some(Card::shared()?)).ok()?;
        if stream.geometry.output == Output::P010 {
            return None;
        }
        stream.fit_in(room).then_some(stream)
    }

    /// `path` decoded by the graphics card, its pictures left whole; `None`
    /// where it cannot be, and where they would not be the processor's.
    fn whole_on_the_card(path: &Path) -> Option<Self> {
        let _runtime = MfRuntime::acquire().ok()?;
        // Asked first: making the device takes longer than opening a file.
        if !may_be_whole(path) {
            return None;
        }
        Self::open(path, Some(Card::of_scenes()?)).ok()
    }

    /// Have the card make the pictures fit `room`; `false` when it cannot.
    fn fit_in(&mut self, room: (u32, u32)) -> bool {
        let Some((card, fitted)) = &mut self.card else {
            return false;
        };
        if card.is_whole() {
            return false;
        }
        let size = fit_size((self.info.width, self.info.height), room);
        if !on_the_card::fit_output(&self.reader, size) {
            return false;
        }
        let Ok(geometry) = geometry(&self.reader) else {
            return false;
        };
        *fitted = room;
        self.geometry = geometry;
        true
    }

    /// The next sample of the video track, not converted.
    fn read(&mut self) -> Result<Option<Raw>, String> {
        let stream = stream_index();
        loop {
            let mut flags = 0_u32;
            let mut time = 0_i64;
            let mut sample: Option<IMFSample> = None;
            // SAFETY: valid out-parameters; synchronous mode (no callback).
            unsafe {
                self.reader.ReadSample(
                    stream,
                    0,
                    None,
                    Some(&raw mut flags),
                    Some(&raw mut time),
                    Some(&raw mut sample),
                )
            }
            .map_err(|error| {
                warn!(code = %error.code(), "reading a video file failed");
                "The video file could not be read.".to_owned()
            })?;
            if flags & MF_SOURCE_READERF_ERROR.0.cast_unsigned() != 0 {
                return Err("The video file could not be read.".to_owned());
            }
            if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0.cast_unsigned() != 0 {
                let geometry = geometry(&self.reader)?;
                if !gives(self.card.as_ref().map(|(card, _)| card), &geometry) {
                    return Err("The video file could not be read.".to_owned());
                }
                self.geometry = geometry;
            }
            if let Some(sample) = sample {
                let time = time.saturating_add(self.shift);
                // SAFETY: a live sample from the reader.
                let duration = unsafe { sample.GetSampleDuration() }.ok();
                let duration = duration.filter(|&units| units > 0);
                if time < 0 && time.saturating_add(duration.unwrap_or(0)) <= 0 {
                    // Decoded for the pictures after it, never shown.
                    continue;
                }
                return Ok(Some(Raw {
                    at_ns: ns(time),
                    duration_ns: duration.map(ns),
                    sample,
                    geometry: self.geometry.clone(),
                    fetched: None,
                }));
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0.cast_unsigned() != 0 {
                return Ok(None);
            }
        }
    }

    /// The next sample in order: a sample read ahead first.
    fn next_raw(&mut self) -> Result<Option<Raw>, String> {
        match self.ahead.take() {
            Some(ahead) => ahead,
            None => self.read(),
        }
    }

    /// The picture showing at the time sought, else the next one.
    fn next_shown(&mut self) -> Result<Option<VideoFilePicture>, String> {
        let mut raw = match self.seek_to.take() {
            None => self.next_raw()?,
            Some(target) => {
                // Skip to the last picture that starts at or before the
                // target; the one after it is kept for the next call.
                let mut held = self.next_raw()?;
                while held.as_ref().is_some_and(|current| current.at_ns < target) {
                    match self.read()? {
                        None => break,
                        Some(next) if next.at_ns > target => {
                            self.ahead = Some(Ok(Some(next)));
                            break;
                        }
                        Some(next) => held = Some(next),
                    }
                }
                held
            }
        };
        let whole = self.card.as_ref().is_some_and(|(card, _)| card.is_whole());
        if let Some(raw) = raw.as_mut().filter(|_| whole) {
            // The next picture is decoded and comes back while this one is
            // converted.
            if self.ahead.is_none() {
                self.ahead = Some(self.read());
            }
            if let Some((card, _)) = &self.card {
                fetch(card, raw)?;
                if let Some(Ok(Some(next))) = &mut self.ahead {
                    fetch(card, next)?;
                }
            }
        }
        raw.map(picture).transpose()
    }

    /// Go on without the graphics card, which took the file but does not
    /// decode it, as some do with AV1 pictures of a few pixels: at the
    /// picture `sought`, else after the last one given.
    fn leave_the_card(&mut self, sought: Option<u64>) -> Result<(), String> {
        let Opened {
            reader, geometry, ..
        } = open_reader(&self.path, None)?;
        // Skipping never goes back to a picture already given.
        let sought = sought.filter(|&at| self.given.is_none_or(|given| at > given));
        self.ahead = None;
        // The reader goes before the card it decodes on.
        self.reader = reader;
        self.geometry = geometry;
        self.card = None;
        let given = self.given;
        if let Some(at_ns) = sought.or(given) {
            self.seek(at_ns)?;
        }
        if sought.is_none() && given.is_some() {
            let _ = self.next_shown()?;
        }
        Ok(())
    }
}

impl VideoFileStream for MfVideoStream {
    fn info(&self) -> VideoFileInfo {
        self.info
    }

    fn next_picture(&mut self) -> Result<Option<VideoFilePicture>, String> {
        let sought = self.seek_to;
        let mut next = self.next_shown();
        if next.is_err() && self.card.is_some() {
            debug!("the graphics card does not decode this video: the processor does");
            self.leave_the_card(sought)?;
            next = self.next_shown();
        }
        if let Ok(Some(picture)) = &next {
            self.given = Some(picture.at_ns);
        }
        next
    }

    fn seek(&mut self, at_ns: u64) -> Result<(), String> {
        // Some sources cannot seek (Matroska without the index Media
        // Foundation wants): the file is opened again and read from its
        // start up to the picture.
        if !set_position(&self.reader, at_ns, self.shift) {
            let card = self.card.as_ref().map(|(card, _)| card);
            let mut opened = open_reader(&self.path, card);
            let leaves = opened.is_err() && card.is_some();
            if leaves {
                opened = open_reader(&self.path, None);
            }
            let Opened {
                reader,
                info: _,
                geometry,
            } = opened.map_err(|_| "The video file cannot be read from there.".to_owned())?;
            self.ahead = None;
            self.reader = reader;
            self.geometry = geometry;
            if leaves {
                self.card = None;
            }
            if let Some((_, room)) = self.card {
                // Whole pictures are right too, only dearer.
                let _ = self.fit_in(room);
            }
        }
        self.ahead = None;
        self.given = None;
        self.seek_to = Some(at_ns);
        Ok(())
    }

    /// The samples before `at_ns` are decoded, for the ones after them,
    /// but not converted.
    fn skip_to(&mut self, at_ns: u64) {
        self.seek_to = Some(self.seek_to.map_or(at_ns, |wanted| wanted.max(at_ns)));
    }

    fn set_room(&mut self, room: (u32, u32)) {
        // A size the card refuses leaves the one before, which is right
        // too: the player makes every picture fit.
        let _ = self.fit_in(room);
    }
}

/// Ask `reader`, whose times are moved by `shift` units, to go to `at_ns`;
/// `false` when its source cannot seek there.
pub(crate) fn set_position(reader: &IMFSourceReader, at_ns: u64, shift: i64) -> bool {
    let units = i64::try_from(at_ns / UNIT_NS).unwrap_or(i64::MAX);
    let units = units.saturating_sub(shift).max(0);
    let position = PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_I8,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 { hVal: units },
            }),
        },
    };
    // SAFETY: the reader is live; GUID_NULL asks for 100 ns units and
    // `position` is a VT_I8 PROPVARIANT that needs no clearing.
    unsafe { reader.SetCurrentPosition(&GUID::zeroed(), &raw const position) }.is_ok()
}

fn ns(units: i64) -> u64 {
    u64::try_from(units.max(0))
        .unwrap_or(0)
        .saturating_mul(UNIT_NS)
}

/// Ask for NV12, or for RGB32 when the decoder gives no NV12. HDR video is
/// asked for as P010 first: in 8 bits its curve would band, and its
/// brightness could not be brought down to SDR.
pub(crate) fn choose_output(
    reader: &IMFSourceReader,
    native: Option<&IMFMediaType>,
) -> Result<(), String> {
    let stream = stream_index();
    let mut last = HRESULT(0);
    let hdr = native.is_some_and(ten_bit::is_hdr);
    let wanted_first = hdr.then_some(MFVideoFormat_P010);
    for subtype in wanted_first
        .into_iter()
        .chain([MFVideoFormat_NV12, MFVideoFormat_RGB32])
    {
        // SAFETY: plain media type creation.
        let wanted = unsafe { MFCreateMediaType() }
            .map_err(|_| "The video could not be opened.".to_owned())?;
        // SAFETY: GUID attributes of a media type this thread owns; the
        // reader is live.
        let set = unsafe {
            wanted
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .and_then(|()| wanted.SetGUID(&MF_MT_SUBTYPE, &raw const subtype))
                .and_then(|()| reader.SetCurrentMediaType(stream, None, &wanted))
        };
        match set {
            Ok(()) => return Ok(()),
            Err(error) => last = error.code(),
        }
    }
    let expected = [
        MF_E_INVALIDMEDIATYPE,
        MF_E_TOPO_CODEC_NOT_FOUND,
        MF_E_NO_MORE_TYPES,
        MF_E_UNSUPPORTED_FORMAT,
    ];
    if !expected.contains(&last) {
        warn!(code = %last, "no output format for a video file");
    }
    Err(no_decoder(native))
}

/// The pixels the current output type `media_type` holds. The decoder has
/// the last word, not the type asked for: VP9 takes NV12 for a 10-bit
/// video, then hands P010 over.
fn output_of(media_type: &IMFMediaType) -> Option<Output> {
    // SAFETY: a GUID attribute of a media type the reader returned.
    let subtype = unsafe { media_type.GetGUID(&MF_MT_SUBTYPE) }.ok()?;
    if subtype == MFVideoFormat_NV12 {
        Some(Output::Nv12)
    } else if subtype == MFVideoFormat_P010 {
        Some(Output::P010)
    } else if subtype == MFVideoFormat_RGB32 {
        // SAFETY: as above; a negative default stride means bottom-up.
        let stride = unsafe { media_type.GetUINT32(&MF_MT_DEFAULT_STRIDE) };
        Some(Output::Rgb32 {
            bottom_up: stride.is_ok_and(|value| value.cast_signed() < 0),
        })
    } else {
        None
    }
}

/// Read the pixels, size, display area and colour of the current output
/// type.
pub(crate) fn geometry(reader: &IMFSourceReader) -> Result<Geometry, String> {
    let failed = || "The video file could not be read.".to_owned();
    // SAFETY: the reader is live and the stream index names its first video
    // stream.
    let media_type = unsafe { reader.GetCurrentMediaType(stream_index()) }.map_err(|_| failed())?;
    // SAFETY: MF_MT_FRAME_SIZE is a UINT64 attribute of video media types.
    let size = unsafe { media_type.GetUINT64(&MF_MT_FRAME_SIZE) }.map_err(|_| failed())?;
    let coded = (
        u32::try_from(size >> 32).unwrap_or(0),
        u32::try_from(size & 0xFFFF_FFFF).unwrap_or(0),
    );
    let mut blob = [0_u8; 16];
    // SAFETY: MF_MT_MINIMUM_DISPLAY_APERTURE is an MFVideoArea blob of 16
    // bytes; `blob` has room for it.
    let aperture = unsafe { media_type.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut blob, None) };
    let area = aperture
        .ok()
        .and_then(|()| display_area(&blob, coded))
        .unwrap_or(Area {
            x: 0,
            y: 0,
            width: coded.0,
            height: coded.1,
        });
    // SAFETY: UINT32 attributes of the type; absent ones are errors.
    let matrix = match unsafe { media_type.GetUINT32(&MF_MT_YUV_MATRIX) } {
        Ok(value) if value == MFVideoTransferMatrix_BT709.0.cast_unsigned() => YuvMatrix::Bt709,
        Ok(value) if value == MFVideoTransferMatrix_BT601.0.cast_unsigned() => YuvMatrix::Bt601,
        _ => YuvMatrix::guess(area.height),
    };
    // SAFETY: as above.
    let full_range = unsafe { media_type.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE) }
        .is_ok_and(|value| value == MFNominalRange_0_255.0.cast_unsigned());
    let output = output_of(&media_type).ok_or_else(failed)?;
    let ten_bit = match output {
        Output::P010 => {
            // SAFETY: the reader is live; the native type in use, which
            // may say what the decoder's output does not.
            let native = unsafe {
                reader.GetNativeMediaType(
                    stream_index(),
                    MF_SOURCE_READER_CURRENT_TYPE_INDEX.0.cast_unsigned(),
                )
            }
            .ok();
            Some(Arc::new(
                ten_bit::converter(&media_type, native.as_ref(), area.height).ok_or_else(failed)?,
            ))
        }
        Output::Nv12 | Output::Rgb32 { .. } => None,
    };
    Ok(Geometry {
        output,
        coded,
        area,
        matrix,
        full_range,
        ten_bit,
    })
}

/// The display area of an `MFVideoArea` blob, when it lies inside
/// `coded` and is not empty.
fn display_area(blob: &[u8; 16], coded: (u32, u32)) -> Option<Area> {
    // MFVideoArea: OffsetX {fract u16, value i16}, OffsetY, SIZE {cx, cy}.
    let field =
        |at: usize| i32::from_le_bytes([blob[at], blob[at + 1], blob[at + 2], blob[at + 3]]);
    let value = |at: usize| i16::from_le_bytes([blob[at + 2], blob[at + 3]]);
    let area = Area {
        x: u32::try_from(value(0)).ok()?,
        y: u32::try_from(value(4)).ok()?,
        width: u32::try_from(field(8)).ok()?,
        height: u32::try_from(field(12)).ok()?,
    };
    let inside = area.width > 0
        && area.height > 0
        && area.x + area.width <= coded.0
        && area.y + area.height <= coded.1;
    inside.then_some(area)
}

/// Have the picture of `raw` come back from `card`, unless it does already.
fn fetch(card: &Card, raw: &mut Raw) -> Result<(), String> {
    if raw.fetched.is_none() {
        let failed = "A picture of the video could not be read.";
        // SAFETY: a live sample from the reader.
        let buffer = unsafe { raw.sample.ConvertToContiguousBuffer() }.map_err(|_| failed)?;
        raw.fetched = card.fetch(&buffer).map_err(|()| failed)?;
    }
    Ok(())
}

/// Convert a sample to a BGRA picture.
fn picture(raw: Raw) -> Result<VideoFilePicture, String> {
    let failed = || "A picture of the video could not be read.".to_owned();
    let geometry = &raw.geometry;
    let pixels = if let Some(fetched) = raw.fetched {
        fetched.read(|bytes, pitch, rows| convert_nv12(bytes, pitch, rows, geometry))
    } else {
        // SAFETY: a live sample from the reader.
        let buffer = unsafe { raw.sample.ConvertToContiguousBuffer() }.map_err(|_| failed())?;
        in_memory(&buffer, geometry)
    }
    .ok_or_else(failed)?;
    let Area { width, height, .. } = raw.geometry.area;
    Ok(VideoFilePicture {
        at_ns: raw.at_ns,
        duration_ns: raw.duration_ns,
        frame: VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width,
            height,
            stride: width * 4,
            data: pixels,
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(i64::try_from(raw.at_ns).unwrap_or(i64::MAX)),
        },
    })
}

/// BGRA rows of the display area of `buffer`, read from memory in one
/// piece; `None` when it cannot be.
fn in_memory(buffer: &IMFMediaBuffer, geometry: &Geometry) -> Option<Arc<[u8]>> {
    let mut data = std::ptr::null_mut();
    let mut length = 0_u32;
    // SAFETY: valid out-parameters; the buffer stays locked until Unlock
    // below.
    unsafe { buffer.Lock(&raw mut data, None, Some(&raw mut length)) }.ok()?;
    // SAFETY: a locked buffer exposes `length` bytes at `data` until
    // Unlock.
    let bytes = unsafe { std::slice::from_raw_parts(data, length as usize) };
    let converted = convert(bytes, geometry);
    // SAFETY: balances the Lock above; `bytes` is not used past here.
    let _ = unsafe { buffer.Unlock() };
    converted
}

/// BGRA rows of the display area of an NV12 picture whose luma is `rows`
/// rows of `pitch` bytes, or `None` when `bytes` is too short.
fn convert_nv12(bytes: &[u8], pitch: usize, rows: usize, geometry: &Geometry) -> Option<Arc<[u8]>> {
    let (luma, chroma) = bytes.split_at((pitch * rows).min(bytes.len()));
    let picture = Nv12 {
        luma,
        luma_pitch: pitch,
        chroma,
        chroma_pitch: pitch,
    };
    nv12_to_bgra(
        &picture,
        geometry.area,
        geometry.matrix,
        geometry.full_range,
    )
}

/// BGRA rows of the display area of a locked buffer, or `None` when the
/// buffer is too short.
pub(crate) fn convert(bytes: &[u8], geometry: &Geometry) -> Option<Arc<[u8]>> {
    let (coded_width, coded_height) = (geometry.coded.0 as usize, geometry.coded.1 as usize);
    match geometry.output {
        Output::Nv12 => {
            let rows = coded_height + coded_height.div_ceil(2);
            let pitch = if rows > 0 && bytes.len().is_multiple_of(rows) {
                bytes.len() / rows
            } else {
                coded_width
            };
            convert_nv12(bytes, pitch, coded_height, geometry)
        }
        Output::P010 => {
            let rows = coded_height + coded_height.div_ceil(2);
            let pitch = if rows > 0 && bytes.len().is_multiple_of(rows) {
                bytes.len() / rows
            } else {
                coded_width * 2
            };
            let (luma, chroma) = bytes.split_at((pitch * coded_height).min(bytes.len()));
            let picture = P010Planes {
                luma,
                luma_pitch: pitch,
                chroma,
                chroma_pitch: pitch,
            };
            let area = geometry.area;
            let pixels = geometry.ten_bit.as_ref()?.convert(
                &picture,
                PictureArea {
                    x: area.x as usize,
                    y: area.y as usize,
                    width: area.width as usize,
                    height: area.height as usize,
                },
            )?;
            Some(Arc::from(pixels))
        }
        Output::Rgb32 { bottom_up } => {
            let pitch = if coded_height > 0 && bytes.len().is_multiple_of(coded_height) {
                bytes.len() / coded_height
            } else {
                coded_width * 4
            };
            let area = geometry.area;
            let width = area.width as usize * 4;
            let mut pixels = opaque(width * area.height as usize);
            let out = Arc::get_mut(&mut pixels)?;
            for (row, out) in (area.y as usize..).zip(out.chunks_exact_mut(width.max(1))) {
                let stored = if bottom_up {
                    coded_height.checked_sub(row + 1)?
                } else {
                    row
                };
                let start = stored * pitch + area.x as usize * 4;
                let line = bytes.get(start..start + width)?;
                let from = line.as_chunks::<4>().0;
                for (pixel, from) in out.as_chunks_mut::<4>().0.iter_mut().zip(from) {
                    // The fourth byte is unset; it is the last one.
                    *pixel = (u32::from_le_bytes(*from) | 0xFF00_0000).to_le_bytes();
                }
            }
            Some(keep(pixels))
        }
    }
}

/// The file's length from its presentation descriptor, if it says.
fn duration_ns(reader: &IMFSourceReader) -> Option<u64> {
    // SAFETY: the reader is live; MF_PD_DURATION is a UINT64 attribute of
    // the media source's presentation.
    let value = unsafe {
        reader.GetPresentationAttribute(
            MF_SOURCE_READER_MEDIASOURCE.0.cast_unsigned(),
            &MF_PD_DURATION,
        )
    }
    .ok()?;
    // SAFETY: every PROPVARIANT starts with its type tag; a VT_UI8 value
    // holds `uhVal` and needs no clearing.
    unsafe {
        let inner = &value.Anonymous.Anonymous;
        (inner.vt == VT_UI8).then(|| inner.Anonymous.uhVal.saturating_mul(UNIT_NS))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_display_area_inside_the_buffers_is_kept() {
        let mut blob = [0_u8; 16];
        blob[2..4].copy_from_slice(&2_i16.to_le_bytes());
        blob[6..8].copy_from_slice(&4_i16.to_le_bytes());
        blob[8..12].copy_from_slice(&1920_i32.to_le_bytes());
        blob[12..16].copy_from_slice(&1080_i32.to_le_bytes());
        assert_eq!(
            display_area(&blob, (1928, 1088)),
            Some(Area {
                x: 2,
                y: 4,
                width: 1920,
                height: 1080
            })
        );
        assert_eq!(display_area(&blob, (1920, 1080)), None);
        assert_eq!(display_area(&[0; 16], (1920, 1080)), None);
    }

    #[test]
    fn refusals_name_the_cause_and_never_the_path() {
        let missing = ERROR_FILE_NOT_FOUND.to_hresult();
        assert_eq!(open_refusal(missing), "The video file is missing.");
        assert_eq!(
            open_refusal(MF_E_UNSUPPORTED_BYTESTREAM_TYPE),
            "This system cannot read this kind of file."
        );
        assert_eq!(
            no_decoder(None),
            "This system has no decoder for this video's format."
        );
        assert_eq!(format_name(MFVideoFormat_HEVC), Some("HEVC"));
        assert_eq!(format_name(MFVideoFormat_NV12), None);
    }

    #[test]
    fn rgb32_rows_are_read_in_either_order() {
        // 2 x 2 BGRX, rows "a" then "b".
        let bytes = [
            1, 2, 3, 0, 4, 5, 6, 0, //
            7, 8, 9, 0, 10, 11, 12, 0,
        ];
        let geometry = |bottom_up| Geometry {
            output: Output::Rgb32 { bottom_up },
            coded: (2, 2),
            area: Area {
                x: 0,
                y: 0,
                width: 2,
                height: 2,
            },
            matrix: YuvMatrix::Bt709,
            full_range: false,
            ten_bit: None,
        };
        let top_down = convert(&bytes, &geometry(false)).unwrap();
        assert_eq!(top_down[..8], [1, 2, 3, 255, 4, 5, 6, 255]);
        let bottom_up = convert(&bytes, &geometry(true)).unwrap();
        assert_eq!(bottom_up[..8], [7, 8, 9, 255, 10, 11, 12, 255]);
    }

    #[test]
    fn a_missing_file_or_a_folder_is_refused_before_media_foundation() {
        let reader = MediaFoundationVideoFiles::new();
        let folder = std::env::temp_dir();
        let error = reader.open(&folder).err().unwrap();
        assert_eq!(error, "This is a folder, not a video file.");
        let missing = folder.join("openrecord-no-such-video-file.mp4");
        let error = reader.open(&missing).err().unwrap();
        assert_eq!(error, "The video file is missing.");
    }
}
