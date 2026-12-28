//! A piece of memory shared with the X server (MIT-SHM), which it writes
//! pictures into.

#![allow(unsafe_code)]

use std::ptr;

use x11rb::connection::Connection as _;
use x11rb::protocol::shm::{ConnectionExt as _, Seg};
use x11rb::rust_connection::RustConnection;

/// Shared memory this process and the X server both see.
#[derive(Debug)]
pub(super) struct Segment {
    /// The server's name of it.
    pub id: Seg,
    address: *mut u8,
    len: usize,
}

// SAFETY: the mapping belongs to the process, not to a thread, and is only
// read through `&Segment`.
unsafe impl Send for Segment {}

impl Segment {
    /// `len` bytes shared with the server of `conn`, or `None` when the
    /// system or the server refuses: it may run on another computer or in
    /// another container.
    pub(super) fn new(conn: &RustConnection, len: usize) -> Option<Self> {
        // SAFETY: plain call; a new segment only this user may open.
        let shared = unsafe { libc::shmget(libc::IPC_PRIVATE, len, libc::IPC_CREAT | 0o600) };
        if shared < 0 {
            return None;
        }
        // SAFETY: the segment just made, mapped where the system likes.
        let address = unsafe { libc::shmat(shared, ptr::null(), 0) };
        let mapped = address.addr() != usize::MAX;
        let id = mapped
            .then(|| conn.generate_id().ok())
            .flatten()
            .filter(|&id| {
                conn.shm_attach(id, shared.cast_unsigned(), false)
                    .is_ok_and(|cookie| cookie.check().is_ok())
            });
        // SAFETY: the segment made above; the system frees it once both
        // sides let it go, also when one of them crashes.
        unsafe { libc::shmctl(shared, libc::IPC_RMID, ptr::null_mut()) };
        let Some(id) = id else {
            if mapped {
                // SAFETY: mapped above and used by nothing.
                unsafe { libc::shmdt(address) };
            }
            return None;
        };
        Some(Self {
            id,
            address: address.cast(),
            len,
        })
    }

    pub(super) fn len(&self) -> usize {
        self.len
    }

    /// What the server last wrote. Read it once the request that writes is
    /// answered, and before the next one: the server writes nothing in
    /// between.
    pub(super) fn bytes(&self) -> &[u8] {
        // SAFETY: a mapping of `len` bytes that lasts as long as `self`;
        // see above for the server's side.
        unsafe { std::slice::from_raw_parts(self.address, self.len) }
    }

    /// Let go of the memory on both sides.
    pub(super) fn detach(self, conn: &RustConnection) {
        let _ = conn.shm_detach(self.id);
    }
}

impl Drop for Segment {
    fn drop(&mut self) {
        // SAFETY: mapped in `new`, unmapped once. The server's side ends
        // with `detach` or the connection.
        unsafe { libc::shmdt(self.address.cast()) };
    }
}
