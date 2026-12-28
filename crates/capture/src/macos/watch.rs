//! Follows the size of a captured display or window, and notices when it is
//! gone.
//!
//! A stream keeps the size it was given: when a window grows, macOS scales
//! it down to fit. A thread therefore reads the source's size a few times a
//! second and gives the stream the new one. It also covers what the
//! stream's own end may not: a window that closed, a display that was
//! unplugged. It never reads a title.
//!
//! While the display is off nothing is concluded; a stream macOS ended then
//! is started again once the display is back (ADR-0410).

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{bounded, RecvTimeoutError, Sender};
use objc2_core_graphics::{CGDisplayIsAsleep, CGMainDisplayID};
use openrecord_application::ports::capture::CaptureError;

use super::session::{Shared, Stream};
use super::{app_windows, content, displays, Target};

/// How often a window is looked at.
const WINDOW_EVERY: Duration = Duration::from_millis(100);
/// How often a display is.
const DISPLAY_EVERY: Duration = Duration::from_millis(250);
/// Looks in a row a display may be missing before it counts as gone: two
/// seconds, as on Windows, since displays come and go while macOS arranges
/// them.
const DISPLAY_GRACE: u32 = 8;
/// Time between two tries to start an ended stream again.
const RESUME_EVERY: Duration = Duration::from_millis(500);

/// What one look found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    /// There, of this size in pixels.
    Sized((u32, u32)),
    Missing,
    /// macOS answered nothing: no conclusion.
    Unknown,
}

/// Whether the displays are off: macOS then lists none, or not all.
fn displays_off() -> bool {
    CGDisplayIsAsleep(CGMainDisplayID())
}

fn look(target: &Target) -> Look {
    if displays_off() {
        return Look::Unknown;
    }
    let displays = displays::enumerate();
    match target {
        Target::Display { .. } if displays.is_empty() => Look::Unknown,
        Target::Display { key, .. } => displays
            .iter()
            .find(|display| display.key == *key)
            .map_or(Look::Missing, |display| Look::Sized(display.pixels)),
        Target::Window { number, process_id } => app_windows::find(*number)
            .filter(|window| window.process_id == *process_id)
            .map_or(Look::Missing, |window| {
                Look::Sized(app_windows::pixel_size(window.bounds, &displays))
            }),
    }
}

/// Start a new stream of `target`, of `size`, in place of the ended one.
fn restart(target: &Target, size: (u32, u32), stream: &Stream) -> Result<(), CaptureError> {
    let number = match target {
        Target::Display { key } => displays::enumerate()
            .iter()
            .find(|display| display.key == *key)
            .map(|display| display.id)
            .ok_or(CaptureError::SourceClosed)?,
        Target::Window { number, .. } => *number,
    };
    let filter = content::filter(target, number)?;
    stream.restart(&filter, size)
}

/// What to do after a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Nothing,
    Resize((u32, u32)),
    Gone,
}

/// The last known size of the source, and for how long it is missing.
#[derive(Debug)]
struct Follow {
    size: (u32, u32),
    missing: u32,
    grace: u32,
}

impl Follow {
    fn after(&mut self, look: Look) -> Next {
        match look {
            Look::Sized(size) => {
                self.missing = 0;
                if size == self.size || size.0 == 0 || size.1 == 0 {
                    return Next::Nothing;
                }
                self.size = size;
                Next::Resize(size)
            }
            Look::Missing => {
                self.missing += 1;
                if self.missing >= self.grace {
                    Next::Gone
                } else {
                    Next::Nothing
                }
            }
            Look::Unknown => Next::Nothing,
        }
    }
}

/// A thread watching one captured source. Stopped by [`SourceWatch::stop`].
#[derive(Debug)]
pub(super) struct SourceWatch {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl SourceWatch {
    /// Watch `target`, whose frames have `size` now.
    pub(super) fn start(
        target: Target,
        size: (u32, u32),
        stream: Arc<Stream>,
        shared: Arc<Shared>,
    ) -> std::io::Result<Self> {
        let (every, grace) = match target {
            Target::Display { .. } => (DISPLAY_EVERY, DISPLAY_GRACE),
            Target::Window { .. } => (WINDOW_EVERY, 1),
        };
        let mut follow = Follow {
            size,
            missing: 0,
            grace,
        };
        let mut tried = None::<Instant>;
        let (stop, stopped) = bounded::<()>(0);
        let thread = std::thread::Builder::new()
            .name("openrecord-screen-watch".into())
            .spawn(move || loop {
                match stopped.recv_timeout(every) {
                    Err(RecvTimeoutError::Timeout) => {}
                    // Stopped: the sender was dropped.
                    Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
                }
                // Core Graphics leaves objects to the thread's pool.
                let gone = objc2::rc::autoreleasepool(|_| {
                    let seen = look(&target);
                    match follow.after(seen) {
                        Next::Gone => return true,
                        Next::Resize(size) if !shared.is_interrupted() => stream.resize(size),
                        Next::Nothing | Next::Resize(_) => {}
                    }
                    let there = matches!(seen, Look::Sized(_));
                    let waited = tried.is_none_or(|last| last.elapsed() >= RESUME_EVERY);
                    if there && waited && shared.is_interrupted() {
                        shared.resume(|| restart(&target, follow.size, &stream));
                        tried = Some(Instant::now());
                    }
                    false
                });
                if gone {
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

impl Drop for SourceWatch {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_size_is_given_once() {
        let mut follow = Follow {
            size: (800, 600),
            missing: 0,
            grace: 1,
        };
        assert_eq!(follow.after(Look::Sized((800, 600))), Next::Nothing);
        assert_eq!(
            follow.after(Look::Sized((900, 600))),
            Next::Resize((900, 600))
        );
        assert_eq!(follow.after(Look::Sized((900, 600))), Next::Nothing);
        assert_eq!(follow.after(Look::Sized((0, 600))), Next::Nothing);
        assert_eq!(follow.after(Look::Missing), Next::Gone);
    }

    #[test]
    fn a_display_may_be_missing_for_a_moment() {
        let mut follow = Follow {
            size: (800, 600),
            missing: 0,
            grace: 3,
        };
        assert_eq!(follow.after(Look::Missing), Next::Nothing);
        assert_eq!(follow.after(Look::Missing), Next::Nothing);
        assert_eq!(follow.after(Look::Unknown), Next::Nothing);
        assert_eq!(follow.after(Look::Sized((800, 600))), Next::Nothing);
        assert_eq!(follow.after(Look::Missing), Next::Nothing);
        assert_eq!(follow.after(Look::Missing), Next::Nothing);
        assert_eq!(follow.after(Look::Missing), Next::Gone);
    }
}
