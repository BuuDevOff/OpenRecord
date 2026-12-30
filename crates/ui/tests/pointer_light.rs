//! The pointer light's cost (Settings > Appearance, "Pointer light"):
//! which views a pointer move draws again, with the light off and on.
//!
//! Each case opens the shell at 1440 x 900 over in-memory services in
//! GPUI's test window (nothing on screen), moves the pointer along a path
//! and counts the renders of the Production view, the scenes rail and the
//! preview stage. Moving the pointer over controls changes their hover
//! state, which draws the window again whatever the light; so each path
//! is measured with the light off and on, and the light's cost is the
//! difference. One test: the render counters are shared by the process.

use std::sync::Arc;

use gpui::{
    point, px, size, Modifiers, MouseExitEvent, Pixels, Point, TestAppContext, VisualTestContext,
    Window,
};
use openrecord_application::in_memory::InMemoryWorkspaceStore;
use openrecord_application::ports::workspace::{
    DisplayPreferences, Motion, WorkspaceState, WorkspaceStore,
};
use openrecord_ui::probe::{Snapshot, View};
use openrecord_ui::{Shell, ThemeSettings, UiServices};

const WIDTH: f32 = 1440.0;
const HEIGHT: f32 = 900.0;
/// Moves along each path.
const MOVES: u8 = 20;

/// Renders of the three views, and of the parts kept beside the stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Renders {
    production: u64,
    rail: u64,
    stage: u64,
    kept: u64,
}

impl Renders {
    fn since(before: &Snapshot) -> Self {
        let drawn = Snapshot::now().since(before);
        Self {
            production: drawn.renders(View::ProductionView),
            rail: drawn.renders(View::ScenesRail),
            stage: drawn.renders(View::PreviewStage),
            kept: drawn.renders(View::KeptPart),
        }
    }
}

/// How the window is set up.
#[derive(Debug, Clone, Copy)]
struct Case {
    light: bool,
    reduce_motion: bool,
}

/// Draw the next frame and let everything it started settle.
fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// Open the shell for `case`, move the pointer from `from` to `to` in
/// [`MOVES`] steps, then out of the window when `leave`, and count the
/// renders the moves caused.
fn measure(case: Case, from: Point<Pixels>, to: Point<Pixels>, leave: bool) -> Renders {
    let mut app = TestAppContext::single();
    // Reduced motion as the user sets it: kept with the workspace, which
    // the Production view applies when it loads.
    let motion = if case.reduce_motion {
        Motion::Reduced
    } else {
        Motion::Full
    };
    let workspace = InMemoryWorkspaceStore::with(WorkspaceState {
        display: DisplayPreferences { motion },
        ..WorkspaceState::default()
    });
    app.set_global(UiServices {
        workspace: Arc::new(workspace) as Arc<dyn WorkspaceStore>,
        ..UiServices::in_memory()
    });
    let settings = ThemeSettings {
        pointer_sheen: case.light,
        ..ThemeSettings::default()
    };
    let window = app.open_window(size(px(WIDTH), px(HEIGHT)), |window, cx| {
        Shell::new(settings, window, cx)
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    assert_eq!(cx.update(|_, cx| cx.reduce_motion()), case.reduce_motion);
    for _ in 0..30 {
        frame(&mut cx);
    }
    // Settle the hover state at the start of the path.
    cx.simulate_mouse_move(from, None, Modifiers::none());
    for _ in 0..3 {
        frame(&mut cx);
    }
    let before = Snapshot::now();
    for step in 1..=MOVES {
        let along = f32::from(step) / f32::from(MOVES);
        let at = point(
            from.x + (to.x - from.x) * along,
            from.y + (to.y - from.y) * along,
        );
        cx.simulate_mouse_move(at, None, Modifiers::none());
        frame(&mut cx);
    }
    if leave {
        cx.simulate_event(MouseExitEvent {
            position: to,
            pressed_button: None,
            modifiers: Modifiers::none(),
        });
        frame(&mut cx);
    }
    let renders = Renders::since(&before);
    cx.quit();
    renders
}

/// Which views the light alone draws again along a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lit {
    /// No panel within reach: nothing.
    Nothing,
    /// A panel of the Production view beside the stage: the part that
    /// draws it, and the Production view as its parent.
    Kept,
    /// A panel of the scenes rail: the rail, and the Production view as
    /// its parent; not the stage.
    Rail,
}

struct Path {
    name: &'static str,
    from: Point<Pixels>,
    to: Point<Pixels>,
    leave: bool,
    lit: Lit,
}

#[test]
fn the_light_draws_again_only_the_views_whose_panels_it_reaches() {
    let at = |x: f32, y: f32| point(px(x), px(y));
    let paths = [
        // The middle of the stage, more than 160 px from every panel.
        Path {
            name: "stage centre",
            from: at(620.0, 330.0),
            to: at(720.0, 330.0),
            leave: false,
            lit: Lit::Nothing,
        },
        // Down the channels panel, then out of the window.
        Path {
            name: "channels",
            from: at(1250.0, 200.0),
            to: at(1250.0, 300.0),
            leave: true,
            lit: Lit::Kept,
        },
        // Down the scene list, then out of the window.
        Path {
            name: "scenes",
            from: at(120.0, 200.0),
            to: at(120.0, 300.0),
            leave: true,
            lit: Lit::Rail,
        },
        // Moves shorter than 2 px in all, over the channels.
        Path {
            name: "jitter",
            from: at(1250.0, 200.0),
            to: at(1251.0, 201.0),
            leave: false,
            lit: Lit::Nothing,
        },
    ];
    let most = u64::from(MOVES) + 1;
    for path in paths {
        let run = |light, reduce_motion| {
            measure(
                Case {
                    light,
                    reduce_motion,
                },
                path.from,
                path.to,
                path.leave,
            )
        };
        let (off, on) = (run(false, false), run(true, false));
        let (off_reduced, on_reduced) = (run(false, true), run(true, true));
        let name = path.name;
        println!("{name}: light off {off:?}, on {on:?}");
        println!("{name}, reduced motion: light off {off_reduced:?}, on {on_reduced:?}");
        // Reduced motion puts the light out.
        assert_eq!(on_reduced, off_reduced, "{name}");
        // The light never draws the stage again.
        assert_eq!(on.stage, off.stage, "{name}");
        let production = on.production - off.production;
        let rail = on.rail - off.rail;
        let kept = on.kept - off.kept;
        match path.lit {
            Lit::Nothing => assert_eq!((production, rail, kept), (0, 0, 0), "{name}"),
            Lit::Kept => {
                // The channels, the mixer's header and the transport bar
                // follow the view: each at most once a move.
                assert!((1..=3 * most).contains(&kept), "{name}: {kept}");
                assert!(production <= most, "{name}: {production}");
                assert_eq!(rail, 0, "{name}");
            }
            Lit::Rail => {
                assert!((1..=most).contains(&rail), "{name}: {rail}");
                assert_eq!(kept, 0, "{name}");
                assert!(production <= most, "{name}: {production}");
            }
        }
    }
}
