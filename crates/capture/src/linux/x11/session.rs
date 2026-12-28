//! The capture thread of one X11 session.
//!
//! At each tick of the asked rate the thread looks where its target is,
//! reads its picture and hands it over when it changed. A tick that comes
//! late is not made up for, and a full queue drops the new frame: nothing
//! waits in line.

use std::fmt;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{bounded, Receiver, RecvTimeoutError, Sender};
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, VideoCaptureMetricsSnapshot, VideoCaptureSession,
    VideoCaptureSourceDescriptor,
};
use openrecord_media_core::MediaClock;
use tracing::{info, warn};
use x11rb::errors::ReplyError;

use super::grab::{Grabber, Look, Pointer};
use crate::linux::output::Output;
use crate::linux::pacing::{nanos, Pacer};
use crate::linux::pixels::{frame, Order, Picture};
use crate::linux::pointer;

/// How long a monitor may be missing before its source counts as closed,
/// as on Windows.
const MISSING_GRACE: Duration = Duration::from_secs(2);
/// How often a target with nothing to read is looked at.
const IDLE: Duration = Duration::from_millis(100);
/// Pictures in a row that cannot be read before the signal counts as lost:
/// one or two fail while a window changes size.
const UNREADABLE: u32 = 5;

/// Why the thread ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Exit {
    Stopped,
    SourceClosed,
    /// The X server is gone.
    DeviceLost,
}

/// What a session's thread works with.
pub(super) struct Worker {
    pub grabber: Grabber,
    pub output: Arc<Output>,
    pub clock: Arc<dyn MediaClock>,
    pub pacer: Pacer,
    pub draw_pointer: bool,
}

/// The last picture handed over.
struct Last {
    /// Without the pointer.
    clean: Arc<[u8]>,
    size: (u32, u32),
    pointer: Option<Pointer>,
}

impl Worker {
    fn run(mut self, stopped: &Receiver<()>) -> Exit {
        let mut last: Option<Last> = None;
        let mut failures = 0;
        // Whether the session said it has no picture.
        let mut no_signal = false;
        let mut missing_since = None;
        let mut idle = false;
        loop {
            let mut wait = self.pacer.wait(nanos(self.clock.as_ref()));
            if idle {
                wait = wait.max(IDLE);
            }
            if wait_or_stop(stopped, wait) {
                return Exit::Stopped;
            }
            let now = nanos(self.clock.as_ref());
            self.pacer.taken(now);
            let look = match self.grabber.look() {
                Ok(look) => look,
                Err(error) => return self.broken(&error),
            };
            idle = !matches!(look, Look::Shown(_));
            match look {
                Look::Shown(size) => {
                    missing_since = None;
                    match self.picture(size, now, &mut last) {
                        Ok(true) => {
                            failures = 0;
                            if std::mem::take(&mut no_signal) {
                                self.output.emit(CaptureEvent::SignalRestored);
                            }
                        }
                        Ok(false) => {}
                        Err(ReplyError::X11Error(_)) => {
                            // The target changed under the request.
                            self.grabber.look_again();
                            failures += 1;
                            if failures == UNREADABLE {
                                self.lose(&mut no_signal, &mut last);
                            }
                        }
                        Err(error) => return self.broken(&error),
                    }
                }
                // As on Windows, a minimized window keeps its last picture.
                Look::Hidden => {}
                Look::Missing => {
                    let since = *missing_since.get_or_insert(now);
                    let grace = i64::try_from(MISSING_GRACE.as_nanos()).unwrap_or(i64::MAX);
                    if now.saturating_sub(since) >= grace {
                        return self.closed();
                    }
                    self.lose(&mut no_signal, &mut last);
                }
                Look::Closed => return self.closed(),
            }
        }
    }

    /// Read the target, which is `size` now, and hand its picture over if
    /// it differs from `last`. `Ok(false)` when nothing of it can be read.
    fn picture(
        &mut self,
        size: (u32, u32),
        now: i64,
        last: &mut Option<Last>,
    ) -> Result<bool, ReplyError> {
        let Some(area) = self.output.area(size) else {
            *last = None;
            return Ok(false);
        };
        let pointer = if self.draw_pointer {
            self.grabber.pointer()?
        } else {
            None
        };
        // From the area's corner, and only when it touches the area.
        let pointer = pointer.and_then(|mut pointer| {
            pointer.at.0 -= i32::try_from(area.x).ok()?;
            pointer.at.1 -= i32::try_from(area.y).ok()?;
            touches(&pointer, (area.width, area.height)).then_some(pointer)
        });
        let Some(bytes) = self.grabber.read(area)? else {
            return Ok(false);
        };
        let size = (area.width, area.height);
        let picture = Picture {
            bytes,
            stride: size.0 as usize * 4,
            size,
            order: Order::Bgr,
        };
        let same = last
            .as_ref()
            .filter(|last| last.size == size && picture.same_as(&last.clean));
        if same.is_some_and(|last| last.pointer == pointer) {
            return Ok(true);
        }
        let clean = match same {
            Some(last) => Arc::clone(&last.clean),
            None => match picture.copy() {
                Some(copy) => copy,
                None => return Ok(false),
            },
        };
        let shown = match &pointer {
            None => Arc::clone(&clean),
            Some(pointer) => {
                let mut pixels: Arc<[u8]> = Arc::from(&clean[..]);
                if let Some(pixels) = Arc::get_mut(&mut pixels) {
                    pointer::draw(pixels, size, &pointer.shape, pointer.at);
                }
                pixels
            }
        };
        self.output.submit(frame(shown, size, now));
        *last = Some(Last {
            clean,
            size,
            pointer,
        });
        Ok(true)
    }

    fn lose(&self, no_signal: &mut bool, last: &mut Option<Last>) {
        // What comes back is handed over even when it is the same.
        *last = None;
        if !std::mem::replace(no_signal, true) {
            self.output.emit(CaptureEvent::SignalLost);
        }
    }

    fn closed(&self) -> Exit {
        self.output.emit(CaptureEvent::SourceClosed);
        Exit::SourceClosed
    }

    fn broken(&self, error: &ReplyError) -> Exit {
        warn!(%error, "the connection to the X server broke");
        self.output.emit(CaptureEvent::DeviceLost);
        Exit::DeviceLost
    }
}

/// Whether any pixel of `pointer` falls inside an area of `size`.
fn touches(pointer: &Pointer, size: (u32, u32)) -> bool {
    let overlaps = |at: i32, hotspot: i32, length: usize, limit: u32| {
        let start = i64::from(at) - i64::from(hotspot);
        let end = start.saturating_add(i64::try_from(length).unwrap_or(i64::MAX));
        end > 0 && start < i64::from(limit)
    };
    let shape = &pointer.shape;
    overlaps(pointer.at.0, shape.hotspot.0, shape.width, size.0)
        && overlaps(pointer.at.1, shape.hotspot.1, shape.height, size.1)
}

/// Wait `delay`, or less if the session ends. `true` when it did.
fn wait_or_stop(stopped: &Receiver<()>, delay: Duration) -> bool {
    !matches!(stopped.recv_timeout(delay), Err(RecvTimeoutError::Timeout))
}

/// A capture of one monitor or window.
pub(super) struct X11Session {
    output: Arc<Output>,
    /// Taken by the thread as the session starts.
    worker: Option<Worker>,
    /// Dropped to stop the thread.
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl fmt::Debug for X11Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("X11Session")
            .field("running", &self.thread.is_some())
            .finish_non_exhaustive()
    }
}

impl X11Session {
    pub(super) fn new(worker: Worker) -> Self {
        Self {
            output: Arc::clone(&worker.output),
            worker: Some(worker),
            stop: None,
            thread: None,
        }
    }
}

impl VideoCaptureSession for X11Session {
    fn start(&mut self) -> Result<(), CaptureError> {
        if !self.output.lifecycle.start()? {
            return Ok(());
        }
        let Some(worker) = self.worker.take() else {
            return Err(CaptureError::SourceClosed);
        };
        let (stop, stopped) = bounded(0);
        // Started goes out before the thread can report anything.
        self.output.emit(CaptureEvent::Started);
        let thread = std::thread::Builder::new()
            .name("openrecord-x11-capture".into())
            .spawn(move || {
                let exit = worker.run(&stopped);
                info!(?exit, "X11 capture thread ended");
            })
            .map_err(|error| CaptureError::InitializationFailed(error.to_string()))?;
        self.stop = Some(stop);
        self.thread = Some(thread);
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        if self.output.lifecycle.stop() {
            self.worker = None;
            drop(self.stop.take());
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
            self.output.close();
            self.output.emit(CaptureEvent::Stopped);
        }
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.output.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        self.output.metrics()
    }
}

impl Drop for X11Session {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linux::pointer::PointerShape;

    #[test]
    fn a_pointer_counts_only_where_it_shows() {
        let pointer = |x, y| Pointer {
            shape: PointerShape {
                width: 4,
                height: 4,
                pixels: vec![[0; 4]; 16],
                hotspot: (1, 1),
            },
            at: (x, y),
        };
        assert!(touches(&pointer(5, 5), (10, 10)));
        assert!(touches(&pointer(-2, 5), (10, 10)));
        assert!(!touches(&pointer(-3, 5), (10, 10)));
        assert!(touches(&pointer(10, 5), (10, 10)));
        assert!(!touches(&pointer(11, 5), (10, 10)));
        assert!(!touches(&pointer(5, 40), (10, 10)));
    }

    #[test]
    #[ignore = "needs an X server; run with --ignored"]
    fn a_broken_connection_loses_the_device_live() {
        use openrecord_application::ports::capture::VideoCaptureConfig;
        use openrecord_media_core::SystemMediaClock;
        use x11rb::protocol::xproto::ConnectionExt as _;
        use x11rb::wrapper::ConnectionExt as _;

        use crate::linux::x11::grab::Target;
        use crate::linux::x11::monitors;
        use crate::linux::x11::server::Server;

        let server = Server::connect().unwrap();
        let monitor = monitors::list(&server).unwrap().remove(0);
        let config = VideoCaptureConfig::default();
        let source = monitors::descriptor(&monitor);
        let (output, _frames, events) = Output::open(&source, &config, None).unwrap();
        let grabber = Grabber::new(server, Target::Monitor(monitor.name), false).unwrap();
        let resource = grabber.resource();
        let mut session = X11Session::new(Worker {
            grabber,
            output,
            clock: Arc::new(SystemMediaClock::new()),
            pacer: Pacer::new(config.frame_rate).unwrap(),
            draw_pointer: false,
        });
        session.start().unwrap();
        assert_eq!(events.recv().unwrap(), CaptureEvent::Started);
        let (other, _) = x11rb::connect(None).unwrap();
        other.kill_client(resource).unwrap();
        other.sync().unwrap();
        assert_eq!(
            events.recv_timeout(Duration::from_secs(5)),
            Ok(CaptureEvent::DeviceLost)
        );
        session.stop().unwrap();
    }
}
