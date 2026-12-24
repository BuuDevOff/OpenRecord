//! Serialized access to the shared immediate context.
//!
//! "The use of a device context is not thread-safe" (Microsoft, Introduction
//! to Multithreading in Direct3D 11), yet capture callbacks, the canvas
//! thread and the encoder thread all need it. Every use goes through a
//! [`ContextGuard`], which holds a Rust mutex for the threads of this
//! process that use the guard, and `ID3D11Multithread::Enter` for the
//! Direct3D work that WGC and drivers issue on their own threads.

use std::fmt;
use std::marker::PhantomData;
use std::sync::{Mutex, MutexGuard, PoisonError};

use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11DeviceContext, ID3D11DeviceContext3, ID3D11Multithread, D3D11_CONTEXT_TYPE_ALL,
};

use super::device::D3d11Device;
use super::done::Done;

/// The immediate context of a [`D3d11Device`], private to this crate.
///
/// The `windows` crate marks `ID3D11DeviceContext` `Send` and `Sync`. That
/// is a convention of the bindings, not a thread-safety guarantee, so the
/// compiler cannot enforce exclusive use: the context never leaves this
/// crate except through a live guard.
pub(crate) struct ImmediateContext {
    lock: Mutex<()>,
    context: ID3D11DeviceContext,
    multithread: ID3D11Multithread,
}

impl ImmediateContext {
    pub(crate) fn new(context: ID3D11DeviceContext, multithread: ID3D11Multithread) -> Self {
        Self {
            lock: Mutex::new(()),
            context,
            multithread,
        }
    }

    /// Lock the context of `device`, which owns `self`.
    pub(crate) fn lock<'a>(&'a self, device: &'a D3d11Device) -> ContextGuard<'a> {
        let lock = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: Enter is balanced by the Leave in the guard's Drop, on this
        // same thread: the guard is neither Send nor Sync.
        unsafe { self.multithread.Enter() };
        ContextGuard {
            device,
            _lock: lock,
            _not_send_sync: PhantomData,
        }
    }

    pub(crate) fn is_protected(&self) -> bool {
        // SAFETY: GetMultithreadProtected only reads a flag of the context.
        unsafe { self.multithread.GetMultithreadProtected() }.as_bool()
    }
}

/// Exclusive use of a device's immediate context, released on drop.
///
/// - Not `Send` and not `Sync`: `ID3D11Multithread::Leave` must run on the
///   thread that entered, and two threads must not issue commands under
///   one guard.
/// - Not reentrant: helpers that issue commands take `&ContextGuard`
///   instead of locking again.
/// - Never hold it across a wait on another pipeline stage (a channel send,
///   an encoder's bitstream lock): every other user of the device would
///   wait too.
pub struct ContextGuard<'a> {
    device: &'a D3d11Device,
    _lock: MutexGuard<'a, ()>,
    _not_send_sync: PhantomData<*const ()>,
}

impl fmt::Debug for ContextGuard<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ContextGuard")
            .field("device", &self.device.id())
            .finish_non_exhaustive()
    }
}

impl<'a> ContextGuard<'a> {
    /// The immediate context, for as long as the guard lives.
    ///
    /// Do not clone the interface out of the guard: a clone would let
    /// commands run without it.
    #[must_use]
    pub fn context(&self) -> &ID3D11DeviceContext {
        &self.device.immediate().context
    }

    /// The device whose context this guard holds.
    #[must_use]
    pub fn device(&self) -> &'a D3d11Device {
        self.device
    }

    /// Submit the commands queued so far to the GPU without waiting for
    /// them (`ID3D11DeviceContext::Flush`).
    pub fn flush(&self) {
        // SAFETY: Flush has no preconditions; the guard gives this thread
        // the context.
        unsafe { self.context().Flush() };
    }

    /// [`flush`](Self::flush), and have `done` set once the GPU has
    /// finished everything queued so far. On a system without the call
    /// that does it, `done` is set at once: its reader then finds the GPU
    /// still busy and has to ask again.
    pub(super) fn flush_then_set(&self, done: &Done) {
        if let Ok(context) = self.context().cast::<ID3D11DeviceContext3>() {
            // SAFETY: the event is alive during the call, which keeps what
            // it needs of it; the guard gives this thread the context.
            unsafe { context.Flush1(D3D11_CONTEXT_TYPE_ALL, Some(done.handle())) };
        } else {
            self.flush();
            done.set();
        }
    }
}

impl Drop for ContextGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: balances the Enter made when the guard was created, on the
        // same thread (the guard cannot move). The mutex is released after
        // this, when the `_lock` field drops.
        unsafe { self.device.immediate().multithread.Leave() };
    }
}
