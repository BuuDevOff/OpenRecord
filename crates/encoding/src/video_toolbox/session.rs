//! One `VTCompressionSession`: its properties, its pictures and what its
//! callback hands back (macOS, ADR-0386).
//!
//! The callback runs on a thread of VideoToolbox. It copies the encoded
//! bytes into a queue and returns; the encoder reads the queue from
//! [`Session::take`]. Each frame goes in with a number of the caller's,
//! which comes back with its packet.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType,
};
use objc2_core_media::{
    kCMTimeInvalid, CMFormatDescription, CMSampleBuffer, CMTime,
    CMVideoFormatDescriptionGetH264ParameterSetAtIndex,
    CMVideoFormatDescriptionGetHEVCParameterSetAtIndex,
};
use objc2_core_video::{
    kCVPixelBufferHeightKey, kCVPixelBufferIOSurfacePropertiesKey,
    kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey,
    kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
    kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, CVAttachmentMode, CVPixelBuffer,
    CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane,
    CVPixelBufferGetHeightOfPlane, CVPixelBufferGetWidthOfPlane, CVPixelBufferLockBaseAddress,
    CVPixelBufferLockFlags, CVPixelBufferPool, CVPixelBufferUnlockBaseAddress,
};
use objc2_video_toolbox::{
    kVTEncodeFrameOptionKey_ForceKeyFrame, VTCompressionSession, VTEncodeInfoFlags,
    VTSessionSetProperty,
};
use openrecord_application::ports::encoding::VideoCodec;

use super::framework::{codec_type, created, specification, Properties};

/// What became of a frame.
#[derive(Debug)]
pub enum Output {
    /// Its packet: NAL units after 4-byte lengths, and the parameter sets
    /// it is decoded with.
    Packet {
        /// The number the frame went in with.
        number: i64,
        /// The access unit.
        data: Vec<u8>,
        /// The stream's parameter sets, in order.
        parameter_sets: Vec<Vec<u8>>,
    },
    /// The encoder left the frame out to keep its data rate.
    Dropped {
        /// The number the frame went in with.
        number: i64,
    },
    /// The frame was not encoded.
    Failed {
        /// The number the frame went in with.
        number: i64,
        /// VideoToolbox's status.
        status: i32,
    },
}

/// The queue the callback fills.
#[derive(Debug)]
struct Outputs {
    codec: VideoCodec,
    queue: Mutex<Vec<Output>>,
    arrived: Condvar,
}

impl Outputs {
    fn lock(&self) -> MutexGuard<'_, Vec<Output>> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The NV12 bytes of a picture: rows of `stride` bytes, the interleaved
/// chroma plane after `height` luma rows. The caller checked that `data`
/// holds them.
#[derive(Debug, Clone, Copy)]
pub struct Nv12<'a> {
    /// The bytes.
    pub data: &'a [u8],
    /// Pixels in a row.
    pub width: usize,
    /// Luma rows.
    pub height: usize,
    /// Bytes from one row to the next.
    pub stride: usize,
}

/// A running compression session.
pub struct Session {
    compression: CFRetained<VTCompressionSession>,
    /// The reference the callback uses is a second one, taken back once
    /// the session is invalidated.
    outputs: Arc<Outputs>,
    callback: *const Outputs,
    /// What every picture says of its colour.
    attachments: Vec<(&'static CFString, &'static CFString)>,
}

// SAFETY: a compression session and its pool have no thread affinity;
// `&mut self` on what changes them keeps calls on one thread at a time,
// and the callback only touches `Outputs`, which is `Sync`.
unsafe impl Send for Session {}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").finish_non_exhaustive()
    }
}

/// What a session is opened with.
#[derive(Debug, Clone)]
pub struct SessionConfig {
    /// H.264 or HEVC.
    pub codec: VideoCodec,
    /// The Mac's hardware encoder, or Apple's software one.
    pub hardware: bool,
    /// Pixels in a row.
    pub width: u32,
    /// Rows.
    pub height: u32,
    /// Whether the samples use the full range.
    pub full_range: bool,
    /// Key and value of each colour attachment of the pictures.
    pub attachments: Vec<(&'static CFString, &'static CFString)>,
}

/// The status of an argument this backend cannot pass on.
const PARAMETER_ERROR: i32 = -12_902;

impl Session {
    /// Create a session.
    ///
    /// # Errors
    ///
    /// VideoToolbox's status.
    pub fn create(config: &SessionConfig) -> Result<Self, i32> {
        let codec = codec_type(config.codec).ok_or(PARAMETER_ERROR)?;
        let width = i32::try_from(config.width).map_err(|_| PARAMETER_ERROR)?;
        let height = i32::try_from(config.height).map_err(|_| PARAMETER_ERROR)?;
        let format = if config.full_range {
            kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
        } else {
            kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
        };
        let format = CFNumber::new_i32(format.cast_signed());
        let columns = CFNumber::new_i32(width);
        let rows = CFNumber::new_i32(height);
        // An empty dictionary asks for buffers in IOSurfaces, which the
        // hardware encoder reads with no further copy.
        let surfaces = Properties::empty();
        // SAFETY: reads of constants CoreVideo defines since macOS 10.4.
        let keys = unsafe {
            [
                kCVPixelBufferPixelFormatTypeKey,
                kCVPixelBufferWidthKey,
                kCVPixelBufferHeightKey,
                kCVPixelBufferIOSurfacePropertiesKey,
            ]
        };
        let values: [&CFType; 4] = [&format, &columns, &rows, &surfaces];
        let source = CFDictionary::from_slices(&keys, &values);
        let outputs = Arc::new(Outputs {
            codec: config.codec,
            queue: Mutex::new(Vec::with_capacity(16)),
            arrived: Condvar::new(),
        });
        let callback = Arc::into_raw(Arc::clone(&outputs));
        let mut session = std::ptr::null_mut();
        // SAFETY: both dictionaries have the string keys and the value
        // types their keys ask for; `encoded` has the callback's
        // signature, and its context is a reference of `outputs` kept
        // until the session is invalidated.
        let status = unsafe {
            VTCompressionSession::create(
                None,
                width,
                height,
                codec,
                Some(specification(config.hardware).as_opaque()),
                Some(source.as_opaque()),
                None,
                Some(encoded),
                callback.cast_mut().cast(),
                NonNull::from(&mut session),
            )
        };
        // SAFETY: on success the function returned a session this call owns.
        let session = unsafe { created(session.cast_const()) };
        match session {
            Some(session) if status == 0 => Ok(Self {
                compression: session,
                outputs,
                callback,
                attachments: config.attachments.clone(),
            }),
            _ => {
                // SAFETY: the reference taken above; no session holds it.
                drop(unsafe { Arc::from_raw(callback) });
                Err(if status == 0 { PARAMETER_ERROR } else { status })
            }
        }
    }

    /// Set the property `key`.
    ///
    /// # Errors
    ///
    /// VideoToolbox's status.
    pub fn set(&self, key: &CFString, value: &CFType) -> Result<(), i32> {
        // SAFETY: a live session; the caller gives a value of the type the
        // property documents, and VideoToolbox checks it.
        checked(unsafe { VTSessionSetProperty(&self.compression, key, Some(value)) })
    }

    /// Set a property that is a list of numbers.
    ///
    /// # Errors
    ///
    /// VideoToolbox's status.
    pub fn set_numbers(&self, key: &CFString, numbers: &[CFRetained<CFNumber>]) -> Result<(), i32> {
        let list = CFArray::from_retained_objects(numbers);
        self.set(key, &list)
    }

    /// Have the encoder take what it needs before the first frame.
    ///
    /// # Errors
    ///
    /// VideoToolbox's status.
    pub fn prepare(&self) -> Result<(), i32> {
        // SAFETY: a live session.
        checked(unsafe { self.compression.prepare_to_encode_frames() })
    }

    /// Encode a copy of `picture` as the frame `number`, shown at `time`
    /// for `duration`, both in `1/timescale` seconds.
    ///
    /// # Errors
    ///
    /// VideoToolbox's or CoreVideo's status; the frame has no output then.
    pub fn encode(
        &mut self,
        picture: Nv12<'_>,
        number: i64,
        (time, duration, timescale): (i64, i64, i32),
        keyframe: bool,
    ) -> Result<(), i32> {
        let buffer = self.buffer(picture)?;
        // SAFETY: a constant VideoToolbox defines since macOS 10.8.
        let key = unsafe { kVTEncodeFrameOptionKey_ForceKeyFrame };
        let force: &CFType = CFBoolean::new(true);
        let options = keyframe.then(|| Properties::from_slices(&[key], &[force]));
        // SAFETY: a live session and a filled buffer it retains; the
        // options hold a boolean for a boolean key; the frame's context is
        // a number carried as a pointer, never read as one.
        checked(unsafe {
            self.compression.encode_frame(
                &buffer,
                CMTime::new(time, timescale),
                CMTime::new(duration, timescale),
                options.as_deref().map(CFDictionary::as_opaque),
                context(number),
                std::ptr::null_mut(),
            )
        })
    }

    /// Wait until every frame has its output in the queue.
    ///
    /// # Errors
    ///
    /// VideoToolbox's status.
    pub fn complete(&self) -> Result<(), i32> {
        // SAFETY: a live session; an invalid time completes every frame.
        checked(unsafe { self.compression.complete_frames(kCMTimeInvalid) })
    }

    /// Move what came out into `out`.
    pub fn take(&self, out: &mut Vec<Output>) {
        out.append(&mut self.outputs.lock());
    }

    /// Wait until something came out, `limit` at most; whether it did.
    pub fn wait(&self, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        let mut queue = self.outputs.lock();
        while queue.is_empty() {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return false;
            };
            queue = self
                .outputs
                .arrived
                .wait_timeout(queue, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        true
    }

    /// A buffer of the session's pool with a copy of `picture`.
    fn buffer(&self, picture: Nv12<'_>) -> Result<CFRetained<CVPixelBuffer>, i32> {
        // SAFETY: a live session.
        let pool = unsafe { self.compression.pixel_buffer_pool() }.ok_or(PARAMETER_ERROR)?;
        let mut buffer = std::ptr::null_mut();
        // SAFETY: a live pool; the buffer pointer is written on success.
        checked(unsafe {
            CVPixelBufferPool::create_pixel_buffer(None, &pool, NonNull::from(&mut buffer))
        })?;
        // SAFETY: the function returned a buffer this call owns.
        let buffer = unsafe { created(buffer.cast_const()) }.ok_or(PARAMETER_ERROR)?;
        fill(&buffer, picture)?;
        for (key, value) in &self.attachments {
            // SAFETY: colour keys of CoreVideo with its own string values.
            unsafe { buffer.set_attachment(key, value, CVAttachmentMode::ShouldPropagate) };
        }
        Ok(buffer)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the frames in flight are finished and the session torn
        // down, so its callback has run for the last time when the
        // reference it used, made by `Arc::into_raw`, is taken back once.
        unsafe {
            let _ = self.compression.complete_frames(kCMTimeInvalid);
            self.compression.invalidate();
            drop(Arc::from_raw(self.callback));
        }
    }
}

const fn checked(status: i32) -> Result<(), i32> {
    if status == 0 {
        Ok(())
    } else {
        Err(status)
    }
}

/// Copy `picture` into `buffer`, row by row: CoreVideo chooses the
/// distance between the rows of each plane.
fn fill(buffer: &CVPixelBuffer, picture: Nv12<'_>) -> Result<(), i32> {
    let Nv12 {
        data,
        width,
        height,
        stride,
    } = picture;
    // SAFETY: a live buffer, unlocked below with the same flags.
    checked(unsafe { CVPixelBufferLockBaseAddress(buffer, CVPixelBufferLockFlags(0)) })?;
    let mut fits = true;
    for (plane, first, rows) in [(0, 0, height), (1, height, height / 2)] {
        let target = CVPixelBufferGetBaseAddressOfPlane(buffer, plane).cast::<u8>();
        let row_bytes = CVPixelBufferGetBytesPerRowOfPlane(buffer, plane);
        let columns = CVPixelBufferGetWidthOfPlane(buffer, plane) * (plane + 1);
        let held = CVPixelBufferGetHeightOfPlane(buffer, plane);
        if target.is_null() || row_bytes < width || columns < width || held < rows {
            fits = false;
            break;
        }
        for row in 0..rows {
            let Some(source) = data.get((first + row) * stride..(first + row) * stride + width)
            else {
                fits = false;
                break;
            };
            // SAFETY: the locked plane has `held >= rows` rows of
            // `row_bytes >= width` bytes; the source slice has `width`
            // bytes and is not part of the buffer.
            unsafe {
                std::ptr::copy_nonoverlapping(source.as_ptr(), target.add(row * row_bytes), width);
            }
        }
    }
    // SAFETY: the buffer locked above, with the same flags.
    let unlocked =
        checked(unsafe { CVPixelBufferUnlockBaseAddress(buffer, CVPixelBufferLockFlags(0)) });
    if fits {
        unlocked
    } else {
        Err(PARAMETER_ERROR)
    }
}

/// The session's output callback.
unsafe extern "C-unwind" fn encoded(
    context: *mut c_void,
    frame: *mut c_void,
    status: i32,
    flags: VTEncodeInfoFlags,
    sample: *mut CMSampleBuffer,
) {
    // SAFETY: the context given to the session, whose reference lives
    // until the session is invalidated.
    let outputs = unsafe { &*context.cast_const().cast::<Outputs>() };
    let number = number_of(frame);
    // SAFETY: null, or a sample valid during the call.
    let sample = unsafe { sample.as_ref() };
    let output = match sample {
        Some(sample) if status == 0 => match packet(outputs.codec, sample) {
            Some((data, parameter_sets)) => Output::Packet {
                number,
                data,
                parameter_sets,
            },
            None => Output::Failed {
                number,
                status: PARAMETER_ERROR,
            },
        },
        _ if status == 0 && flags.contains(VTEncodeInfoFlags::FrameDropped) => {
            Output::Dropped { number }
        }
        _ => Output::Failed {
            number,
            status: if status == 0 { PARAMETER_ERROR } else { status },
        },
    };
    outputs.lock().push(output);
    outputs.arrived.notify_all();
}

/// The bytes of `sample` and its parameter sets.
fn packet(codec: VideoCodec, sample: &CMSampleBuffer) -> Option<(Vec<u8>, Vec<Vec<u8>>)> {
    // SAFETY: reads of a sample valid for the call; the block's bytes are
    // copied into a buffer of the length it reports.
    unsafe {
        let block = sample.data_buffer()?;
        let mut data = vec![0_u8; block.data_length()];
        let target = NonNull::new(data.as_mut_ptr().cast())?;
        if block.copy_data_bytes(0, data.len(), target) != 0 {
            return None;
        }
        let format = sample.format_description()?;
        Some((data, parameter_sets(codec, &format)?))
    }
}

/// The parameter sets of `format`; `None` unless it can be read and its
/// packets use 4-byte lengths.
fn parameter_sets(codec: VideoCodec, format: &CMFormatDescription) -> Option<Vec<Vec<u8>>> {
    let read = |index: usize| {
        let mut data = std::ptr::null();
        let (mut len, mut count, mut length_bytes) = (0_usize, 0_usize, 0_i32);
        let get = match codec {
            VideoCodec::Hevc => CMVideoFormatDescriptionGetHEVCParameterSetAtIndex,
            _ => CMVideoFormatDescriptionGetH264ParameterSetAtIndex,
        };
        // SAFETY: a live format description of this codec; every pointer
        // is to a local the function writes.
        let status = unsafe {
            get(
                format,
                index,
                &raw mut data,
                &raw mut len,
                &raw mut count,
                &raw mut length_bytes,
            )
        };
        if status != 0 || data.is_null() || length_bytes != 4 {
            return None;
        }
        // SAFETY: on success `data` points to `len` bytes the format
        // description owns; they are copied while it is borrowed.
        let set = unsafe { std::slice::from_raw_parts(data, len) }.to_vec();
        Some((set, count))
    };
    let (first, count) = read(0)?;
    let mut sets = vec![first];
    for index in 1..count {
        sets.push(read(index)?.0);
    }
    Some(sets)
}

/// A frame's number as the context its callback receives, never read as a
/// pointer. Every Mac this builds for has 64-bit pointers.
#[allow(clippy::cast_possible_truncation)]
const fn context(number: i64) -> *mut c_void {
    std::ptr::without_provenance_mut(number.cast_unsigned() as usize)
}

/// The number [`context`] carried.
fn number_of(context: *mut c_void) -> i64 {
    (context.addr() as u64).cast_signed()
}
