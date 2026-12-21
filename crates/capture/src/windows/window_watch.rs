//! Notices that a captured window closed.
//!
//! WGC's `GraphicsCaptureItem::Closed` did not fire when a captured window
//! of this process was destroyed, even after 20 seconds, so a window
//! session also checks, a few times a second on a thread of its own,
//! whether its window still exists and still belongs to the same process.
//! That also covers a process that exits without destroying its windows.
//! The check is two plain user32 queries (`IsWindow` and
//! `GetWindowThreadProcessId`); it never reads the title.

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{bounded, RecvTimeoutError, Sender};

use super::session::Shared;
use super::top_windows;

/// How often the window is checked; a closed window is reported at most
/// this late.
const CHECK_EVERY: Duration = Duration::from_millis(100);

/// A thread watching one captured window. Stopped by [`WindowWatch::stop`].
#[derive(Debug)]
pub(super) struct WindowWatch {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl WindowWatch {
    /// Watch the window `handle` of `process_id`, and report through
    /// `shared` when it is gone.
    pub(super) fn start(
        handle: isize,
        process_id: u32,
        shared: Arc<Shared>,
    ) -> std::io::Result<Self> {
        let (stop, stopped) = bounded::<()>(0);
        let thread = std::thread::Builder::new()
            .name("openrecord-wgc-window-watch".into())
            .spawn(move || loop {
                match stopped.recv_timeout(CHECK_EVERY) {
                    Err(RecvTimeoutError::Timeout) => {}
                    // Stopped: the sender was dropped.
                    Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
                }
                if !top_windows::still_open(handle, process_id) {
                    shared.report_source_closed();
                    return;
                }
            })?;
        Ok(Self {
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    /// Stop watching and wait for the thread to end; harmless twice.
    pub(super) fn stop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for WindowWatch {
    fn drop(&mut self) {
        self.stop();
    }
}
