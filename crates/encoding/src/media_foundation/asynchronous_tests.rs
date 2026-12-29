//! The asynchronous path of a session, on an asynchronous MFT made here:
//! Microsoft's software H.264 encoder behind the event model hardware
//! MFTs follow (`METransformNeedInput`, `METransformHaveOutput` and
//! `METransformDrainComplete`), so no hardware encoder is opened. Like
//! them it is locked until `MF_TRANSFORM_ASYNC_UNLOCK`, hands out its own
//! samples, and refuses a frame it did not ask for or a read it did not
//! announce.
//!
//! The COM object is written by hand over the vtable the `windows` crate
//! publishes, as `openrecord-platform` does: `#[implement]` would need
//! `windows-core` as a direct dependency.

#![allow(unsafe_code)]

use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use openrecord_application::ports::encoding::{
    EncodedPacket, EncoderError, GopConfig, LatencyMode, QualityPreset, RateControlMode,
    VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};
use windows::core::{IUnknown, IUnknown_Vtbl, Interface, GUID, HRESULT};
use windows::Win32::Foundation::{E_FAIL, E_NOINTERFACE, E_NOTIMPL, E_POINTER, E_UNEXPECTED, S_OK};
use windows::Win32::Media::MediaFoundation::{
    ICodecAPI, IMFAttributes, IMFMediaEventGenerator, IMFMediaEventQueue, IMFSample, IMFTransform,
    IMFTransform_Vtbl, MEError, METransformDrainComplete, METransformHaveOutput,
    METransformNeedInput, MFCreateAttributes, MFCreateEventQueue, MFCreateMemoryBuffer,
    MFCreateSample, MFT_INPUT_STREAM_INFO, MFT_MESSAGE_COMMAND_DRAIN,
    MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_MESSAGE_TYPE, MFT_OUTPUT_DATA_BUFFER,
    MFT_OUTPUT_STREAM_INFO, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MF_E_NOTACCEPTING,
    MF_E_TRANSFORM_ASYNC_LOCKED, MF_E_TRANSFORM_STREAM_CHANGE, MF_TRANSFORM_ASYNC,
    MF_TRANSFORM_ASYNC_UNLOCK,
};

use super::choice::software_choice;
use super::com::{in_mta, MfRuntime};
use super::encoder::apply;
use super::encoder::MfVideoEncoder;
use super::enumerate::list;
use super::mapping::{plan, CodecProperty, CodecValue};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;

/// What the MFT does with the frames it is given.
#[derive(Debug, Default)]
struct Flow {
    /// Encoded samples it announced and that were not read yet.
    outputs: VecDeque<IMFSample>,
    /// Frames it asked for and did not get yet.
    asked: u32,
    /// Whether it stops asking for frames.
    holds_back: bool,
    /// Whether the next read is answered by a change of its output type.
    changes: bool,
    /// Whether it waits for the client to set the type it now offers.
    offers: bool,
}

/// Its state, shared with the test.
#[derive(Debug)]
struct Shared {
    queue: IMFMediaEventQueue,
    flow: Mutex<Flow>,
}

// SAFETY: the event queue and the samples were made in the MTA, whose
// interface pointers are valid on any of its threads; the test calls them
// inside `in_mta` or from the session's thread, which joined it.
unsafe impl Send for Shared {}
// SAFETY: as above; the queue is free-threaded and the flow is locked.
unsafe impl Sync for Shared {}

impl Shared {
    fn flow(&self) -> MutexGuard<'_, Flow> {
        self.flow.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn announce(&self, event: i32, status: HRESULT) {
        let kind = u32::try_from(event).unwrap();
        // SAFETY: a live event queue; a null extended type is `GUID_NULL`.
        unsafe {
            self.queue
                .QueueEventParamUnk(kind, &GUID::zeroed(), status, None::<&IUnknown>)
        }
        .expect("queue an event");
    }

    /// Ask for one more frame.
    fn ask(&self) {
        self.flow().asked += 1;
        self.announce(METransformNeedInput.0, S_OK);
    }
}

/// The COM object: the vtable pointer first, as every interface pointer
/// expects.
#[repr(C)]
struct AsyncMft {
    vtable: &'static IMFTransform_Vtbl,
    references: AtomicU32,
    /// The synchronous encoder that does the work.
    inner: IMFTransform,
    attributes: IMFAttributes,
    shared: Arc<Shared>,
}

/// An asynchronous MFT over `inner`, and its state.
fn asynchronous(inner: IMFTransform) -> (IMFTransform, Arc<Shared>) {
    // SAFETY: factory calls; the attribute is set on the store made here.
    let (queue, attributes) = unsafe {
        let mut attributes = None;
        MFCreateAttributes(&raw mut attributes, 2).expect("an attribute store");
        let attributes = attributes.expect("an attribute store");
        attributes
            .SetUINT32(&MF_TRANSFORM_ASYNC, 1)
            .expect("mark it asynchronous");
        (MFCreateEventQueue().expect("an event queue"), attributes)
    };
    let shared = Arc::new(Shared {
        queue,
        flow: Mutex::new(Flow::default()),
    });
    let object = Box::into_raw(Box::new(AsyncMft {
        vtable: &VTABLE,
        references: AtomicU32::new(1),
        inner,
        attributes,
        shared: Arc::clone(&shared),
    }));
    // SAFETY: a live object whose first field points to a complete
    // `IMFTransform` vtable; the interface takes over its one reference.
    (unsafe { IMFTransform::from_raw(object.cast()) }, shared)
}

/// The object behind `this`.
///
/// # Safety
///
/// `this` is a live interface pointer of an [`AsyncMft`].
unsafe fn object<'a>(this: *mut c_void) -> &'a AsyncMft {
    // SAFETY: the caller's promise.
    unsafe { &*this.cast::<AsyncMft>() }
}

impl AsyncMft {
    fn unlocked(&self) -> bool {
        // SAFETY: a read of the object's own attribute store.
        unsafe { self.attributes.GetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK) }.unwrap_or(0) != 0
    }

    /// Announce every sample the inner encoder has ready.
    fn work(&self) {
        while let Some(sample) = self.encoded() {
            self.shared.flow().outputs.push_back(sample);
            self.shared.announce(METransformHaveOutput.0, S_OK);
        }
    }

    /// The inner encoder's next sample; `None` when it needs input.
    fn encoded(&self) -> Option<IMFSample> {
        // SAFETY: one output buffer for stream 0 that lives across the
        // call; both of its COM fields are taken back once.
        unsafe {
            let size = self
                .inner
                .GetOutputStreamInfo(0)
                .ok()?
                .cbSize
                .max(WIDTH * HEIGHT * 2);
            let sample = MFCreateSample().ok()?;
            sample.AddBuffer(&MFCreateMemoryBuffer(size).ok()?).ok()?;
            let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: ManuallyDrop::new(Some(sample)),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            }];
            let mut status = 0;
            let result = self.inner.ProcessOutput(0, &mut buffers, &raw mut status);
            let sample = ManuallyDrop::take(&mut buffers[0].pSample);
            drop(ManuallyDrop::take(&mut buffers[0].pEvents));
            result.ok().and(sample)
        }
    }
}

unsafe extern "system" fn query_interface(
    this: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    // SAFETY: valid pointers by the contract of `QueryInterface`; every
    // interface handed out carries a reference of its own. The event
    // queue stands for the generator: the two vtables agree up to
    // `EndGetEvent`, and the session calls nothing after it.
    unsafe {
        let object = object(this);
        let found = match *iid {
            IUnknown::IID | IMFTransform::IID => {
                add_ref(this);
                Some(this)
            }
            IMFMediaEventGenerator::IID => Some(object.shared.queue.clone().into_raw()),
            ICodecAPI::IID => object
                .inner
                .cast::<ICodecAPI>()
                .ok()
                .map(Interface::into_raw),
            _ => None,
        };
        *out = found.unwrap_or(std::ptr::null_mut());
        if found.is_some() {
            S_OK
        } else {
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
    // SAFETY: a live object, by the contract of `AddRef`.
    unsafe { object(this) }
        .references
        .fetch_add(1, Ordering::Relaxed)
        + 1
}

unsafe extern "system" fn release(this: *mut c_void) -> u32 {
    // SAFETY: a live object, by the contract of `Release`; the last
    // reference takes the box back once.
    unsafe {
        let left = object(this).references.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            drop(Box::from_raw(this.cast::<AsyncMft>()));
        }
        left
    }
}

unsafe extern "system" fn stream_info(
    this: *mut c_void,
    stream: u32,
    info: *mut MFT_OUTPUT_STREAM_INFO,
) -> HRESULT {
    // SAFETY: the inner encoder's own call with the caller's pointer,
    // read and changed only when it succeeded.
    unsafe {
        let inner = &object(this).inner;
        let result = (inner.vtable().GetOutputStreamInfo)(inner.as_raw(), stream, info);
        if result.is_ok() {
            (*info).dwFlags |= u32::try_from(MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0).unwrap();
        }
        result
    }
}

unsafe extern "system" fn attributes(this: *mut c_void, out: *mut *mut c_void) -> HRESULT {
    // SAFETY: `out` is writable by the contract of the call; it gets a
    // reference of its own.
    unsafe { *out = object(this).attributes.clone().into_raw() };
    S_OK
}

unsafe extern "system" fn message(
    this: *mut c_void,
    message: MFT_MESSAGE_TYPE,
    parameter: usize,
) -> HRESULT {
    // SAFETY: a live object; the inner encoder's own call.
    unsafe {
        let object = object(this);
        if !object.unlocked() {
            return MF_E_TRANSFORM_ASYNC_LOCKED;
        }
        let result =
            (object.inner.vtable().ProcessMessage)(object.inner.as_raw(), message, parameter);
        if result.is_err() {
            return result;
        }
        if message == MFT_MESSAGE_NOTIFY_START_OF_STREAM {
            // Room for two frames, as hardware MFTs ask ahead.
            object.shared.ask();
            object.shared.ask();
        }
        if message == MFT_MESSAGE_COMMAND_DRAIN {
            object.work();
            object.shared.announce(METransformDrainComplete.0, S_OK);
        }
        S_OK
    }
}

unsafe extern "system" fn input(
    this: *mut c_void,
    stream: u32,
    sample: *mut c_void,
    flags: u32,
) -> HRESULT {
    // SAFETY: a live object; the inner encoder's own call with the
    // caller's sample.
    unsafe {
        let object = object(this);
        {
            let mut flow = object.shared.flow();
            if flow.asked == 0 {
                return MF_E_NOTACCEPTING;
            }
            flow.asked -= 1;
        }
        let result =
            (object.inner.vtable().ProcessInput)(object.inner.as_raw(), stream, sample, flags);
        if result.is_ok() {
            object.work();
            if !object.shared.flow().holds_back {
                object.shared.ask();
            }
        }
        result
    }
}

unsafe extern "system" fn output(
    this: *mut c_void,
    _flags: u32,
    count: u32,
    buffers: *mut MFT_OUTPUT_DATA_BUFFER,
    _status: *mut u32,
) -> HRESULT {
    // SAFETY: a live object and `count` output buffers by the contract
    // of the call; the first gets a sample the caller releases.
    unsafe {
        let mut flow = object(this).shared.flow();
        if std::mem::take(&mut flow.changes) {
            flow.offers = true;
            return MF_E_TRANSFORM_STREAM_CHANGE;
        }
        let Some(sample) = flow.outputs.pop_front() else {
            return E_UNEXPECTED;
        };
        if count != 1 || (*buffers).pSample.is_some() {
            return E_FAIL;
        }
        (*buffers).pSample = ManuallyDrop::new(Some(sample));
        S_OK
    }
}

/// The type it already writes when it offers a change, else the inner
/// encoder's own.
unsafe extern "system" fn output_available(
    this: *mut c_void,
    stream: u32,
    index: u32,
    out: *mut *mut c_void,
) -> HRESULT {
    // SAFETY: a live object; the inner encoder's own calls with the
    // caller's pointer.
    unsafe {
        let object = object(this);
        let (inner, vtable) = (object.inner.as_raw(), object.inner.vtable());
        if object.shared.flow().offers {
            (vtable.GetOutputCurrentType)(inner, stream, out)
        } else {
            (vtable.GetOutputAvailableType)(inner, stream, index, out)
        }
    }
}

/// Once the client took the change, the output that waited is announced
/// again: one event for each read, as asynchronous MFTs do.
unsafe extern "system" fn set_output(
    this: *mut c_void,
    stream: u32,
    media_type: *mut c_void,
    flags: u32,
) -> HRESULT {
    // SAFETY: a live object; the inner encoder's own call with the
    // caller's type.
    unsafe {
        let object = object(this);
        if std::mem::take(&mut object.shared.flow().offers) {
            object.shared.announce(METransformHaveOutput.0, S_OK);
            return S_OK;
        }
        (object.inner.vtable().SetOutputType)(object.inner.as_raw(), stream, media_type, flags)
    }
}

/// A method that forwards to the inner encoder.
macro_rules! forward {
    ($name:ident, $method:ident, $($argument:ident: $kind:ty),*) => {
        unsafe extern "system" fn $name(this: *mut c_void, $($argument: $kind),*) -> HRESULT {
            // SAFETY: a live object; the caller's own arguments.
            unsafe {
                let inner = &object(this).inner;
                (inner.vtable().$method)(inner.as_raw(), $($argument),*)
            }
        }
    };
}

forward!(limits, GetStreamLimits, a: *mut u32, b: *mut u32, c: *mut u32, d: *mut u32);
forward!(count, GetStreamCount, a: *mut u32, b: *mut u32);
forward!(ids, GetStreamIDs, a: u32, b: *mut u32, c: u32, d: *mut u32);
forward!(input_info, GetInputStreamInfo, a: u32, b: *mut MFT_INPUT_STREAM_INFO);
forward!(input_available, GetInputAvailableType, a: u32, b: u32, c: *mut *mut c_void);
forward!(set_input, SetInputType, a: u32, b: *mut c_void, c: u32);
forward!(current_input, GetInputCurrentType, a: u32, b: *mut *mut c_void);
forward!(current_output, GetOutputCurrentType, a: u32, b: *mut *mut c_void);
forward!(input_status, GetInputStatus, a: u32, b: *mut u32);
forward!(output_status, GetOutputStatus, a: *mut u32);
forward!(bounds, SetOutputBounds, a: i64, b: i64);

unsafe extern "system" fn no_attributes(
    _this: *mut c_void,
    _stream: u32,
    _out: *mut *mut c_void,
) -> HRESULT {
    E_NOTIMPL
}

unsafe extern "system" fn no_delete(_this: *mut c_void, _stream: u32) -> HRESULT {
    E_NOTIMPL
}

unsafe extern "system" fn no_add(_this: *mut c_void, _count: u32, _ids: *const u32) -> HRESULT {
    E_NOTIMPL
}

unsafe extern "system" fn no_event(
    _this: *mut c_void,
    _stream: u32,
    _event: *mut c_void,
) -> HRESULT {
    E_NOTIMPL
}

static VTABLE: IMFTransform_Vtbl = IMFTransform_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: query_interface,
        AddRef: add_ref,
        Release: release,
    },
    GetStreamLimits: limits,
    GetStreamCount: count,
    GetStreamIDs: ids,
    GetInputStreamInfo: input_info,
    GetOutputStreamInfo: stream_info,
    GetAttributes: attributes,
    GetInputStreamAttributes: no_attributes,
    GetOutputStreamAttributes: no_attributes,
    DeleteInputStream: no_delete,
    AddInputStreams: no_add,
    GetInputAvailableType: input_available,
    GetOutputAvailableType: output_available,
    SetInputType: set_input,
    SetOutputType: set_output,
    GetInputCurrentType: current_input,
    GetOutputCurrentType: current_output,
    GetInputStatus: input_status,
    GetOutputStatus: output_status,
    SetOutputBounds: bounds,
    ProcessEvent: no_event,
    ProcessMessage: message,
    ProcessInput: input,
    ProcessOutput: output,
};

fn config(max_b_frames: u8) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: VideoCodec::H264,
        input_pixel_format: PixelFormat::Nv12,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantBitrate {
            bitrate_kbps: 800,
            buffer_ms: 1_000,
        },
        gop: GopConfig {
            keyframe_interval_frames: 15,
            max_b_frames,
            scene_cut_detection: false,
        },
        preset: QualityPreset::Balanced,
        latency: if max_b_frames > 0 {
            LatencyMode::Balanced
        } else {
            LatencyMode::LowLatency
        },
    }
}

/// Picture `index`: a ramp that moves.
fn frame(index: u32) -> VideoFrame {
    let (width, height) = (WIDTH as usize, HEIGHT as usize);
    let mut data = vec![128_u8; width * height * 3 / 2];
    for (at, luma) in data[..width * height].iter_mut().enumerate() {
        let moved = at % width + at / width + index as usize * 3;
        *luma = u8::try_from(16 + moved % 220).unwrap();
    }
    VideoFrame::Cpu {
        format: PixelFormat::Nv12,
        width: WIDTH,
        height: HEIGHT,
        stride: WIDTH,
        data: Arc::from(data),
        color_space: ColorSpace::BT709_SDR,
        pts: Timestamp::new(9_000 + i64::from(index) * 3_000, 90_000),
    }
}

/// A session on Microsoft's software H.264 encoder, behind the
/// asynchronous MFT when `asynchronously`; `None` (with `SKIPPED`
/// printed) where Windows does not carry it.
fn session(
    asynchronously: bool,
    config: VideoEncoderConfig,
) -> Option<(MfVideoEncoder, Option<Arc<Shared>>)> {
    in_mta(|| {
        let runtime = MfRuntime::acquire().expect("start Media Foundation");
        let listed = list(VideoCodec::H264).expect("list the encoder MFTs");
        let entries: Vec<_> = listed.iter().map(|item| item.entry.clone()).collect();
        let Some(chosen) = software_choice(&entries, VideoCodec::H264).cloned() else {
            println!("SKIPPED: no Microsoft software H.264 encoder MFT");
            return None;
        };
        let item = listed.into_iter().find(|item| item.entry == chosen)?;
        // SAFETY: creates the software encoder, in the MTA.
        let inner: IMFTransform =
            unsafe { item.activate.ActivateObject() }.expect("the software encoder");
        let (transform, shared) = if asynchronously {
            let (transform, shared) = asynchronous(inner);
            (transform, Some(shared))
        } else {
            (inner, None)
        };
        let encoder = MfVideoEncoder::open_transform(
            "test",
            transform,
            asynchronously,
            config,
            None,
            runtime,
        )
        .expect("open the session");
        Some((encoder, shared))
    })
}

/// Encode `count` frames, giving a busy encoder each frame again, and
/// end the stream.
fn encode(encoder: &mut MfVideoEncoder, count: u32) -> Vec<EncodedPacket> {
    let mut packets = Vec::new();
    for index in 0..count {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            match encoder.feed(&frame(index)) {
                Ok(()) => break,
                Err(EncoderError::EncoderBusy) if Instant::now() < deadline => {}
                Err(error) => panic!("frame {index}: {error}"),
            }
        }
        encoder.drain(&mut packets).expect("drain");
    }
    encoder.flush(&mut packets).expect("flush");
    packets
}

/// A session held to another stream's record, as after a change of rate,
/// says so at its first keyframe instead of writing pictures the stream
/// cannot read.
#[test]
fn a_keyframe_with_other_parameter_sets_than_the_stream_is_refused() {
    let Some((mut encoder, _)) = session(true, config(0)) else {
        return;
    };
    encoder.adopt_record(Some(bytes::Bytes::from_static(&[1, 100, 0, 31])));
    let mut packets = Vec::new();
    let refused = (0..45).any(|index| {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            match encoder.feed(&frame(index)) {
                Ok(()) => return encoder.drain(&mut packets).is_err(),
                Err(EncoderError::EncoderBusy) if Instant::now() < deadline => {}
                Err(_) => return true,
            }
        }
    });
    assert!(refused);
    assert!(packets.is_empty());
}

/// Driven by its events, the encoder writes what it writes without them:
/// no frame lost, repeated or out of its time, with and without B-frames.
#[test]
fn an_asynchronous_mft_writes_the_stream_of_the_synchronous_one() {
    for b_frames in [0, 2] {
        let Some((mut plain, _)) = session(false, config(b_frames)) else {
            return;
        };
        let (mut driven, shared) = session(true, config(b_frames)).expect("the same encoder");
        // What a graphics card's encoder announces is not taken.
        assert_eq!(driven.codec_config(), None);
        let expected = encode(&mut plain, 45);
        let packets = encode(&mut driven, 45);
        assert_eq!(driven.codec_config(), plain.codec_config());
        assert_eq!(packets.len(), 45);
        for (packet, wanted) in packets.iter().zip(&expected) {
            assert_eq!((packet.pts, packet.dts), (wanted.pts, wanted.dts));
            assert_eq!(packet.is_keyframe, wanted.is_keyframe);
            assert_eq!(packet.data, wanted.data, "at {}", packet.pts);
        }
        assert_eq!(packets.iter().filter(|p| p.is_keyframe).count(), 3);
        assert!(shared.unwrap().flow().outputs.is_empty());
    }
}

/// An encoder that asks for nothing is busy, for a bounded time, and goes
/// on with the frame it asks for later.
#[test]
fn a_frame_the_mft_did_not_ask_for_is_refused_as_busy() {
    let Some((mut encoder, shared)) = session(true, config(0)) else {
        return;
    };
    let shared = shared.unwrap();
    shared.flow().holds_back = true;
    let mut packets = Vec::new();
    for index in 0..2 {
        encoder.feed(&frame(index)).expect("a frame asked for");
    }
    assert!(matches!(
        encoder.feed(&frame(2)),
        Err(EncoderError::EncoderBusy)
    ));
    shared.ask();
    encoder.feed(&frame(3)).expect("a frame asked for later");
    encoder.flush(&mut packets).expect("flush");
    let times: Vec<i64> = packets.iter().map(|packet| packet.pts.ticks).collect();
    assert_eq!(times, vec![9_000, 12_000, 18_000]);
}

/// An MFT that changes its output type before its first packet, as some
/// drivers' do, is read again only when it announces that output again: a
/// read it did not announce fails (`E_UNEXPECTED`).
#[test]
fn a_changed_output_type_is_taken_and_the_output_read_once_announced_again() {
    let Some((mut encoder, shared)) = session(true, config(0)) else {
        return;
    };
    let shared = shared.unwrap();
    shared.flow().changes = true;
    let packets = encode(&mut encoder, 5);
    let times: Vec<i64> = packets.iter().map(|packet| packet.pts.ticks).collect();
    assert_eq!(times, [9_000, 12_000, 15_000, 18_000, 21_000]);
    assert!(packets[0].is_keyframe);
    let flow = shared.flow();
    assert!(!flow.changes && !flow.offers, "the change was taken");
}

/// A setting that is only a hint does not keep an encoder that refuses it
/// from opening; one that is needed does.
#[test]
fn a_refused_hint_is_left_out_and_a_refused_need_is_told() {
    in_mta(|| {
        let _runtime = MfRuntime::acquire().expect("start Media Foundation");
        let listed = list(VideoCodec::H264).expect("list the encoder MFTs");
        let entries: Vec<_> = listed.iter().map(|item| item.entry.clone()).collect();
        let Some(chosen) = software_choice(&entries, VideoCodec::H264).cloned() else {
            println!("SKIPPED: no Microsoft software H.264 encoder MFT");
            return;
        };
        let item = listed
            .into_iter()
            .find(|item| item.entry == chosen)
            .unwrap();
        // SAFETY: creates the software encoder, in the MTA.
        let encoder: IMFTransform =
            unsafe { item.activate.ActivateObject() }.expect("the software encoder");
        let codec_api: ICodecAPI = encoder.cast().expect("its settings");
        let mut plan = plan(&config(0));
        for setting in &mut plan.settings {
            if setting.property == CodecProperty::BPictureCount {
                assert!(!setting.required);
                // No encoder takes that many.
                setting.value = CodecValue::U32(1_000);
            }
        }
        apply("test", &codec_api, &plan).expect("a hint is left out");
        for setting in &mut plan.settings {
            setting.required = true;
        }
        let error = apply("test", &codec_api, &plan).expect_err("a need is not");
        assert!(matches!(error, EncoderError::UnsupportedConfig(_)));
    });
}

/// An error the MFT reports in an event reaches the caller.
#[test]
fn an_error_event_fails_the_session() {
    let Some((mut encoder, shared)) = session(true, config(0)) else {
        return;
    };
    shared.unwrap().announce(MEError.0, E_FAIL);
    let error = encoder.feed(&frame(0)).expect_err("the MFT failed");
    assert!(
        matches!(&error, EncoderError::BackendError { message, .. } if message.contains("reported an error")),
        "{error}"
    );
}
