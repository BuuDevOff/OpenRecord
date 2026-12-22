//! A browser source shows the pictures of its shared page and says in
//! words why it has none (ADR-0313). Over a fake engine: no browser runs.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{BrowserSource, SourceKind};
use openrecord_media_core::{FrameRate, VideoFrame};

use super::{InputPorts, Inputs};
use crate::ports::browser_page::{BrowserPageControl, PageProblem};
use crate::ports::program::StillImageLoader;
use crate::services::browser_pages::fakes::{page_source, FakePages};
use crate::services::browser_pages::BrowserPages;
use crate::services::scene::SceneService;

const SIZE: Size = Size::new(32, 16);
/// Half-transparent green, straight BGRA.
const GREEN: [u8; 4] = [0, 255, 0, 128];

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

fn inputs(pages: Option<Arc<BrowserPages>>) -> Inputs {
    Inputs::new(InputPorts {
        capture: None,
        capture_unavailable: "No capture here.".into(),
        images: Arc::new(NoImages),
        frame_rate: FrameRate::FPS_30,
    })
    .with_browser_pages(pages)
}

fn scene_of(browser: BrowserSource) -> (SceneService, SourceId) {
    let scenes = SceneService::in_memory();
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let (source, _) = scenes
        .add_source(scene, SourceKind::Browser(browser), None)
        .unwrap();
    (scenes, source)
}

fn problem(inputs: &Inputs, source: SourceId) -> Option<String> {
    inputs
        .problems()
        .find(|(id, _)| *id == source)
        .map(|(_, reason)| reason.to_owned())
}

/// The first pixel drawn of `source`.
fn pixel(inputs: &Inputs, source: SourceId) -> Option<Vec<u8>> {
    let (frames, infos) = inputs.frames();
    match &frames[infos.get(&source)?.index] {
        VideoFrame::Cpu { data, .. } => Some(data[..4].to_vec()),
        VideoFrame::Gpu { .. } => None,
    }
}

#[test]
fn a_page_runs_only_while_its_scene_shows_it() {
    let fake = FakePages::default();
    let pages = Arc::new(BrowserPages::new(Some(Arc::new(fake.clone()))));
    let (scenes, source) = scene_of(page_source(SIZE));
    let mut inputs = inputs(Some(Arc::clone(&pages)));
    let needed = HashSet::from([source]);
    assert_eq!(fake.state().opened.len(), 0, "nothing before a scene");

    inputs.reconcile(&scenes.snapshot(), &needed);
    assert_eq!(fake.state().held, 1);
    assert_eq!(pixel(&inputs, source), None);
    let before = inputs.generation();
    fake.paint(SIZE, GREEN);
    inputs.poll();
    assert!(inputs.generation() > before);
    assert_eq!(pixel(&inputs, source).as_deref(), Some(&GREEN[..]));
    assert_eq!(problem(&inputs, source), None);

    inputs.reconcile(&scenes.snapshot(), &HashSet::new());
    assert_eq!(fake.state().held, 0, "ended with its scene");
}

#[test]
fn a_page_that_shows_nothing_says_why() {
    let fake = FakePages::default();
    let pages = Arc::new(BrowserPages::new(Some(Arc::new(fake.clone()))));
    let (scenes, source) = scene_of(page_source(SIZE));
    let mut inputs = inputs(Some(Arc::clone(&pages)));
    inputs.reconcile(&scenes.snapshot(), &HashSet::from([source]));
    fake.paint(SIZE, GREEN);
    inputs.poll();
    fake.fail(PageProblem::RuntimeMissing);
    inputs.poll();
    assert_eq!(pixel(&inputs, source), None);
    assert_eq!(
        problem(&inputs, source).as_deref(),
        Some(PageProblem::RuntimeMissing.reason())
    );

    fake.paint(SIZE, GREEN);
    inputs.poll();
    pages.set_on(false).unwrap();
    inputs.poll();
    assert_eq!(pixel(&inputs, source), None);
    assert_eq!(
        problem(&inputs, source).as_deref(),
        Some(PageProblem::TurnedOff.reason())
    );
}

#[test]
fn without_a_page_or_an_engine_the_source_says_so() {
    let (scenes, source) = scene_of(BrowserSource::default());
    let pages = Arc::new(BrowserPages::new(Some(Arc::new(FakePages::default()))));
    let mut some = inputs(Some(pages));
    some.reconcile(&scenes.snapshot(), &HashSet::from([source]));
    assert_eq!(
        problem(&some, source).as_deref(),
        Some(PageProblem::NoPage.reason())
    );
    let mut none = inputs(None);
    none.reconcile(&scenes.snapshot(), &HashSet::from([source]));
    assert_eq!(
        problem(&none, source).as_deref(),
        Some(PageProblem::NotInThisBuild.reason())
    );
}
