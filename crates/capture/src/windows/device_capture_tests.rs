//! The Media Foundation device capture without a device: synthetic
//! buffers laid out as a camera's `IMFSample` hands them (NV12 rows with
//! a padded pitch, RGB32 stored bottom-up) become BGRA frames, and the
//! errors of an unplugged or held device become port errors.

use windows::Win32::Foundation::{ERROR_DEVICE_REMOVED, E_ACCESSDENIED, E_FAIL};
use windows::Win32::Media::MediaFoundation::{
    MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED, MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED,
};

use openrecord_media_core::hdr::{HdrOptions, P010ToBgra};

use super::*;
use crate::video_file::yuv::YuvMatrix;
use crate::video_file::Output;

fn area(width: u32, height: u32) -> Area {
    Area {
        x: 0,
        y: 0,
        width,
        height,
    }
}

fn pixels(frame: &VideoFrame) -> (u32, u32, Vec<u8>, i64) {
    match frame {
        VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data,
            pts,
            ..
        } => {
            assert_eq!(*format, PixelFormat::Bgra8);
            assert_eq!(*stride, width * 4);
            (*width, *height, data.to_vec(), pts.as_nanos().unwrap())
        }
        VideoFrame::Gpu { .. } => panic!("a device frame must be on the CPU"),
    }
}

#[test]
fn an_nv12_sample_with_a_padded_pitch_becomes_bgra() {
    // 4 × 2 NV12 as a camera hands it: luma rows of 8 bytes (4 used),
    // then one chroma row of 8 bytes. Left half black, right half white,
    // no colour, limited range.
    let mut bytes = vec![0_u8; 8 * 2 + 8];
    for row in 0..2 {
        bytes[row * 8..row * 8 + 4].copy_from_slice(&[16, 16, 235, 235]);
    }
    bytes[16..20].copy_from_slice(&[128, 128, 128, 128]);
    let geometry = Geometry {
        output: Output::Nv12,
        coded: (4, 2),
        area: area(4, 2),
        matrix: YuvMatrix::Bt601,
        full_range: false,
        ten_bit: None,
    };
    let frame = frame_of(&bytes, &geometry, 333_667).unwrap();
    let (width, height, data, pts) = pixels(&frame);
    assert_eq!((width, height), (4, 2));
    assert_eq!(pts, 33_366_700, "100 ns units become nanoseconds");
    for row in data.as_chunks::<16>().0 {
        assert_eq!(&row[..8], &[0, 0, 0, 255, 0, 0, 0, 255]);
        assert_eq!(&row[8..], &[255, 255, 255, 255, 255, 255, 255, 255]);
    }
}

#[test]
fn an_hdr10_sample_is_tone_mapped_to_sdr() {
    // 4 × 2 P010 as a capture card hands it: luma rows of 12 bytes (8
    // used), then one chroma row. Left half black, right half the 1000
    // cd/m² peak assumed when the card states none, no colour.
    let sample = |code: u16| (code << 6).to_le_bytes();
    let mut bytes = Vec::new();
    for _ in 0..2 {
        for code in [64, 64, 723, 723] {
            bytes.extend_from_slice(&sample(code));
        }
        bytes.extend_from_slice(&[0; 4]);
    }
    for _ in 0..4 {
        bytes.extend_from_slice(&sample(512));
    }
    bytes.extend_from_slice(&[0; 4]);
    let geometry = Geometry {
        output: Output::P010,
        coded: (4, 2),
        area: area(4, 2),
        matrix: YuvMatrix::Bt709,
        full_range: false,
        ten_bit: Some(std::sync::Arc::new(
            P010ToBgra::new(ColorSpace::BT2020_HDR10, HdrOptions::default()).unwrap(),
        )),
    };
    let (width, height, data, _) = pixels(&frame_of(&bytes, &geometry, 0).unwrap());
    assert_eq!((width, height), (4, 2));
    for row in data.as_chunks::<16>().0 {
        assert_eq!(&row[..8], &[0, 0, 0, 255, 0, 0, 0, 255]);
        assert!(row[8..].iter().all(|&c| c >= 254), "{row:?}");
    }
    // Short of its chroma row: no frame rather than a wrong one.
    assert!(frame_of(&bytes[..20], &geometry, 0).is_none());
}

#[test]
fn an_rgb32_sample_stored_bottom_up_is_turned_upright_and_opaque() {
    // 2 × 2 BGRX, the bottom row first in memory.
    let bytes = [
        1, 2, 3, 0, 4, 5, 6, 0, // bottom row
        7, 8, 9, 0, 10, 11, 12, 0, // top row
    ];
    let geometry = Geometry {
        output: Output::Rgb32 { bottom_up: true },
        coded: (2, 2),
        area: area(2, 2),
        matrix: YuvMatrix::Bt709,
        full_range: false,
        ten_bit: None,
    };
    let (_, _, data, _) = pixels(&frame_of(&bytes, &geometry, 0).unwrap());
    assert_eq!(
        data,
        [7, 8, 9, 255, 10, 11, 12, 255, 1, 2, 3, 255, 4, 5, 6, 255]
    );
}

#[test]
fn a_sample_too_short_for_its_format_gives_no_frame() {
    let geometry = Geometry {
        output: Output::Rgb32 { bottom_up: false },
        coded: (4, 4),
        area: area(4, 4),
        matrix: YuvMatrix::Bt709,
        full_range: false,
        ten_bit: None,
    };
    assert!(frame_of(&[0; 12], &geometry, 0).is_none());
}

#[test]
fn a_negative_sample_time_is_stamped_at_zero() {
    let geometry = Geometry {
        output: Output::Rgb32 { bottom_up: false },
        coded: (1, 1),
        area: area(1, 1),
        matrix: YuvMatrix::Bt709,
        full_range: false,
        ten_bit: None,
    };
    let (_, _, _, pts) = pixels(&frame_of(&[1, 2, 3, 0], &geometry, -5).unwrap());
    assert_eq!(pts, 0);
}

#[test]
fn a_device_held_elsewhere_unplugged_or_refused_maps_to_port_errors() {
    for held in [
        MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED,
        MF_E_HW_MFT_FAILED_START_STREAMING,
        MF_E_VIDEO_DEVICE_LOCKED,
        ERROR_SHARING_VIOLATION.to_hresult(),
    ] {
        assert_eq!(capture_error("x", held), VideoDeviceError::Busy, "{held:?}");
    }
    for gone in [
        MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED,
        ERROR_DEVICE_REMOVED.to_hresult(),
    ] {
        assert_eq!(capture_error("x", gone), VideoDeviceError::NotFound);
    }
    assert_eq!(
        capture_error("x", E_ACCESSDENIED),
        VideoDeviceError::AccessDenied
    );
    assert_eq!(
        capture_error("reading the device", E_FAIL).to_string(),
        "media-foundation failed: reading the device failed with HRESULT 0x80004005"
    );
}

#[test]
fn the_capture_names_its_backend() {
    assert_eq!(
        MediaFoundationVideoCapture::new().backend_id(),
        "media-foundation"
    );
}

/// A camera made here: a media source of one RGB32 stream that gives
/// `samples` pictures, then stalls, as a driver without a signal does.
mod stalled {
    // `#[implement]` generates `#[inline(always)]` conversions.
    #![allow(clippy::inline_always)]

    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};

    use windows::core::{implement, IUnknown, IUnknownImpl, Interface, Ref, GUID, HRESULT};
    use windows::Win32::Media::MediaFoundation::{
        IMFAsyncCallback, IMFAsyncResult, IMFMediaEvent, IMFMediaEventGenerator_Impl,
        IMFMediaEventQueue, IMFMediaSource, IMFMediaSource_Impl, IMFMediaStream,
        IMFMediaStream_Impl, IMFPresentationDescriptor, IMFStreamDescriptor, MEMediaSample,
        MENewStream, MESourceStarted, MEStreamStarted, MFCreateEventQueue, MFCreateMediaType,
        MFCreateMemoryBuffer, MFCreatePresentationDescriptor, MFCreateSample,
        MFCreateStreamDescriptor, MFMediaType_Video, MFVideoFormat_RGB32,
        MFVideoInterlace_Progressive, MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS, MFMEDIASOURCE_IS_LIVE,
        MF_E_SHUTDOWN, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE,
        MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE,
    };
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;

    type Result<T> = windows::core::Result<T>;

    pub const SIZE: (u32, u32) = (64, 48);

    /// Counts itself while it lives: the buffers of a stream live with it.
    #[derive(Debug)]
    pub struct Alive(Arc<AtomicU32>);

    impl Alive {
        fn new(count: &Arc<AtomicU32>) -> Self {
            count.fetch_add(1, Ordering::SeqCst);
            Self(Arc::clone(count))
        }
    }

    impl Drop for Alive {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }

    fn queue() -> Result<IMFMediaEventQueue> {
        // SAFETY: Media Foundation runs: the test holds an `MfRuntime`.
        unsafe { MFCreateEventQueue() }
    }

    fn say(queue: &IMFMediaEventQueue, kind: i32, object: &IUnknown) -> Result<()> {
        // SAFETY: a live queue and object.
        unsafe {
            queue.QueueEventParamUnk(kind.cast_unsigned(), &GUID::zeroed(), HRESULT(0), object)
        }
    }

    #[allow(missing_debug_implementations)] // Only a source for the reader.
    #[implement(IMFMediaSource)]
    pub struct Camera {
        events: IMFMediaEventQueue,
        descriptor: IMFStreamDescriptor,
        samples: u32,
        stream: Mutex<Option<(IMFMediaStream, IMFMediaEventQueue)>>,
        over: AtomicBool,
        alive: Arc<AtomicU32>,
        _alive: Alive,
    }

    // SAFETY: Media Foundation's queues and descriptors are free-threaded in
    // the multithreaded apartment the tests run in; the rest is atomics.
    unsafe impl Send for Camera {}
    // SAFETY: as above.
    unsafe impl Sync for Camera {}

    impl Camera {
        pub fn source(samples: u32, alive: &Arc<AtomicU32>) -> Result<IMFMediaSource> {
            let pack = |high: u32, low: u32| u64::from(high) << 32 | u64::from(low);
            // SAFETY: plain attributes of a type made here.
            let descriptor = unsafe {
                let kind = MFCreateMediaType()?;
                kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
                kind.SetUINT64(&MF_MT_FRAME_SIZE, pack(SIZE.0, SIZE.1))?;
                kind.SetUINT64(&MF_MT_FRAME_RATE, pack(30, 1))?;
                kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
                kind.SetUINT32(
                    &MF_MT_INTERLACE_MODE,
                    MFVideoInterlace_Progressive.0.cast_unsigned(),
                )?;
                MFCreateStreamDescriptor(1, &[Some(kind)])?
            };
            Ok(Self {
                events: queue()?,
                descriptor,
                samples,
                stream: Mutex::default(),
                over: AtomicBool::new(false),
                alive: Arc::clone(alive),
                _alive: Alive::new(alive),
            }
            .into())
        }

        fn live(&self) -> Result<()> {
            if self.over.load(Ordering::SeqCst) {
                return Err(MF_E_SHUTDOWN.into());
            }
            Ok(())
        }
    }

    impl IMFMediaEventGenerator_Impl for Camera_Impl {
        fn GetEvent(&self, flags: MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS) -> Result<IMFMediaEvent> {
            // SAFETY: a live queue.
            unsafe { self.events.GetEvent(flags.0) }
        }
        fn BeginGetEvent(
            &self,
            callback: Ref<'_, IMFAsyncCallback>,
            state: Ref<'_, IUnknown>,
        ) -> Result<()> {
            // SAFETY: as above.
            unsafe { self.events.BeginGetEvent(callback.as_ref(), state.as_ref()) }
        }
        fn EndGetEvent(&self, result: Ref<'_, IMFAsyncResult>) -> Result<IMFMediaEvent> {
            // SAFETY: as above.
            unsafe { self.events.EndGetEvent(result.as_ref()) }
        }
        fn QueueEvent(
            &self,
            kind: u32,
            extended: *const GUID,
            status: HRESULT,
            value: *const PROPVARIANT,
        ) -> Result<()> {
            // SAFETY: the caller's pointers, passed on.
            unsafe {
                self.events
                    .QueueEventParamVar(kind, extended, status, value)
            }
        }
    }

    impl IMFMediaSource_Impl for Camera_Impl {
        fn GetCharacteristics(&self) -> Result<u32> {
            self.live()?;
            Ok(MFMEDIASOURCE_IS_LIVE.0.cast_unsigned())
        }
        fn CreatePresentationDescriptor(&self) -> Result<IMFPresentationDescriptor> {
            self.live()?;
            // SAFETY: one live stream descriptor, selected.
            unsafe {
                let made = MFCreatePresentationDescriptor(Some(&[Some(self.descriptor.clone())]))?;
                made.SelectStream(0)?;
                Ok(made)
            }
        }
        fn Start(
            &self,
            _: Ref<'_, IMFPresentationDescriptor>,
            _: *const GUID,
            _: *const PROPVARIANT,
        ) -> Result<()> {
            self.live()?;
            let events = queue()?;
            let stream: IMFMediaStream = Stream {
                events: events.clone(),
                descriptor: self.descriptor.clone(),
                source: self.to_interface(),
                left: AtomicU32::new(self.samples),
                _alive: Alive::new(&self.alive),
            }
            .into();
            say(&self.events, MENewStream.0, &stream.cast()?)?;
            // SAFETY: live queues; no value.
            unsafe {
                let none = PROPVARIANT::default();
                let zero = GUID::zeroed();
                self.events.QueueEventParamVar(
                    MESourceStarted.0.cast_unsigned(),
                    &raw const zero,
                    HRESULT(0),
                    &raw const none,
                )?;
                events.QueueEventParamVar(
                    MEStreamStarted.0.cast_unsigned(),
                    &raw const zero,
                    HRESULT(0),
                    &raw const none,
                )?;
            }
            *self.stream.lock().unwrap() = Some((stream, events));
            Ok(())
        }
        fn Stop(&self) -> Result<()> {
            self.live()
        }
        fn Pause(&self) -> Result<()> {
            self.live()
        }
        fn Shutdown(&self) -> Result<()> {
            self.live()?;
            self.over.store(true, Ordering::SeqCst);
            // SAFETY: live queues; each is shut down once.
            unsafe {
                self.events.Shutdown()?;
                if let Some((_, events)) = self.stream.lock().unwrap().take() {
                    events.Shutdown()?;
                }
            }
            Ok(())
        }
    }

    #[implement(IMFMediaStream)]
    struct Stream {
        events: IMFMediaEventQueue,
        descriptor: IMFStreamDescriptor,
        source: IMFMediaSource,
        left: AtomicU32,
        _alive: Alive,
    }

    // SAFETY: Media Foundation's queues and descriptors are free-threaded in
    // the multithreaded apartment the tests run in; the rest is atomics.
    unsafe impl Send for Stream {}
    // SAFETY: as above.
    unsafe impl Sync for Stream {}

    impl IMFMediaEventGenerator_Impl for Stream_Impl {
        fn GetEvent(&self, flags: MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS) -> Result<IMFMediaEvent> {
            // SAFETY: a live queue.
            unsafe { self.events.GetEvent(flags.0) }
        }
        fn BeginGetEvent(
            &self,
            callback: Ref<'_, IMFAsyncCallback>,
            state: Ref<'_, IUnknown>,
        ) -> Result<()> {
            // SAFETY: as above.
            unsafe { self.events.BeginGetEvent(callback.as_ref(), state.as_ref()) }
        }
        fn EndGetEvent(&self, result: Ref<'_, IMFAsyncResult>) -> Result<IMFMediaEvent> {
            // SAFETY: as above.
            unsafe { self.events.EndGetEvent(result.as_ref()) }
        }
        fn QueueEvent(
            &self,
            kind: u32,
            extended: *const GUID,
            status: HRESULT,
            value: *const PROPVARIANT,
        ) -> Result<()> {
            // SAFETY: the caller's pointers, passed on.
            unsafe {
                self.events
                    .QueueEventParamVar(kind, extended, status, value)
            }
        }
    }

    impl IMFMediaStream_Impl for Stream_Impl {
        fn GetMediaSource(&self) -> Result<IMFMediaSource> {
            Ok(self.source.clone())
        }
        fn GetStreamDescriptor(&self) -> Result<IMFStreamDescriptor> {
            Ok(self.descriptor.clone())
        }
        fn RequestSample(&self, token: Ref<'_, IUnknown>) -> Result<()> {
            let left = self.left.load(Ordering::SeqCst);
            if left == 0 {
                // The driver stalls: the sample never comes.
                return Ok(());
            }
            self.left.store(left - 1, Ordering::SeqCst);
            let bytes = SIZE.0 * SIZE.1 * 4;
            // SAFETY: a buffer and a sample made here; the token is the
            // caller's.
            unsafe {
                let buffer = MFCreateMemoryBuffer(bytes)?;
                buffer.SetCurrentLength(bytes)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buffer)?;
                sample.SetSampleTime(0)?;
                sample.SetSampleDuration(333_333)?;
                if let Some(token) = token.as_ref() {
                    sample.SetUnknown(
                        &windows::Win32::Media::MediaFoundation::MFSampleExtension_Token,
                        token,
                    )?;
                }
                say(&self.events, MEMediaSample.0, &sample.cast()?)
            }
        }
    }
}

fn camera(samples: u32, alive: &std::sync::Arc<std::sync::atomic::AtomicU32>) -> MfDeviceStream {
    let runtime = MfRuntime::acquire().unwrap();
    let source = stalled::Camera::source(samples, alive).unwrap();
    let mode = {
        // SAFETY: a live source of one stream of one type.
        let kind = unsafe {
            let descriptor = source.CreatePresentationDescriptor().unwrap();
            let (mut selected, mut stream) = (BOOL::default(), None);
            descriptor
                .GetStreamDescriptorByIndex(0, &raw mut selected, &raw mut stream)
                .unwrap();
            let handler = stream.unwrap().GetMediaTypeHandler().unwrap();
            handler.GetMediaTypeByIndex(0).unwrap()
        };
        mode_of(&kind).unwrap()
    };
    MfDeviceStream::over(source, None, mode, runtime).unwrap()
}

#[test]
fn a_camera_that_stalls_is_a_gap_and_leaves_nothing_behind_once_closed() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let alive = std::sync::Arc::new(AtomicU32::new(0));
    for _ in 0..5 {
        let mut stream = camera(3, &alive);
        let mut pictures = 0;
        for _ in 0..20 {
            if let Some(frame) = stream.next_frame().unwrap() {
                let (width, height, ..) = pixels(&frame);
                assert_eq!((width, height), stalled::SIZE);
                pictures += 1;
            } else if pictures == 3 {
                break;
            }
        }
        assert_eq!(pictures, 3);
        // The next sample was asked for and never comes.
        assert!(stream.next_frame().unwrap().is_none());
        assert!(alive.load(Ordering::SeqCst) > 0);
        let closing = std::time::Instant::now();
        drop(stream);
        assert!(closing.elapsed() < CLOSE_WAIT, "{:?}", closing.elapsed());
    }
    // Media Foundation lets go on its own threads.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while alive.load(Ordering::SeqCst) > 0 && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(alive.load(Ordering::SeqCst), 0, "sources and streams kept");
}

/// Media Foundation never answers a read that was waiting when its source
/// was shut down: what a synchronous read waited for without end.
#[test]
fn a_read_is_never_answered_once_the_source_is_shut_down_and_holds_nothing() {
    let alive = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let mut stream = camera(1, &alive);
    while stream.next_frame().unwrap().is_none() {}
    shut_down(&stream.source, None);
    let asked = std::time::Instant::now();
    assert!(stream.next_frame().unwrap().is_none());
    assert!(asked.elapsed() < READ_WAIT * 4, "{:?}", asked.elapsed());
    let closing = std::time::Instant::now();
    drop(stream);
    assert!(closing.elapsed() < CLOSE_WAIT, "{:?}", closing.elapsed());
}
