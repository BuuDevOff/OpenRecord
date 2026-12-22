//! Counting fakes of the hook's medium source and writer threads, for
//! the tests that show a dormant store makes nothing (TASK.md 17.2c).

use std::io;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

use super::{WriterThreads, WRITER_THREAD};
use crate::ports::packet_store::{MediumError, PacketMedium, PacketMediumSource};
use crate::services::packet_store::MemoryMedium;

/// Media in memory that count how many were made and how many are
/// alive.
#[derive(Debug, Default)]
pub(crate) struct CountingMedia {
    pub(crate) opened: AtomicUsize,
    pub(crate) alive: Arc<AtomicUsize>,
    /// Refuse to make one, as a full disk does.
    pub(crate) fail: AtomicBool,
}

impl CountingMedia {
    /// Media made so far.
    pub(crate) fn opened(&self) -> usize {
        self.opened.load(Ordering::SeqCst)
    }

    /// Media not dropped yet.
    pub(crate) fn alive(&self) -> usize {
        self.alive.load(Ordering::SeqCst)
    }
}

#[derive(Debug)]
struct Counted {
    inner: MemoryMedium,
    alive: Arc<AtomicUsize>,
}

impl PacketMedium for Counted {
    fn capacity(&self) -> u64 {
        self.inner.capacity()
    }
    fn allocated(&self) -> u64 {
        self.inner.allocated()
    }
    fn write_at(&self, position: u64, bytes: &[u8]) -> Result<(), MediumError> {
        self.inner.write_at(position, bytes)
    }
    fn read_at(&self, position: u64, out: &mut [u8]) -> Result<(), MediumError> {
        self.inner.read_at(position, out)
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.alive.fetch_sub(1, Ordering::SeqCst);
    }
}

impl PacketMediumSource for CountingMedia {
    fn open(&self) -> Result<Box<dyn PacketMedium>, MediumError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(MediumError::Failed("no room".into()));
        }
        self.opened.fetch_add(1, Ordering::SeqCst);
        self.alive.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Counted {
            inner: MemoryMedium::new(4 * 1024 * 1024),
            alive: Arc::clone(&self.alive),
        }))
    }
}

/// Threads that count how many started and how many still run.
#[derive(Debug, Default)]
pub(crate) struct CountingThreads {
    pub(crate) started: AtomicUsize,
    pub(crate) running: Arc<AtomicUsize>,
    /// Refuse to start one.
    pub(crate) refuse: AtomicBool,
}

impl CountingThreads {
    /// Threads started so far.
    pub(crate) fn started(&self) -> usize {
        self.started.load(Ordering::SeqCst)
    }

    /// Threads whose work has not returned.
    pub(crate) fn running(&self) -> usize {
        self.running.load(Ordering::SeqCst)
    }
}

struct Running(Arc<AtomicUsize>);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl WriterThreads for CountingThreads {
    fn spawn(&self, work: Box<dyn FnOnce() + Send>) -> io::Result<JoinHandle<()>> {
        if self.refuse.load(Ordering::SeqCst) {
            return Err(io::Error::other("no thread"));
        }
        self.started.fetch_add(1, Ordering::SeqCst);
        self.running.fetch_add(1, Ordering::SeqCst);
        let running = Running(Arc::clone(&self.running));
        std::thread::Builder::new()
            .name(WRITER_THREAD.into())
            .spawn(move || {
                let _running = running;
                work();
            })
    }
}
