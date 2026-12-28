//! The mailbox and thread that convert and deliver frames.
//!
//! `push_frame` runs on the caller's thread (the pipeline), so it only
//! offers the frame to a one-slot mailbox; a worker thread converts and
//! writes it. When the mailbox is full the newest frame is dropped and
//! counted, as the capture adapters do: the pipeline never waits for the
//! camera. Frames are `Arc`-backed, so offering one is cheap.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::{bounded, RecvTimeoutError, Sender, TrySendError};
use openrecord_application::ApplicationError;
use openrecord_media_core::VideoFrame;
use tracing::error;

/// How often an idle worker calls [`FrameSink::idle`].
pub const IDLE_TICK: Duration = Duration::from_millis(100);

/// Where the worker delivers frames.
pub trait FrameSink: Send + 'static {
    /// Deliver one accepted frame.
    fn deliver(&mut self, frame: &VideoFrame);

    /// Called when no frame arrived for one idle tick.
    fn idle(&mut self) {}

    /// Called once, on the worker thread, when the worker stops.
    fn finish(&mut self) {}
}

/// A worker thread fed through a one-frame mailbox.
#[derive(Debug)]
pub struct FrameWorker {
    sender: Option<Sender<VideoFrame>>,
    handle: Option<JoinHandle<()>>,
    stopping: Arc<AtomicBool>,
    dropped: AtomicU64,
}

impl FrameWorker {
    /// Start a worker thread named `name` delivering to `sink`.
    pub fn spawn<S: FrameSink>(name: &str, sink: S) -> Result<Self, ApplicationError> {
        Self::spawn_with_tick(name, sink, IDLE_TICK)
    }

    /// [`FrameWorker::spawn`] with another idle tick.
    pub fn spawn_with_tick<S: FrameSink>(
        name: &str,
        mut sink: S,
        tick: Duration,
    ) -> Result<Self, ApplicationError> {
        let (sender, receiver) = bounded::<VideoFrame>(1);
        let stopping = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stopping);
        let handle = thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                loop {
                    match receiver.recv_timeout(tick) {
                        Ok(_) if flag.load(Ordering::Acquire) => break,
                        Ok(frame) => sink.deliver(&frame),
                        Err(RecvTimeoutError::Timeout) => sink.idle(),
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
                sink.finish();
            })
            .map_err(|error| {
                ApplicationError::Adapter(format!("virtual camera: cannot start {name}: {error}"))
            })?;
        Ok(Self {
            sender: Some(sender),
            handle: Some(handle),
            stopping,
            dropped: AtomicU64::new(0),
        })
    }

    /// Offer `frame` to the mailbox. Returns `false`, counting a drop,
    /// when the mailbox is full or the worker stopped.
    pub fn offer(&self, frame: &VideoFrame) -> bool {
        let Some(sender) = &self.sender else {
            return false;
        };
        match sender.try_send(frame.clone()) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                false
            }
        }
    }

    /// Frames dropped so far.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Stop the worker and wait for it. A frame still in the mailbox is
    /// discarded. Stopping twice is harmless.
    pub fn stop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        self.sender = None;
        if let Some(handle) = self.handle.take() {
            if handle.join().is_err() {
                error!("virtual camera worker panicked");
            }
        }
    }
}

impl Drop for FrameWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Instant;

    use crossbeam_channel::Receiver;
    use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp};

    use super::*;

    fn frame(pts: i64) -> VideoFrame {
        VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width: 2,
            height: 2,
            stride: 2,
            data: Arc::from(vec![0u8; 6].into_boxed_slice()),
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::new(pts, 30),
        }
    }

    #[derive(Debug, Default)]
    struct Log {
        delivered: Vec<i64>,
        idle: u32,
        finished: bool,
    }

    /// Records calls; blocks in `deliver` until released.
    struct Recorder {
        log: Arc<Mutex<Log>>,
        entered: Sender<()>,
        release: Receiver<()>,
    }

    impl FrameSink for Recorder {
        fn deliver(&mut self, frame: &VideoFrame) {
            self.entered.send(()).unwrap();
            self.release.recv().unwrap();
            self.log.lock().unwrap().delivered.push(frame.pts().ticks);
        }

        fn idle(&mut self) {
            self.log.lock().unwrap().idle += 1;
        }

        fn finish(&mut self) {
            self.log.lock().unwrap().finished = true;
        }
    }

    fn recorder() -> (Recorder, Arc<Mutex<Log>>, Receiver<()>, Sender<()>) {
        let log = Arc::new(Mutex::new(Log::default()));
        let (entered, entered_rx) = bounded(8);
        let (release_tx, release) = bounded(8);
        let sink = Recorder {
            log: Arc::clone(&log),
            entered,
            release,
        };
        (sink, log, entered_rx, release_tx)
    }

    #[test]
    fn a_full_mailbox_drops_the_newest_frame_and_counts_it() {
        let (sink, log, entered, release) = recorder();
        let mut worker = FrameWorker::spawn("test worker", sink).unwrap();
        assert!(worker.offer(&frame(1)));
        entered.recv().unwrap(); // the worker is busy with frame 1
        assert!(worker.offer(&frame(2))); // waits in the mailbox
        assert!(!worker.offer(&frame(3))); // dropped
        assert_eq!(worker.dropped(), 1);
        release.send(()).unwrap();
        entered.recv().unwrap();
        release.send(()).unwrap();
        worker.stop();
        let log = log.lock().unwrap();
        assert_eq!(log.delivered, [1, 2]);
        assert!(log.finished);
        assert!(!worker.offer(&frame(4)));
    }

    #[test]
    fn stopping_discards_a_waiting_frame_and_joins() {
        let (sink, log, entered, release) = recorder();
        let mut worker = FrameWorker::spawn("test worker", sink).unwrap();
        assert!(worker.offer(&frame(1)));
        entered.recv().unwrap();
        assert!(worker.offer(&frame(2)));
        // Let frame 1 finish only after stop() has been requested.
        let releaser = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            release.send(()).unwrap();
        });
        worker.stop();
        releaser.join().unwrap();
        let log = log.lock().unwrap();
        assert_eq!(log.delivered, [1]);
        assert!(log.finished);
        worker.stop();
    }

    #[test]
    fn an_idle_worker_ticks() {
        let (sink, log, _entered, _release) = recorder();
        let worker =
            FrameWorker::spawn_with_tick("test worker", sink, Duration::from_millis(5)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while log.lock().unwrap().idle < 2 {
            assert!(Instant::now() < deadline, "no two idle ticks");
            thread::sleep(Duration::from_millis(1));
        }
        drop(worker);
        let log = log.lock().unwrap();
        assert!(log.finished);
    }
}
