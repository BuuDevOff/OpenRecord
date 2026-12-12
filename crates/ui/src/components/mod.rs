//! Reusable Glass UI components. Each takes the resolved
//! [`Palette`](crate::theme::Palette) so it follows the theme, and reports
//! user input through callbacks instead of owning state.

mod button;
mod panel;
// Used by the Production and Settings destination views, which are being
// rebuilt; drop this allowance once they call it.
#[allow(dead_code, unused_imports)]
mod platform_badge;
mod segmented;
mod slider;
mod tab_bar;
mod toggle;

pub use button::{button, ButtonKind};
pub use panel::{glass_panel, rim, section_header, sheen};
#[allow(unused_imports)]
pub use platform_badge::platform_badge;
pub use segmented::segmented;
pub use slider::slider;
pub use tab_bar::tab_bar;
pub use toggle::toggle;

use std::rc::Rc;

use gpui::{App, Window};

/// Callback a component calls with the value the user picked.
pub type OnChange<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
