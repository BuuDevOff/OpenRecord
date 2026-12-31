//! Reusable Glass UI components. Each takes the resolved
//! [`Palette`](crate::theme::Palette) so it follows the theme, and reports
//! user input through callbacks instead of owning state; the text field,
//! which keeps its editing state between frames, is an entity instead.

mod button;
mod empty_state;
mod field;
mod find_mark;
mod focus_ring;
mod ghost_button;
#[cfg(test)]
pub(crate) mod headless;
mod icon;
mod menu;
mod mini_studio;
pub mod motion;
mod panel;
mod platform_badge;
mod pointer_sheen;
mod progress;
mod segmented;
mod select;
mod setting_controls;
mod slider;
mod splitter;
mod stat;
mod status_pill;
mod steps;
mod tab_bar;
mod text_input;
mod toggle;
mod tooltip;

pub use button::{button, button_with_icon, content_color, icon_only_button, ButtonKind};
pub use empty_state::empty_state;
pub use field::{field, FieldMessage};
pub use find_mark::{mark, marking, FindTarget};
pub use focus_ring::{focus_ring, kept_focus, tab_stop, RING_ROOM};
pub use ghost_button::{ghost_button, icon_button, GHOST_HEIGHT, GHOST_LINE_HEIGHT};
pub use icon::{chevron, icon, IconName};
pub use menu::{
    floating_room, menu_caption, menu_fill, menu_item, menu_panel, menu_section, menu_separator,
    MenuItemLook,
};
pub use mini_studio::{mini_studio, studio_tour, StudioPart};
pub use panel::{glass_panel, rim, section_header, sheen};
pub use platform_badge::platform_badge;
pub use pointer_sheen::{paint_pointer_sheen, REACH as POINTER_REACH};
pub use progress::progress;
pub use segmented::segmented;
pub use select::{choice, select, Choice};
pub use setting_controls::{
    NumberRange, SettingChoice, SettingControl, SettingControls, SettingEvent, SettingRow,
};
pub use slider::slider;
pub use splitter::{
    splitter, splitter_drag_value, Grows, Splitter, SplitterAxis, SplitterInput, SplitterValue,
};
pub use stat::{stat_lines, stat_row};
pub use status_pill::{status_dot, status_pill, StatusTone};
pub use steps::steps;
pub use tab_bar::tab_bar;
pub use text_input::{FieldState, TextInput, TextInputEvent, FIELD_HEIGHT};
pub use toggle::{toggle, SWITCH_RADIUS};
pub(crate) use tooltip::pointer_left;
pub use tooltip::{pointer_tooltip, tooltip};

use std::rc::Rc;

use gpui::{App, Window};

/// Callback a component calls with the value the user picked.
pub type OnChange<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
