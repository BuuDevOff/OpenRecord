//! Drives the real camera media source DLL in this process, without
//! registering it and without creating a camera: the DLL is loaded from
//! the build directory, its class factory is obtained through
//! `DllGetClassObject`, and the activation object, source and stream are
//! called directly as Frame Server would. A `Local\` test ring replaces the
//! production `Global\` ring, and Open Record's own ring writer feeds it.
//!
//! Media Foundation is resolved at run time: this test binary has no
//! load-time import of `mfplat.dll`, so on a system without Media
//! Foundation it prints `SKIPPED` instead of failing to start. It also
//! prints `SKIPPED` under a service account, where the source refuses
//! test rings.

#![cfg(windows)]
#![allow(
    unsafe_code,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::time::{Duration, Instant, SystemTime};

use openrecord_virtual_camera::shared::formats::{Fourcc, MediaFormat, MEDIA_FORMATS};
use openrecord_virtual_camera::shared::ids::{
    SOURCE_CLSID_U128, TEST_RING_ATTRIBUTE_U128, TEST_RING_PREFIX,
};
use openrecord_virtual_camera::shared::placeholder;
use openrecord_virtual_camera::shared::ring::{counter_to_100ns, initialize, Layout, RingWriter};
use openrecord_virtual_camera::shared::security::ring_sddl;
use openrecord_virtual_camera::windows::RingMapping;
use windows::core::{s, Interface, BOOL, GUID, HRESULT, HSTRING, PCSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, FreeLibrary, LocalFree, CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION,
    ERROR_SET_NOT_FOUND, E_INVALIDARG, HANDLE, HLOCAL, HMODULE, INVALID_HANDLE_VALUE, S_FALSE,
    S_OK,
};
use windows::Win32::Media::KernelStreaming::{IKsControl, KSIDENTIFIER, PINNAME_VIDEO_CAPTURE};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFGetService, IMFMediaEvent, IMFMediaEventGenerator, IMFMediaSource,
    IMFMediaSourceEx, IMFMediaStream2, IMFMediaType, IMFPresentationDescriptor, IMFSample,
    MEMediaSample, MENewStream, MESourceStarted, MESourceStopped, MEStreamStarted, MEStreamStopped,
    MEUpdatedStream, MFMediaType_Video, MFSampleExtension_Token, MFVideoFormat_NV12,
    MFVideoFormat_YUY2, MF_DEVICESTREAM_ATTRIBUTE_FRAMESOURCE_TYPES,
    MF_DEVICESTREAM_FRAMESERVER_SHARED, MF_DEVICESTREAM_STREAM_CATEGORY, MF_DEVICESTREAM_STREAM_ID,
    MF_EVENT_FLAG_NO_WAIT, MF_E_INVALIDSTREAMNUMBER, MF_E_INVALID_STATE_TRANSITION,
    MF_E_MEDIA_SOURCE_WRONGSTATE, MF_E_NOTACCEPTING, MF_E_SHUTDOWN, MF_E_UNSUPPORTED_SERVICE,
    MF_E_UNSUPPORTED_TIME_FORMAT, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
    MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_YUV_MATRIX,
    MF_STREAM_STATE_RUNNING, MF_STREAM_STATE_STOPPED, MF_VERSION,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY,
    TOKEN_USER,
};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PROPVARIANT};
use windows::Win32::System::Com::{CoInitializeEx, IClassFactory, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, UnmapViewOfFile, FILE_MAP_READ, FILE_MAP_WRITE,
    PAGE_READWRITE, SEC_COMMIT,
};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::Variant::VT_UNKNOWN;

const DLL_NAME: &str = "openrecord_virtual_camera_source.dll";
const MFSTARTUP_LITE: u32 = 1;

type GetClassObjectFn =
    unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
type CanUnloadNowFn = unsafe extern "system" fn() -> HRESULT;
type StartupFn = unsafe extern "system" fn(u32, u32) -> HRESULT;
type ShutdownFn = unsafe extern "system" fn() -> HRESULT;

/// The DLL Cargo built for this test run. Cargo's build directory layout
/// changed over releases (`target/<profile>/deps` before, a per-unit
/// `out` directory now), so every known place under this profile is
/// searched and the newest copy wins: Cargo rebuilds the library before
/// running its tests. `OPENRECORD_CAMERA_SOURCE_DLL`, an absolute path,
/// overrides the search (tests run from the crate directory).
fn dll_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("OPENRECORD_CAMERA_SOURCE_DLL") {
        return Some(PathBuf::from(path));
    }
    let exe = std::env::current_exe().ok()?;
    let profile = exe
        .ancestors()
        .find(|dir| dir.join("build").is_dir() || dir.join("deps").is_dir())?;
    let mut candidates = vec![profile.join(DLL_NAME), profile.join("deps").join(DLL_NAME)];
    let build = profile
        .join("build")
        .join("openrecord-virtual-camera-source");
    if let Ok(entries) = std::fs::read_dir(build) {
        for entry in entries.flatten() {
            candidates.push(entry.path().join("out").join(DLL_NAME));
        }
    }
    candidates
        .into_iter()
        .filter_map(|path| {
            let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
            Some((modified, path))
        })
        .max_by_key(|(modified, _): &(SystemTime, PathBuf)| *modified)
        .map(|(_, path)| path)
}

fn proc_address(module: HMODULE, name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    // SAFETY: `module` is a loaded module and `name` a NUL-terminated literal.
    unsafe { GetProcAddress(module, name) }
}

/// The DLL and Media Foundation, loaded and started.
struct Harness {
    module: HMODULE,
    get_class_object: GetClassObjectFn,
    can_unload_now: CanUnloadNowFn,
    mf_shutdown: ShutdownFn,
}

impl Harness {
    /// `None`, after printing `SKIPPED`, only when Media Foundation is
    /// absent (Windows N editions without the Media Feature Pack). A
    /// missing or broken DLL fails the test.
    fn load() -> Option<Self> {
        // SAFETY: a valid HSTRING; the search is limited to System32.
        let mfplat = match unsafe {
            LoadLibraryExW(
                &HSTRING::from("mfplat.dll"),
                None,
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        } {
            Ok(mfplat) => mfplat,
            Err(error) => {
                println!("SKIPPED: mfplat.dll cannot be loaded ({error})");
                return None;
            }
        };
        let startup = proc_address(mfplat, s!("MFStartup")).expect("MFStartup");
        let shutdown = proc_address(mfplat, s!("MFShutdown")).expect("MFShutdown");
        let path = dll_path()
            .expect("the camera source DLL was built (OPENRECORD_CAMERA_SOURCE_DLL overrides)");
        println!("camera source DLL: {}", path.display());
        // SAFETY: a valid HSTRING path to the DLL Cargo built from this workspace;
        // its initialisation is part of the code under test.
        let module = unsafe {
            LoadLibraryExW(
                &HSTRING::from(path.as_os_str()),
                None,
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
            )
        }
        .unwrap_or_else(|error| panic!("{} cannot be loaded: {error}", path.display()));
        let get_class_object =
            proc_address(module, s!("DllGetClassObject")).expect("DllGetClassObject export");
        let can_unload_now =
            proc_address(module, s!("DllCanUnloadNow")).expect("DllCanUnloadNow export");
        // SAFETY: these exports have exactly these signatures (MFStartup(ULONG, DWORD),
        // MFShutdown(), DllGetClassObject(REFCLSID, REFIID, LPVOID*),
        // DllCanUnloadNow()), and both modules stay loaded until the end of
        // the test, which frees the DLL only after its last use.
        let (startup, mf_shutdown, get_class_object, can_unload_now) = unsafe {
            (
                std::mem::transmute::<unsafe extern "system" fn() -> isize, StartupFn>(startup),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, ShutdownFn>(shutdown),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, GetClassObjectFn>(
                    get_class_object,
                ),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, CanUnloadNowFn>(
                    can_unload_now,
                ),
            )
        };
        // SAFETY: puts this test thread in the multithreaded apartment, never left,
        // so COM stays usable for every interface used below.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .expect("CoInitializeEx");
        // SAFETY: `startup` is MFStartup (see above), given the version this SDK expects.
        unsafe { startup(MF_VERSION, MFSTARTUP_LITE) }
            .ok()
            .expect("MFStartup");
        Some(Self {
            module,
            get_class_object,
            can_unload_now,
            mf_shutdown,
        })
    }

    fn class_object(&self, clsid: &GUID) -> windows::core::Result<IClassFactory> {
        let mut factory = std::ptr::null_mut();
        // SAFETY: DllGetClassObject with valid GUID pointers and an out-pointer to a
        // local.
        unsafe { (self.get_class_object)(clsid, &IClassFactory::IID, &raw mut factory) }.ok()?;
        // SAFETY: the call succeeded, so `factory` is an owned IClassFactory reference,
        // adopted here exactly once.
        Ok(unsafe { IClassFactory::from_raw(factory) })
    }

    fn can_unload_now(&self) -> HRESULT {
        // SAFETY: DllCanUnloadNow takes no arguments, and the DLL is loaded.
        unsafe { (self.can_unload_now)() }
    }
}

fn now_100ns() -> u64 {
    let (mut counter, mut frequency) = (0i64, 0i64);
    // SAFETY: both out-parameters are valid locals.
    unsafe {
        QueryPerformanceCounter(&raw mut counter).unwrap();
        QueryPerformanceFrequency(&raw mut frequency).unwrap();
    }
    counter_to_100ns(counter, frequency)
}

/// The next event of `generator`, waiting up to 30 s.
fn next_event(generator: &IMFMediaEventGenerator) -> IMFMediaEvent {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        // SAFETY: `generator` is a live interface owned by this test for the whole call.
        match unsafe { generator.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
            Ok(event) => return event,
            Err(error) => assert!(
                Instant::now() < deadline,
                "no event within 30 s (last error {error})"
            ),
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn event_kind(event: &IMFMediaEvent) -> i32 {
    // SAFETY: `event` is a live interface owned by this test for the whole call.
    let kind = unsafe { event.GetType() }.unwrap();
    // SAFETY: `event` is a live interface owned by this test for the whole call.
    assert_eq!(unsafe { event.GetStatus() }.unwrap(), S_OK);
    kind as i32
}

/// The `VT_UNKNOWN` value of `event`.
fn unknown_value(event: &IMFMediaEvent) -> windows::core::IUnknown {
    // SAFETY: `event` is live; the PROPVARIANT returned is owned and cleared below.
    let mut value: PROPVARIANT = unsafe { event.GetValue() }.unwrap();
    // SAFETY: `punkVal` is read only after `vt` is checked to be VT_UNKNOWN; the
    // clone adds its own reference, and the variant keeps its own until
    // PropVariantClear.
    let unknown = unsafe {
        let inner = &value.Anonymous.Anonymous;
        assert_eq!(inner.vt, VT_UNKNOWN);
        (*inner.Anonymous.punkVal).clone().unwrap()
    };
    // SAFETY: `value` is an initialised PROPVARIANT owned here and cleared once.
    unsafe { PropVariantClear(&raw mut value) }.unwrap();
    unknown
}

fn expect_event(generator: &IMFMediaEventGenerator, kind: i32) -> IMFMediaEvent {
    let event = next_event(generator);
    assert_eq!(event_kind(&event), kind);
    event
}

/// The bytes of `sample`, tightly packed.
fn sample_bytes(sample: &IMFSample) -> Vec<u8> {
    // SAFETY: `sample` is live; `data` is valid for `length` bytes while the
    // buffer is locked, and the bytes are copied before `Unlock`.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer().unwrap();
        let mut data = std::ptr::null_mut();
        let mut length = 0u32;
        buffer
            .Lock(&raw mut data, None, Some(&raw mut length))
            .unwrap();
        let bytes = std::slice::from_raw_parts(data, length as usize).to_vec();
        buffer.Unlock().unwrap();
        bytes
    }
}

fn next_sample(stream: &IMFMediaEventGenerator) -> IMFSample {
    let event = expect_event(stream, MEMediaSample.0);
    unknown_value(&event).cast().unwrap()
}

fn same_object(a: &impl Interface, b: &impl Interface) -> bool {
    let a: windows::core::IUnknown = a.cast().unwrap();
    let b: windows::core::IUnknown = b.cast().unwrap();
    a.as_raw() == b.as_raw()
}

fn pack(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

/// The media type of `handler` equal to `format`.
fn select_type(descriptor: &IMFPresentationDescriptor, format: &MediaFormat) {
    // SAFETY: `descriptor` is live, the out-parameters are valid locals, and each
    // interface returned is owned by its wrapper.
    unsafe {
        let mut selected = BOOL::default();
        let mut stream = None;
        descriptor
            .GetStreamDescriptorByIndex(0, &raw mut selected, &raw mut stream)
            .unwrap();
        let handler = stream.unwrap().GetMediaTypeHandler().unwrap();
        let wanted_subtype = match format.fourcc {
            Fourcc::Nv12 => MFVideoFormat_NV12,
            Fourcc::Yuy2 => MFVideoFormat_YUY2,
        };
        for index in 0..handler.GetMediaTypeCount().unwrap() {
            let media_type: IMFMediaType = handler.GetMediaTypeByIndex(index).unwrap();
            if media_type.GetGUID(&MF_MT_SUBTYPE).unwrap() == wanted_subtype
                && media_type.GetUINT64(&MF_MT_FRAME_SIZE).unwrap()
                    == pack(format.width, format.height)
                && media_type.GetUINT64(&MF_MT_FRAME_RATE).unwrap()
                    == pack(format.fps_num, format.fps_den)
            {
                handler.SetCurrentMediaType(&media_type).unwrap();
                return;
            }
        }
    }
    panic!("{format:?} is not advertised");
}

/// A frame whose bytes all differ from the placeholder's.
fn pattern(format: &MediaFormat, seed: u8) -> Vec<u8> {
    (0..format.frame_len().unwrap())
        .map(|i| 100u8.wrapping_add(seed).wrapping_add((i % 97) as u8))
        .collect()
}

fn placeholder_of(format: &MediaFormat) -> Vec<u8> {
    let mut frame = vec![0u8; format.frame_len().unwrap()];
    assert!(placeholder::fill(format, &mut frame));
    frame
}

/// Request one sample and return it.
fn request(stream: &IMFMediaStream2) -> IMFSample {
    // SAFETY: `stream` is a live interface owned by this test for the whole call.
    unsafe { stream.RequestSample(None) }.unwrap();
    next_sample(&stream.cast().unwrap())
}

#[test]
fn the_media_source_runs_in_process() {
    // The source refuses test rings under a service account (as inside
    // Frame Server), and this test needs one.
    let account = current_user_sid();
    if matches!(account.as_str(), "S-1-5-18" | "S-1-5-19" | "S-1-5-20") {
        println!("SKIPPED: running as the service account {account}");
        return;
    }
    let Some(harness) = Harness::load() else {
        return;
    };
    let clsid = GUID::from_u128(SOURCE_CLSID_U128);
    let ring_name = format!("{TEST_RING_PREFIX}inproc.{}", std::process::id());
    let ring_key = GUID::from_u128(TEST_RING_ATTRIBUTE_U128);

    // DllGetClassObject: only our CLSID.
    let other = GUID::from_u128(0x1234_5678_0000_0000_0000_0000_0000_0001);
    assert_eq!(
        harness.class_object(&other).unwrap_err().code(),
        CLASS_E_CLASSNOTAVAILABLE
    );
    let factory = harness.class_object(&clsid).unwrap();
    assert_eq!(harness.can_unload_now(), S_FALSE);

    // The factory creates the activation object and refuses aggregation.
    let outer: windows::core::IUnknown = factory.cast().unwrap();
    // SAFETY: `factory` and `outer` are live interfaces; aggregation is refused.
    let aggregated = unsafe { factory.CreateInstance::<_, IMFActivate>(&outer) }.map(|_| ());
    assert_eq!(aggregated.unwrap_err().code(), CLASS_E_NOAGGREGATION);
    // SAFETY: `factory` is a live interface owned by this test for the whole call.
    let activate: IMFActivate = unsafe { factory.CreateInstance(None) }.unwrap();

    // A test ring may never be a Global name.
    // SAFETY: `activate` is live; `ring_key` is a local GUID and each string a
    // valid HSTRING for the duration of its call.
    unsafe {
        activate
            .SetString(
                &raw const ring_key,
                &HSTRING::from("Global\\OpenRecord.VirtualCamera.v1"),
            )
            .unwrap();
        assert_eq!(
            activate
                .ActivateObject::<IMFMediaSource>()
                .unwrap_err()
                .code(),
            E_INVALIDARG
        );
        activate
            .SetString(&raw const ring_key, &HSTRING::from(ring_name.as_str()))
            .unwrap();
    }
    // SAFETY: `activate` is a live interface owned by this test for the whole call.
    let source: IMFMediaSource = unsafe { activate.ActivateObject() }.unwrap();
    // SAFETY: `activate` is a live interface owned by this test for the whole call.
    let again: IMFMediaSource = unsafe { activate.ActivateObject() }.unwrap();
    assert!(same_object(&source, &again), "the source is reused");
    drop(again);

    // The interfaces Frame Server needs, and their fixed answers.
    let source_ex: IMFMediaSourceEx = source.cast().unwrap();
    let ks: IKsControl = source.cast().unwrap();
    let service: IMFGetService = source.cast().unwrap();
    let source_events: IMFMediaEventGenerator = source.cast().unwrap();
    // SAFETY: every interface used here is live and owned by this test; the
    // pointers passed (`property`, `returned`, `ring_key`, `selected`,
    // `stream_descriptor`) are locals that outlive the calls, and the null
    // property buffer is declared with a length of 0.
    unsafe {
        assert_eq!(
            source.GetCharacteristics().unwrap(),
            1,
            "MFMEDIASOURCE_IS_LIVE"
        );
        assert_eq!(
            service
                .GetService::<windows::core::IUnknown>(&GUID::zeroed())
                .unwrap_err()
                .code(),
            MF_E_UNSUPPORTED_SERVICE
        );
        let property = KSIDENTIFIER::default();
        let mut returned = 0u32;
        assert_eq!(
            ks.KsProperty(
                &raw const property,
                std::mem::size_of::<KSIDENTIFIER>() as u32,
                std::ptr::null_mut(),
                0,
                &raw mut returned,
            )
            .unwrap_err()
            .code(),
            ERROR_SET_NOT_FOUND.to_hresult()
        );
        assert_eq!(
            source.Pause().unwrap_err().code(),
            MF_E_INVALID_STATE_TRANSITION
        );
        source_ex.SetD3DManager(None).unwrap();

        // The activation attributes were copied into the source's store.
        let attributes = source_ex.GetSourceAttributes().unwrap();
        assert!(attributes.GetStringLength(&raw const ring_key).is_ok());

        // Stream attributes, on the attribute store and the descriptor.
        let stream_attributes = source_ex.GetStreamAttributes(0).unwrap();
        assert_eq!(
            source_ex.GetStreamAttributes(1).unwrap_err().code(),
            MF_E_INVALIDSTREAMNUMBER
        );
        let descriptor = source.CreatePresentationDescriptor().unwrap();
        assert_eq!(descriptor.GetStreamDescriptorCount().unwrap(), 1);
        let mut selected = BOOL::default();
        let mut stream_descriptor = None;
        descriptor
            .GetStreamDescriptorByIndex(0, &raw mut selected, &raw mut stream_descriptor)
            .unwrap();
        let stream_descriptor = stream_descriptor.unwrap();
        assert!(selected.as_bool());
        assert_eq!(stream_descriptor.GetStreamIdentifier().unwrap(), 0);
        for store in [stream_attributes, stream_descriptor.cast().unwrap()] {
            assert_eq!(
                store.GetGUID(&MF_DEVICESTREAM_STREAM_CATEGORY).unwrap(),
                PINNAME_VIDEO_CAPTURE
            );
            assert_eq!(store.GetUINT32(&MF_DEVICESTREAM_STREAM_ID).unwrap(), 0);
            assert_eq!(
                store
                    .GetUINT32(&MF_DEVICESTREAM_FRAMESERVER_SHARED)
                    .unwrap(),
                1
            );
            assert_eq!(
                store
                    .GetUINT32(&MF_DEVICESTREAM_ATTRIBUTE_FRAMESOURCE_TYPES)
                    .unwrap(),
                1
            );
        }

        // The 12 media types of the table, in order, the default current.
        let handler = stream_descriptor.GetMediaTypeHandler().unwrap();
        assert_eq!(handler.GetMediaTypeCount().unwrap(), 12);
        for (index, format) in MEDIA_FORMATS.iter().enumerate() {
            let media_type = handler.GetMediaTypeByIndex(index as u32).unwrap();
            assert_eq!(
                media_type.GetGUID(&MF_MT_MAJOR_TYPE).unwrap(),
                MFMediaType_Video
            );
            assert_eq!(
                media_type.GetUINT64(&MF_MT_FRAME_SIZE).unwrap(),
                pack(format.width, format.height)
            );
            assert_eq!(
                media_type.GetUINT64(&MF_MT_FRAME_RATE).unwrap(),
                pack(format.fps_num, format.fps_den)
            );
            assert_eq!(
                media_type.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap(),
                format.stride().unwrap()
            );
            assert_eq!(
                media_type.GetUINT32(&MF_MT_YUV_MATRIX).unwrap(),
                1,
                "BT.709"
            );
            assert_eq!(
                media_type.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).unwrap(),
                2,
                "16-235"
            );
        }
        let current = handler.GetCurrentMediaType().unwrap();
        assert_eq!(
            current.GetUINT64(&MF_MT_FRAME_SIZE).unwrap(),
            pack(1920, 1080)
        );
        assert_eq!(current.GetGUID(&MF_MT_SUBTYPE).unwrap(), MFVideoFormat_NV12);
    }

    // Start at 1280x720 NV12, 30 fps.
    let nv12 = MediaFormat::new(1280, 720, Fourcc::Nv12, 30, 1);
    // SAFETY: `source` is a live interface owned by this test for the whole call.
    let descriptor = unsafe { source.CreatePresentationDescriptor() }.unwrap();
    select_type(&descriptor, &nv12);
    let empty = PROPVARIANT::default();
    let bad_format = GUID::from_u128(1);
    assert_eq!(
        // SAFETY: `source` and `descriptor` are live; `bad_format` and `empty` are
        // locals that outlive the call.
        unsafe { source.Start(&descriptor, &raw const bad_format, &raw const empty) }
            .unwrap_err()
            .code(),
        MF_E_UNSUPPORTED_TIME_FORMAT
    );
    // SAFETY: `source` and `descriptor` are live; `empty` outlives the call.
    unsafe { source.Start(&descriptor, &GUID::zeroed(), &raw const empty) }.unwrap();
    expect_event(&source_events, MESourceStarted.0);
    let stream: IMFMediaStream2 = unknown_value(&expect_event(&source_events, MENewStream.0))
        .cast()
        .unwrap();
    let stream_events: IMFMediaEventGenerator = stream.cast().unwrap();
    expect_event(&stream_events, MEStreamStarted.0);
    // SAFETY: `stream` is a live interface owned by this test for the whole call.
    unsafe {
        assert!(same_object(&stream.GetMediaSource().unwrap(), &source));
        assert_eq!(stream.GetStreamState().unwrap(), MF_STREAM_STATE_RUNNING);
    }

    // No writer yet: placeholder samples, paced at 30 fps. At most 8
    // requests wait, then requests are refused. The pacing thread may
    // answer one while they are made (its first tick is due as soon as it
    // starts), so requests are made until one is refused, and at least 8
    // must have been accepted. The first carries a token, which its sample
    // returns.
    let token: windows::core::IUnknown = activate.cast().unwrap();
    // SAFETY: `stream` and `token` are live interfaces owned by this test.
    unsafe { stream.RequestSample(&token) }.unwrap();
    let mut accepted = 1usize;
    loop {
        // SAFETY: `stream` is a live interface owned by this test for the whole call.
        match unsafe { stream.RequestSample(None) } {
            Ok(()) => accepted += 1,
            Err(error) => {
                assert_eq!(error.code(), MF_E_NOTACCEPTING);
                break;
            }
        }
        assert!(accepted <= 64, "requests are never refused");
    }
    assert!(
        accepted >= 8,
        "the queue was full after {accepted} requests"
    );
    let samples: Vec<IMFSample> = (0..accepted).map(|_| next_sample(&stream_events)).collect();
    let times: Vec<i64> = samples
        .iter()
        // SAFETY: each sample is a live interface owned by this test for the whole call.
        .map(|sample| unsafe { sample.GetSampleTime() }.unwrap())
        .collect();
    let spacing = (times[accepted - 1] - times[0]) / (accepted as i64 - 1);
    println!("placeholder samples: average spacing {spacing} x 100 ns (30 fps = 333333)");
    // Never faster than 30 fps. On a shared CI runner the pacing thread can
    // be descheduled for a while (one run averaged 1377574), so the upper
    // bound there only says the samples keep coming.
    let slowest = if std::env::var_os("CI").is_some() {
        3_333_330
    } else {
        450_000
    };
    assert!(
        (250_000..=slowest).contains(&spacing),
        "spacing {spacing} is not near 333333"
    );
    // SAFETY: the samples are live interfaces owned by this test.
    unsafe {
        let carried: windows::core::IUnknown =
            samples[0].GetUnknown(&MFSampleExtension_Token).unwrap();
        assert_eq!(carried.as_raw(), token.as_raw());
        assert!(samples[1]
            .GetUnknown::<windows::core::IUnknown>(&MFSampleExtension_Token)
            .is_err());
        assert_eq!(samples[0].GetSampleDuration().unwrap(), 333_333);
    }
    for sample in &samples {
        assert!(sample_bytes(sample) == placeholder_of(&nv12), "placeholder");
    }
    drop(samples);

    // Open Record's writer opens the source's ring and sees the request.
    let mapping = RingMapping::open(&ring_name, &Layout::V1)
        .unwrap()
        .expect("the source created the test ring");
    let writer = RingWriter::attach(mapping, Layout::V1).unwrap();
    assert_eq!(writer.requested_format(&MEDIA_FORMATS), Some(nv12));
    assert!(writer.reader_streaming(now_100ns()));
    // Frames are built before the writer beats: the source shows only the
    // frames of a writer that beat within 1 s.
    let frame = pattern(&nv12, 1);
    writer.set_running(true, std::process::id(), now_100ns());
    writer.publish(&nv12, &frame, now_100ns()).unwrap();
    assert!(
        sample_bytes(&request(&stream)) == frame,
        "the published frame"
    );

    // A writer that stops beating: its last frame is held, then after 2 s
    // the Open Record picture returns.
    let silent = Instant::now();
    std::thread::sleep(Duration::from_millis(1_100));
    assert!(sample_bytes(&request(&stream)) == frame, "held frame");
    std::thread::sleep(Duration::from_millis(3_300).saturating_sub(silent.elapsed()));
    assert!(
        sample_bytes(&request(&stream)) == placeholder_of(&nv12),
        "placeholder after 2 s"
    );
    // One that comes back shows what it publishes, not its older frame,
    // and the picture returns at once when it says that it stops.
    writer.set_running(true, std::process::id(), now_100ns());
    assert!(
        sample_bytes(&request(&stream)) == placeholder_of(&nv12),
        "the older frame is not shown"
    );
    writer.set_running(true, std::process::id(), now_100ns());
    writer.publish(&nv12, &frame, now_100ns()).unwrap();
    assert!(sample_bytes(&request(&stream)) == frame, "a new frame");
    writer.set_running(false, std::process::id(), now_100ns());
    assert!(
        sample_bytes(&request(&stream)) == placeholder_of(&nv12),
        "placeholder at once"
    );

    // Stop: both queues report it, and requests are refused.
    // SAFETY: `source` is a live interface owned by this test for the whole call.
    unsafe { source.Stop() }.unwrap();
    expect_event(&stream_events, MEStreamStopped.0);
    expect_event(&source_events, MESourceStopped.0);
    // SAFETY: `stream` is a live interface owned by this test for the whole call.
    unsafe {
        assert_eq!(stream.GetStreamState().unwrap(), MF_STREAM_STATE_STOPPED);
        assert_eq!(
            stream.RequestSample(None).unwrap_err().code(),
            MF_E_MEDIA_SOURCE_WRONGSTATE
        );
    }

    // Restart at 640x360 YUY2: the stream is updated and the writer is
    // asked for the new format.
    let yuy2 = MediaFormat::new(640, 360, Fourcc::Yuy2, 30, 1);
    select_type(&descriptor, &yuy2);
    // SAFETY: `source` and `descriptor` are live; `empty` outlives the call.
    unsafe { source.Start(&descriptor, &GUID::zeroed(), &raw const empty) }.unwrap();
    expect_event(&source_events, MESourceStarted.0);
    let updated: IMFMediaStream2 = unknown_value(&expect_event(&source_events, MEUpdatedStream.0))
        .cast()
        .unwrap();
    assert!(same_object(&updated, &stream));
    drop(updated);
    expect_event(&stream_events, MEStreamStarted.0);
    assert_eq!(writer.requested_format(&MEDIA_FORMATS), Some(yuy2));
    let frame = pattern(&yuy2, 2);
    writer.set_running(true, std::process::id(), now_100ns());
    writer.publish(&yuy2, &frame, now_100ns()).unwrap();
    let sample = request(&stream);
    // SAFETY: `sample` is a live interface owned by this test for the whole call.
    assert_eq!(unsafe { sample.GetSampleDuration() }.unwrap(), 333_333);
    assert!(sample_bytes(&sample) == frame, "the published YUY2 frame");
    drop(sample);

    // Every advertised format carries the writer's frame byte for byte
    // (which checks the plane layout of Media Foundation's 2D buffers),
    // with the format's frame duration.
    for (index, format) in MEDIA_FORMATS.iter().enumerate() {
        // SAFETY: `source` is a live interface owned by this test for the whole call.
        unsafe { source.Stop() }.unwrap();
        expect_event(&stream_events, MEStreamStopped.0);
        expect_event(&source_events, MESourceStopped.0);
        select_type(&descriptor, format);
        // SAFETY: `source` and `descriptor` are live; `empty` outlives the call.
        unsafe { source.Start(&descriptor, &GUID::zeroed(), &raw const empty) }.unwrap();
        expect_event(&source_events, MESourceStarted.0);
        drop(unknown_value(&expect_event(
            &source_events,
            MEUpdatedStream.0,
        )));
        expect_event(&stream_events, MEStreamStarted.0);
        assert_eq!(writer.requested_format(&MEDIA_FORMATS), Some(*format));
        let frame = pattern(format, index as u8 + 3);
        writer.heartbeat(now_100ns());
        writer.publish(format, &frame, now_100ns()).unwrap();
        let sample = request(&stream);
        assert_eq!(
            // SAFETY: `sample` is a live interface owned by this test for the whole call.
            unsafe { sample.GetSampleDuration() }.unwrap(),
            format.frame_interval().unwrap() as i64,
            "{format:?}"
        );
        assert!(sample_bytes(&sample) == frame, "{format:?}");
        drop(sample);

        // Pacing at this format's rate: 8 queued requests are answered
        // one frame interval apart on average.
        for _ in 0..8 {
            // SAFETY: `stream` is a live interface owned by this test for the whole call.
            unsafe { stream.RequestSample(None) }.unwrap();
        }
        let times: Vec<i64> = (0..8)
            // SAFETY: each sample returned is a live interface owned by this closure.
            .map(|_| unsafe { next_sample(&stream_events).GetSampleTime() }.unwrap())
            .collect();
        let spacing = (times[7] - times[0]) / 7;
        let interval = format.frame_interval().unwrap() as i64;
        println!("{format:?}: average spacing {spacing} x 100 ns (interval {interval})");
        assert!(
            (spacing - interval).abs() <= interval / 4,
            "{format:?}: spacing {spacing}, interval {interval}"
        );
    }
    println!(
        "all {} formats delivered the published frame",
        MEDIA_FORMATS.len()
    );

    // Shutdown: every call now fails with MF_E_SHUTDOWN.
    // SAFETY: the source, stream and event generator are live interfaces owned
    // by this test (shutting them down does not release them);
    // `descriptor` and `empty` outlive the calls.
    unsafe {
        source.Shutdown().unwrap();
        assert_eq!(
            source.GetCharacteristics().unwrap_err().code(),
            MF_E_SHUTDOWN
        );
        assert_eq!(
            source
                .Start(&descriptor, &GUID::zeroed(), &raw const empty)
                .unwrap_err()
                .code(),
            MF_E_SHUTDOWN
        );
        assert_eq!(source.Shutdown().unwrap_err().code(), MF_E_SHUTDOWN);
        assert_eq!(
            stream.RequestSample(None).unwrap_err().code(),
            MF_E_SHUTDOWN
        );
        assert_eq!(stream.GetMediaSource().unwrap_err().code(), MF_E_SHUTDOWN);
        assert_eq!(
            source_events
                .GetEvent(MF_EVENT_FLAG_NO_WAIT)
                .unwrap_err()
                .code(),
            MF_E_SHUTDOWN
        );
    }
    assert!(!writer.reader_streaming(now_100ns()));

    // A shut-down source is not reused by the activation object.
    // SAFETY: `activate` is a live interface owned by this test for the whole call.
    let fresh: IMFMediaSource = unsafe { activate.ActivateObject() }.unwrap();
    assert!(!same_object(&fresh, &source));
    // SAFETY: `fresh` is a live interface owned by this test for the whole call.
    unsafe { fresh.Shutdown() }.unwrap();

    // Once everything is released (and only then), the DLL may unload.
    drop((fresh, source_ex, ks, service, source_events, stream_events));
    drop((stream, descriptor, source, token, outer, activate, writer));
    // SAFETY: `factory` is a live interface owned by this test for the whole call.
    unsafe { factory.LockServer(true) }.unwrap();
    assert_eq!(harness.can_unload_now(), S_FALSE);
    // SAFETY: `factory` is live; this undoes the lock taken just above.
    unsafe { factory.LockServer(false) }.unwrap();
    drop(factory);
    assert_eq!(harness.can_unload_now(), S_OK);

    // SAFETY: every object of the DLL was released above and DllCanUnloadNow
    // returned S_OK, so none of its code runs after it is freed;
    // `mf_shutdown` is MFShutdown, matching the MFStartup of `load`.
    unsafe {
        (harness.mf_shutdown)().unwrap();
        FreeLibrary(harness.module).unwrap();
    }
}

/// A section named `name` of `bytes`, created with the descriptor
/// `sddl` as the source creates the production ring.
fn create_section(name: &str, sddl: &str, bytes: usize) -> windows::core::Result<HANDLE> {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: a valid SDDL string and an out-parameter to a local.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &HSTRING::from(sddl),
            SDDL_REVISION_1,
            &raw mut descriptor,
            None,
        )
    }?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    // SAFETY: `attributes` and the descriptor it points to outlive the call; the
    // name is a valid HSTRING.
    let created = unsafe {
        CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            Some(&raw const attributes),
            PAGE_READWRITE | SEC_COMMIT,
            (bytes as u64 >> 32) as u32,
            bytes as u32,
            &HSTRING::from(name),
        )
    };
    // SAFETY: the descriptor was allocated by the conversion above, freed once.
    let _ = unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    created
}

/// The ring's production security descriptor, as the source builds it,
/// is accepted by Windows (mandatory label included); an allowed user at
/// medium integrity opens the full-size ring through the app's own
/// `RingMapping::open` and attaches its writer; a user missing from the
/// list is refused. Uses `Local\` names because creating a `Global\`
/// section needs a privilege this test does not have.
#[test]
fn the_ring_security_descriptor_admits_only_the_allowed_user() {
    let layout = Layout::V1;
    let sid = current_user_sid();
    let sddl = ring_sddl(&[sid.as_str()]).unwrap();
    println!("ring SDDL: {sddl}");
    let name = format!("{TEST_RING_PREFIX}sddl.{}", std::process::id());
    let section = create_section(&name, &sddl, layout.total_bytes())
        .expect("a section with the ring descriptor");

    // Initialise the header as the source does, through its own view.
    // SAFETY: `section` is a valid section handle of `total_bytes()` bytes.
    let view = unsafe {
        MapViewOfFile(
            section,
            FILE_MAP_READ | FILE_MAP_WRITE,
            0,
            0,
            layout.total_bytes(),
        )
    };
    assert!(!view.Value.is_null());
    // SAFETY: the view is `total_bytes()` long, page-aligned (so aligned for
    // `AtomicU64`) and `total_words()` words; it is accessed only through
    // atomics and stays mapped until after the last use of `words`.
    let words =
        unsafe { std::slice::from_raw_parts(view.Value.cast::<AtomicU64>(), layout.total_words()) };
    initialize(words, &layout).unwrap();

    let mapping = RingMapping::open(&name, &layout)
        .expect("the allowed user may open the ring")
        .expect("the ring exists");
    let writer = RingWriter::attach(mapping, layout).expect("the writer attaches");
    writer.set_running(true, std::process::id(), now_100ns());
    drop(writer);

    // The same descriptor naming another account: this user is refused.
    let other = ring_sddl(&["S-1-5-21-1-2-3-1001"]).unwrap();
    let denied_name = format!("{TEST_RING_PREFIX}denied.{}", std::process::id());
    let denied = create_section(&denied_name, &other, 65_536).unwrap();
    let error = RingMapping::open(&denied_name, &Layout::for_max_frame(1024).unwrap())
        .expect_err("a user missing from the list cannot open the ring");
    println!("unlisted user: {error}");

    // SAFETY: the view, mapped above, is unmapped after the last use of `words`,
    // and each handle created above is closed once.
    unsafe {
        UnmapViewOfFile(view).unwrap();
        CloseHandle(section).unwrap();
        CloseHandle(denied).unwrap();
    }
}

/// The current user's SID string.
fn current_user_sid() -> String {
    // SAFETY: the token is opened and closed once; `buffer` is u64-aligned and as
    // large as the size the first call reported, so after the second call
    // it starts with a TOKEN_USER whose SID lies inside `buffer`; the
    // string from ConvertSidToStringSidW is freed once with LocalFree.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token).unwrap();
        let mut size = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &raw mut size);
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size,
            &raw mut size,
        )
        .unwrap();
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &raw mut text).unwrap();
        let sid = text.to_string().unwrap();
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        CloseHandle(token).unwrap();
        sid
    }
}
