//! Draws a widget's frames off the preview and canvas threads: one helper
//! thread per widget, one drawing at a time (ADR-0305).
//!
//! The thread starts with the first drawing and waits for the next one
//! between two, so an animated widget starts no thread per frame. It ends
//! with the [`Drawer`]; a drawing in flight then ends unread.

use crossbeam_channel::{Receiver, Sender, TryRecvError};
use openrecord_media_core::VideoFrame;
use tracing::warn;

/// A drawing: the frame, or why there is none, for the user.
type Drawing = Result<VideoFrame, String>;

/// The work of one drawing.
type Job = Box<dyn FnOnce() -> Drawing + Send>;

/// A widget's helper thread.
pub(super) struct Drawer {
    /// The thread's name.
    name: &'static str,
    /// Said when the thread could not start or stopped.
    failure: &'static str,
    worker: Option<(Sender<Job>, Receiver<Drawing>)>,
    /// Whether a drawing is in flight.
    busy: bool,
}

impl Drawer {
    /// A drawer whose thread, once started, is called `name`; `failure` is
    /// what the user is told when it cannot draw at all.
    pub(super) const fn new(name: &'static str, failure: &'static str) -> Self {
        Self {
            name,
            failure,
            worker: None,
            busy: false,
        }
    }

    /// Whether a drawing asked for has not been taken yet.
    pub(super) const fn busy(&self) -> bool {
        self.busy
    }

    /// Have `job` drawn on the helper thread. Call it only while
    /// [`Drawer::busy`] is false.
    ///
    /// # Errors
    ///
    /// The thread could not be started.
    pub(super) fn draw(
        &mut self,
        job: impl FnOnce() -> Drawing + Send + 'static,
    ) -> Result<(), String> {
        let (jobs, _) = match &mut self.worker {
            Some(worker) => worker,
            none => none.insert(start(self.name).map_err(|error| {
                warn!(%error, thread = self.name, "could not start a widget helper thread");
                self.failure.to_owned()
            })?),
        };
        // The thread takes a job only after the one before: there is room.
        // One that stopped is found out by `take`.
        let _ = jobs.try_send(Box::new(job));
        self.busy = true;
        Ok(())
    }

    /// The drawing that finished since the last call, if one did.
    pub(super) fn take(&mut self) -> Option<Drawing> {
        if !self.busy {
            return None;
        }
        let (_, drawings) = self.worker.as_ref()?;
        match drawings.try_recv() {
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                // The next drawing starts another thread.
                self.worker = None;
                self.busy = false;
                Some(Err(self.failure.to_owned()))
            }
            Ok(drawing) => {
                self.busy = false;
                Some(drawing)
            }
        }
    }
}

fn start(name: &str) -> std::io::Result<(Sender<Job>, Receiver<Drawing>)> {
    let (jobs, todo) = crossbeam_channel::bounded::<Job>(1);
    let (done, drawings) = crossbeam_channel::bounded(1);
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            for job in todo {
                if done.send(job()).is_err() {
                    return;
                }
            }
        })?;
    Ok((jobs, drawings))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn taken(drawer: &mut Drawer) -> Drawing {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(drawing) = drawer.take() {
                return drawing;
            }
            assert!(Instant::now() < deadline, "a drawing arrived");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn drawings_are_made_one_after_the_other_on_one_thread() {
        let mut drawer = Drawer::new("openrecord-test-drawer", "No drawing.");
        assert!(!drawer.busy());
        assert_eq!(drawer.take().map(|drawing| drawing.is_err()), None);
        let mut threads = Vec::new();
        for _ in 0..3 {
            let (tell, told) = crossbeam_channel::bounded(1);
            drawer
                .draw(move || {
                    let _ = tell.send(std::thread::current().id());
                    Err("drawn".to_owned())
                })
                .unwrap();
            assert!(drawer.busy());
            assert_eq!(taken(&mut drawer).err().as_deref(), Some("drawn"));
            assert!(!drawer.busy());
            threads.push(told.recv().unwrap());
        }
        assert!(threads.iter().all(|&thread| thread == threads[0]));
        assert_ne!(threads[0], std::thread::current().id());
    }

    #[test]
    fn a_drawing_that_panics_is_told_and_the_next_one_is_drawn() {
        let mut drawer = Drawer::new("openrecord-test-drawer", "No drawing.");
        drawer.draw(|| panic!("a font went wrong")).unwrap();
        assert_eq!(taken(&mut drawer).err().as_deref(), Some("No drawing."));
        drawer.draw(|| Err("drawn".to_owned())).unwrap();
        assert_eq!(taken(&mut drawer).err().as_deref(), Some("drawn"));
    }
}
