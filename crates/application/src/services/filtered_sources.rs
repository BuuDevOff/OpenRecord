//! The pictures of sources filtered by plugins (ADR-0451), one for each
//! source and chain of plugins, shared by every view that shows it: the
//! previews, the program recorded and streamed, and the virtual camera.
//!
//! A view offers the picture it has at each of its rounds
//! ([`FilterView::show`]) and is given the last filtered one. It never
//! waits: a thread of the source's own copies the picture, reads it back
//! first when it is on the graphics card, hands it to the plugins and takes
//! their answer. It has one picture at a time. What comes meanwhile is not
//! kept: the next one it takes is the newest there is then.
//!
//! One view leads: its pictures are the ones filtered, and the others show
//! the same. A view on air leads before one that is not, and another takes
//! over once the leader has not come for [`LEAD_LOST`].
//!
//! When no filtered picture came for [`LATE_AFTER`] the source is shown as
//! it is, until one comes; at once when none of the plugins runs. A picture
//! that does not change is filtered once.
//!
//! The thread starts with the first picture and ends [`KEPT_FOR`] after the
//! last view asked. Without a plugin filter in the scenes nothing here runs.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use openrecord_domain::ids::SourceId;
use openrecord_domain::plugin::PluginId;
use openrecord_media_core::{GpuTextureHandle, VideoFrame};
use tracing::warn;

use self::pixels::{to_filter, to_frame};
use crate::ports::plugin_filters::{
    CardPictures, CardReader, FilterStanding, PluginFilters, SourceFilterOffers,
};
use crate::ports::plugin_sounds::PluginSoundSource;

mod pixels;
#[cfg(test)]
mod tests;

/// How long the last filtered picture stays while the next one is awaited.
/// Shorter, a filter slower than a frame would make the source flicker
/// between both; longer, a stuck one would freeze it.
pub const LATE_AFTER: Duration = Duration::from_millis(500);

/// How long a view leads after its last round.
const LEAD_LOST: Duration = Duration::from_millis(500);

/// How long a source nobody shows keeps its thread and its last picture: a
/// scene shown again at once finds it.
const KEPT_FOR: Duration = Duration::from_secs(10);

/// How long what reads the graphics card is kept without a picture to read.
const READER_KEPT_FOR: Duration = Duration::from_secs(2);

/// How long the thread waits for one plugin. A plugin that is stuck is
/// stopped by its host before.
const PATIENCE: Duration = Duration::from_millis(2500);

/// How long after a picture was refused before another is tried.
const RETRY_AFTER: Duration = Duration::from_millis(250);

/// A source filtered, and by what.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct FilteredKey {
    /// The collection the source is of, by the scene service's `opened()`.
    pub opened: u64,
    pub source: SourceId,
    /// The plugins, in order; never empty.
    pub plugins: Vec<PluginId>,
}

/// The filtered pictures of the app.
#[derive(Clone)]
pub struct FilteredSources {
    shared: Arc<Shared>,
}

impl fmt::Debug for FilteredSources {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FilteredSources").finish_non_exhaustive()
    }
}

struct Shared {
    plugins: Arc<dyn PluginFilters>,
    card: Option<Arc<dyn CardPictures>>,
    slots: Mutex<HashMap<FilteredKey, Arc<Slot>>>,
    views: AtomicU64,
    places: AtomicU32,
    began: Instant,
    kept_for: Duration,
}

/// One source filtered by one chain.
struct Slot {
    key: FilteredKey,
    /// The number each plugin knows the source by.
    places: Vec<u32>,
    state: Mutex<State>,
    work: Condvar,
}

#[derive(Default)]
struct State {
    leader: Option<Leader>,
    /// The process of each plugin, as last seen.
    runs: Vec<Option<u64>>,
    /// Grows when what is on its way is not wanted any more.
    round: u64,
    /// The last picture taken to be filtered.
    taken: Option<Identity>,
    /// What the thread has to do.
    job: Job,
    /// Whether the thread runs.
    working: bool,
    /// Since when a filtered picture is awaited.
    awaited: Option<Instant>,
    /// Not before.
    retry_at: Option<Instant>,
    /// The last filtered picture.
    filtered: Option<VideoFrame>,
    late: bool,
    unreadable: bool,
    /// When a view last asked.
    asked: Option<Instant>,
}

#[derive(Default)]
enum Job {
    /// Nothing: it can be given a picture.
    #[default]
    None,
    /// To filter this picture.
    Given(VideoFrame),
    /// The picture it took is on its way.
    Taken,
}

#[derive(Clone, Copy)]
struct Leader {
    view: u64,
    on_air: bool,
    seen: Instant,
}

/// Which picture it was, without keeping it: a texture goes back to its
/// pool. The address is not used again while this is held.
enum Identity {
    Memory(Weak<[u8]>),
    Card(Weak<dyn std::any::Any + Send + Sync>),
}

impl Identity {
    fn of(frame: &VideoFrame) -> Self {
        match frame {
            VideoFrame::Cpu { data, .. } => Self::Memory(Arc::downgrade(data)),
            VideoFrame::Gpu {
                handle: GpuTextureHandle { resource, .. },
                ..
            } => Self::Card(Arc::downgrade(resource)),
        }
    }

    fn is(&self, frame: &VideoFrame) -> bool {
        match (self, frame) {
            (Self::Memory(held), VideoFrame::Cpu { data, .. }) => {
                std::ptr::addr_eq(held.as_ptr(), Arc::as_ptr(data))
            }
            (Self::Card(held), VideoFrame::Gpu { handle, .. }) => {
                std::ptr::addr_eq(held.as_ptr(), Arc::as_ptr(&handle.resource))
            }
            _ => false,
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl FilteredSources {
    /// Pictures filtered by `plugins`; those on the graphics card are read
    /// by `card`, and shown as they are without it.
    #[must_use]
    pub fn new(plugins: Arc<dyn PluginFilters>, card: Option<Arc<dyn CardPictures>>) -> Self {
        Self::keeping(KEPT_FOR, plugins, card)
    }

    fn keeping(
        kept_for: Duration,
        plugins: Arc<dyn PluginFilters>,
        card: Option<Arc<dyn CardPictures>>,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                plugins,
                card,
                slots: Mutex::default(),
                views: AtomicU64::new(0),
                places: AtomicU32::new(0),
                began: Instant::now(),
                kept_for,
            }),
        }
    }

    /// A view that shows them, `on_air` or not.
    pub(crate) fn view(&self, on_air: bool) -> FilterView {
        FilterView {
            shared: Arc::clone(&self.shared),
            id: self.shared.views.fetch_add(1, Ordering::Relaxed),
            on_air,
        }
    }
}

impl SourceFilterOffers for FilteredSources {
    fn filters(&self) -> Vec<PluginSoundSource> {
        self.shared.plugins.filters()
    }

    fn standing(&self, source: SourceId, plugin: &PluginId) -> Option<FilterStanding> {
        self.shared.plugins.filtering(plugin)?;
        let slots: Vec<Arc<Slot>> = lock(&self.shared.slots)
            .values()
            .filter(|slot| slot.key.source == source && slot.key.plugins.contains(plugin))
            .map(Arc::clone)
            .collect();
        let newest = |slot: Arc<Slot>| {
            let state = lock(&slot.state);
            Some((slot.key.opened, state.asked?, state.standing()))
        };
        let shown = slots.into_iter().filter_map(newest);
        let (_, asked, standing) = shown.max_by_key(|(opened, asked, _)| (*opened, *asked))?;
        (asked.elapsed() < LEAD_LOST).then_some(standing)
    }
}

/// One view of the scenes, as the filtered pictures know it.
pub(crate) struct FilterView {
    shared: Arc<Shared>,
    id: u64,
    on_air: bool,
}

impl FilterView {
    /// Whether a plugin of `key` runs: a filtered picture may come.
    pub(crate) fn runs(&self, key: &FilteredKey) -> bool {
        let plugins = &self.shared.plugins;
        key.plugins.iter().any(|id| plugins.filtering(id).is_some())
    }

    /// The source of `key` filtered, `frame` being its picture now; `None`
    /// when it is to be shown as it is. Asked at each round of the view:
    /// never waits for a plugin nor for the graphics card.
    pub(crate) fn show(&self, key: &FilteredKey, frame: &VideoFrame) -> Option<VideoFrame> {
        let plugins = &self.shared.plugins;
        let runs: Vec<_> = key.plugins.iter().map(|id| plugins.filtering(id)).collect();
        let slot = self.shared.slot(key, runs.iter().any(Option::is_some))?;
        let now = Instant::now();
        let mut state = lock(&slot.state);
        if state.runs != runs {
            state.taken = None;
            state.retry_at = None;
            state.runs = runs;
            if state.runs.iter().all(Option::is_none) {
                state.round += 1;
                state.filtered = None;
                state.awaited = None;
                state.late = false;
                state.unreadable = false;
            }
        }
        if state.runs.iter().all(Option::is_none) {
            // Not asked for: the thread of a plugin that stopped ends, and
            // its slot goes, while the source is still shown.
            return None;
        }
        state.asked = Some(now);
        let leads = self.leads(&mut state, now);
        if leads && state.takes(frame, now) {
            state.taken = Some(Identity::of(frame));
            state.job = Job::Given(frame.clone());
            state.awaited.get_or_insert(now);
            if !state.working {
                state.working = Worker::start(&self.shared, &slot);
                if !state.working {
                    state.refuse(now);
                }
            }
            slot.work.notify_one();
        }
        if state.is_late(now) {
            if !state.late {
                state.late = true;
                let runs = key.plugins.iter().zip(&state.runs);
                for (plugin, _) in runs.filter(|(_, run)| run.is_some()) {
                    plugins.count_late_filter(plugin);
                }
            }
            return None;
        }
        state.filtered.clone()
    }

    /// Whether this view's pictures are the ones filtered.
    fn leads(&self, state: &mut State, now: Instant) -> bool {
        let another = state.leader.is_some_and(|leader| {
            leader.view != self.id
                && (leader.on_air || !self.on_air)
                && now.saturating_duration_since(leader.seen) < LEAD_LOST
        });
        if !another {
            state.leader = Some(Leader {
                view: self.id,
                on_air: self.on_air,
                seen: now,
            });
        }
        !another
    }
}

impl Shared {
    /// The slot of `key`, made when it is missing and `wanted`.
    fn slot(&self, key: &FilteredKey, wanted: bool) -> Option<Arc<Slot>> {
        let mut slots = lock(&self.slots);
        if let Some(slot) = slots.get(key) {
            return Some(Arc::clone(slot));
        }
        if !wanted {
            return None;
        }
        let number = |_: &PluginId| self.places.fetch_add(1, Ordering::Relaxed);
        let slot = Arc::new(Slot {
            key: key.clone(),
            places: key.plugins.iter().map(number).collect(),
            state: Mutex::default(),
            work: Condvar::new(),
        });
        slots.insert(key.clone(), Arc::clone(&slot));
        Some(slot)
    }
}

impl State {
    /// Whether `frame` is one to filter, and the thread is free for it.
    fn takes(&self, frame: &VideoFrame, now: Instant) -> bool {
        matches!(self.job, Job::None)
            && self.retry_at.is_none_or(|at| now >= at)
            && !self.taken.as_ref().is_some_and(|taken| taken.is(frame))
    }

    fn is_late(&self, now: Instant) -> bool {
        let since = |at: Instant| now.saturating_duration_since(at);
        self.awaited.is_some_and(|at| since(at) >= LATE_AFTER)
    }

    fn standing(&self) -> FilterStanding {
        if self.unreadable {
            FilterStanding::Unreadable
        } else if self.is_late(Instant::now()) {
            FilterStanding::Late
        } else {
            FilterStanding::Filtering
        }
    }

    /// No filtered picture came of the one taken: try again in a while.
    fn refuse(&mut self, now: Instant) {
        self.job = Job::None;
        self.taken = None;
        self.retry_at = Some(now + RETRY_AFTER);
    }
}

/// What became of a picture.
enum Outcome {
    Filtered(VideoFrame),
    /// It is on the graphics card and cannot be read.
    Unreadable,
    Refused,
}

/// The thread of one slot.
struct Worker {
    shared: Arc<Shared>,
    slot: Arc<Slot>,
    /// Made for the first picture on the graphics card.
    reader: Option<Box<dyn CardReader>>,
}

impl Worker {
    /// Start the thread of `slot`; `false` when there is none.
    fn start(shared: &Arc<Shared>, slot: &Arc<Slot>) -> bool {
        let (shared, slot) = (Arc::clone(shared), Arc::clone(slot));
        let started = std::thread::Builder::new()
            .name("plugin-filter".into())
            .spawn(move || {
                let reader = None;
                Self {
                    shared,
                    slot,
                    reader,
                }
                .run();
            });
        if let Err(error) = &started {
            warn!(%error, "a source is not filtered: no thread");
        }
        started.is_ok()
    }

    fn run(mut self) {
        while let Some((frame, runs, round)) = self.next() {
            let outcome = self.filter(frame, &runs);
            let mut state = lock(&self.slot.state);
            state.job = Job::None;
            if state.round != round {
                continue;
            }
            state.unreadable = matches!(outcome, Outcome::Unreadable);
            match outcome {
                Outcome::Filtered(frame) => {
                    state.filtered = Some(frame);
                    state.awaited = None;
                    state.late = false;
                }
                Outcome::Unreadable => {
                    state.filtered = None;
                    state.awaited = None;
                    state.retry_at = Some(Instant::now() + RETRY_AFTER);
                }
                Outcome::Refused => state.refuse(Instant::now()),
            }
        }
        for (plugin, place) in self.slot.key.plugins.iter().zip(&self.slot.places) {
            self.shared.plugins.end_filter(plugin, *place);
        }
    }

    /// The next picture to filter, with the processes there were; `None`
    /// once nobody asked for a while.
    fn next(&mut self) -> Option<(VideoFrame, Vec<Option<u64>>, u64)> {
        let mut state = lock(&self.slot.state);
        loop {
            if let Job::Given(frame) = &state.job {
                let next = (frame.clone(), state.runs.clone(), state.round);
                state.job = Job::Taken;
                return Some(next);
            }
            let kept_for = self.shared.kept_for;
            let idle = state.asked.map_or(kept_for, |at| at.elapsed());
            let left = kept_for.saturating_sub(idle);
            if left.is_zero() {
                drop(state);
                if self.leave() {
                    return None;
                }
                state = lock(&self.slot.state);
                continue;
            }
            let wait = if self.reader.is_some() {
                left.min(READER_KEPT_FOR)
            } else {
                left
            };
            let waited = self.slot.work.wait_timeout(state, wait);
            let (after, timeout) = waited.unwrap_or_else(PoisonError::into_inner);
            state = after;
            if timeout.timed_out() && matches!(state.job, Job::None) {
                // It holds a device and memory: made again when needed.
                self.reader = None;
            }
        }
    }

    /// Forget the slot, unless a view asked meanwhile. The slots are held
    /// first, as a view does: none finds one that is going.
    fn leave(&self) -> bool {
        let mut slots = lock(&self.shared.slots);
        let mut state = lock(&self.slot.state);
        let kept_for = self.shared.kept_for;
        let asked = state.asked.is_some_and(|at| at.elapsed() < kept_for);
        if asked || !matches!(state.job, Job::None) {
            return false;
        }
        slots.remove(&self.slot.key);
        // A view that found it just before starts it again.
        *state = State::default();
        true
    }

    /// `frame` through every plugin that runs.
    fn filter(&mut self, frame: VideoFrame, runs: &[Option<u64>]) -> Outcome {
        let frame = match frame {
            VideoFrame::Cpu { .. } => frame,
            VideoFrame::Gpu { .. } => {
                let read = self.read(&frame);
                // The texture goes back to its pool before the plugins work.
                drop(frame);
                let Some(read) = read else {
                    return Outcome::Unreadable;
                };
                read
            }
        };
        let Some(mut picture) = to_filter(&frame) else {
            return Outcome::Unreadable;
        };
        let (color_space, pts) = match &frame {
            VideoFrame::Cpu {
                color_space, pts, ..
            }
            | VideoFrame::Gpu {
                color_space, pts, ..
            } => (*color_space, *pts),
        };
        // Not kept while the plugins work.
        drop(frame);
        let chain = self.slot.key.plugins.iter().zip(&self.slot.places);
        for ((plugin, place), _) in chain.zip(runs).filter(|(_, run)| run.is_some()) {
            let time = self.shared.began.elapsed();
            let plugins = &self.shared.plugins;
            match plugins.filter(plugin, *place, picture, time, PATIENCE) {
                Ok(filtered) => picture = filtered,
                Err(_) => return Outcome::Refused,
            }
        }
        Outcome::Filtered(to_frame(picture, color_space, pts))
    }

    fn read(&mut self, frame: &VideoFrame) -> Option<VideoFrame> {
        if self.reader.is_none() {
            self.reader = Some(self.shared.card.as_ref()?.reader());
        }
        self.reader.as_mut()?.read(frame)
    }
}
