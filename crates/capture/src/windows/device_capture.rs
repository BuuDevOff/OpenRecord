//! Capturing cameras and capture cards through Media Foundation's source
//! reader (ADR-0271).
//!
//! [`MediaFoundationVideoCapture::open`] finds the device by its symbolic
//! link among the video capture sources, activates its media source, sets
//! the native media type of the chosen mode on the source's video stream,
//! and reads it with an `IMFSourceReader`. The reader is asked for NV12,
//! or for RGB32 from its own converter (YUY2, UYVY, and Motion JPEG
//! through the system's decoder), and for P010 when the mode says it is
//! HDR (ADR-0303); each picture is converted to BGRA on
//! the CPU, as video files are (ADR-0193), and handed to the scene inputs
//! like any other frame.
//!
//! The reader runs in its asynchronous mode: each sample is asked for, and
//! handed over by a callback when it comes. No thread waits inside Media
//! Foundation, so a driver that stalls, or a card without a signal, is a
//! gap that ends after [`READ_WAIT`], and closing the stream shuts the
//! media source down and lets the reader go with every buffer it holds. A
//! read made synchronously on a thread of its own did not always end with
//! the source: each camera closed left its thread, its reader and its
//! buffers behind for as long as the app ran. The process's multithreaded
//! COM apartment is joined and Media Foundation started for as long as
//! the stream and its reader live. An unplugged device makes
//! the read fail with "device invalidated", a device taken by another
//! application with "preempted" or "failed to start streaming": both are
//! reported as port errors, never with the device's name or link.

// `#[implement]` generates `#[inline(always)]` conversions.
#![allow(clippy::inline_always)]

use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use openrecord_application::ports::video_devices::capture::{
    VideoDeviceCapture, VideoDeviceStream,
};
use openrecord_application::ports::video_devices::{
    VideoDeviceError, VideoDeviceId, VideoDeviceMode,
};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};
use tracing::warn;
use windows::core::{implement, Ref, BOOL, HRESULT};
use windows::Win32::Foundation::ERROR_SHARING_VIOLATION;
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, IMFMediaEvent, IMFMediaSource, IMFMediaType, IMFSample,
    IMFSourceReader, IMFSourceReaderCallback, IMFSourceReaderCallback_Impl, IMFStreamDescriptor,
    MFCreateAttributes, MFCreateSourceReaderFromMediaSource,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, MF_E_HW_MFT_FAILED_START_STREAMING,
    MF_E_VIDEO_DEVICE_LOCKED, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MF_SOURCE_READERF_STREAMTICK,
    MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_ASYNC_CALLBACK,
    MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
};

use super::video_devices::{device_error, mode_of, read_string, DeviceSources, MfRuntime, BACKEND};
use crate::video_file::yuv::Area;
use crate::video_file::{choose_output, convert, geometry, Geometry};

/// Media Foundation's time unit, in nanoseconds.
const UNIT_NS: i64 = 100;

/// How long [`MfDeviceStream`] waits for a picture before it says there is
/// none this time.
const READ_WAIT: Duration = Duration::from_millis(250);

/// How long closing a stream waits for its reader to be let go, once the
/// media source is shut down.
const CLOSE_WAIT: Duration = Duration::from_secs(1);

/// Samples in a row whose pictures cannot be read before the stream
/// counts as failed, so the source says so instead of waiting.
const MAX_UNREADABLE: u32 = 60;

/// Opens cameras and capture cards with Media Foundation.
#[derive(Debug, Default, Clone, Copy)]
pub struct MediaFoundationVideoCapture;

impl MediaFoundationVideoCapture {
    /// A capture backend. Nothing is started until a device is opened.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl VideoDeviceCapture for MediaFoundationVideoCapture {
    fn backend_id(&self) -> &'static str {
        BACKEND
    }

    fn open(
        &self,
        id: &VideoDeviceId,
        mode: VideoDeviceMode,
    ) -> Result<Box<dyn VideoDeviceStream>, VideoDeviceError> {
        MfDeviceStream::open(id, mode).map(|stream| Box::new(stream) as Box<dyn VideoDeviceStream>)
    }
}

/// The port error for a failed open or read: a device held by another
/// application is [`VideoDeviceError::Busy`], besides the errors every
/// device call maps.
fn capture_error(action: &str, code: HRESULT) -> VideoDeviceError {
    let held = [
        MF_E_HW_MFT_FAILED_START_STREAMING,
        MF_E_VIDEO_DEVICE_LOCKED,
        ERROR_SHARING_VIOLATION.to_hresult(),
    ];
    if held.contains(&code) {
        return VideoDeviceError::Busy;
    }
    device_error(action, code)
}

/// What reading the device once gave.
type Read = Result<Option<VideoFrame>, VideoDeviceError>;

/// A running stream of one device.
struct MfDeviceStream {
    source: IMFMediaSource,
    /// What made the source; none in the tests, which make their own.
    activate: Option<IMFActivate>,
    /// Present until the stream is dropped.
    reader: Option<DeviceReader>,
    // Dropped last: the source needs Media Foundation.
    _runtime: MfRuntime,
}

// SAFETY: the process joined the multithreaded apartment
// (`CoIncrementMTAUsage` in `MfRuntime`), in which the media source, the
// activation object and the source reader are free-threaded; the stream is
// moved once, before any read, to the session thread that reads it.
unsafe impl Send for MfDeviceStream {}

/// One answer of the reader to a sample asked for.
struct Delivered {
    status: HRESULT,
    flags: u32,
    sample: Option<IMFSample>,
}

// SAFETY: samples are free-threaded in the multithreaded apartment (see
// `MfDeviceStream`), and this one is handed over, not shared.
unsafe impl Send for Delivered {}

/// Passes the reader's samples on. Called on Media Foundation's own
/// threads.
#[implement(IMFSourceReaderCallback)]
struct Handover {
    samples: Sender<Delivered>,
}

impl IMFSourceReaderCallback_Impl for Handover_Impl {
    fn OnReadSample(
        &self,
        status: HRESULT,
        _: u32,
        flags: u32,
        _: i64,
        sample: Ref<'_, IMFSample>,
    ) -> windows::core::Result<()> {
        // One sample is asked for at a time, so there is room; a stream
        // that was dropped takes nothing more.
        let _ = self.samples.try_send(Delivered {
            status,
            flags,
            sample: sample.cloned(),
        });
        Ok(())
    }

    fn OnFlush(&self, _: u32) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnEvent(&self, _: u32, _: Ref<'_, IMFMediaEvent>) -> windows::core::Result<()> {
        Ok(())
    }
}

/// The source reader of a stream.
struct DeviceReader {
    reader: IMFSourceReader,
    samples: Receiver<Delivered>,
    /// Whether a sample was asked for and has not come yet.
    asked: bool,
    geometry: Geometry,
    /// Samples in a row whose picture could not be read.
    unreadable: u32,
    // Dropped last: the reader needs Media Foundation, also when it is let
    // go after the stream.
    _runtime: MfRuntime,
}

// SAFETY: as for the stream: the source reader is free-threaded in the
// multithreaded apartment, and is used by one thread at a time.
unsafe impl Send for DeviceReader {}

fn stream_index() -> u32 {
    MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned()
}

impl MfDeviceStream {
    fn open(id: &VideoDeviceId, mode: VideoDeviceMode) -> Result<Self, VideoDeviceError> {
        let runtime = MfRuntime::acquire()?;
        let sources = DeviceSources::enumerate()?;
        let activate = sources
            .as_slice()
            .iter()
            .flatten()
            .find(|activate| {
                read_string(
                    activate,
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
                )
                .is_some_and(|link| link.eq_ignore_ascii_case(id.as_str()))
            })
            .cloned()
            .ok_or(VideoDeviceError::NotFound)?;
        drop(sources);
        // SAFETY: a valid activation object from `MFEnumDeviceSources`;
        // the source it creates is shut down in drop or below.
        let source: IMFMediaSource = unsafe { activate.ActivateObject() }
            .map_err(|error| capture_error("activating the device", error.code()))?;
        Self::over(source, Some(activate), mode, runtime)
    }

    /// Read `source` in `mode`. It is shut down when it cannot be, as when
    /// the stream is dropped.
    fn over(
        source: IMFMediaSource,
        activate: Option<IMFActivate>,
        mode: VideoDeviceMode,
        runtime: MfRuntime,
    ) -> Result<Self, VideoDeviceError> {
        match MfRuntime::acquire().and_then(|share| DeviceReader::open(&source, mode, share)) {
            Ok(reader) => Ok(Self {
                source,
                activate,
                reader: Some(reader),
                _runtime: runtime,
            }),
            Err(error) => {
                shut_down(&source, activate.as_ref());
                Err(error)
            }
        }
    }
}

impl VideoDeviceStream for MfDeviceStream {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoDeviceError> {
        self.reader
            .as_mut()
            .map_or(Ok(None), |reader| reader.next_frame(READ_WAIT))
    }
}

impl Drop for MfDeviceStream {
    fn drop(&mut self) {
        // The media source takes calls from any thread: shutting it down
        // lets the device go.
        shut_down(&self.source, self.activate.as_ref());
        // Letting the reader go calls into the device's driver: not on
        // this thread, which other sources and the exit wait for.
        let reader = self.reader.take();
        let (done, ended) = crossbeam_channel::bounded::<()>(0);
        let closing = std::thread::Builder::new()
            .name("openrecord-video-device-close".to_owned())
            .spawn(move || {
                drop(reader);
                drop(done);
            });
        if closing.is_ok() && ended.recv_timeout(CLOSE_WAIT) == Err(RecvTimeoutError::Timeout) {
            warn!("a video device is slow to close");
        }
    }
}

impl DeviceReader {
    fn open(
        source: &IMFMediaSource,
        mode: VideoDeviceMode,
        runtime: MfRuntime,
    ) -> Result<Self, VideoDeviceError> {
        // Room for a sample more than is ever asked for.
        let (sender, samples) = crossbeam_channel::bounded(2);
        let callback = Handover { samples: sender }.into();
        let (reader, geometry) = open_reader(source, mode, &callback)?;
        Ok(Self {
            reader,
            samples,
            asked: false,
            geometry,
            unreadable: 0,
            _runtime: runtime,
        })
    }

    /// Ask for the next sample, unless one is on its way.
    fn ask(&mut self) -> Result<(), VideoDeviceError> {
        if !self.asked {
            // SAFETY: asynchronous mode: every out-parameter must be null;
            // the callback of the reader gets the answer.
            unsafe {
                self.reader
                    .ReadSample(stream_index(), 0, None, None, None, None)
            }
            .map_err(|error| capture_error("reading the device", error.code()))?;
            self.asked = true;
        }
        Ok(())
    }

    /// The next sample of the stream, or `None` for a gap or when none
    /// comes within `wait`.
    fn read(&mut self, wait: Duration) -> Result<Option<IMFSample>, VideoDeviceError> {
        self.ask()?;
        let Ok(Delivered {
            status,
            flags,
            sample,
        }) = self.samples.recv_timeout(wait)
        else {
            return Ok(None);
        };
        self.asked = false;
        status
            .ok()
            .map_err(|error| capture_error("reading the device", error.code()))?;
        if flags & MF_SOURCE_READERF_ERROR.0.cast_unsigned() != 0 {
            return Err(VideoDeviceError::Backend {
                backend: BACKEND,
                message: "the device's stream failed".to_owned(),
            });
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0.cast_unsigned() != 0 {
            return Err(VideoDeviceError::Backend {
                backend: BACKEND,
                message: "the device's stream ended".to_owned(),
            });
        }
        if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0.cast_unsigned() != 0 {
            self.geometry = geometry(&self.reader).map_err(|_| VideoDeviceError::Backend {
                backend: BACKEND,
                message: "the device changed its format".to_owned(),
            })?;
        }
        if flags & MF_SOURCE_READERF_STREAMTICK.0.cast_unsigned() != 0 {
            return Ok(None);
        }
        Ok(sample)
    }

    /// Wait for the next picture; `None` for a gap.
    fn next_frame(&mut self, wait: Duration) -> Read {
        let Some(sample) = self.read(wait)? else {
            return Ok(None);
        };
        // The device works on the next one while this one is converted. A
        // refusal is said by the next read.
        let _ = self.ask();
        // A picture that cannot be read is skipped, as a gap, unless no
        // picture can be.
        let frame = sample_frame(&sample, &self.geometry);
        self.unreadable = match frame {
            Some(_) => 0,
            None => self.unreadable + 1,
        };
        if self.unreadable >= MAX_UNREADABLE {
            return Err(VideoDeviceError::Backend {
                backend: BACKEND,
                message: "the device's pictures cannot be read".to_owned(),
            });
        }
        Ok(frame)
    }
}

/// Shut the media source down, which lets the device go at once.
fn shut_down(source: &IMFMediaSource, activate: Option<&IMFActivate>) {
    // SAFETY: the source this stream activated, shut down once; the
    // activation object then releases what it holds for it. Failures
    // leave nothing to undo.
    unsafe {
        let _ = source.Shutdown();
        if let Some(activate) = activate {
            let _ = activate.ShutdownObject();
        }
    }
}

/// Set `mode` on the device's video stream and create a reader that
/// hands NV12, P010 or RGB32 pictures of it to `callback`.
fn open_reader(
    source: &IMFMediaSource,
    mode: VideoDeviceMode,
    callback: &IMFSourceReaderCallback,
) -> Result<(IMFSourceReader, Geometry), VideoDeviceError> {
    let native = select_mode(source, mode)?;
    let mut attributes: Option<IMFAttributes> = None;
    // SAFETY: the out pointer is a local; two attributes.
    unsafe { MFCreateAttributes(&raw mut attributes, 2) }
        .map_err(|error| capture_error("creating attributes", error.code()))?;
    let attributes = attributes.ok_or_else(|| capture_error("creating attributes", HRESULT(0)))?;
    // SAFETY: attributes of the store just created: the reader's own
    // converter gives RGB32 from YUY2 and decoded Motion JPEG; the store
    // and then the reader hold the callback.
    unsafe {
        attributes
            .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
            .and_then(|()| attributes.SetUnknown(&MF_SOURCE_READER_ASYNC_CALLBACK, callback))
    }
    .map_err(|error| capture_error("creating attributes", error.code()))?;
    // SAFETY: a live media source and attribute store.
    let reader = unsafe { MFCreateSourceReaderFromMediaSource(source, &attributes) }
        .map_err(|error| capture_error("creating the reader", error.code()))?;
    // SAFETY: the reader is live; the stream constants are valid for every
    // reader.
    unsafe {
        let _ = reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0.cast_unsigned(), false);
        reader.SetStreamSelection(stream_index(), true)
    }
    .map_err(|error| capture_error("selecting the video stream", error.code()))?;
    choose_output(&reader, Some(&native)).map_err(|_| VideoDeviceError::Backend {
        backend: BACKEND,
        message: "no decoder or converter takes the device's format".to_owned(),
    })?;
    let geometry = geometry(&reader).map_err(|_| VideoDeviceError::Backend {
        backend: BACKEND,
        message: "reading the output format failed".to_owned(),
    })?;
    Ok((reader, geometry))
}

/// Make `mode` the current media type of the source's first video stream
/// that offers it, and return that native type.
fn select_mode(
    source: &IMFMediaSource,
    mode: VideoDeviceMode,
) -> Result<IMFMediaType, VideoDeviceError> {
    // SAFETY: a live media source; the descriptor is read and its stream
    // selection set before the reader starts it.
    let presentation = unsafe { source.CreatePresentationDescriptor() }
        .map_err(|error| capture_error("reading the presentation", error.code()))?;
    // SAFETY: as above.
    let streams = unsafe { presentation.GetStreamDescriptorCount() }
        .map_err(|error| capture_error("counting the streams", error.code()))?;
    for index in 0..streams {
        let mut selected = BOOL::default();
        let mut stream: Option<IMFStreamDescriptor> = None;
        // SAFETY: `index` is below the count; both out pointers point to
        // locals that outlive the call.
        unsafe {
            presentation.GetStreamDescriptorByIndex(index, &raw mut selected, &raw mut stream)
        }
        .map_err(|error| capture_error("reading a stream", error.code()))?;
        let Some(stream) = stream else {
            continue;
        };
        // SAFETY: a live stream descriptor.
        let handler = unsafe { stream.GetMediaTypeHandler() }
            .map_err(|error| capture_error("reading the media types", error.code()))?;
        // SAFETY: as above.
        let count = unsafe { handler.GetMediaTypeCount() }
            .map_err(|error| capture_error("counting the media types", error.code()))?;
        for type_index in 0..count {
            // SAFETY: `type_index` is below the count.
            let Ok(media_type) = (unsafe { handler.GetMediaTypeByIndex(type_index) }) else {
                continue;
            };
            if mode_of(&media_type) != Some(mode) {
                continue;
            }
            // SAFETY: a native type of this very handler; the source is not
            // started yet.
            unsafe { handler.SetCurrentMediaType(&media_type) }
                .map_err(|error| capture_error("setting the mode", error.code()))?;
            return Ok(media_type);
        }
    }
    Err(VideoDeviceError::Backend {
        backend: BACKEND,
        message: "the device no longer offers the mode".to_owned(),
    })
}

/// The BGRA frame of a sample, or `None` when its buffer cannot be read.
fn sample_frame(sample: &IMFSample, geometry: &Geometry) -> Option<VideoFrame> {
    // SAFETY: a live sample from the reader; absent times read as zero.
    let at = unsafe { sample.GetSampleTime() }.unwrap_or(0);
    // SAFETY: as above.
    let buffer = unsafe { sample.ConvertToContiguousBuffer() }.ok()?;
    let mut data = std::ptr::null_mut();
    let mut length = 0_u32;
    // SAFETY: valid out-parameters; the buffer stays locked until Unlock
    // below.
    unsafe { buffer.Lock(&raw mut data, None, Some(&raw mut length)) }.ok()?;
    // SAFETY: a locked buffer exposes `length` bytes at `data` until
    // Unlock.
    let bytes = unsafe { std::slice::from_raw_parts(data, length as usize) };
    let frame = frame_of(bytes, geometry, at);
    // SAFETY: balances the Lock above; `bytes` is not used past here.
    let _ = unsafe { buffer.Unlock() };
    frame
}

/// The BGRA frame of the bytes of a sample's contiguous buffer, stamped
/// with the sample's time in 100 ns units, or `None` when the buffer is
/// too short for its format.
fn frame_of(bytes: &[u8], geometry: &Geometry, at_units: i64) -> Option<VideoFrame> {
    let pixels = convert(bytes, geometry)?;
    let Area { width, height, .. } = geometry.area;
    Some(VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data: std::sync::Arc::from(pixels.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(at_units.max(0).saturating_mul(UNIT_NS)),
    })
}

#[cfg(test)]
#[path = "device_capture_tests.rs"]
mod tests;
