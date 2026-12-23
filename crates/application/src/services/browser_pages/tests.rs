//! The shared pages over a fake engine (ADR-0313): no browser runs.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use openrecord_domain::canvas::Size;
use openrecord_domain::source::BrowserPage;

use super::fakes::{page_source, FakePages};
use super::*;

const SMALL: Size = Size::new(16, 16);
const RED: [u8; 4] = [0, 0, 255, 255];

fn pages() -> (FakePages, BrowserPages) {
    let fake = FakePages::default();
    let pages = BrowserPages::new(Some(Arc::new(fake.clone())));
    (fake, pages)
}

#[test]
fn a_page_opens_once_for_every_view_and_closes_with_the_last() {
    let (fake, pages) = pages();
    assert_eq!(pages.open_pages(), 0);
    let mut preview = pages.subscribe(&page_source(SMALL));
    let mut program = pages.subscribe(&page_source(SMALL));
    assert_eq!(fake.state().opened.len(), 1, "one process for both");
    assert!(!preview.poll(), "nothing shown yet");

    fake.paint(SMALL, RED);
    assert!(preview.poll() && program.poll());
    assert!(preview.frame().is_some() && program.frame().is_some());
    assert!(!preview.poll(), "each picture is taken once");

    drop(preview);
    assert_eq!(fake.state().held, 1);
    drop(program);
    assert_eq!((fake.state().held, pages.open_pages()), (0, 0));

    // Other settings are another page.
    let mut other = page_source(SMALL);
    other.fps = 10;
    let _first = pages.subscribe(&page_source(SMALL));
    let _second = pages.subscribe(&other);
    assert_eq!(fake.state().held, 2);
}

#[test]
fn a_source_without_a_page_or_an_engine_opens_nothing_and_says_so() {
    let (fake, pages) = pages();
    let feed = pages.subscribe(&BrowserSource::default());
    assert_eq!(feed.problem(), Some(PageProblem::NoPage));
    // Settings that never went through the collection's check.
    let mut script = page_source(SMALL);
    script.page = Some(BrowserPage::Address("javascript:alert(1)".into()));
    let feed = pages.subscribe(&script);
    assert_eq!(feed.problem(), Some(PageProblem::NoPage));
    assert_eq!(fake.state().opened.len(), 0);

    let feed = BrowserPages::new(None).subscribe(&page_source(SMALL));
    assert_eq!(feed.problem(), Some(PageProblem::NotInThisBuild));
}

#[derive(Debug)]
struct Kept(AtomicBool);

impl BrowserSwitchStore for Kept {
    fn load(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    fn save(&self, on: bool) -> Result<(), String> {
        self.0.store(on, Ordering::Release);
        Ok(())
    }
}

#[test]
fn the_switch_closes_every_page_at_once_and_is_kept() {
    let fake = FakePages::default();
    let kept = Arc::new(Kept(AtomicBool::new(true)));
    let pages = BrowserPages::new(Some(Arc::new(fake.clone())))
        .with_switch(Arc::clone(&kept) as Arc<dyn BrowserSwitchStore>);
    let mut feed = pages.subscribe(&page_source(SMALL));
    fake.paint(SMALL, RED);
    assert!(feed.poll());

    pages.set_on(false).unwrap();
    assert_eq!(fake.state().held, 0, "ended before any view looked");
    assert!(!kept.load());
    assert!(feed.poll());
    assert_eq!(
        (feed.frame().is_none(), feed.problem()),
        (true, Some(PageProblem::TurnedOff))
    );
    assert!(!feed.poll());
    // One shown meanwhile stays closed.
    let mut later = page_source(SMALL);
    later.fps = 5;
    let later = pages.subscribe(&later);
    assert_eq!(later.problem(), Some(PageProblem::TurnedOff));
    assert_eq!(fake.state().opened.len(), 1);

    pages.set_on(true).unwrap();
    assert_eq!(fake.state().held, 2);
    assert!(feed.poll() && feed.frame().is_some());

    // The next run starts as it was left.
    pages.set_on(false).unwrap();
    let next = BrowserPages::new(Some(Arc::new(fake.clone()))).with_switch(kept);
    assert!(!next.is_on());
}

#[test]
fn closing_ends_the_pages_still_shown_and_keeps_the_switch() {
    let fake = FakePages::default();
    let kept = Arc::new(Kept(AtomicBool::new(true)));
    let pages = BrowserPages::new(Some(Arc::new(fake.clone())))
        .with_switch(Arc::clone(&kept) as Arc<dyn BrowserSwitchStore>);
    let _shown = pages.subscribe(&page_source(SMALL));
    assert!(pages.close(Duration::ZERO), "the engine is asked last");
    assert_eq!(fake.state().held, 0);
    assert!(kept.load(), "the next run has its pages");
    // A view that is late to stop opens nothing more.
    let _late = pages.subscribe(&page_source(Size::new(32, 32)));
    assert_eq!(fake.state().opened.len(), 1);
    assert!(BrowserPages::new(None).close(Duration::ZERO));
}

/// A disk slow to save "off": it is still writing when the next choice is
/// made.
#[derive(Debug)]
struct SlowDisk {
    kept: AtomicBool,
    begun: Mutex<mpsc::Sender<()>>,
    /// Told when "on" is saved.
    on_saved: (Mutex<mpsc::Sender<()>>, Mutex<mpsc::Receiver<()>>),
}

impl BrowserSwitchStore for SlowDisk {
    fn load(&self) -> bool {
        self.kept.load(Ordering::Acquire)
    }

    fn save(&self, on: bool) -> Result<(), String> {
        if on {
            self.kept.store(true, Ordering::Release);
            let _ = lock(&self.on_saved.0).send(());
        } else {
            let _ = lock(&self.begun).send(());
            // The other save goes past this one only if nothing holds it.
            let _ = lock(&self.on_saved.1).recv_timeout(Duration::from_millis(200));
            self.kept.store(false, Ordering::Release);
        }
        Ok(())
    }
}

#[test]
fn of_two_choices_in_a_row_the_last_one_is_kept() {
    let (begun, off_begun) = mpsc::channel();
    let (saved, on_saved) = mpsc::channel();
    let disk = Arc::new(SlowDisk {
        kept: AtomicBool::new(true),
        begun: Mutex::new(begun),
        on_saved: (Mutex::new(saved), Mutex::new(on_saved)),
    });
    let pages =
        BrowserPages::new(None).with_switch(Arc::clone(&disk) as Arc<dyn BrowserSwitchStore>);
    thread::scope(|scope| {
        scope.spawn(|| pages.set_on(false));
        off_begun.recv().unwrap();
        assert!(!pages.is_on(), "off before the disk answered");
        pages.set_on(true).unwrap();
    });
    assert!(pages.is_on());
    assert!(disk.load(), "the next run has the last choice");
}

#[test]
fn reload_reaches_the_open_page_only() {
    let (fake, pages) = pages();
    pages.reload(&page_source(SMALL));
    let _feed = pages.subscribe(&page_source(SMALL));
    pages.reload(&page_source(SMALL));
    assert_eq!(fake.state().reloads, 1);
    assert_eq!(fake.state().opened.len(), 1);
}

#[test]
fn every_problem_is_found_by_its_sentence() {
    for problem in PageProblem::ALL {
        assert_eq!(PageProblem::of_reason(problem.reason()), Some(problem));
    }
}
