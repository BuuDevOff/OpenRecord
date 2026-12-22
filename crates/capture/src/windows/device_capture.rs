//! Capturing cameras and capture cards through Media Foundation's source
//! reader (ADR-0271).
//!
//! [`MediaFoundationVideoCapture::open`] finds the device by its symbolic
//! link among the video capture sources, activates its media source, sets
//! the native media type of the chosen mode on the source's video stream,
//! and reads it with an `IMFSourceReader`. The reader is asked for NV12,
//! or for RGB32 from its own converter (YUY2, UYVY, and Motion JPEG
//! through the system's decoder); each picture is converted to BGRA on
//! the CPU, as video files are (ADR-0193), and handed to the scene inputs
//! like any other frame.
//!
//! The reader is read synchronously on a thread of its own, which hands
//! the pictures to the stream: a driver that stalls, or a card without a
//! signal, blocks that thread only, so the stream answers within
//! [`READ_WAIT`] and closing it shuts the media source down, which lets
//! the device go even while a read is stuck. The process's multithreaded
//! COM apartment is joined and Media Foundation started for as long as
//! the stream and its thread live. An unplugged device makes
//! the read fail with "device invalidated", a device taken by another
//! application with "preempted" or "failed to start streaming": both are
//! reported as port errors, never with the device's name or link.

use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use openrecord_application::ports::video_devices::capture::{
    VideoDeviceCapture, VideoDeviceStream,
};
use openrecord_application::ports::video_devices::{
    VideoDeviceError, VideoDeviceId, VideoDeviceMode,
};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};
use windows::core::{BOOL, HRESULT};
use windows::Win32::Foundation::ERROR_SHARING_VIOLATION;
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, IMFMediaSource, IMFMediaType, IMFSample, IMFSourceReader,
    IMFStreamDescriptor, MFCreateAttributes, MFCreateSourceReaderFromMediaSource,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, MF_E_HW_MFT_FAILED_START_STREAMING,
    MF_E_VIDEO_DEVICE_LOCKED, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MF_SOURCE_READERF_STREAMTICK,
    MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM,
};

use super::video_devices::{device_error, mode_of, read_string, DeviceSources, MfRuntime, BACKEND};
use crate::video_file::yuv::Area;
use crate::video_file::{choose_output, convert, geometry, Geometry};

/// Media Foundation's time unit, in nanoseconds.
const UNIT_NS: i64 = 100;

/// How long [`MfDeviceStream`] waits for a picture before it says there is
/// none this time.
const READ_WAIT: Duration = Duration::from_millis(250);

/// How long closing a stream waits for its reading thread to end, once the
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
    activate: IMFActivate,
    reads: Reads,
    // Dropped last: the source needs Media Foundation.
    _runtime: MfRuntime,
}

// SAFETY: the process joined the multithreaded apartment
// (`CoIncrementMTAUsage` in `MfRuntime`), in which the media source and
// the activation object are free-threaded; the stream is moved once,
// before any call, to the session thread that reads it.
unsafe impl Send for MfDeviceStream {}

/// Reads made on a thread of their own, taken one at a time.
struct Reads {
    results: Receiver<Read>,
}

impl Reads {
    /// Call `read` on a new thread until it fails or this is dropped. At
    /// most one result waits to be taken.
    fn spawn(mut read: impl FnMut() -> Read + Send + 'static) -> Result<Self, VideoDeviceError> {
        let (sender, results): (Sender<Read>, _) = crossbeam_channel::bounded(1);
        std::thread::Builder::new()
            .name("openrecord-video-device-read".to_owned())
            .spawn(move || loop {
                let result = read();
                let over = result.is_err();
                if sender.send(result).is_err() || over {
                    break;
                }
            })
            .map_err(|_| VideoDeviceError::Backend {
                backend: BACKEND,
                message: "the reading thread did not start".to_owned(),
            })?;
        Ok(Self { results })
    }

    /// The next result, or no picture when none comes within `wait`.
    fn next(&self, wait: Duration) -> Read {
        match self.results.recv_timeout(wait) {
            Ok(result) => result,
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(VideoDeviceError::Backend {
                backend: BACKEND,
                message: "the device's stream ended".to_owned(),
            }),
        }
    }

    /// Wait until the thread ended, for `wait` in all; one stuck in a read
    /// is left behind, and ends when its read does.
    fn settle(&self, wait: Duration) {
        let deadline = Instant::now() + wait;
        while self.results.recv_deadline(deadline).is_ok() {}
    }
}

/// The source reader of a stream, on the thread that reads it.
struct DeviceReader {
    reader: IMFSourceReader,
    geometry: Geometry,
    /// Samples in a row whose picture could not be read.
    unreadable: u32,
    // Dropped last: the reader needs Media Foundation, also when the
    // stream went before a stuck read ended.
    _runtime: MfRuntime,
}

// SAFETY: as for the stream: the source reader is free-threaded in the
// multithreaded apartment, and is moved once, before any read, to the
// thread that reads it.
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
        let reads = MfRuntime::acquire().and_then(|share| {
            let (reader, geometry) = open_reader(&source, mode)?;
            let mut reader = DeviceReader {
                reader,
                geometry,
                unreadable: 0,
                _runtime: share,
            };
            Reads::spawn(move || reader.next_frame())
        });
        match reads {
            Ok(reads) => Ok(Self {
                source,
                activate,
                reads,
                _runtime: runtime,
            }),
            Err(error) => {
                shut_down(&source, &activate);
                Err(error)
            }
        }
    }
}

impl VideoDeviceStream for MfDeviceStream {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoDeviceError> {
        self.reads.next(READ_WAIT)
    }
}

impl Drop for MfDeviceStream {
    fn drop(&mut self) {
        // The media source takes calls from any thread: shutting it down
        // lets the device go and ends a read in progress.
        shut_down(&self.source, &self.activate);
        self.reads.settle(CLOSE_WAIT);
    }
}

impl DeviceReader {
    /// The next sample of the stream, or `None` for a gap.
    fn read(&mut self) -> Result<Option<IMFSample>, VideoDeviceError> {
        let mut flags = 0_u32;
        let mut sample: Option<IMFSample> = None;
        // SAFETY: valid out-parameters; synchronous mode (no callback).
        unsafe {
            self.reader.ReadSample(
                stream_index(),
                0,
                None,
                Some(&raw mut flags),
                None,
                Some(&raw mut sample),
            )
        }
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
            self.geometry = geometry(&self.reader, self.geometry.output).map_err(|_| {
                VideoDeviceError::Backend {
                    backend: BACKEND,
                    message: "the device changed its format".to_owned(),
                }
            })?;
        }
        if flags & MF_SOURCE_READERF_STREAMTICK.0.cast_unsigned() != 0 {
            return Ok(None);
        }
        Ok(sample)
    }

    /// Wait for the next picture; `None` for a gap.
    fn next_frame(&mut self) -> Read {
        let Some(sample) = self.read()? else {
            return Ok(None);
        };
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
fn shut_down(source: &IMFMediaSource, activate: &IMFActivate) {
    // SAFETY: the source this stream activated, shut down once; the
    // activation object then releases what it holds for it. Failures
    // leave nothing to undo.
    unsafe {
        let _ = source.Shutdown();
        let _ = activate.ShutdownObject();
    }
}

/// Set `mode` on the device's video stream and create a reader that
/// hands NV12 or RGB32 pictures of it.
fn open_reader(
    source: &IMFMediaSource,
    mode: VideoDeviceMode,
) -> Result<(IMFSourceReader, Geometry), VideoDeviceError> {
    let native = select_mode(source, mode)?;
    let mut attributes: Option<IMFAttributes> = None;
    // SAFETY: the out pointer is a local; one attribute.
    unsafe { MFCreateAttributes(&raw mut attributes, 1) }
        .map_err(|error| capture_error("creating attributes", error.code()))?;
    let attributes = attributes.ok_or_else(|| capture_error("creating attributes", HRESULT(0)))?;
    // SAFETY: a UINT32 attribute of the store just created: the reader's
    // own converter gives RGB32 from YUY2 and decoded Motion JPEG.
    unsafe { attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1) }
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
    let output = choose_output(&reader, Some(&native)).map_err(|_| VideoDeviceError::Backend {
        backend: BACKEND,
        message: "no decoder or converter takes the device's format".to_owned(),
    })?;
    let geometry = geometry(&reader, output).map_err(|_| VideoDeviceError::Backend {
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
