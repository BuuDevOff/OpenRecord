//! One NVENC session, on the shared Direct3D 11 device (ADR-0018) or, on
//! Linux, on a CUDA context (ADR-0401).
//!
//! [`Session`] owns the encoder handle and everything made with it:
//! bitstream buffers and inputs, which are registered textures on Windows and
//! NVENC's own input buffers on Linux. Callers hold opaque handles; the session releases what is left, in the order the API
//! requires, when it drops. Every call takes `&mut self`, so one session is
//! never called from two threads at once.
//!
//! Calls that touch inputs take the device's [`Guard`]: on Windows, proof
//! that no other thread is using the immediate context; on Linux, that the
//! CUDA context is current. Locking a bitstream waits for the GPU and runs
//! without the immediate context.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::{c_void, CStr};
use std::fmt;

use crate::device::{self, Attached, Guard};
use crate::error::{status, Failure};
use crate::guid::Guid;
use crate::library::Library;
use crate::sys::{self, Guarded, Plain};

/// The entry point `$field` of a function table, or a [`Failure`] naming
/// `$name` when the driver left it empty.
macro_rules! entry {
    ($api:expr, $field:ident, $name:literal) => {
        match $api.$field {
            Some(entry) => Ok((entry, $name)),
            None => Err(Failure {
                call: $name,
                status: status::UNIMPLEMENTED,
                detail: "the driver's function table has no such entry".into(),
            }),
        }
    };
}

#[cfg(target_os = "linux")]
#[path = "session/cuda.rs"]
mod inputs;
#[cfg(windows)]
#[path = "session/direct3d.rs"]
mod inputs;

use inputs::Inputs;
#[cfg(windows)]
pub(crate) use inputs::{Input, Mapping, Registration};
#[cfg(target_os = "linux")]
pub(crate) use inputs::{Input, Nv12};

/// Bytes reserved for the parameter sets `nvEncGetSequenceParams` writes.
const SEQUENCE_BUFFER_BYTES: u32 = 1024;

/// An opaque NVENC handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Handle(*mut c_void);

// SAFETY: a handle is an opaque value the driver gave this session. It is
// only ever passed back to that session's entry points, which `&mut
// Session` serializes; nothing dereferences it on this side.
unsafe impl Send for Handle {}

/// A bitstream buffer of a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Bitstream(Handle);

/// What `nvEncEncodePicture` did with a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Submitted {
    /// The picture and every one queued before it are encoded: their
    /// bitstreams can be locked, in submission order.
    Ready,
    /// The picture is queued (B-frames): more input is needed first.
    Queued,
}

/// One picture to encode.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Picture {
    /// The input.
    pub input: Input,
    /// `inputPitch`: bytes from one row of the input to the next.
    pub pitch: u32,
    /// Where the driver writes its bitstream.
    pub output: Bitstream,
    /// Size of the input, pixels.
    pub width: u32,
    /// Size of the input, pixels.
    pub height: u32,
    /// [`sys::pic_flag`] bits.
    pub flags: u32,
    /// `frameIdx`.
    pub frame_idx: u32,
    /// `inputTimeStamp`, returned with the packet.
    pub timestamp: u64,
}

/// What a locked bitstream said about its packet, besides the payload.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Readout {
    /// The `inputTimeStamp` of its picture.
    pub timestamp: u64,
    /// An [`sys::pic_type`] value.
    pub picture_type: u32,
}

/// An NVENC encoder session and the resources made with it.
pub(crate) struct Session {
    api: Box<sys::FunctionList>,
    encoder: Handle,
    attached: Attached,
    guard_fill: u8,
    bitstreams: Vec<Bitstream>,
    inputs: Inputs,
    /// The parameters of `nvEncEncodePicture` and `nvEncLockBitstream`,
    /// allocated once and filled again for every call, so encoding a
    /// picture allocates nothing.
    pic_params: Box<Guarded<sys::PicParams>>,
    lock_params: Box<Guarded<sys::LockBitstream>>,
}

// SAFETY: the function table holds code pointers of the loaded driver,
// valid for the process and never written after `open`. The encoder handle
// may be used from any thread as long as calls do not overlap, which `&mut
// self` on every call ensures (`Session` is not `Sync`). The textures kept
// on Windows are free-threaded COM objects.
unsafe impl Send for Session {}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("encoder", &self.encoder.0)
            .field("attached", &self.attached)
            .field("bitstreams", &self.bitstreams.len())
            .field("inputs", &self.inputs)
            .finish_non_exhaustive()
    }
}

impl Session {
    /// Open a session on the device of `attached`.
    ///
    /// `guard_fill` is the byte written after every structure handed to the
    /// driver (see [`Guarded`]): 0 in production, a pattern in the smoke
    /// test so that writes of zeros past a structure show too.
    pub(crate) fn open(
        library: &Library,
        attached: Attached,
        guard_fill: u8,
    ) -> Result<Self, Failure> {
        let mut list = Box::new(Guarded::with_fill(sys::FunctionList::zeroed(), guard_fill));
        list.value.version = sys::version::FUNCTION_LIST;
        let create = library.create_instance_fn();
        // SAFETY: `create` is `NvEncodeAPICreateInstance`, which fills the
        // table whose version is set; the table is followed by slack in case
        // the driver's is longer, checked below.
        let code = unsafe { create(list.as_mut_ptr()) };
        if code != status::SUCCESS {
            return Err(Failure {
                call: "NvEncodeAPICreateInstance",
                status: code,
                detail: String::new(),
            });
        }
        guard_intact("NvEncodeAPICreateInstance", &list)?;
        let api = Box::new(list.value);
        let (open, name) = entry!(api, open_encode_session_ex, "nvEncOpenEncodeSessionEx")?;
        let mut params = Guarded::with_fill(sys::OpenSessionParams::zeroed(), guard_fill);
        params.value.version = sys::version::OPEN_SESSION;
        params.value.device_type = device::DEVICE_TYPE;
        params.value.device = attached.raw();
        params.value.api_version = sys::API_VERSION;
        let mut encoder: sys::Encoder = std::ptr::null_mut();
        // SAFETY: the parameters are a valid, versioned structure naming a
        // live device that `attached` keeps alive for the session;
        // `encoder` is a valid out-parameter.
        let code = unsafe { open(params.as_mut_ptr(), &raw mut encoder) };
        let session = Self {
            api,
            encoder: Handle(encoder),
            attached,
            guard_fill,
            bitstreams: Vec::new(),
            inputs: Inputs::default(),
            pic_params: Box::new(Guarded::with_fill(sys::PicParams::zeroed(), guard_fill)),
            lock_params: Box::new(Guarded::with_fill(sys::LockBitstream::zeroed(), guard_fill)),
        };
        if code != status::SUCCESS {
            // The programming guide asks for nvEncDestroyEncoder even when
            // opening fails; `Drop` does it when a handle came back.
            let detail = if encoder.is_null() {
                String::new()
            } else {
                session.last_error()
            };
            return Err(Failure {
                call: name,
                status: code,
                detail,
            });
        }
        guard_intact(name, &params)?;
        Ok(session)
    }

    /// The device the session encodes from.
    pub(crate) fn attached(&self) -> &Attached {
        &self.attached
    }

    /// The driver's text for the last failure of this session.
    fn last_error(&self) -> String {
        let Some(get) = self.api.get_last_error_string else {
            return String::new();
        };
        if self.encoder.0.is_null() {
            return String::new();
        }
        // SAFETY: the encoder handle is live; the driver returns null or a
        // NUL-terminated string valid until the next call on this session,
        // which cannot happen before it is copied here (`&self` borrows the
        // session and nothing else calls it meanwhile).
        let text = unsafe { get(self.encoder.0) };
        if text.is_null() {
            return String::new();
        }
        // SAFETY: as above, `text` is a NUL-terminated string.
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .trim()
            .to_owned()
    }

    /// `Ok` for `NV_ENC_SUCCESS`, else the failure with the driver's text.
    fn check(&self, call: &'static str, code: sys::Status) -> Result<(), Failure> {
        if code == status::SUCCESS {
            Ok(())
        } else {
            Err(Failure {
                call,
                status: code,
                detail: self.last_error(),
            })
        }
    }

    /// A [`Failure`] unless `guard` holds this session's device.
    fn check_guard(&self, call: &'static str, guard: &Guard<'_>) -> Result<(), Failure> {
        self.attached.check(guard).map_err(|detail| Failure {
            call,
            status: status::INVALID_DEVICE,
            detail,
        })
    }

    /// The codecs the GPU encodes.
    pub(crate) fn codecs(&mut self) -> Result<Vec<Guid>, Failure> {
        let (count_fn, count_name) =
            entry!(self.api, get_encode_guid_count, "nvEncGetEncodeGUIDCount")?;
        let (list_fn, list_name) = entry!(self.api, get_encode_guids, "nvEncGetEncodeGUIDs")?;
        let encoder = self.encoder.0;
        let mut count = 0_u32;
        // SAFETY: live encoder, valid out-parameter.
        self.check(count_name, unsafe { count_fn(encoder, &raw mut count) })?;
        self.list(list_name, count, |guids, capacity, written| {
            // SAFETY: `guids` has room for `capacity` GUIDs; `written` is a
            // valid out-parameter.
            unsafe { list_fn(encoder, guids, capacity, written) }
        })
    }

    /// The profiles the GPU offers for `codec`.
    pub(crate) fn profiles(&mut self, codec: Guid) -> Result<Vec<Guid>, Failure> {
        let (count_fn, count_name) = entry!(
            self.api,
            get_encode_profile_guid_count,
            "nvEncGetEncodeProfileGUIDCount"
        )?;
        let (list_fn, list_name) = entry!(
            self.api,
            get_encode_profile_guids,
            "nvEncGetEncodeProfileGUIDs"
        )?;
        let encoder = self.encoder.0;
        let mut count = 0_u32;
        // SAFETY: live encoder, valid out-parameter.
        self.check(count_name, unsafe {
            count_fn(encoder, codec, &raw mut count)
        })?;
        self.list(list_name, count, |guids, capacity, written| {
            // SAFETY: as in `codecs`.
            unsafe { list_fn(encoder, codec, guids, capacity, written) }
        })
    }

    /// The presets the GPU offers for `codec`.
    pub(crate) fn presets(&mut self, codec: Guid) -> Result<Vec<Guid>, Failure> {
        let (count_fn, count_name) = entry!(
            self.api,
            get_encode_preset_count,
            "nvEncGetEncodePresetCount"
        )?;
        let (list_fn, list_name) = entry!(
            self.api,
            get_encode_preset_guids,
            "nvEncGetEncodePresetGUIDs"
        )?;
        let encoder = self.encoder.0;
        let mut count = 0_u32;
        // SAFETY: live encoder, valid out-parameter.
        self.check(count_name, unsafe {
            count_fn(encoder, codec, &raw mut count)
        })?;
        self.list(list_name, count, |guids, capacity, written| {
            // SAFETY: as in `codecs`.
            unsafe { list_fn(encoder, codec, guids, capacity, written) }
        })
    }

    /// The input formats (`NV_ENC_BUFFER_FORMAT` values) for `codec`.
    pub(crate) fn input_formats(&mut self, codec: Guid) -> Result<Vec<u32>, Failure> {
        let (count_fn, count_name) =
            entry!(self.api, get_input_format_count, "nvEncGetInputFormatCount")?;
        let (list_fn, list_name) = entry!(self.api, get_input_formats, "nvEncGetInputFormats")?;
        let encoder = self.encoder.0;
        let mut count = 0_u32;
        // SAFETY: live encoder, valid out-parameter.
        self.check(count_name, unsafe {
            count_fn(encoder, codec, &raw mut count)
        })?;
        self.list(list_name, count, |formats, capacity, written| {
            // SAFETY: `formats` has room for `capacity` values; `written` is
            // a valid out-parameter.
            unsafe { list_fn(encoder, codec, formats, capacity, written) }
        })
    }

    /// Fill a list of `count` items with `fill(items, capacity, written)`.
    fn list<T: Clone + Default>(
        &self,
        call: &'static str,
        count: u32,
        fill: impl FnOnce(*mut T, u32, *mut u32) -> sys::Status,
    ) -> Result<Vec<T>, Failure> {
        let capacity = count.min(256);
        let mut items = vec![T::default(); capacity as usize];
        let mut written = 0_u32;
        self.check(call, fill(items.as_mut_ptr(), capacity, &raw mut written))?;
        items.truncate(written.min(capacity) as usize);
        Ok(items)
    }

    /// One `NV_ENC_CAPS` value of `codec`.
    pub(crate) fn cap(&mut self, codec: Guid, cap: u32) -> Result<i32, Failure> {
        let (get, name) = entry!(self.api, get_encode_caps, "nvEncGetEncodeCaps")?;
        let mut param = Guarded::with_fill(sys::CapsParam::zeroed(), self.guard_fill);
        param.value.version = sys::version::CAPS_PARAM;
        param.value.caps_to_query = cap;
        let mut value = 0_i32;
        // SAFETY: live encoder; `param` is a versioned structure followed by
        // slack; `value` is a valid out-parameter.
        let code = unsafe { get(self.encoder.0, codec, param.as_mut_ptr(), &raw mut value) };
        self.check(name, code)?;
        guard_intact(name, &param)?;
        Ok(value)
    }

    /// The configuration of `preset` tuned for `tuning`, as a base to
    /// adjust before [`initialize`](Self::initialize).
    pub(crate) fn preset_config(
        &mut self,
        codec: Guid,
        preset: Guid,
        tuning: u32,
    ) -> Result<sys::EncodeConfig, Failure> {
        let (get, name) = entry!(
            self.api,
            get_encode_preset_config_ex,
            "nvEncGetEncodePresetConfigEx"
        )?;
        let mut config = Box::new(Guarded::with_fill(
            sys::PresetConfig::zeroed(),
            self.guard_fill,
        ));
        config.value.version = sys::version::PRESET_CONFIG;
        config.value.preset_cfg.version = sys::version::CONFIG;
        // SAFETY: live encoder; `config` is versioned, with its inner
        // configuration's version set as the API requires, and followed by
        // slack.
        let code = unsafe { get(self.encoder.0, codec, preset, tuning, config.as_mut_ptr()) };
        self.check(name, code)?;
        guard_intact(name, &config)?;
        Ok(config.value.preset_cfg)
    }

    /// Initialize the encoder with `params` and `config`. The pointer to the
    /// configuration in `params` is set here.
    pub(crate) fn initialize(
        &mut self,
        params: &sys::InitializeParams,
        config: &sys::EncodeConfig,
    ) -> Result<(), Failure> {
        let (init, name) = entry!(self.api, initialize_encoder, "nvEncInitializeEncoder")?;
        let mut config = Box::new(Guarded::with_fill(*config, self.guard_fill));
        let mut params = Box::new(Guarded::with_fill(*params, self.guard_fill));
        params.value.version = sys::version::INITIALIZE_PARAMS;
        config.value.version = sys::version::CONFIG;
        params.value.encode_config = config.as_mut_ptr();
        // SAFETY: live encoder; both structures are versioned and followed
        // by slack, and the configuration outlives the call (the driver
        // copies it).
        let code = unsafe { init(self.encoder.0, params.as_mut_ptr()) };
        self.check(name, code)?;
        guard_intact(name, &params)?;
        guard_intact(name, &config)
    }

    /// Give the running encoder new initialization parameters and
    /// configuration (ADR-0090): only the rate control may differ from
    /// [`initialize`](Self::initialize)'s, which the driver accepts on the
    /// fly. The rate control state is reset, after which the driver starts
    /// the next picture as an IDR (measured); `forceIDR` is not set (see
    /// [`sys::ReconfigureParams`]).
    pub(crate) fn reconfigure(
        &mut self,
        params: &sys::InitializeParams,
        config: &sys::EncodeConfig,
    ) -> Result<(), Failure> {
        let (reconfigure, name) = entry!(self.api, reconfigure_encoder, "nvEncReconfigureEncoder")?;
        let mut config = Box::new(Guarded::with_fill(*config, self.guard_fill));
        let mut reconfig = Box::new(Guarded::with_fill(
            sys::ReconfigureParams::zeroed(),
            self.guard_fill,
        ));
        config.value.version = sys::version::CONFIG;
        reconfig.value.version = sys::version::RECONFIGURE_PARAMS;
        reconfig.value.re_init_encode_params = *params;
        // A fresh rate control state: without it, a switch from constant
        // quality to CBR pays back the earlier pictures' bits and spends
        // half its target for seconds (measured, ADR-0090).
        reconfig.value.flags = sys::RECONFIGURE_RESET_ENCODER;
        reconfig.value.re_init_encode_params.version = sys::version::INITIALIZE_PARAMS;
        reconfig.value.re_init_encode_params.encode_config = config.as_mut_ptr();
        // SAFETY: live encoder; both structures are versioned and followed
        // by slack, and the configuration outlives the call (the driver
        // copies it).
        let code = unsafe { reconfigure(self.encoder.0, reconfig.as_mut_ptr()) };
        self.check(name, code)?;
        guard_intact(name, &reconfig)?;
        guard_intact(name, &config)
    }

    /// The parameter sets of the initialized encoder, as an Annex B byte
    /// stream (VPS, SPS and PPS for HEVC; SPS and PPS for H.264).
    pub(crate) fn sequence_params(&mut self) -> Result<Vec<u8>, Failure> {
        let (get, name) = entry!(self.api, get_sequence_params, "nvEncGetSequenceParams")?;
        let mut buffer = vec![0_u8; SEQUENCE_BUFFER_BYTES as usize];
        let mut size = 0_u32;
        let mut payload = Guarded::with_fill(sys::SequenceParamPayload::zeroed(), self.guard_fill);
        payload.value.version = sys::version::SEQUENCE_PARAM_PAYLOAD;
        payload.value.in_buffer_size = SEQUENCE_BUFFER_BYTES;
        payload.value.spspps_buffer = buffer.as_mut_ptr().cast();
        payload.value.out_spspps_payload_size = &raw mut size;
        // SAFETY: live, initialized encoder; the payload is versioned and
        // followed by slack; it points to `buffer` of the size it states and
        // to `size`, both alive for the call.
        let code = unsafe { get(self.encoder.0, payload.as_mut_ptr()) };
        self.check(name, code)?;
        guard_intact(name, &payload)?;
        if size > SEQUENCE_BUFFER_BYTES {
            return Err(Failure {
                call: name,
                status: status::NOT_ENOUGH_BUFFER,
                detail: format!("{size} bytes reported for a {SEQUENCE_BUFFER_BYTES}-byte buffer"),
            });
        }
        buffer.truncate(size as usize);
        Ok(buffer)
    }

    /// A new bitstream buffer.
    pub(crate) fn create_bitstream(&mut self) -> Result<Bitstream, Failure> {
        let (create, name) = entry!(
            self.api,
            create_bitstream_buffer,
            "nvEncCreateBitstreamBuffer"
        )?;
        let mut params = Guarded::with_fill(sys::CreateBitstreamBuffer::zeroed(), self.guard_fill);
        params.value.version = sys::version::CREATE_BITSTREAM_BUFFER;
        // SAFETY: live, initialized encoder; versioned structure followed by
        // slack.
        let code = unsafe { create(self.encoder.0, params.as_mut_ptr()) };
        self.check(name, code)?;
        guard_intact(name, &params)?;
        let buffer = Bitstream(Handle(params.value.bitstream_buffer));
        if buffer.0 .0.is_null() {
            return Err(null_handle(name));
        }
        self.bitstreams.push(buffer);
        Ok(buffer)
    }

    /// Encode one picture.
    pub(crate) fn encode(
        &mut self,
        guard: &Guard<'_>,
        picture: Picture,
    ) -> Result<Submitted, Failure> {
        if !self.inputs.holds(picture.input) || !self.bitstreams.contains(&picture.output) {
            return Err(unknown_handle("nvEncEncodePicture"));
        }
        *self.pic_params = Guarded::with_fill(sys::PicParams::zeroed(), self.guard_fill);
        let params = &mut self.pic_params.value;
        params.input_width = picture.width;
        params.input_height = picture.height;
        params.input_pitch = picture.pitch;
        params.encode_pic_flags = picture.flags;
        params.frame_idx = picture.frame_idx;
        params.input_time_stamp = picture.timestamp;
        params.input_buffer = picture.input.0 .0;
        params.output_bitstream = picture.output.0 .0;
        params.buffer_fmt = sys::BUFFER_FORMAT_NV12;
        params.picture_struct = sys::PIC_STRUCT_FRAME;
        self.submit(guard)
    }

    /// Signal the end of the stream: every queued picture is encoded.
    pub(crate) fn end_of_stream(&mut self, guard: &Guard<'_>) -> Result<Submitted, Failure> {
        *self.pic_params = Guarded::with_fill(sys::PicParams::zeroed(), self.guard_fill);
        self.pic_params.value.encode_pic_flags = sys::pic_flag::EOS;
        self.submit(guard)
    }

    /// Call `nvEncEncodePicture` with the parameters in `pic_params`.
    fn submit(&mut self, guard: &Guard<'_>) -> Result<Submitted, Failure> {
        let (encode, name) = entry!(self.api, encode_picture, "nvEncEncodePicture")?;
        self.check_guard(name, guard)?;
        self.pic_params.value.version = sys::version::PIC_PARAMS;
        // SAFETY: live, initialized encoder; versioned structure followed by
        // slack, whose input and output (when set) are an input and a
        // bitstream of this session (checked by `encode`); the guard gives
        // this thread the context.
        let code = unsafe { encode(self.encoder.0, self.pic_params.as_mut_ptr()) };
        guard_intact(name, &self.pic_params)?;
        match code {
            status::SUCCESS => Ok(Submitted::Ready),
            status::NEED_MORE_INPUT => Ok(Submitted::Queued),
            code => Err(Failure {
                call: name,
                status: code,
                detail: self.last_error(),
            }),
        }
    }

    /// Wait for the picture written to `output`, hand its payload to
    /// `copy` while the buffer is locked, and unlock it. Lock buffers in
    /// the order they were submitted. `copy` is not called for an empty
    /// bitstream, which is an error.
    pub(crate) fn read<R>(
        &mut self,
        output: Bitstream,
        copy: impl FnOnce(&[u8]) -> R,
    ) -> Result<(R, Readout), Failure> {
        let (lock, lock_name) = entry!(self.api, lock_bitstream, "nvEncLockBitstream")?;
        let (unlock, unlock_name) = entry!(self.api, unlock_bitstream, "nvEncUnlockBitstream")?;
        if !self.bitstreams.contains(&output) {
            return Err(unknown_handle(lock_name));
        }
        let attached = self.attached.clone();
        let _entered = attached.enter();
        *self.lock_params = Guarded::with_fill(sys::LockBitstream::zeroed(), self.guard_fill);
        self.lock_params.value.version = sys::version::LOCK_BITSTREAM;
        self.lock_params.value.output_bitstream = output.0 .0;
        // SAFETY: live encoder; versioned structure followed by slack,
        // naming a bitstream buffer of this session; `doNotWait` is 0, so
        // the call waits for the GPU.
        let code = unsafe { lock(self.encoder.0, self.lock_params.as_mut_ptr()) };
        self.check(lock_name, code)?;
        let locked = &self.lock_params.value;
        let size = locked.bitstream_size_in_bytes as usize;
        let readout = Readout {
            timestamp: locked.output_time_stamp,
            picture_type: locked.picture_type,
        };
        let copied = if locked.bitstream_buffer_ptr.is_null() || size == 0 {
            None
        } else {
            // SAFETY: while the buffer is locked, the driver guarantees
            // `bitstreamSizeInBytes` readable bytes at `bitstreamBufferPtr`;
            // `copy` reads them before the unlock below, and the slice does
            // not outlive the call.
            let payload = unsafe {
                std::slice::from_raw_parts(locked.bitstream_buffer_ptr.cast::<u8>(), size)
            };
            Some(copy(payload))
        };
        // SAFETY: the buffer was locked above; nothing reads its memory any
        // more.
        let code = unsafe { unlock(self.encoder.0, output.0 .0) };
        self.check(unlock_name, code)?;
        guard_intact(lock_name, &self.lock_params)?;
        let Some(copied) = copied else {
            return Err(Failure {
                call: lock_name,
                status: status::GENERIC,
                detail: "the driver returned an empty bitstream".into(),
            });
        };
        Ok((copied, readout))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.encoder.0.is_null() {
            return;
        }
        let encoder = self.encoder.0;
        let attached = self.attached.clone();
        let _entered = attached.enter();
        self.release_inputs(encoder);
        if let Some(destroy) = self.api.destroy_bitstream_buffer {
            for buffer in self.bitstreams.drain(..) {
                // SAFETY: a bitstream buffer of this live session, released
                // once.
                let _ = unsafe { destroy(encoder, buffer.0 .0) };
            }
        }
        if let Some(destroy) = self.api.destroy_encoder {
            // SAFETY: the session's handle, destroyed once, after every
            // resource made with it.
            let code = unsafe { destroy(encoder) };
            if code != status::SUCCESS {
                tracing::warn!(code, "nvEncDestroyEncoder failed");
            }
        }
        self.encoder = Handle(std::ptr::null_mut());
    }
}

/// A [`Failure`] for `call` unless the slack after `value` is untouched.
fn guard_intact<T: Plain>(call: &'static str, value: &Guarded<T>) -> Result<(), Failure> {
    if value.tail_intact() {
        Ok(())
    } else {
        Err(Failure {
            call,
            status: status::GENERIC,
            detail: format!(
                "the driver wrote past the {}-byte structure declared for this call; the \
                 transcribed layout is shorter than the driver's",
                std::mem::size_of::<T>()
            ),
        })
    }
}

fn null_handle(call: &'static str) -> Failure {
    Failure {
        call,
        status: status::GENERIC,
        detail: "the driver returned a null handle".into(),
    }
}

fn unknown_handle(call: &'static str) -> Failure {
    Failure {
        call,
        status: status::INVALID_PARAM,
        detail: "a handle that this session did not make or already released".into(),
    }
}
