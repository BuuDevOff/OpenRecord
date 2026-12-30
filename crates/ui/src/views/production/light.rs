//! Production tab: the pointer light on its glass panels (Settings >
//! Appearance, "Pointer light"; `components::pointer_sheen`).
//!
//! Off by default. When it is on, a tracker painted with the tab listens
//! to every pointer move in the window, so it stops with the tab: nothing
//! listens while Settings is shown. Each panel lays a light under its
//! content, which notes where the panel was laid out. A view is drawn
//! again only when the pointer moved [`STEP`] px or more, or left the
//! window, and one of its panels is within reach of where the pointer was
//! or is.
//!
//! The Production view draws the light of its own panels. The scenes rail
//! is drawn from its cache, and the preview stage redraws whenever the
//! rail is notified; so each of the rail's two panels holds a
//! [`PanelLight`], a view of its own: notifying it draws the rail again,
//! as its parent, without notifying the rail, and the stage is not drawn
//! again. The stage never catches the light.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    canvas, div, prelude::*, px, AnyElement, App, Bounds, Canvas, Context, DispatchPhase,
    MouseExitEvent, MouseMoveEvent, Pixels, Point, Render, WeakEntity, Window,
};

use super::ProductionView;
use crate::components::{paint_pointer_sheen, POINTER_REACH};
use crate::theme::{Appearance, Contrast, Palette, ThemeSettings};
use crate::tokens::radius;

/// The smallest pointer move that redraws, in logical pixels.
const STEP: f32 = 2.0;

/// Where each panel was laid out, by its name.
type Laid = Vec<(&'static str, Bounds<Pixels>)>;

/// The pointer light of one view's panels.
#[derive(Debug, Default)]
pub(super) struct PointerLight {
    /// Whether the light was on when the view was drawn last.
    on: bool,
    /// Where the pointer is; `None` before it moved or once it left.
    at: Option<Point<Pixels>>,
    /// Where each panel was laid out when it was drawn last. The view may
    /// be drawn again without its panels, which are kept
    /// (`views/kept.rs`): each only replaces its own.
    panels: Rc<RefCell<Laid>>,
}

/// Note that the panel `name` was laid out at `bounds`.
fn note(panels: &mut Laid, name: &'static str, bounds: Bounds<Pixels>) {
    match panels.iter_mut().find(|(known, _)| *known == name) {
        Some((_, at)) => *at = bounds,
        None => panels.push((name, bounds)),
    }
}

impl PointerLight {
    /// Whether the light is on: switched on, glass rather than opaque
    /// surfaces, not in the system's high contrast, whose palette is
    /// unlit (ADR-0157), and no request from the system to reduce motion.
    pub(super) fn is_on(settings: &ThemeSettings, cx: &App) -> bool {
        settings.pointer_sheen
            && !settings.draws_opaque()
            && settings.contrast == Contrast::Standard
            && !cx.reduce_motion()
    }

    /// Start drawing the view: whether the light is on.
    pub(super) fn begin(&mut self, settings: &ThemeSettings, cx: &App) -> bool {
        self.on = Self::is_on(settings, cx);
        if !self.on {
            self.at = None;
            self.panels.borrow_mut().clear();
        }
        self.on
    }

    /// Where the pointer is, if the light follows it.
    #[cfg(test)]
    pub(super) fn at(&self) -> Option<Point<Pixels>> {
        self.at
    }

    /// Follow the pointer to `to`, `None` once it has left the window.
    /// Whether the view must be drawn again: not for a move shorter than
    /// [`STEP`], nor when no panel is within reach of where the pointer
    /// was or is.
    pub(super) fn follow(&mut self, to: Option<Point<Pixels>>) -> bool {
        let still = match (self.at, to) {
            (None, None) => true,
            (Some(from), Some(to)) => {
                f32::from(to.x - from.x).abs() < STEP && f32::from(to.y - from.y).abs() < STEP
            }
            _ => false,
        };
        if still {
            return false;
        }
        let panels = self.panels.borrow();
        let reached = [self.at, to].into_iter().flatten().any(|at| {
            panels
                .iter()
                .any(|(_, panel)| panel.dilate(px(POINTER_REACH)).contains(&at))
        });
        drop(panels);
        self.at = to;
        reached
    }

    /// The light of the glass panel `name`, inside its 1 px border, under
    /// its content: add it right after `glass_panel`. `None` while the light
    /// is off.
    pub(super) fn overlay(&self, name: &'static str, palette: &Palette) -> Option<Canvas<()>> {
        if !self.on {
            return None;
        }
        let panels = Rc::clone(&self.panels);
        let at = self.at;
        let color = palette.sheen;
        Some(
            canvas(
                move |bounds, _, _| note(&mut panels.borrow_mut(), name, bounds),
                move |bounds, (), window, _| {
                    if let Some(at) = at {
                        paint_pointer_sheen(window, bounds, at, radius::LG - 1.0, color);
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }
}

/// The light of one panel of a view drawn from its cache, as a view of
/// its own: add it right after `glass_panel`.
#[derive(Debug, Default)]
pub(super) struct PanelLight {
    light: PointerLight,
}

impl PanelLight {
    /// Whether the light is drawn somewhere.
    #[cfg(test)]
    pub(super) fn is_lit(&self) -> bool {
        self.light.at().is_some()
    }

    /// Follow the pointer to `to`, `None` once it has left the window;
    /// drawn again when the light reaches the panel.
    pub(super) fn follow(&mut self, to: Option<Point<Pixels>>, cx: &mut Context<'_, Self>) {
        if self.light.follow(to) {
            cx.notify();
        }
    }
}

impl Render for PanelLight {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let settings = cx.global::<Appearance>().settings;
        self.light.begin(&settings, cx);
        let overlay: AnyElement = match self.light.overlay("rail", &settings.palette()) {
            Some(overlay) => overlay.into_any_element(),
            None => div().absolute().into_any_element(),
        };
        overlay
    }
}

/// Paint with the tab while the light is on: listens to the pointer
/// moving anywhere in the window and leaving it. It takes no room and no
/// input.
pub(super) fn tracker(view: WeakEntity<ProductionView>) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            let moved = view.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    let at = Some(event.position);
                    moved
                        .update(cx, |view, cx| view.follow_pointer(at, cx))
                        .ok();
                }
            });
            let left = view.clone();
            window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    left.update(cx, |view, cx| view.follow_pointer(None, cx))
                        .ok();
                }
            });
        },
    )
    .absolute()
    .size_0()
}

#[cfg(test)]
mod tests {
    use gpui::{point, size};

    use super::*;

    /// A light that was drawn with one panel at 0,0, 300 x 600.
    fn lit_panel() -> PointerLight {
        let light = PointerLight {
            on: true,
            ..PointerLight::default()
        };
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(300.0), px(600.0)));
        note(&mut light.panels.borrow_mut(), "channels", bounds);
        light
    }

    #[test]
    fn a_move_shorter_than_the_step_does_not_redraw() {
        let mut light = lit_panel();
        assert!(!light.follow(None));
        assert!(light.follow(Some(point(px(10.0), px(10.0)))));
        assert!(!light.follow(Some(point(px(11.5), px(8.5)))));
        assert_eq!(light.at(), Some(point(px(10.0), px(10.0))));
        assert!(light.follow(Some(point(px(12.0), px(10.0)))));
        assert!(light.follow(None));
        assert_eq!(light.at(), None);
    }

    #[test]
    fn only_a_move_within_reach_of_a_panel_redraws() {
        let mut light = lit_panel();
        // Inside, even at the very centre: a panel beside it may be lit.
        assert!(light.follow(Some(point(px(150.0), px(300.0)))));
        // Out of reach, from within it: drawn again to lose the light.
        assert!(light.follow(Some(point(px(300.0 + 170.0), px(300.0)))));
        // Out of reach, from out of reach: the light is already gone.
        assert!(!light.follow(Some(point(px(300.0 + 400.0), px(300.0)))));
        assert!(!light.follow(Some(point(px(150.0), px(-170.0)))));
        assert!(light.follow(Some(point(px(300.0 + 150.0), px(300.0)))));
        // Leaving the window from within reach.
        assert!(light.follow(None));
        assert_eq!(light.at(), None);
    }

    #[test]
    fn drawing_with_the_light_off_puts_it_out_and_lays_no_panel() {
        let mut light = lit_panel();
        light.follow(Some(point(px(10.0), px(10.0))));
        let off = ThemeSettings::default();
        assert!(!off.pointer_sheen);
        gpui::TestAppContext::single().update(|cx| {
            assert!(!light.begin(&off, cx));
            assert_eq!(light.at(), None);
            assert!(light.panels.borrow().is_empty());
            assert!(light.overlay("channels", &off.palette()).is_none());
            let on = ThemeSettings {
                pointer_sheen: true,
                ..off
            };
            assert!(light.begin(&on, cx));
            assert!(light.overlay("channels", &on.palette()).is_some());
            cx.set_reduce_motion(true);
            assert!(!light.begin(&on, cx));
            cx.set_reduce_motion(false);
            let opaque = ThemeSettings { opaque: true, ..on };
            assert!(!light.begin(&opaque, cx));
            let reduced = ThemeSettings {
                transparency: crate::theme::Transparency::Reduced,
                ..on
            };
            assert!(!light.begin(&reduced, cx));
            let high = ThemeSettings {
                contrast: Contrast::High,
                ..on
            };
            assert!(!light.begin(&high, cx));
            assert!(light.overlay("channels", &high.palette()).is_none());
        });
    }
}
