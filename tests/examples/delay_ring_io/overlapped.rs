//! Overlapped block writes: the call that starts one returns while the disk
//! works, and the writer asks later whether it ended. Windows only.
//!
//! The three functions and the structure are declared here: the `windows`
//! crate has them behind a feature this package does not ask for.

use std::fs::File;
use std::io;
use std::path::Path;

use crate::workload::Aligned;

/// Open `path` for overlapped writes, with the system cache or without it.
/// Another handle makes and sizes the file, and reads it.
#[cfg(windows)]
pub fn open(path: &Path, unbuffered: bool) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt as _;
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_NO_BUFFERING, FILE_FLAG_OVERLAPPED};
    let mut flags = FILE_FLAG_OVERLAPPED.0;
    if unbuffered {
        flags |= FILE_FLAG_NO_BUFFERING.0;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(flags)
        .open(path)
}

#[cfg(not(windows))]
pub fn open(_path: &Path, _unbuffered: bool) -> io::Result<File> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(windows)]
pub use self::windows_write::BlockWrite;

#[cfg(windows)]
mod windows_write {
    use std::ffi::c_void;
    use std::fs::File;
    use std::io;
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle, RawHandle};
    use std::ptr;
    use std::sync::Arc;

    use super::Aligned;

    const ERROR_IO_INCOMPLETE: i32 = 996;
    const ERROR_IO_PENDING: i32 = 997;

    /// `OVERLAPPED`, its union read as the offset.
    #[repr(C)]
    struct Overlapped {
        internal: usize,
        internal_high: usize,
        offset: u32,
        offset_high: u32,
        event: RawHandle,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateEventW(
            attributes: *const c_void,
            manual_reset: i32,
            initial_state: i32,
            name: *const u16,
        ) -> RawHandle;
        fn WriteFile(
            file: RawHandle,
            buffer: *const u8,
            bytes: u32,
            written: *mut u32,
            overlapped: *mut Overlapped,
        ) -> i32;
        fn GetOverlappedResult(
            file: RawHandle,
            overlapped: *mut Overlapped,
            transferred: *mut u32,
            wait: i32,
        ) -> i32;
    }

    /// One block being written. The block, the state the system updates, the
    /// event it signals and the file all live until the write ended.
    pub struct BlockWrite {
        file: Arc<File>,
        block: Option<Aligned>,
        length: u32,
        /// From `Box::into_raw`, freed when dropped.
        state: *mut Overlapped,
        _event: OwnedHandle,
        ended: bool,
    }

    // SAFETY: `state` is this write's own allocation, reached by nothing else
    // but the system, whichever thread asks how the write ended.
    unsafe impl Send for BlockWrite {}

    impl BlockWrite {
        /// Start writing `block` at `offset` of `file`, opened by
        /// [`open`](super::open).
        pub fn start(file: &Arc<File>, offset: u64, block: Aligned) -> io::Result<Self> {
            let length = u32::try_from(block.bytes().len()).map_err(io::Error::other)?;
            // SAFETY: no attributes and no name; the call only makes a
            // handle.
            let event = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
            if event.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: `event` was just made, is valid and nobody else
            // closes it.
            let owned = unsafe { OwnedHandle::from_raw_handle(event) };
            let low = u32::try_from(offset & u64::from(u32::MAX)).map_err(io::Error::other)?;
            let high = u32::try_from(offset >> 32).map_err(io::Error::other)?;
            let mut write = Self {
                file: Arc::clone(file),
                block: Some(block),
                length,
                state: Box::into_raw(Box::new(Overlapped {
                    internal: 0,
                    internal_high: 0,
                    offset: low,
                    offset_high: high,
                    event,
                })),
                _event: owned,
                ended: true,
            };
            let bytes = write
                .block
                .as_ref()
                .map_or(ptr::null(), |block| block.bytes().as_ptr());
            // SAFETY: the handle is `file`'s, open for overlapped I/O;
            // `bytes` is `length` readable bytes nobody changes, and `state`
            // is live, until the write ended: `write` keeps both, gives the
            // block back only then and waits for it when dropped.
            let started = unsafe {
                WriteFile(
                    file.as_raw_handle(),
                    bytes,
                    length,
                    ptr::null_mut(),
                    write.state,
                )
            };
            if started == 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(ERROR_IO_PENDING) {
                    return Err(error);
                }
            }
            write.ended = false;
            Ok(write)
        }

        /// How the write ended; `None` while it runs, unless `wait`.
        pub fn result(&mut self, wait: bool) -> Option<io::Result<()>> {
            let mut written = 0;
            // SAFETY: the file is open and `state` is the one the write was
            // started with, live until `self` is dropped.
            let ended = unsafe {
                GetOverlappedResult(
                    self.file.as_raw_handle(),
                    self.state,
                    &raw mut written,
                    i32::from(wait),
                )
            };
            let result = if ended != 0 {
                if written == self.length {
                    Ok(())
                } else {
                    Err(io::ErrorKind::WriteZero.into())
                }
            } else {
                let error = io::Error::last_os_error();
                if error.raw_os_error() == Some(ERROR_IO_INCOMPLETE) {
                    return None;
                }
                Err(error)
            };
            self.ended = true;
            Some(result)
        }

        /// The block back, to fill again: once the write ended.
        pub fn into_block(mut self) -> Option<Aligned> {
            if self.ended {
                self.block.take()
            } else {
                None
            }
        }
    }

    impl Drop for BlockWrite {
        fn drop(&mut self) {
            if !self.ended {
                let _ = self.result(true);
            }
            // SAFETY: from `Box::into_raw` in `start`, freed only here, and
            // the write ended: the system is done with it.
            drop(unsafe { Box::from_raw(self.state) });
        }
    }
}

/// No overlapped I/O here: a plain write, never used since [`open`] refuses.
#[cfg(not(windows))]
pub struct BlockWrite(Aligned);

#[cfg(not(windows))]
impl BlockWrite {
    pub fn start(file: &std::sync::Arc<File>, offset: u64, block: Aligned) -> io::Result<Self> {
        crate::system::write_all_at(file, offset, block.bytes())?;
        Ok(Self(block))
    }

    #[allow(clippy::unused_self, clippy::unnecessary_wraps)] // as on Windows
    pub fn result(&mut self, _wait: bool) -> Option<io::Result<()>> {
        Some(Ok(()))
    }

    #[allow(clippy::unnecessary_wraps)] // as on Windows
    pub fn into_block(self) -> Option<Aligned> {
        Some(self.0)
    }
}
