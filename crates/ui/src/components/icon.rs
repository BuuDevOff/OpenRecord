//! Small line icons, drawn in the colour of the text around them.
//!
//! The drawings are hand-written 16-unit SVGs compiled into the binary
//! (`assets/icons/`, served by [`crate::assets`]).

use gpui::{prelude::*, radians, svg, Hsla, Svg, Transformation};

use crate::assets::icon_path;
use crate::tokens::px;

/// The icons of the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconName {
    /// An item that is shown.
    Eye,
    /// An item that is hidden.
    EyeOff,
    /// A locked item.
    Lock,
    /// An unlocked item.
    LockOpen,
    /// A collapsed group, pointing right.
    Chevron,
    /// A menu of more actions.
    More,
}

#[cfg(test)]
impl IconName {
    /// Every icon.
    pub const ALL: [Self; 6] = [
        Self::Eye,
        Self::EyeOff,
        Self::Lock,
        Self::LockOpen,
        Self::Chevron,
        Self::More,
    ];

    /// File name of the drawing, without the folder.
    pub const fn file(self) -> &'static str {
        match self {
            Self::Eye => "eye.svg",
            Self::EyeOff => "eye-off.svg",
            Self::Lock => "lock.svg",
            Self::LockOpen => "lock-open.svg",
            Self::Chevron => "chevron.svg",
            Self::More => "more.svg",
        }
    }
}

/// `name` drawn `size` px square in `color`.
pub fn icon(name: IconName, size: f32, color: Hsla) -> Svg {
    svg()
        .path(icon_path(name))
        .flex_none()
        .size(px(size))
        .text_color(color)
}

/// The chevron of a group: pointing right while collapsed, down while
/// expanded.
pub fn chevron(expanded: bool, size: f32, color: Hsla) -> Svg {
    let chevron = icon(IconName::Chevron, size, color);
    if expanded {
        chevron.with_transformation(Transformation::rotate(radians(std::f32::consts::FRAC_PI_2)))
    } else {
        chevron
    }
}
