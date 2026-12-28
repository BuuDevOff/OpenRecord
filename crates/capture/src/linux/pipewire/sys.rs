//! The part of `libpipewire-0.3` this backend calls, loaded at run time.
//!
//! The library is not linked: Open Record starts where it is missing, and
//! says so when a capture needs it. The layouts are those of the public
//! headers, which the library keeps stable for all of 0.3 and 1.x; the
//! tests hold them to the sizes the C headers give.

use std::ffi::{c_char, c_int, c_void};
use std::ptr;
use std::sync::OnceLock;

/// The library's file, by the name programs link to.
const FILE: &str = "libpipewire-0.3.so.0";

/// An object of the library's, only ever handled by address.
#[repr(C)]
pub(super) struct Opaque {
    _private: [u8; 0],
}

/// `struct pw_buffer`.
#[repr(C)]
pub(super) struct PwBuffer {
    pub buffer: *mut SpaBuffer,
    user_data: *mut c_void,
    size: u64,
    requested: u64,
}

/// `struct spa_buffer`.
#[repr(C)]
pub(super) struct SpaBuffer {
    pub meta_count: u32,
    pub data_count: u32,
    pub metas: *const SpaMeta,
    pub datas: *const SpaData,
}

/// `struct spa_meta`.
#[repr(C)]
pub(super) struct SpaMeta {
    pub kind: u32,
    pub size: u32,
    pub data: *const c_void,
}

/// `struct spa_data`.
#[repr(C)]
pub(super) struct SpaData {
    pub kind: u32,
    pub flags: u32,
    pub fd: i64,
    pub map_offset: u32,
    pub max_size: u32,
    pub data: *const c_void,
    pub chunk: *const SpaChunk,
}

/// `struct spa_chunk`.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct SpaChunk {
    pub offset: u32,
    pub size: u32,
    pub stride: i32,
    pub flags: u32,
}

/// `struct spa_hook`: a listener's place in the library's list.
#[repr(C)]
pub(super) struct SpaHook([*mut c_void; 6]);

impl SpaHook {
    pub(super) const fn new() -> Self {
        Self([ptr::null_mut(); 6])
    }
}

type Event = Option<unsafe extern "C" fn(*mut c_void)>;
type BufferEvent = Option<unsafe extern "C" fn(*mut c_void, *mut PwBuffer)>;

/// `struct pw_stream_events`, version 2.
#[repr(C)]
pub(super) struct StreamEvents {
    pub version: u32,
    pub destroy: Event,
    pub state_changed: Option<unsafe extern "C" fn(*mut c_void, c_int, c_int, *const c_char)>,
    pub control_info: Option<unsafe extern "C" fn(*mut c_void, u32, *const c_void)>,
    pub io_changed: Option<unsafe extern "C" fn(*mut c_void, u32, *mut c_void, u32)>,
    pub param_changed: Option<unsafe extern "C" fn(*mut c_void, u32, *const u32)>,
    pub add_buffer: BufferEvent,
    pub remove_buffer: BufferEvent,
    pub process: Event,
    pub drained: Event,
    pub command: Option<unsafe extern "C" fn(*mut c_void, *const c_void)>,
    pub trigger_done: Event,
}

// Values of `pw_stream_state`, `pw_direction` and `pw_stream_flags`.
pub(super) const STATE_ERROR: c_int = -1;
pub(super) const STATE_UNCONNECTED: c_int = 0;
pub(super) const DIRECTION_INPUT: c_int = 0;
pub(super) const FLAG_AUTOCONNECT: c_int = 1 << 0;
pub(super) const FLAG_MAP_BUFFERS: c_int = 1 << 2;
pub(super) const FLAG_DONT_RECONNECT: c_int = 1 << 7;

/// Declares the functions with their C signatures, and loads them all.
macro_rules! library {
    ($($name:ident: fn($($argument:ty),*) $(-> $result:ty)?;)*) => {
        /// The functions of the loaded library.
        pub(super) struct Library {
            $(pub $name: unsafe extern "C" fn($($argument),*) $(-> $result)?,)*
        }

        impl Library {
            fn load(file: &str) -> Result<Self, libloading::Error> {
                // SAFETY: loading the system's own PipeWire runs no more
                // than its initializers, as linking to it would.
                let library = unsafe { libloading::Library::new(file) }?;
                let loaded = Self {
                    $($name: {
                        // SAFETY: the name's signature in the C headers is
                        // the one declared.
                        *unsafe { library.get(concat!(stringify!($name), "\0").as_bytes()) }?
                    },)*
                };
                // Never unloaded: its functions stay callable.
                std::mem::forget(library);
                Ok(loaded)
            }
        }
    };
}

library! {
    pw_init: fn(*mut c_int, *mut *mut *mut c_char);
    pw_thread_loop_new: fn(*const c_char, *const c_void) -> *mut Opaque;
    pw_thread_loop_get_loop: fn(*mut Opaque) -> *mut Opaque;
    pw_thread_loop_start: fn(*mut Opaque) -> c_int;
    pw_thread_loop_stop: fn(*mut Opaque);
    pw_thread_loop_destroy: fn(*mut Opaque);
    pw_context_new: fn(*mut Opaque, *mut Opaque, usize) -> *mut Opaque;
    pw_context_destroy: fn(*mut Opaque);
    pw_context_connect_fd: fn(*mut Opaque, c_int, *mut Opaque, usize) -> *mut Opaque;
    pw_core_disconnect: fn(*mut Opaque) -> c_int;
    pw_properties_new_string: fn(*const c_char) -> *mut Opaque;
    pw_stream_new: fn(*mut Opaque, *const c_char, *mut Opaque) -> *mut Opaque;
    pw_stream_destroy: fn(*mut Opaque);
    pw_stream_add_listener: fn(*mut Opaque, *mut SpaHook, *const StreamEvents, *mut c_void);
    pw_stream_connect: fn(*mut Opaque, c_int, u32, c_int, *mut *const u64, u32) -> c_int;
    pw_stream_update_params: fn(*mut Opaque, *mut *const u64, u32) -> c_int;
    pw_stream_dequeue_buffer: fn(*mut Opaque) -> *mut PwBuffer;
    pw_stream_queue_buffer: fn(*mut Opaque, *mut PwBuffer) -> c_int;
}

/// The library, loaded and initialized the first time it is asked for;
/// `None` where it is not installed.
pub(super) fn library() -> Option<&'static Library> {
    static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
    LIBRARY
        .get_or_init(|| {
            let library = Library::load(FILE).ok()?;
            // SAFETY: null arguments are allowed, and this runs once.
            unsafe { (library.pw_init)(ptr::null_mut(), ptr::null_mut()) };
            Some(library)
        })
        .as_ref()
}

#[cfg(test)]
mod tests {
    use std::mem::{offset_of, size_of};

    use super::*;

    #[test]
    fn the_layouts_are_those_of_the_c_headers() {
        assert_eq!(size_of::<SpaHook>(), 48);
        assert_eq!(size_of::<StreamEvents>(), 96);
        assert_eq!(size_of::<PwBuffer>(), 32);
        assert_eq!(size_of::<SpaBuffer>(), 24);
        assert_eq!(size_of::<SpaMeta>(), 16);
        assert_eq!(size_of::<SpaData>(), 40);
        assert_eq!(size_of::<SpaChunk>(), 16);
        assert_eq!(offset_of!(SpaData, data), 24);
        assert_eq!(offset_of!(StreamEvents, process), 64);
    }

    #[test]
    fn a_library_that_is_not_installed_is_an_error() {
        assert!(Library::load("libopenrecord-not-there.so.0").is_err());
    }
}
