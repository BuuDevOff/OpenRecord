//! GPU time of submitted work, from Direct3D 11 timestamp queries.
//!
//! A `TIMESTAMP_DISJOINT` query brackets two `TIMESTAMP` queries; the
//! interval is valid unless the disjoint query reports that the GPU clock
//! changed frequency in between. Results arrive later than the commands, so
//! the timer keeps a ring of query sets and is polled without waiting: a
//! frame callback never blocks on the GPU to measure it.

use std::collections::VecDeque;
use std::fmt;
use std::time::Duration;

use windows::core::Interface;
use windows::Win32::Foundation::{S_FALSE, S_OK};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Asynchronous, ID3D11DeviceContext, ID3D11Query, D3D11_ASYNC_GETDATA_DONOTFLUSH,
    D3D11_QUERY, D3D11_QUERY_DATA_TIMESTAMP_DISJOINT, D3D11_QUERY_DESC, D3D11_QUERY_TIMESTAMP,
    D3D11_QUERY_TIMESTAMP_DISJOINT,
};

use super::context::ContextGuard;
use super::device::D3d11Device;
use crate::GpuError;

struct Slot {
    disjoint: ID3D11Query,
    start: ID3D11Query,
    end: ID3D11Query,
}

/// An interval being timed, returned by [`GpuTimer::begin`].
#[derive(Debug)]
#[must_use = "end the span with GpuTimer::end"]
pub struct TimerSpan {
    slot: usize,
}

/// Measures the GPU time of command ranges without stalling the CPU.
pub struct GpuTimer {
    slots: Vec<Slot>,
    free: Vec<usize>,
    pending: VecDeque<usize>,
    skipped: u64,
}

impl fmt::Debug for GpuTimer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GpuTimer")
            .field("depth", &self.slots.len())
            .field("pending", &self.pending.len())
            .field("skipped", &self.skipped)
            .finish_non_exhaustive()
    }
}

/// State of one in-flight interval.
enum Reading {
    /// The GPU has not reached the end of the interval yet.
    Running,
    /// Finished; `None` when the GPU clock changed frequency meanwhile.
    Done(Option<Duration>),
}

impl GpuTimer {
    /// A timer that can have `depth` intervals in flight.
    pub fn new(device: &D3d11Device, depth: usize) -> Result<Self, GpuError> {
        if depth == 0 {
            return Err(GpuError::Invalid(
                "a GPU timer needs at least one slot".into(),
            ));
        }
        let query = |kind: D3D11_QUERY| -> Result<ID3D11Query, GpuError> {
            let desc = D3D11_QUERY_DESC {
                Query: kind,
                MiscFlags: 0,
            };
            let mut query = None;
            // SAFETY: `desc` is valid and `query` is a valid out-parameter;
            // the device is free-threaded.
            unsafe {
                device
                    .device()
                    .CreateQuery(&raw const desc, Some(&raw mut query))
            }
            .map_err(|e| device.error("CreateQuery", &e))?;
            query.ok_or_else(|| GpuError::Invalid("CreateQuery returned no query".into()))
        };
        let slots = (0..depth)
            .map(|_| {
                Ok(Slot {
                    disjoint: query(D3D11_QUERY_TIMESTAMP_DISJOINT)?,
                    start: query(D3D11_QUERY_TIMESTAMP)?,
                    end: query(D3D11_QUERY_TIMESTAMP)?,
                })
            })
            .collect::<Result<Vec<_>, GpuError>>()?;
        Ok(Self {
            free: (0..depth).rev().collect(),
            slots,
            pending: VecDeque::new(),
            skipped: 0,
        })
    }

    /// Start timing the commands that follow, or `None` (counted in
    /// [`skipped`](Self::skipped)) when every slot still waits for results.
    pub fn begin(&mut self, guard: &ContextGuard<'_>) -> Option<TimerSpan> {
        let Some(slot) = self.free.pop() else {
            self.skipped += 1;
            return None;
        };
        let queries = &self.slots[slot];
        // SAFETY: the queries were created on the guard's device and are not
        // in flight (the slot was free); the guard gives this thread the
        // context.
        unsafe {
            guard.context().Begin(&queries.disjoint);
            guard.context().End(&queries.start);
        }
        Some(TimerSpan { slot })
    }

    /// Stop timing `span`. Its result becomes available to
    /// [`poll`](Self::poll) once the GPU has run the commands.
    // Taking the span by value is the point: a span ends once.
    #[allow(clippy::needless_pass_by_value)]
    pub fn end(&mut self, guard: &ContextGuard<'_>, span: TimerSpan) {
        let TimerSpan { slot } = span;
        let queries = &self.slots[slot];
        // SAFETY: as in `begin`; `span` comes from `begin` on this timer, so
        // its disjoint query is the one begun there.
        unsafe {
            guard.context().End(&queries.end);
            guard.context().End(&queries.disjoint);
        }
        self.pending.push_back(slot);
    }

    /// The intervals that finished, oldest first, without waiting and
    /// without flushing. `None` marks an interval the GPU could not time
    /// (its clock changed frequency).
    pub fn poll(&mut self, guard: &ContextGuard<'_>) -> Result<Vec<Option<Duration>>, GpuError> {
        let mut done = Vec::new();
        while let Some(&slot) = self.pending.front() {
            match self.read(guard, slot)? {
                Reading::Done(result) => {
                    self.pending.pop_front();
                    self.free.push(slot);
                    done.push(result);
                }
                Reading::Running => break,
            }
        }
        Ok(done)
    }

    /// Wait for every pending interval. Blocks the calling thread while
    /// holding `guard`: for tests and measurements, never a frame callback.
    pub fn wait_all(
        &mut self,
        guard: &ContextGuard<'_>,
    ) -> Result<Vec<Option<Duration>>, GpuError> {
        // SAFETY: the guard gives this thread the context.
        unsafe { guard.context().Flush() };
        let mut done = Vec::new();
        while !self.pending.is_empty() {
            let mut batch = self.poll(guard)?;
            if batch.is_empty() {
                std::thread::yield_now();
            }
            done.append(&mut batch);
        }
        Ok(done)
    }

    /// Intervals not timed because every slot was busy.
    #[must_use]
    pub fn skipped(&self) -> u64 {
        self.skipped
    }

    /// Whether `slot` has finished, and its interval.
    fn read(&self, guard: &ContextGuard<'_>, slot: usize) -> Result<Reading, GpuError> {
        let queries = &self.slots[slot];
        let context = guard.context();
        let device = guard.device();
        let Some(disjoint) =
            get_data::<D3D11_QUERY_DATA_TIMESTAMP_DISJOINT>(context, &queries.disjoint, device)?
        else {
            return Ok(Reading::Running);
        };
        let (Some(start), Some(end)) = (
            get_data::<u64>(context, &queries.start, device)?,
            get_data::<u64>(context, &queries.end, device)?,
        ) else {
            return Ok(Reading::Running);
        };
        if disjoint.Disjoint.as_bool() || disjoint.Frequency == 0 || end < start {
            return Ok(Reading::Done(None));
        }
        let nanos = u128::from(end - start) * 1_000_000_000 / u128::from(disjoint.Frequency);
        Ok(Reading::Done(Some(Duration::from_nanos(
            u64::try_from(nanos).unwrap_or(u64::MAX),
        ))))
    }
}

/// `GetData` of `query` without flushing: `Some` when ready, `None` while
/// the GPU has not reached it. The `windows` crate's wrapper turns the
/// "not ready" code `S_FALSE` into success, so the call goes through the
/// vtable to see it.
fn get_data<T: Default>(
    context: &ID3D11DeviceContext,
    query: &ID3D11Query,
    device: &D3d11Device,
) -> Result<Option<T>, GpuError> {
    let mut data = T::default();
    let size = u32::try_from(std::mem::size_of::<T>()).unwrap_or(u32::MAX);
    let query: &ID3D11Asynchronous = query;
    // SAFETY: `context` and `query` are live interfaces of one device, used
    // under its context guard (the caller holds it); `data` is a writable
    // `T` of exactly `size` bytes, the size GetData expects for this query
    // type (u64 for TIMESTAMP, the DISJOINT structure for TIMESTAMP_DISJOINT).
    let result = unsafe {
        (Interface::vtable(context).GetData)(
            Interface::as_raw(context),
            Interface::as_raw(query),
            (&raw mut data).cast(),
            size,
            D3D11_ASYNC_GETDATA_DONOTFLUSH.0.cast_unsigned(),
        )
    };
    if result == S_OK {
        Ok(Some(data))
    } else if result == S_FALSE {
        Ok(None)
    } else {
        let error = GpuError::from_hresult("GetData", result.0, result.message());
        Err(device.removed_reason().err().unwrap_or(error))
    }
}
