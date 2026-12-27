//! The size a window opens at, on displays of different scales.
//!
//! On Windows GPUI makes a window on the display the system picks, then
//! moves it to the one it was asked for. When their scales differ, Windows
//! takes the move for a change of scale and resizes the window by the ratio
//! of the two: from a display at 125 % to one at 100 %, it opens at 80 % of
//! its size.

use gpui::{Pixels, Size, Window, WindowBounds};

/// Give a window that has just opened the size it was asked for, `asked`,
/// when it has another. One that opens maximized or full screen is left.
pub(crate) fn keep(asked: WindowBounds, window: &mut Window) {
    let WindowBounds::Windowed(bounds) = asked else {
        return;
    };
    if differs(bounds.size, window.viewport_size()) {
        window.resize(bounds.size);
    }
}

/// By more than what rounding to whole pixels takes.
fn differs(asked: Size<Pixels>, given: Size<Pixels>) -> bool {
    let apart = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() > 2.0;
    apart(asked.width, given.width) || apart(asked.height, given.height)
}

#[cfg(test)]
mod tests {
    use gpui::{point, px, size, Bounds, Empty, TestAppContext, VisualTestContext};

    use super::*;

    #[test]
    fn a_window_shrunk_on_its_way_to_its_display_gets_its_size_back() {
        let mut app = TestAppContext::single();
        // What 860 by 520 becomes from 125 % to 100 %.
        let window = app.open_window(size(px(688.0), px(416.0)), |_, _| Empty);
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        let asked = Bounds::new(point(px(0.0), px(0.0)), size(px(860.0), px(520.0)));
        cx.update(|window, _| keep(WindowBounds::Maximized(asked), window));
        cx.run_until_parked();
        let now = |cx: &mut VisualTestContext| cx.update(|window, _| window.bounds().size);
        assert_eq!(now(&mut cx), size(px(688.0), px(416.0)));
        cx.update(|window, _| keep(WindowBounds::Windowed(asked), window));
        cx.run_until_parked();
        assert_eq!(now(&mut cx), asked.size);
    }

    #[test]
    fn rounding_is_no_difference() {
        let asked = size(px(860.0), px(520.0));
        assert!(!differs(asked, size(px(859.2), px(520.8))));
        assert!(differs(asked, size(px(688.0), px(416.0))));
    }
}
