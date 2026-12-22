//! The chat's pictures (TASK.md 10.2, ADR-0280): emote pictures and
//! avatars, read only once the user turned them on, kept in a bounded
//! cache, and checked before anything decodes them.
//!
//! [`ChatPictures::picture`] answers at once from the cache. A picture it
//! does not hold yet is queued, when its kind is turned on, and read by
//! at most [`MAX_FETCHING`] helper threads through the
//! [`PictureFetcher`]; each answer raises [`ChatPictures::revision`], so
//! a view that polls the revision draws the picture once it is there.
//! Helper threads start with the first queued picture and end once the
//! queue is empty: nothing runs, and nothing is read, while both kinds
//! are off, which is how the service starts.
//!
//! The cache keeps at most [`MAX_CACHED`] pictures and
//! [`MAX_CACHED_BYTES`] bytes, dropping the least recently drawn first. A
//! reference that failed is remembered (at most [`MAX_FAILED`]): one the
//! server refused or that failed the checks is not read again while the
//! service lives, and one whose server could not be reached is read
//! again after [`RETRY_AFTER`]. References are untrusted: they are never
//! logged, and only the fetcher decides which servers it reads from.

mod header;

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use openrecord_domain::chat::ImageRef;

use crate::ports::chat::{PictureFetchError, PictureFetcher};
pub use header::{ChatPicture, PictureFormat, PictureProblem, MAX_PICTURE_BYTES, MAX_PICTURE_SIDE};

/// Most pictures kept.
pub const MAX_CACHED: usize = 512;

/// Most bytes of pictures kept.
pub const MAX_CACHED_BYTES: usize = 16 * 1024 * 1024;

/// Most references remembered as failed.
pub const MAX_FAILED: usize = 1024;

/// Most pictures waiting to be read; past it, a picture is asked for
/// again at a later drawing.
pub const MAX_QUEUED: usize = 256;

/// Most pictures read at once.
pub const MAX_FETCHING: usize = 4;

/// How long a picture whose server could not be reached waits before it
/// is read again.
pub const RETRY_AFTER: Duration = Duration::from_secs(60);

/// Which pictures the user turned on. Both are off until the user turns
/// them on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct PictureSettings {
    /// Emote pictures, drawn in place of their codes.
    pub emotes: bool,
    /// Authors' avatars, drawn before their names.
    pub avatars: bool,
}

impl PictureSettings {
    fn allows(self, kind: PictureKind) -> bool {
        match kind {
            PictureKind::Emote => self.emotes,
            PictureKind::Avatar => self.avatars,
        }
    }
}

/// What a picture stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PictureKind {
    /// An emote's picture.
    Emote,
    /// An author's avatar.
    Avatar,
}

struct Cached {
    picture: Arc<ChatPicture>,
    used: u64,
}

#[derive(Default)]
struct State {
    settings: PictureSettings,
    revision: u64,
    cache: HashMap<String, Cached>,
    cached_bytes: usize,
    clock: u64,
    /// Failed references, with the time they may be read again; `None`
    /// never.
    failed: HashMap<String, Option<Instant>>,
    failed_order: VecDeque<String>,
    queue: VecDeque<(PictureKind, String)>,
    /// Queued or being read.
    pending: HashSet<String>,
    fetching: usize,
    /// Pictures read, successfully or not, since the service started.
    fetched: u64,
}

impl State {
    fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    fn keep(&mut self, reference: String, picture: ChatPicture) {
        self.clock += 1;
        self.cached_bytes += picture.bytes().len();
        let used = self.clock;
        if let Some(old) = self.cache.insert(
            reference,
            Cached {
                picture: Arc::new(picture),
                used,
            },
        ) {
            self.cached_bytes -= old.picture.bytes().len();
        }
        while self.cache.len() > MAX_CACHED || self.cached_bytes > MAX_CACHED_BYTES {
            let Some(oldest) = self
                .cache
                .iter()
                .min_by_key(|(_, cached)| cached.used)
                .map(|(reference, _)| reference.clone())
            else {
                break;
            };
            if let Some(dropped) = self.cache.remove(&oldest) {
                self.cached_bytes -= dropped.picture.bytes().len();
            }
        }
    }

    fn fail(&mut self, reference: String, retry_at: Option<Instant>) {
        if self.failed.insert(reference.clone(), retry_at).is_none() {
            self.failed_order.push_back(reference);
            while self.failed_order.len() > MAX_FAILED {
                if let Some(forgotten) = self.failed_order.pop_front() {
                    self.failed.remove(&forgotten);
                }
            }
        }
    }

    /// Whether `reference` failed and may not be read again yet; one
    /// whose wait is over is forgotten.
    fn failed(&mut self, reference: &str, now: Instant) -> bool {
        match self.failed.get(reference) {
            None => false,
            Some(None) => true,
            Some(Some(retry_at)) if now < *retry_at => true,
            Some(Some(_)) => {
                self.failed.remove(reference);
                self.failed_order.retain(|each| each != reference);
                false
            }
        }
    }
}

struct Shared {
    fetcher: Arc<dyn PictureFetcher>,
    state: Mutex<State>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The chat's pictures: the setting, the cache and the helper threads
/// that read them.
pub struct ChatPictures {
    shared: Arc<Shared>,
}

impl fmt::Debug for ChatPictures {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.shared.lock();
        f.debug_struct("ChatPictures")
            .field("settings", &state.settings)
            .field("cached", &state.cache.len())
            .field("failed", &state.failed.len())
            .finish_non_exhaustive()
    }
}

impl ChatPictures {
    /// Pictures read through `fetcher`, both kinds off.
    #[must_use]
    pub fn new(fetcher: Arc<dyn PictureFetcher>) -> Self {
        Self {
            shared: Arc::new(Shared {
                fetcher,
                state: Mutex::new(State::default()),
            }),
        }
    }

    /// Which pictures are on.
    #[must_use]
    pub fn settings(&self) -> PictureSettings {
        self.shared.lock().settings
    }

    /// Turn pictures on or off. A kind turned off is no longer drawn and
    /// its waiting pictures are not read.
    pub fn set_settings(&self, settings: PictureSettings) {
        let mut state = self.shared.lock();
        if state.settings == settings {
            return;
        }
        state.settings = settings;
        let dropped: Vec<String> = state
            .queue
            .iter()
            .filter(|(kind, _)| !settings.allows(*kind))
            .map(|(_, reference)| reference.clone())
            .collect();
        state.queue.retain(|(kind, _)| settings.allows(*kind));
        for reference in dropped {
            state.pending.remove(&reference);
        }
        state.changed();
    }

    /// Changes whenever the setting changes or a picture was read: a view
    /// that drew every picture it could at one revision has nothing new
    /// to draw until it changes.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.shared.lock().revision
    }

    /// Pictures read, successfully or not, since the service started.
    #[must_use]
    pub fn fetched(&self) -> u64 {
        self.shared.lock().fetched
    }

    /// The picture of `reference`, if its kind is on and it was read. A
    /// picture not read yet is queued, and `None` is returned until it
    /// is there; one that failed stays `None`. Never waits on the
    /// network.
    pub fn picture(&self, kind: PictureKind, reference: &ImageRef) -> Option<Arc<ChatPicture>> {
        let mut state = self.shared.lock();
        if !state.settings.allows(kind) {
            return None;
        }
        let key = reference.as_str();
        state.clock += 1;
        let now = state.clock;
        if let Some(cached) = state.cache.get_mut(key) {
            cached.used = now;
            return Some(Arc::clone(&cached.picture));
        }
        if state.failed(key, Instant::now())
            || state.pending.contains(key)
            || state.queue.len() >= MAX_QUEUED
        {
            return None;
        }
        state.queue.push_back((kind, key.to_owned()));
        state.pending.insert(key.to_owned());
        if state.fetching < MAX_FETCHING {
            state.fetching += 1;
            drop(state);
            self.spawn_helper();
        }
        None
    }

    fn spawn_helper(&self) {
        let shared = Arc::clone(&self.shared);
        let started = thread::Builder::new()
            .name("chat-pictures".to_owned())
            .spawn(move || read_queue(&shared));
        if started.is_err() {
            // No thread: give the queue back to the next drawing's ask.
            let mut state = self.shared.lock();
            state.fetching -= 1;
            let queued: Vec<(PictureKind, String)> = state.queue.drain(..).collect();
            for (_, reference) in queued {
                state.pending.remove(&reference);
            }
            tracing::warn!("no thread to read chat pictures");
        }
    }
}

impl Drop for ChatPictures {
    /// Helper threads finish the picture they read and end.
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        state.queue.clear();
    }
}

/// A helper thread: read queued pictures until the queue is empty.
fn read_queue(shared: &Shared) {
    loop {
        let reference = {
            let mut state = shared.lock();
            let Some((_, reference)) = state.queue.pop_front() else {
                state.fetching -= 1;
                return;
            };
            reference
        };
        let read = shared
            .fetcher
            .fetch(&reference, MAX_PICTURE_BYTES)
            .map(|bytes| ChatPicture::check(bytes).ok());
        let mut state = shared.lock();
        state.pending.remove(&reference);
        state.fetched += 1;
        match read {
            Ok(Some(picture)) => state.keep(reference, picture),
            Err(PictureFetchError::Network) => {
                state.fail(reference, Some(Instant::now() + RETRY_AFTER));
            }
            Ok(None) | Err(_) => state.fail(reference, None),
        }
        state.changed();
    }
}

#[cfg(test)]
mod tests;
