//! Headless windows for the components' own tests (ADR-0040).
//!
//! A component is drawn by a small host view in a GPUI test window: drawn
//! into memory, text laid out by the test platform's no-op text system,
//! nothing on screen. The host keeps whatever state the test needs and
//! rebuilds the component from it on every render, as a real view would.

use std::time::Duration;

use gpui::{
    div, point, prelude::*, px, size, AnyElement, Bounds, Context, Entity, KeyDownEvent,
    KeyUpEvent, Keystroke, Pixels, Point, Render, TestAppContext, VisualTestContext, Window,
};

use crate::theme::{Palette, ThemeSettings};

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// Builds the host's content from its state.
type Build<S> = Box<dyn Fn(&S, &mut Window, &mut Context<'_, Host<S>>) -> AnyElement>;

/// A view showing one component built from `state`.
pub(super) struct Host<S: 'static> {
    /// What the test changes and reads back.
    pub(super) state: S,
    build: Build<S>,
}

impl<S: 'static> Render for Host<S> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let content = (self.build)(&self.state, window, cx);
        div().size_full().p(px(40.0)).child(content)
    }
}

/// A test window 480 x 320 px showing `build(state)`, and its host.
pub(super) fn open<S: 'static>(
    state: S,
    build: impl Fn(&S, &mut Window, &mut Context<'_, Host<S>>) -> AnyElement + 'static,
) -> (VisualTestContext, Entity<Host<S>>) {
    let mut app = TestAppContext::single();
    let window = app.open_window(size(px(480.0), px(320.0)), move |_, _| Host {
        state,
        build: Box::new(build),
    });
    let host = window
        .root(&mut app)
        .expect("the window's root is the host");
    let cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    (cx, host)
}

/// The palette of the default settings.
pub(super) fn palette() -> Palette {
    ThemeSettings::default().palette()
}

/// Let `count` display frames go by, delivering the frame callbacks that
/// animations wait for. Returns how many ran.
pub(super) fn frames(cx: &mut VisualTestContext, count: u32) -> usize {
    let mut callbacks = 0;
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        callbacks += cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
    callbacks
}

/// Where the element tagged `selector` was laid out in the last frame.
pub(super) fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("nothing tagged {selector} was drawn"))
}

/// The centre of the element tagged `selector`.
pub(super) fn centre(cx: &mut VisualTestContext, selector: &'static str) -> Point<Pixels> {
    let bounds = bounds(cx, selector);
    point(
        bounds.origin.x + bounds.size.width / 2.0,
        bounds.origin.y + bounds.size.height / 2.0,
    )
}

/// Press and release `key` (a GPUI key name such as "enter"), as a
/// keyboard does: GPUI turns Enter and Space into a click on the key up.
pub(super) fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a key name");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
}
