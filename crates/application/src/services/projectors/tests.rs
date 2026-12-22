//! Projectors driven through a fake window port: no window ever opens.

use openrecord_domain::canvas::{CanvasMode, CanvasSet, Size};
use openrecord_domain::ids::{CanvasId, SceneId};
use openrecord_domain::projector::{Screen, ScreenBounds};
use openrecord_domain::scene::{Scene, SceneCollection};

use super::*;

const PC: CanvasId = CanvasId::from_raw(1);
const MOBILE: CanvasId = CanvasId::from_raw(2);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    Open(ProjectorWindow),
    Close(ProjectorId),
}

/// Records every call; refuses to open while `refuse` is set.
#[derive(Default)]
struct FakeWindows {
    screens: Vec<Screen>,
    calls: Vec<Call>,
    refuse: Option<String>,
}

impl ProjectorWindows for FakeWindows {
    fn screens(&self) -> Vec<Screen> {
        self.screens.clone()
    }

    fn open(&mut self, window: &ProjectorWindow) -> Result<(), String> {
        if let Some(reason) = &self.refuse {
            return Err(reason.clone());
        }
        self.calls.push(Call::Open(window.clone()));
        Ok(())
    }

    fn close(&mut self, id: ProjectorId) {
        self.calls.push(Call::Close(id));
    }
}

fn screen(key: &str, x: i32) -> Screen {
    Screen {
        key: ScreenKey::new(key),
        bounds: ScreenBounds {
            x,
            y: 0,
            width: 2560,
            height: 1440,
        },
        primary: x == 0,
    }
}

fn windows() -> FakeWindows {
    FakeWindows {
        screens: vec![screen("main", 0), screen("side", 2560)],
        ..FakeWindows::default()
    }
}

fn collection() -> (SceneCollection, SceneId) {
    let mut collection = SceneCollection::empty("Test").unwrap();
    let scene = SceneId::from_raw(5);
    collection
        .insert_scene(0, Scene::new(scene, "Intro"))
        .unwrap();
    (collection, scene)
}

#[test]
fn opening_a_projector_opens_its_window_on_the_screen_at_the_canvas_size() {
    let mut service = ProjectorService::new();
    let mut windows = windows();
    let set = CanvasSet::standard();
    let (scenes, _) = collection();
    let id = service
        .open(
            &mut windows,
            ProjectorSource::Canvas(MOBILE),
            &ScreenKey::new("side"),
            &set,
            &scenes,
        )
        .unwrap();
    assert_eq!(
        windows.calls,
        vec![Call::Open(ProjectorWindow {
            id,
            source: ProjectorSource::Canvas(MOBILE),
            screen: screen("side", 2560),
            canvas: Size::new(1080, 1920),
            mode: CanvasMode::Mobile,
        })]
    );
    assert_eq!(service.projected_canvases(), vec![MOBILE]);
}

#[test]
fn a_refused_projector_opens_no_window() {
    let mut service = ProjectorService::new();
    let mut windows = windows();
    let set = CanvasSet::standard();
    let (scenes, _) = collection();
    let refused = [
        (ProjectorSource::Canvas(PC), "unplugged"),
        (ProjectorSource::Canvas(CanvasId::from_raw(9)), "side"),
        (
            ProjectorSource::Scene {
                scene: SceneId::from_raw(77),
                canvas: PC,
            },
            "side",
        ),
    ];
    for (source, key) in refused {
        let error = service
            .open(&mut windows, source, &ScreenKey::new(key), &set, &scenes)
            .unwrap_err();
        assert!(matches!(error, OpenProjectorError::Refused(_)), "{error:?}");
    }
    assert_eq!(windows.calls.len(), 0);
    assert_eq!(service.projectors().len(), 0);
}

#[test]
fn a_window_that_fails_to_open_leaves_no_projector() {
    let mut service = ProjectorService::new();
    let mut windows = windows();
    windows.refuse = Some("No window".to_owned());
    let set = CanvasSet::standard();
    let (scenes, _) = collection();
    let error = service
        .open(
            &mut windows,
            ProjectorSource::Canvas(PC),
            &ScreenKey::new("main"),
            &set,
            &scenes,
        )
        .unwrap_err();
    assert_eq!(error, OpenProjectorError::Window("No window".to_owned()));
    assert_eq!(service.projectors().len(), 0);
    assert_eq!(service.projected_canvases().len(), 0);
}

#[test]
fn a_projector_on_an_occupied_screen_closes_the_former_window_first() {
    let mut service = ProjectorService::new();
    let mut windows = windows();
    let set = CanvasSet::standard();
    let (scenes, scene) = collection();
    let side = ScreenKey::new("side");
    let first = service
        .open(
            &mut windows,
            ProjectorSource::Canvas(PC),
            &side,
            &set,
            &scenes,
        )
        .unwrap();
    windows.calls.clear();
    let second = service
        .open(
            &mut windows,
            ProjectorSource::Scene { scene, canvas: PC },
            &side,
            &set,
            &scenes,
        )
        .unwrap();
    assert_eq!(windows.calls.len(), 2);
    assert_eq!(windows.calls[0], Call::Close(first));
    assert!(matches!(&windows.calls[1], Call::Open(window) if window.id == second));
    assert_eq!(service.projectors().len(), 1);
}

#[test]
fn escape_or_a_menu_closes_the_window_once() {
    let mut service = ProjectorService::new();
    let mut windows = windows();
    let set = CanvasSet::standard();
    let (scenes, _) = collection();
    let id = service
        .open(
            &mut windows,
            ProjectorSource::Canvas(PC),
            &ScreenKey::new("main"),
            &set,
            &scenes,
        )
        .unwrap();
    windows.calls.clear();
    assert!(service.close(&mut windows, id));
    assert!(!service.close(&mut windows, id));
    assert_eq!(windows.calls, vec![Call::Close(id)]);
    assert_eq!(service.projected_canvases().len(), 0);
}

#[test]
fn a_window_closed_by_itself_is_forgotten_without_closing_it_again() {
    let mut service = ProjectorService::new();
    let mut windows = windows();
    let set = CanvasSet::standard();
    let (scenes, _) = collection();
    let id = service
        .open(
            &mut windows,
            ProjectorSource::Canvas(PC),
            &ScreenKey::new("main"),
            &set,
            &scenes,
        )
        .unwrap();
    windows.calls.clear();
    assert!(service.window_closed(id));
    assert!(!service.window_closed(id));
    assert_eq!(windows.calls.len(), 0);
    assert_eq!(service.projectors().len(), 0);
}

#[test]
fn reconcile_and_close_all_close_the_windows() {
    let mut service = ProjectorService::new();
    let mut windows = windows();
    let mut set = CanvasSet::standard();
    let (mut scenes, scene) = collection();
    let on_main = service
        .open(
            &mut windows,
            ProjectorSource::Scene { scene, canvas: PC },
            &ScreenKey::new("main"),
            &set,
            &scenes,
        )
        .unwrap();
    let on_side = service
        .open(
            &mut windows,
            ProjectorSource::Canvas(MOBILE),
            &ScreenKey::new("side"),
            &set,
            &scenes,
        )
        .unwrap();
    windows.calls.clear();

    // Nothing changed: nothing closes.
    assert_eq!(service.reconcile(&mut windows, &set, &scenes).len(), 0);
    assert_eq!(windows.calls.len(), 0);

    // The scene goes, then the side screen is unplugged.
    scenes.remove_scene(scene).unwrap();
    let closed = service.reconcile(&mut windows, &set, &scenes);
    assert_eq!(closed.len(), 1);
    assert_eq!(closed[0].0.id, on_main);
    assert_eq!(closed[0].1, CloseReason::SceneGone);
    windows
        .screens
        .retain(|screen| screen.key.as_str() == "main");
    let closed = service.reconcile(&mut windows, &set, &scenes);
    assert_eq!(closed[0].1, CloseReason::ScreenGone);
    assert_eq!(
        windows.calls,
        vec![Call::Close(on_main), Call::Close(on_side)]
    );

    // Close all closes every window left.
    windows.calls.clear();
    let id = service
        .open(
            &mut windows,
            ProjectorSource::Canvas(PC),
            &ScreenKey::new("main"),
            &set,
            &scenes,
        )
        .unwrap();
    set.set_enabled(MOBILE, false).unwrap();
    windows.calls.clear();
    service.close_all(&mut windows);
    assert_eq!(windows.calls, vec![Call::Close(id)]);
    assert_eq!(service.projectors().len(), 0);
}
