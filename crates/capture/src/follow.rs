//! A capture that follows whatever source it is pointed at, for games
//! (TASK.md 4.1c, ADR-0132).
//!
//! [`FollowSession`] is one long-lived session over many short ones: a
//! thread of its own asks a [`Front`] a few times a second which source
//! should be captured, opens it, and hands its frames on under the
//! session's own source id. When that source closes, or another one takes
//! its place, the next one is opened; in between, the session reports
//! `SignalLost`, then `SignalRestored`, and stays open. Only a lost device
//! ends it.
//!
//! It knows nothing of windows: the Windows adapter gives it the front
//! full-screen window, the tests a list.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{bounded, never, select, tick, Receiver, Sender};
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CapturedVideoFrame, VideoCaptureConfig,
    VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCaptureSession,
    VideoCaptureSourceDescriptor,
};
use tracing::{debug, info};

use crate::shared::{require_queue_capacity, DropNewestProducer, Lifecycle};

/// How often the source to follow is looked for.
#[cfg(target_os = "windows")]
pub(crate) const LOOK_EVERY: Duration = Duration::from_millis(500);

/// What a [`FollowSession`] follows.
pub(crate) trait Front: Send {
    /// The source to capture now. `None` keeps the one being captured
    /// while it lasts: a game left for the desktop is still the game.
    fn find(&mut self) -> Option<VideoCaptureSourceDescriptor>;

    /// Open `source` with `config`.
    fn open(
        &mut self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError>;
}

/// State shared between the session and its thread.
struct Shared {
    descriptor: VideoCaptureSourceDescriptor,
    lifecycle: Lifecycle,
    frames: DropNewestProducer<CapturedVideoFrame>,
    events: Sender<CaptureEvent>,
    signal_losses: AtomicU64,
}

impl Shared {
    /// Lifecycle events are best effort, as in every capture backend.
    fn emit(&self, event: CaptureEvent) {
        if event == CaptureEvent::SignalLost {
            self.signal_losses.fetch_add(1, Ordering::Relaxed);
        }
        let _ = self.events.try_send(event);
    }
}

/// What the thread needs, until [`VideoCaptureSession::start`] starts it.
struct Follower {
    front: Box<dyn Front>,
    config: VideoCaptureConfig,
    look_every: Duration,
}

/// A session that follows a [`Front`].
pub(crate) struct FollowSession {
    shared: Arc<Shared>,
    follower: Option<Follower>,
    /// Dropped to stop the thread.
    stop: Option<Sender<()>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl fmt::Debug for FollowSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FollowSession")
            .field("source", &self.shared.descriptor.id)
            .finish_non_exhaustive()
    }
}

/// A session named `descriptor` that follows `front`, looking for what to
/// capture every `look_every`.
pub(crate) fn follow(
    descriptor: VideoCaptureSourceDescriptor,
    config: VideoCaptureConfig,
    front: Box<dyn Front>,
    look_every: Duration,
) -> Result<VideoCaptureOpenResult, CaptureError> {
    require_queue_capacity("frame", config.frame_queue_capacity)?;
    require_queue_capacity("event", config.event_queue_capacity)?;
    let (frame_tx, frames) = bounded(config.frame_queue_capacity);
    let (event_tx, events) = bounded(config.event_queue_capacity);
    let session = FollowSession {
        shared: Arc::new(Shared {
            descriptor,
            lifecycle: Lifecycle::default(),
            frames: DropNewestProducer::new(frame_tx),
            events: event_tx,
            signal_losses: AtomicU64::new(0),
        }),
        follower: Some(Follower {
            front,
            config,
            look_every,
        }),
        stop: None,
        thread: Mutex::new(None),
    };
    Ok(VideoCaptureOpenResult {
        session: Box::new(session),
        frames,
        events,
    })
}

impl VideoCaptureSession for FollowSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        if !self.shared.lifecycle.start()? {
            return Ok(());
        }
        let Some(follower) = self.follower.take() else {
            return Err(CaptureError::SourceClosed);
        };
        let (stop, stopped) = bounded(0);
        let shared = Arc::clone(&self.shared);
        let thread = std::thread::Builder::new()
            .name("openrecord-capture-follow".into())
            .spawn(move || follower.run(&shared, &stopped))
            .map_err(|error| CaptureError::InitializationFailed(error.to_string()))?;
        self.stop = Some(stop);
        *self.thread.lock().unwrap_or_else(PoisonError::into_inner) = Some(thread);
        self.shared.emit(CaptureEvent::Started);
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        if self.shared.lifecycle.stop() {
            drop(self.stop.take());
            let thread = self
                .thread
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if let Some(thread) = thread {
                let _ = thread.join();
            }
            self.shared.frames.close();
            self.shared.emit(CaptureEvent::Stopped);
        }
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.shared.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot {
            frames_delivered: self.shared.frames.delivered(),
            frames_dropped: self.shared.frames.dropped(),
            signal_losses: self.shared.signal_losses.load(Ordering::Relaxed),
        }
    }
}

impl Drop for FollowSession {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

/// The source being captured.
struct Current {
    source: VideoCaptureSourceDescriptor,
    /// Stopped when dropped.
    opened: VideoCaptureOpenResult,
}

impl Follower {
    /// Follow until told to stop or the device is lost.
    fn run(mut self, shared: &Shared, stopped: &Receiver<()>) {
        let look = tick(self.look_every);
        let mut current: Option<Current> = None;
        // Whether a source was captured before, so its end is a loss.
        let mut lost = false;
        self.look(shared, &mut current, &mut lost);
        loop {
            let (frames, events) = current.as_ref().map_or_else(
                || (never(), never()),
                |current| (current.opened.frames.clone(), current.opened.events.clone()),
            );
            select! {
                recv(stopped) -> _ => return,
                recv(look) -> _ => self.look(shared, &mut current, &mut lost),
                recv(frames) -> frame => match frame {
                    Ok(frame) => {
                        let source = shared.descriptor.id.clone();
                        for _ in 0..frame.dropped_since_last {
                            shared.frames.record_drop();
                        }
                        shared.frames.submit(|dropped_since_last| CapturedVideoFrame {
                            source,
                            dropped_since_last,
                            ..frame
                        });
                    }
                    Err(_) => end(shared, &mut current, &mut lost),
                },
                recv(events) -> event => match event {
                    Ok(CaptureEvent::DeviceLost) => {
                        shared.emit(CaptureEvent::DeviceLost);
                        return;
                    }
                    Ok(CaptureEvent::SourceClosed) | Err(_) => {
                        end(shared, &mut current, &mut lost);
                    }
                    Ok(_) => {}
                },
            }
        }
    }

    /// Open the source to follow, unless it is the one being captured.
    fn look(&mut self, shared: &Shared, current: &mut Option<Current>, lost: &mut bool) {
        let Some(source) = self.front.find() else {
            return;
        };
        if current
            .as_ref()
            .is_some_and(|now| now.source.id == source.id)
        {
            return;
        }
        let opened = self
            .front
            .open(&source, self.config.clone())
            .and_then(|mut opened| opened.session.start().map(|()| opened));
        match opened {
            Ok(opened) => {
                // The id carries the program's name: not in the log.
                info!(source = %shared.descriptor.id, "following another source");
                *current = Some(Current { source, opened });
                if std::mem::take(lost) {
                    shared.emit(CaptureEvent::SignalRestored);
                }
            }
            // It may have closed meanwhile; the next look tries again.
            Err(error) => debug!(%error, "the source to follow could not be opened"),
        }
    }
}

/// Let go of the source that ended.
fn end(shared: &Shared, current: &mut Option<Current>, lost: &mut bool) {
    if current.take().is_some() && !std::mem::replace(lost, true) {
        shared.emit(CaptureEvent::SignalLost);
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::capture::{CaptureSourceId, VideoSourceKind};
    use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

    use super::*;

    const WAIT: Duration = Duration::from_secs(20);

    fn source(id: &str) -> VideoCaptureSourceDescriptor {
        VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new(id),
            kind: VideoSourceKind::Window,
            display_name: String::new(),
            native_resolution: None,
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        }
    }

    /// The device side of one opened source.
    struct Opened {
        id: String,
        frames: Sender<CapturedVideoFrame>,
        events: Sender<CaptureEvent>,
    }

    impl Opened {
        fn frame(&self, ticks: i64) {
            let pts = Timestamp::from_nanos(ticks);
            self.frames
                .send(CapturedVideoFrame {
                    frame: VideoFrame::Cpu {
                        format: PixelFormat::Bgra8,
                        width: 1,
                        height: 1,
                        stride: 4,
                        data: Arc::from(vec![0_u8; 4]),
                        color_space: ColorSpace::SRGB,
                        pts,
                    },
                    source: CaptureSourceId::new(&self.id),
                    capture_pts: pts,
                    dropped_since_last: 0,
                })
                .unwrap();
        }
    }

    #[derive(Debug)]
    struct Quiet(VideoCaptureSourceDescriptor);

    impl VideoCaptureSession for Quiet {
        fn start(&mut self) -> Result<(), CaptureError> {
            Ok(())
        }
        fn stop(&mut self) -> Result<(), CaptureError> {
            Ok(())
        }
        fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
            &self.0
        }
        fn metrics(&self) -> VideoCaptureMetricsSnapshot {
            VideoCaptureMetricsSnapshot::default()
        }
    }

    /// Follows the id in `now`, telling the test of every source opened.
    struct Scripted {
        now: Arc<Mutex<Option<&'static str>>>,
        opened: Sender<Opened>,
    }

    impl Front for Scripted {
        fn find(&mut self) -> Option<VideoCaptureSourceDescriptor> {
            self.now.lock().unwrap().map(source)
        }

        fn open(
            &mut self,
            source: &VideoCaptureSourceDescriptor,
            _: VideoCaptureConfig,
        ) -> Result<VideoCaptureOpenResult, CaptureError> {
            let (frame_tx, frames) = bounded(4);
            let (event_tx, events) = bounded(4);
            self.opened
                .send(Opened {
                    id: source.id.as_str().to_owned(),
                    frames: frame_tx,
                    events: event_tx,
                })
                .unwrap();
            Ok(VideoCaptureOpenResult {
                session: Box::new(Quiet(source.clone())),
                frames,
                events,
            })
        }
    }

    struct Rig {
        now: Arc<Mutex<Option<&'static str>>>,
        opened: Receiver<Opened>,
        capture: VideoCaptureOpenResult,
    }

    impl Rig {
        fn start(first: Option<&'static str>) -> Self {
            let now = Arc::new(Mutex::new(first));
            let (opened_tx, opened) = bounded(4);
            let front = Scripted {
                now: Arc::clone(&now),
                opened: opened_tx,
            };
            let mut capture = follow(
                source("game"),
                VideoCaptureConfig::default(),
                Box::new(front),
                Duration::from_millis(5),
            )
            .unwrap();
            capture.session.start().unwrap();
            Self {
                now,
                opened,
                capture,
            }
        }

        fn show(&self, id: Option<&'static str>) {
            *self.now.lock().unwrap() = id;
        }

        fn next_opened(&self) -> Opened {
            self.opened.recv_timeout(WAIT).expect("a source opened")
        }

        fn event(&self) -> CaptureEvent {
            self.capture.events.recv_timeout(WAIT).expect("an event")
        }
    }

    #[test]
    fn the_session_waits_for_a_source_then_hands_its_frames_on_as_its_own() {
        let rig = Rig::start(None);
        assert_eq!(rig.event(), CaptureEvent::Started);
        assert!(rig.opened.is_empty(), "nothing to open yet");
        rig.show(Some("a"));
        let a = rig.next_opened();
        a.frame(7);
        let frame = rig.capture.frames.recv_timeout(WAIT).unwrap();
        assert_eq!(frame.source.as_str(), "game");
        assert_eq!(frame.capture_pts, Timestamp::from_nanos(7));
        // The same source is not opened twice, nor let go of when nothing
        // is in front any more.
        rig.show(None);
        a.frame(8);
        assert!(rig.capture.frames.recv_timeout(WAIT).is_ok());
        assert!(rig.opened.is_empty());
        assert!(rig.capture.events.is_empty(), "the first source is no loss");
    }

    #[test]
    fn a_source_that_closes_is_a_loss_until_another_takes_its_place() {
        let rig = Rig::start(Some("a"));
        assert_eq!(rig.event(), CaptureEvent::Started);
        let a = rig.next_opened();
        rig.show(None);
        a.events.send(CaptureEvent::SourceClosed).unwrap();
        assert_eq!(rig.event(), CaptureEvent::SignalLost);
        rig.show(Some("b"));
        let b = rig.next_opened();
        assert_eq!(b.id, "b");
        assert_eq!(rig.event(), CaptureEvent::SignalRestored);
        b.frame(1);
        assert!(rig.capture.frames.recv_timeout(WAIT).is_ok());
        // Another one in front replaces it, with no loss in between.
        rig.show(Some("c"));
        let c = rig.next_opened();
        assert_eq!(c.id, "c");
        c.frame(2);
        assert!(rig.capture.frames.recv_timeout(WAIT).is_ok());
        assert!(b.frames.send(frame_of_nothing()).is_err(), "b was let go");
        assert!(rig.capture.events.is_empty());
        assert_eq!(rig.capture.session.metrics().signal_losses, 1);
    }

    fn frame_of_nothing() -> CapturedVideoFrame {
        let (frames, taken) = bounded(1);
        let (events, _) = bounded(1);
        Opened {
            id: String::new(),
            frames,
            events,
        }
        .frame(0);
        taken.recv().unwrap()
    }

    #[test]
    fn a_lost_device_ends_the_session_and_stopping_joins_its_thread() {
        let mut rig = Rig::start(Some("a"));
        assert_eq!(rig.event(), CaptureEvent::Started);
        let a = rig.next_opened();
        a.events.send(CaptureEvent::DeviceLost).unwrap();
        assert_eq!(rig.event(), CaptureEvent::DeviceLost);
        rig.capture.session.stop().unwrap();
        assert_eq!(rig.event(), CaptureEvent::Stopped);
        assert!(rig.capture.frames.recv().is_err(), "the stream is closed");
        assert!(rig.capture.session.start().is_err());
    }
}
