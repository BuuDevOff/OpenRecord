//! Images shown by several views at once, decoded once (ADR-0432).
//!
//! The preview, the canvases and the virtual camera each have their own
//! inputs, and each asks for the images of its scene. A picture is kept
//! here while one of them shows it, for the others: [`VideoFrame`] shares
//! its pixels, which nobody writes. A thread looks from time to time for
//! the ones nobody shows any more, and ends with the last of them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use openrecord_media_core::VideoFrame;
use tracing::warn;

/// How long a picture may stay after the last view that showed it.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// A file as it was when it was decoded: written again, it is another one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Key {
    path: PathBuf,
    length: u64,
    modified: SystemTime,
}

impl Key {
    /// The key of the file at `path`, `None` where the system does not say
    /// enough of it.
    pub(super) fn of(path: &Path) -> Option<Self> {
        let file = std::fs::metadata(path).ok()?;
        Some(Self {
            path: path.to_owned(),
            length: file.len(),
            modified: file.modified().ok()?,
        })
    }
}

/// A picture, or the room one being decoded will take: who asks for it
/// meanwhile waits for the lock.
type Slot = Arc<Mutex<Option<VideoFrame>>>;

/// The pictures shown now.
#[derive(Debug, Default)]
pub(super) struct Shown {
    slots: Mutex<HashMap<Key, Slot>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether nothing but this frame holds its pixels.
fn is_alone(frame: &VideoFrame) -> bool {
    match frame {
        VideoFrame::Cpu { data, .. } => Arc::strong_count(data) == 1,
        VideoFrame::Gpu { .. } => false,
    }
}

impl Shown {
    /// The picture of `key`, decoded by `decode` unless it is shown
    /// already. A refusal is not kept: the next one to ask tries again.
    pub(super) fn get(
        &'static self,
        key: Key,
        decode: impl FnOnce() -> Result<VideoFrame, String>,
    ) -> Result<VideoFrame, String> {
        let slot = {
            let mut slots = lock(&self.slots);
            if slots.is_empty() {
                self.watch(LOOK_EVERY);
            }
            Arc::clone(slots.entry(key).or_default())
        };
        let mut shown = lock(&slot);
        if let Some(frame) = &*shown {
            return Ok(frame.clone());
        }
        let frame = decode()?;
        *shown = Some(frame.clone());
        Ok(frame)
    }

    /// Forget the pictures nobody shows; `true` once none is left.
    fn sweep(&self) -> bool {
        let mut slots = lock(&self.slots);
        slots.retain(|_, slot| {
            // Someone else has the slot: it is asked for now.
            let Some(shown) = Arc::get_mut(slot) else {
                return true;
            };
            let shown = shown.get_mut().unwrap_or_else(PoisonError::into_inner);
            shown.as_ref().is_some_and(|frame| !is_alone(frame))
        });
        slots.is_empty()
    }

    /// Sweep on a thread, until nothing is left. Called with the table
    /// locked and empty, about to take a picture.
    fn watch(&'static self, every: Duration) {
        let started = std::thread::Builder::new()
            .name("openrecord-shown-images".to_owned())
            .spawn(move || loop {
                std::thread::sleep(every);
                if self.sweep() {
                    return;
                }
            });
        if let Err(error) = started {
            // The pictures stay until the next thread that starts.
            warn!(%error, "could not start watching the images shown");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp};

    use super::*;

    fn key(name: &str) -> Key {
        Key {
            path: name.into(),
            length: 1,
            modified: SystemTime::UNIX_EPOCH,
        }
    }

    fn picture() -> VideoFrame {
        VideoFrame::Cpu {
            format: PixelFormat::Rgba8,
            width: 1,
            height: 1,
            stride: 4,
            data: Arc::from([1, 2, 3, 4]),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        }
    }

    fn pixels(frame: &VideoFrame) -> *const u8 {
        match frame {
            VideoFrame::Cpu { data, .. } => data.as_ptr(),
            VideoFrame::Gpu { .. } => panic!("in memory"),
        }
    }

    fn shown() -> &'static Shown {
        Box::leak(Box::default())
    }

    #[test]
    fn views_that_ask_together_share_one_decode() {
        let shown = shown();
        let decoded = AtomicU32::new(0);
        let views: Vec<VideoFrame> = std::thread::scope(|scope| {
            let ask = || {
                shown.get(key("a"), || {
                    decoded.fetch_add(1, Ordering::Relaxed);
                    std::thread::sleep(Duration::from_millis(20));
                    Ok(picture())
                })
            };
            let views: Vec<_> = (0..4).map(|_| scope.spawn(ask)).collect();
            views
                .into_iter()
                .map(|view| view.join().unwrap().unwrap())
                .collect()
        });
        assert_eq!(decoded.load(Ordering::Relaxed), 1);
        assert!(views.iter().all(|view| pixels(view) == pixels(&views[0])));
        // A file written again is another one.
        let again = Key {
            length: 2,
            ..key("a")
        };
        let other = shown.get(again, || Ok(picture())).unwrap();
        assert_ne!(pixels(&other), pixels(&views[0]));
    }

    #[test]
    fn a_picture_goes_after_the_last_view_that_shows_it() {
        let shown = shown();
        let first = shown.get(key("a"), || Ok(picture())).unwrap();
        let second = shown.get(key("a"), || panic!("shown already")).unwrap();
        drop(first);
        assert!(!shown.sweep(), "a view still shows it");
        drop(second);
        assert!(shown.sweep());
    }

    #[test]
    fn a_refusal_is_not_kept() {
        let shown = shown();
        let refused = shown.get(key("a"), || Err("Damaged.".into()));
        assert_eq!(refused.unwrap_err(), "Damaged.");
        assert!(shown.get(key("a"), || Ok(picture())).is_ok());
    }
}
