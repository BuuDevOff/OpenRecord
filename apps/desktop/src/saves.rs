//! The replays and screenshots being written, waited for at exit
//! (ADR-0265).
//!
//! They are saved on the interface's background threads, which nothing
//! joins: a window closed during a save would end the process in the
//! middle of the write. A replay is only in memory until its file is
//! complete, so that would lose it and leave a file cut short.
//! So would the content a delayed stream leaves unseen (ADR-0300).
//! [`counted`] counts each one in [`SavesInFlight`] while it is written,
//! and [`FinishSaves`], held until the exit, waits for them there.

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use openrecord_application::ports::preferences::ClipLength;
use openrecord_application::services::screenshot::{Screenshot, ScreenshotError};
use openrecord_ui::media::{ReplaySaver, ScreenshotTaker};
use openrecord_ui::MediaServices;

/// How many replays and screenshots are being written.
#[derive(Debug, Default)]
pub struct SavesInFlight {
    running: Mutex<usize>,
    ended: Condvar,
}

impl SavesInFlight {
    /// Count a save until the returned guard is dropped.
    fn begin(&self) -> Saving<'_> {
        *self.lock() += 1;
        Saving(self)
    }

    fn lock(&self) -> MutexGuard<'_, usize> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Count a save made on a thread of its own until what is returned is
    /// dropped.
    #[must_use]
    pub fn hold(self: &Arc<Self>) -> SaveHeld {
        *self.lock() += 1;
        SaveHeld(Arc::clone(self))
    }

    /// Wait until nothing is being saved.
    pub(crate) fn wait(&self) {
        let mut running = self.lock();
        while *running > 0 {
            running = self
                .ended
                .wait(running)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// A save counted by [`SavesInFlight::begin`].
struct Saving<'a>(&'a SavesInFlight);

impl Drop for Saving<'_> {
    fn drop(&mut self) {
        *self.0.lock() -= 1;
        self.0.ended.notify_all();
    }
}

/// A save counted by [`SavesInFlight::hold`].
#[derive(Debug)]
pub struct SaveHeld(Arc<SavesInFlight>);

impl Drop for SaveHeld {
    fn drop(&mut self) {
        drop(Saving(&self.0));
    }
}

/// Waits, when dropped, for the saves in flight. Held until the exit,
/// whose step limit bounds the wait.
#[derive(Debug)]
pub struct FinishSaves(Arc<SavesInFlight>);

impl FinishSaves {
    /// The count it waits for, for saves made elsewhere.
    #[must_use]
    pub fn in_flight(&self) -> Arc<SavesInFlight> {
        Arc::clone(&self.0)
    }
}

impl Drop for FinishSaves {
    fn drop(&mut self) {
        self.0.wait();
    }
}

/// A save counted in `saves` while it runs.
struct Counted<T: ?Sized> {
    inner: Arc<T>,
    saves: Arc<SavesInFlight>,
}

impl ReplaySaver for Counted<dyn ReplaySaver> {
    fn save(&self, length: ClipLength) -> Result<PathBuf, String> {
        let _saving = self.saves.begin();
        self.inner.save(length)
    }
}

impl ScreenshotTaker for Counted<dyn ScreenshotTaker> {
    fn take(&self) -> Result<Screenshot, ScreenshotError> {
        let _saving = self.saves.begin();
        self.inner.take()
    }
}

/// `media` with its replay and screenshot saves counted, and what waits
/// for them when dropped.
#[must_use]
pub fn counted(mut media: MediaServices) -> (MediaServices, FinishSaves) {
    let saves = Arc::new(SavesInFlight::default());
    media.replay = media.replay.map(|inner| {
        Arc::new(Counted {
            inner,
            saves: Arc::clone(&saves),
        }) as _
    });
    media.screenshot = media.screenshot.map(|inner| {
        Arc::new(Counted {
            inner,
            saves: Arc::clone(&saves),
        }) as _
    });
    (media, FinishSaves(saves))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    /// Room for a loaded machine.
    const LONG: Duration = Duration::from_secs(60);

    /// A save that takes until the test lets it go.
    struct Slow {
        started: mpsc::Sender<()>,
        release: Mutex<mpsc::Receiver<()>>,
    }

    impl Slow {
        fn write(&self) {
            self.started.send(()).unwrap();
            let _ = self.release.lock().unwrap().recv();
        }
    }

    impl ReplaySaver for Slow {
        fn save(&self, _: ClipLength) -> Result<PathBuf, String> {
            self.write();
            Ok(PathBuf::from("replay.mp4"))
        }
    }

    impl ScreenshotTaker for Slow {
        fn take(&self) -> Result<Screenshot, ScreenshotError> {
            self.write();
            Err(ScreenshotError::NoFrame)
        }
    }

    #[test]
    fn the_exit_waits_for_the_replay_and_the_screenshot_being_written() {
        type Save = Box<dyn FnOnce(MediaServices) + Send>;
        let saves: [Save; 2] = [
            Box::new(|media| {
                let saved = media.replay.unwrap().save(ClipLength::Whole);
                assert_eq!(saved, Ok(PathBuf::from("replay.mp4")));
            }),
            Box::new(|media| {
                assert!(media.screenshot.unwrap().take().is_err());
            }),
        ];
        for save in saves {
            let (started, on_start) = mpsc::channel();
            let (release, released) = mpsc::channel::<()>();
            let slow = Arc::new(Slow {
                started,
                release: Mutex::new(released),
            });
            let (media, finish) = counted(MediaServices {
                replay: Some(Arc::clone(&slow) as _),
                screenshot: Some(slow as _),
                ..MediaServices::none()
            });
            let saving = std::thread::spawn(move || save(media));
            on_start.recv_timeout(LONG).expect("the save runs");

            let (gone, exited) = mpsc::channel();
            let exit = std::thread::spawn(move || {
                drop(finish);
                gone.send(()).unwrap();
            });
            assert!(
                exited.recv_timeout(Duration::from_millis(50)).is_err(),
                "the exit went on in the middle of the write"
            );
            drop(release);
            exited.recv_timeout(LONG).expect("the exit goes on");
            saving.join().unwrap();
            exit.join().unwrap();
        }
    }

    #[test]
    fn with_nothing_being_saved_the_exit_goes_on() {
        let (media, finish) = counted(MediaServices::none());
        assert!(media.replay.is_none() && media.screenshot.is_none());
        drop(finish);
    }
}
