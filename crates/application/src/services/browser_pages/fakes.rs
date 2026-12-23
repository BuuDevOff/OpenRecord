//! A browser engine that opens nothing: the test plays the page.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use openrecord_domain::canvas::Size;
use openrecord_domain::source::{BrowserPage, BrowserSource};

use crate::ports::browser_page::{
    BrowserPageEngine, BrowserPageSession, PagePicture, PageProblem, PageRequest, PageShown,
};

/// What the test and the open pages share.
#[derive(Debug, Default)]
pub(crate) struct Played {
    /// Every page asked for, in order.
    pub opened: Vec<PageRequest>,
    pub reloads: usize,
    /// Pages open now.
    pub held: usize,
    shown: PageShown,
}

/// The engine: every page it opens shows what the test last played.
#[derive(Debug, Clone, Default)]
pub(crate) struct FakePages(Arc<Mutex<Played>>);

impl FakePages {
    pub(crate) fn state(&self) -> std::sync::MutexGuard<'_, Played> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Show a picture of one colour, straight BGRA.
    pub(crate) fn paint(&self, size: Size, bgra: [u8; 4]) {
        let mut state = self.state();
        state.shown.revision += 1;
        state.shown.picture = Some(PagePicture {
            size,
            rows: Arc::from(bgra.repeat(size.width as usize * size.height as usize)),
        });
        state.shown.problem = None;
    }

    pub(crate) fn fail(&self, problem: PageProblem) {
        let mut state = self.state();
        state.shown.revision += 1;
        state.shown.picture = None;
        state.shown.problem = Some(problem);
    }
}

/// A browser source of `size` showing a page of the example domain.
pub(crate) fn page_source(size: Size) -> BrowserSource {
    BrowserSource {
        page: Some(BrowserPage::Address("https://overlay.example/w".into())),
        size,
        ..BrowserSource::default()
    }
}

impl BrowserPageEngine for FakePages {
    fn open(&self, request: &PageRequest) -> Box<dyn BrowserPageSession> {
        let mut state = self.state();
        state.opened.push(request.clone());
        state.held += 1;
        Box::new(FakeSession(self.clone()))
    }

    fn finish(&self, _: Duration) -> bool {
        self.state().held == 0
    }
}

#[derive(Debug)]
struct FakeSession(FakePages);

impl BrowserPageSession for FakeSession {
    fn shown_since(&self, revision: u64) -> Option<PageShown> {
        let state = self.0.state();
        (state.shown.revision != revision).then(|| state.shown.clone())
    }

    fn reload(&self) {
        self.0.state().reloads += 1;
    }
}

impl Drop for FakeSession {
    fn drop(&mut self) {
        self.0.state().held -= 1;
    }
}
