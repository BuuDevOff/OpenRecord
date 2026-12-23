//! The pages browser sources draw, shared by everything that draws a
//! scene (ADR-0313).
//!
//! The preview, the studio's Program view, the recorded program, each
//! canvas and the virtual camera keep their own scene inputs, but a page
//! is one process: the inputs subscribe to [`BrowserPages`], which opens
//! each page once, while something shows it, and closes it with its last
//! subscriber. Nothing runs before a subscription.
//!
//! The switch turns every page off at once: the open ones are closed, and
//! their sources say so until it is on again.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use openrecord_domain::source::BrowserSource;
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};
use tracing::warn;

use crate::ports::browser_page::{
    BrowserPageControl, BrowserPageEngine, BrowserPageSession, BrowserSwitchStore, PagePicture,
    PageProblem, PageRequest,
};

/// A page kept open by its subscribers.
///
/// The session sits behind a lock so that the switch can close it while
/// subscribers still hold the page.
#[derive(Debug)]
struct Page {
    request: PageRequest,
    session: Mutex<Option<Box<dyn BrowserPageSession>>>,
    /// Grows each time the switch closes or opens the page.
    round: Mutex<u64>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug)]
struct State {
    on: bool,
    /// The last choice made with the switch, the one to keep.
    chosen: bool,
    pages: HashMap<PageRequest, Weak<Page>>,
}

/// The open pages. See the module documentation.
#[derive(Debug)]
pub struct BrowserPages {
    /// `None` where this build has no engine.
    engine: Option<Arc<dyn BrowserPageEngine>>,
    /// Where the switch is kept; without it, it holds until the app
    /// closes.
    store: Option<Arc<dyn BrowserSwitchStore>>,
    /// Held while the switch is saved: of two choices in a row on a slow
    /// disk, the last one is kept.
    saving: Mutex<()>,
    state: Mutex<State>,
}

impl BrowserPages {
    /// Pages opened by `engine`, turned on. Opens nothing.
    #[must_use]
    pub fn new(engine: Option<Arc<dyn BrowserPageEngine>>) -> Self {
        Self {
            engine,
            store: None,
            saving: Mutex::new(()),
            state: Mutex::new(State {
                on: true,
                chosen: true,
                pages: HashMap::new(),
            }),
        }
    }

    /// The same pages, on or off as `store` says, which keeps the switch
    /// from now on.
    #[must_use]
    pub fn with_switch(mut self, store: Arc<dyn BrowserSwitchStore>) -> Self {
        lock(&self.state).on = store.load();
        self.store = Some(store);
        self
    }

    /// The same pages, off for this run without a word to the store: a
    /// safe start.
    #[must_use]
    pub fn turned_off(self) -> Self {
        lock(&self.state).on = false;
        self
    }

    /// How many pages are open now.
    #[must_use]
    pub fn open_pages(&self) -> usize {
        lock(&self.state)
            .pages
            .values()
            .filter_map(Weak::upgrade)
            .filter(|page| lock(&page.session).is_some())
            .count()
    }

    /// Follow the page of `source`: the one already open, or a new one.
    /// Dropping the feed unsubscribes.
    #[must_use]
    pub fn subscribe(&self, source: &BrowserSource) -> PageFeed {
        let Some(request) = PageRequest::of(source) else {
            return PageFeed::without(PageProblem::NoPage);
        };
        let Some(engine) = &self.engine else {
            return PageFeed::without(PageProblem::NotInThisBuild);
        };
        let mut state = lock(&self.state);
        state.pages.retain(|_, page| page.strong_count() > 0);
        if let Some(page) = state.pages.get(&request).and_then(Weak::upgrade) {
            return PageFeed::of(page);
        }
        let session = state.on.then(|| engine.open(&request));
        let page = Arc::new(Page {
            request: request.clone(),
            session: Mutex::new(session),
            round: Mutex::new(1),
        });
        state.pages.insert(request, Arc::downgrade(&page));
        PageFeed::of(page)
    }

    /// Close every page, whoever still shows it, and wait `wait` at most
    /// until each has ended and left nothing on the disk; `false` when
    /// one did not in time. None opens afterwards. For the end of the
    /// app: the switch the user left is not touched.
    pub fn close(&self, wait: Duration) -> bool {
        self.turn(false);
        self.engine
            .as_ref()
            .is_none_or(|engine| engine.finish(wait))
    }

    /// Open every page shown, or close them all.
    fn turn(&self, on: bool) {
        let mut state = lock(&self.state);
        if state.on == on {
            return;
        }
        state.on = on;
        for page in state.pages.values().filter_map(Weak::upgrade) {
            // Dropping a session ends its process without waiting.
            *lock(&page.session) = match &self.engine {
                Some(engine) if on => Some(engine.open(&page.request)),
                _ => None,
            };
            *lock(&page.round) += 1;
        }
    }
}

impl BrowserPageControl for BrowserPages {
    fn is_on(&self) -> bool {
        lock(&self.state).on
    }

    fn set_on(&self, on: bool) -> Result<(), String> {
        lock(&self.state).chosen = on;
        self.turn(on);
        match &self.store {
            Some(store) => {
                let _one_at_a_time = lock(&self.saving);
                let chosen = lock(&self.state).chosen;
                store.save(chosen).inspect_err(|error| {
                    warn!(%error, "the browser source switch was not saved");
                })
            }
            None => Ok(()),
        }
    }

    fn reload(&self, source: &BrowserSource) {
        let Some(request) = PageRequest::of(source) else {
            return;
        };
        let page = lock(&self.state)
            .pages
            .get(&request)
            .and_then(Weak::upgrade);
        if let Some(page) = page {
            if let Some(session) = lock(&page.session).as_ref() {
                session.reload();
            }
        }
    }
}

/// `picture` as a frame the scenes draw; `None` when its rows are not of
/// its size.
fn frame_of(picture: PagePicture) -> Option<VideoFrame> {
    let PagePicture { size, rows } = picture;
    let bytes = u64::from(size.width) * u64::from(size.height) * 4;
    (u64::try_from(rows.len()).ok()? == bytes).then_some(VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: size.width,
        height: size.height,
        stride: size.width * 4,
        data: rows,
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    })
}

/// One subscriber's view of a page: its latest picture, or why there is
/// none.
#[derive(Debug)]
pub struct PageFeed {
    page: Option<Arc<Page>>,
    /// The round and the revision last taken.
    seen: (u64, u64),
    frame: Option<VideoFrame>,
    problem: Option<PageProblem>,
}

impl PageFeed {
    fn without(problem: PageProblem) -> Self {
        Self {
            page: None,
            seen: (0, 0),
            frame: None,
            problem: Some(problem),
        }
    }

    fn of(page: Arc<Page>) -> Self {
        let mut feed = Self {
            page: Some(page),
            seen: (0, 0),
            frame: None,
            problem: None,
        };
        feed.poll();
        feed
    }

    /// Take what the page showed since the last call; `true` when the
    /// picture or the problem changed.
    pub fn poll(&mut self) -> bool {
        let Some(page) = &self.page else {
            return false;
        };
        let round = *lock(&page.round);
        let anew = round != self.seen.0;
        if anew {
            self.seen = (round, 0);
            self.frame = None;
            self.problem = None;
        }
        let session = lock(&page.session);
        let Some(session) = session.as_ref() else {
            self.problem = Some(PageProblem::TurnedOff);
            return anew;
        };
        let Some(shown) = session.shown_since(self.seen.1) else {
            return anew;
        };
        self.seen.1 = shown.revision;
        self.frame = shown.picture.and_then(frame_of);
        self.problem = shown.problem;
        true
    }

    /// The latest picture, if the page has one.
    #[must_use]
    pub fn frame(&self) -> Option<&VideoFrame> {
        self.frame.as_ref()
    }

    /// Why there is no picture.
    #[must_use]
    pub fn problem(&self) -> Option<PageProblem> {
        self.problem
    }
}

#[cfg(test)]
pub(crate) mod fakes;
#[cfg(test)]
mod tests;
