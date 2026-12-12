//! Reusable Glass UI components. Each takes the resolved
//! [`Palette`](crate::theme::Palette) so it follows the theme, and reports
//! user input through callbacks instead of owning state; the text field,
//! which keeps its editing state between frames, is an entity instead.

mod button;
mod empty_state;
mod field;
mod ghost_button;
mod panel;
mod platform_badge;
mod segmented;
mod slider;
mod stat;
mod status_pill;
mod tab_bar;
mod text_input;
mod toggle;

pub use button::{button, ButtonKind};
pub use empty_state::empty_state;
pub use field::{field, FieldMessage};
pub use ghost_button::{ghost_button, GHOST_HEIGHT, GHOST_LINE_HEIGHT};
pub use panel::{glass_panel, rim, section_header, sheen};
pub use platform_badge::platform_badge;
pub use segmented::segmented;
pub use slider::slider;
pub use stat::{stat, stat_row};
pub use status_pill::{status_dot, status_pill, StatusTone};
pub use tab_bar::tab_bar;
pub use text_input::{FieldState, TextInput, TextInputEvent};
pub use toggle::toggle;

use std::rc::Rc;

use gpui::{App, Window};

/// Callback a component calls with the value the user picked.
pub type OnChange<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
