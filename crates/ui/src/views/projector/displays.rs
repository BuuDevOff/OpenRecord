//! How the projector menus name the displays (ADR-0334): by the number
//! and the size in pixels the display picker of the sources gives them
//! (ADR-0196).
//!
//! GPUI lists the displays in an order of its own and measures them in
//! logical pixels: a 1920 × 1080 display at 150 % is 1280 × 720 there.
//! The arrangement of [`UiServices::display_pictures`] has the picker's
//! order and the pixels. It may block, so [`read`] asks for it on the
//! background executor as a menu opens, never before; the menus observe
//! the [`ProjectorHost`] and name the displays again once it is there.

use std::sync::Arc;

use gpui::App;
use openrecord_application::ports::capture::PlacedDisplay;
use openrecord_domain::projector::Screen;

use super::ProjectorHost;
use crate::services::UiServices;

/// A display's name in the menus, before it is put in words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Name {
    /// Counted from 1.
    pub(super) number: usize,
    pub(super) width: u32,
    pub(super) height: u32,
}

/// Read the displays' arrangement again, for the menu that opens.
pub(super) fn read(cx: &mut App) {
    let Some(services) = cx.try_global::<UiServices>() else {
        return;
    };
    let pictures = Arc::clone(&services.display_pictures);
    let read = cx
        .background_executor()
        .spawn(async move { pictures.arrangement() });
    cx.spawn(async move |cx| {
        // Without it the displays keep the names the window system gives.
        let Ok(placed) = read.await else { return };
        cx.update(|cx| {
            if cx.has_global::<ProjectorHost>() {
                cx.global_mut::<ProjectorHost>().placed = placed;
            }
        });
    })
    .detach();
}

/// The name of each of `screens`: as `placed` numbers and measures them
/// when it knows them all, else in the window system's order and pixels.
pub(super) fn names(screens: &[Screen], placed: &[PlacedDisplay]) -> Vec<Name> {
    let known: Option<Vec<usize>> = screens
        .iter()
        .map(|screen| placed.iter().position(|display| same(screen, display)))
        .collect();
    let distinct = |known: &Vec<usize>| {
        known
            .iter()
            .enumerate()
            .all(|(at, index)| !known[..at].contains(index))
    };
    if let Some(known) = known.filter(distinct) {
        return known
            .into_iter()
            .map(|index| Name {
                number: index + 1,
                width: placed[index].pixel_size.width,
                height: placed[index].pixel_size.height,
            })
            .collect();
    }
    screens
        .iter()
        .enumerate()
        .map(|(index, screen)| Name {
            number: index + 1,
            width: screen.bounds.width,
            height: screen.bounds.height,
        })
        .collect()
}

/// Whether `screen`, in logical pixels, is `display`: some scale factor
/// takes its rectangle to the display's, to a logical pixel.
fn same(screen: &Screen, display: &PlacedDisplay) -> bool {
    if screen.primary != display.primary || screen.bounds.width == 0 {
        return false;
    }
    let (logical, pixels) = (screen.bounds, display.bounds);
    let scale = f64::from(pixels.width) / f64::from(logical.width);
    let near = |logical: f64, pixels: f64| (logical * scale - pixels).abs() <= scale;
    near(f64::from(logical.x), f64::from(pixels.x))
        && near(f64::from(logical.y), f64::from(pixels.y))
        && near(f64::from(logical.height), f64::from(pixels.height))
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::capture::DesktopRect;
    use openrecord_domain::canvas::Size;
    use openrecord_domain::projector::{ScreenBounds, ScreenKey};
    use openrecord_domain::source::CaptureTarget;

    use super::*;

    fn screen((x, y, width, height): (i32, i32, u32, u32), primary: bool) -> Screen {
        Screen {
            key: ScreenKey::new(format!("{x},{y}")),
            bounds: ScreenBounds {
                x,
                y,
                width,
                height,
            },
            primary,
        }
    }

    fn placed((x, y, width, height): (i32, i32, u32, u32), primary: bool) -> PlacedDisplay {
        PlacedDisplay {
            target: CaptureTarget {
                key: String::new(),
                label: String::new(),
            },
            bounds: DesktopRect::new(x, y, width, height),
            pixel_size: Size::new(width, height),
            primary,
        }
    }

    fn told(names: &[Name]) -> Vec<(usize, u32, u32)> {
        names
            .iter()
            .map(|name| (name.number, name.width, name.height))
            .collect()
    }

    #[test]
    fn a_display_has_the_number_and_the_pixels_of_the_picker() {
        // A 1920 × 1080 display at 150 % on the left of the main one, which
        // is 3840 × 2160 at 175 %: its logical sides are not whole.
        let screens = [
            screen((-1280, 0, 1280, 720), false),
            screen((0, 0, 2194, 1234), true),
        ];
        let arrangement = [
            placed((0, 0, 3840, 2160), true),
            placed((-1920, 0, 1920, 1080), false),
        ];
        assert_eq!(
            told(&names(&screens, &arrangement)),
            [(2, 1920, 1080), (1, 3840, 2160)]
        );
    }

    #[test]
    fn an_arrangement_that_misses_a_display_names_none() {
        let screens = [
            screen((0, 0, 1920, 1080), true),
            screen((1920, 0, 1280, 720), false),
        ];
        let system = [(1, 1920, 1080), (2, 1280, 720)];
        assert_eq!(told(&names(&screens, &[])), system);
        // Read before the second display was plugged in, or moved.
        let alone = [placed((0, 0, 1920, 1080), true)];
        assert_eq!(told(&names(&screens, &alone)), system);
        let elsewhere = [alone[0].clone(), placed((1920, 300, 1280, 720), false)];
        assert_eq!(told(&names(&screens, &elsewhere)), system);
    }
}
