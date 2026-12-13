//! The transport bar's layout buttons in the shell (ADR-0041), in a
//! headless GPUI test window: nothing on screen.
//!
//! The bar is tightest just wide enough for all four layout buttons
//! (1200 px), just under it, where the compact bar leaves the rails'
//! buttons to the Layout menu, and at the smallest window.

use gpui::{px, size, TestAppContext, VisualTestContext, Window};
use openrecord_ui::{Shell, ThemeSettings, UiServices};

/// The shell's padding around the tab.
const PADDING: f32 = 16.0;

#[test]
fn the_layout_buttons_fit_the_transport_bar_at_every_width() {
    for width in [1200.0_f32, 1199.0, 960.0] {
        let mut app = TestAppContext::single();
        app.set_global(UiServices::in_memory());
        let window = app.open_window(size(px(width), px(720.0)), |window, cx| {
            Shell::new(ThemeSettings::default(), window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
        let menu = cx
            .debug_bounds("layout-menu-button")
            .expect("the Layout button is drawn");
        let preview = cx
            .debug_bounds("layout-preview-only")
            .expect("the preview-only button is drawn");
        let left = cx.debug_bounds("layout-left-rail");
        let right = cx.debug_bounds("layout-right-rail");
        println!("{width} px: Layout button {menu:?}");
        assert!(
            f32::from(menu.right()) <= width - PADDING,
            "{width} px: {menu:?}"
        );
        assert!(preview.right() <= menu.origin.x, "{width} px");
        let full = width >= 1200.0;
        assert_eq!(left.is_some(), full, "{width} px");
        assert_eq!(right.is_some(), full, "{width} px");
        if let (Some(left), Some(right)) = (left, right) {
            assert!(left.right() <= right.origin.x, "{width} px");
            assert!(right.right() <= preview.origin.x, "{width} px");
        }
        cx.quit();
    }
}
