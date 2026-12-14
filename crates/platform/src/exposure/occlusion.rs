//! What the exposure tracker concludes from what it reads about windows.
//! Pure: the Windows module reads the facts, these functions decide, and
//! the tests feed them made-up windows.
//!
//! The rule everywhere: when unsure, the region is visible. A window counts
//! as covering only when it is clearly drawn and clearly opaque.

use openrecord_application::ports::exposure::Exposure;

use super::region::{Rect, Remaining};

/// How a layered window is blended, from `GetLayeredWindowAttributes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layering {
    /// Not a layered window.
    None,
    /// Layered with a constant alpha (255 is opaque) and maybe a colour
    /// key, which punches holes through it.
    Attributes {
        /// The constant alpha, when the alpha flag is set.
        alpha: Option<u8>,
        /// Whether a colour key is set.
        color_key: bool,
    },
    /// Layered with per-pixel alpha (`UpdateLayeredWindow`): the attributes
    /// cannot be read.
    PerPixel,
}

impl Layering {
    /// Whether every pixel of the window is surely opaque. A layered window
    /// is only when it set a constant alpha of 255 and no colour key: one
    /// that set neither may not be drawn at all yet.
    fn is_opaque(self) -> bool {
        match self {
            Self::None => true,
            Self::Attributes { alpha, color_key } => !color_key && alpha == Some(u8::MAX),
            Self::PerPixel => false,
        }
    }
}

/// The window region set on a window (`SetWindowRgn`), which clips what it
/// draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// No region: the whole frame.
    Frame,
    /// A rectangular region, on the screen.
    Rect(Rect),
    /// A region of several rectangles or curves.
    Complex,
}

/// What the tracker reads about a window above the watched one, read
/// lazily in this order so that most windows cost one or two calls.
pub trait WindowFacts {
    /// Whether it is the shell's desktop window.
    fn is_shell(&self) -> bool;
    /// Whether it has the visible style.
    fn is_visible(&self) -> bool;
    /// Whether it belongs to the process of the watched window.
    fn is_same_process(&self) -> bool;
    /// Whether it is minimised.
    fn is_minimized(&self) -> bool;
    /// Whether it is cloaked: on another virtual desktop, or hidden by the
    /// shell.
    fn is_cloaked(&self) -> bool;
    /// Whether it lets the pointer through (`WS_EX_TRANSPARENT`), the mark
    /// of overlays drawn over other windows.
    fn is_click_through(&self) -> bool;
    /// How it is blended.
    fn layering(&self) -> Layering;
    /// Its frame as drawn, without the invisible resize borders, or `None`
    /// when it cannot be read.
    fn frame(&self) -> Option<Rect>;
    /// Its window region.
    fn shape(&self) -> Shape;
}

/// The rectangle `window` hides of what lies below it, or `None` when it
/// hides nothing for sure.
pub fn occluder(window: &impl WindowFacts) -> Option<Rect> {
    if window.is_shell()
        || !window.is_visible()
        || window.is_same_process()
        || window.is_minimized()
        || window.is_cloaked()
        || window.is_click_through()
        || !window.layering().is_opaque()
    {
        return None;
    }
    let frame = window.frame()?;
    let drawn = match window.shape() {
        Shape::Frame => Some(frame),
        Shape::Rect(rect) => frame.intersect(rect),
        Shape::Complex => None,
    }?;
    (!drawn.is_empty()).then_some(drawn)
}

/// What the tracker reads about the watched window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Watched {
    /// Whether the window still exists and has the visible style.
    pub shown: bool,
    /// Whether it is minimised.
    pub minimized: bool,
    /// Whether it is cloaked.
    pub cloaked: bool,
}

/// What the session tells the tracker, from its notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Session {
    /// The session is locked.
    pub locked: bool,
    /// The session's displays are off.
    pub display_off: bool,
}

/// The answer for one region, from the session, the watched window, the
/// region on the screen (`None` when it could not be placed), the
/// displays, and the windows above the watched one from the top down
/// (`None` when the watched window was not found among them).
pub fn exposure<W: WindowFacts>(
    session: Session,
    watched: Watched,
    region: Option<Rect>,
    displays: &[Rect],
    above: Option<&mut dyn Iterator<Item = W>>,
) -> Exposure {
    if session.locked {
        return Exposure::SessionLocked;
    }
    if session.display_off {
        return Exposure::DisplayOff;
    }
    if !watched.shown {
        return Exposure::Hidden;
    }
    if watched.minimized {
        return Exposure::Minimized;
    }
    if watched.cloaked {
        return Exposure::Cloaked;
    }
    let (Some(region), Some(above)) = (region, above) else {
        return Exposure::Visible;
    };
    if region.is_empty() {
        return Exposure::Visible;
    }
    let mut remaining = Remaining::on_displays(region, displays);
    if remaining.is_empty() {
        return Exposure::OffScreen;
    }
    for window in above {
        let Some(cut) = occluder(&window) else {
            continue;
        };
        if remaining.cut(cut).is_err() {
            // Too fragmented to finish cheaply: not sure, so visible.
            return Exposure::Visible;
        }
        if remaining.is_empty() {
            return Exposure::Covered;
        }
    }
    Exposure::Visible
}

/// The display state carried by a `GUID_SESSION_DISPLAY_STATUS`
/// notification: `Some(true)` when the displays are off. The value is a
/// `DWORD`: 0 off, 1 on, 2 dimmed (still seen, so on). Anything else, or
/// too few bytes, is ignored.
pub fn display_off(data: &[u8]) -> Option<bool> {
    let bytes: [u8; 4] = data.get(..4)?.try_into().ok()?;
    match u32::from_ne_bytes(bytes) {
        0 => Some(true),
        1 | 2 => Some(false),
        _ => None,
    }
}

/// The lock state carried by a `WM_WTSSESSION_CHANGE` event code:
/// `Some(true)` for `WTS_SESSION_LOCK` (7), `Some(false)` for
/// `WTS_SESSION_UNLOCK` (8), `None` for the other events.
pub fn session_locked(event: usize) -> Option<bool> {
    match event {
        7 => Some(true),
        8 => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up window: an opaque, visible window of another process. One
    /// flag per fact, as the trait reads them.
    #[allow(clippy::struct_excessive_bools)]
    #[derive(Debug, Clone, Copy)]
    struct Fake {
        shell: bool,
        visible: bool,
        same_process: bool,
        minimized: bool,
        cloaked: bool,
        click_through: bool,
        layering: Layering,
        frame: Option<Rect>,
        shape: Shape,
    }

    impl Fake {
        fn at(frame: Rect) -> Self {
            Self {
                shell: false,
                visible: true,
                same_process: false,
                minimized: false,
                cloaked: false,
                click_through: false,
                layering: Layering::None,
                frame: Some(frame),
                shape: Shape::Frame,
            }
        }
    }

    impl WindowFacts for Fake {
        fn is_shell(&self) -> bool {
            self.shell
        }
        fn is_visible(&self) -> bool {
            self.visible
        }
        fn is_same_process(&self) -> bool {
            self.same_process
        }
        fn is_minimized(&self) -> bool {
            self.minimized
        }
        fn is_cloaked(&self) -> bool {
            self.cloaked
        }
        fn is_click_through(&self) -> bool {
            self.click_through
        }
        fn layering(&self) -> Layering {
            self.layering
        }
        fn frame(&self) -> Option<Rect> {
            self.frame
        }
        fn shape(&self) -> Shape {
            self.shape
        }
    }

    const SHOWN: Watched = Watched {
        shown: true,
        minimized: false,
        cloaked: false,
    };
    const DISPLAY: Rect = Rect::new(0, 0, 1920, 1080);
    const REGION: Rect = Rect::new(400, 300, 1200, 750);
    const OVER: Rect = Rect::new(300, 200, 1300, 800);

    fn answer(windows: &[Fake]) -> Exposure {
        exposure(
            Session::default(),
            SHOWN,
            Some(REGION),
            &[DISPLAY],
            Some(&mut windows.iter().copied()),
        )
    }

    #[test]
    fn an_opaque_window_over_the_region_covers_it() {
        assert_eq!(answer(&[Fake::at(OVER)]), Exposure::Covered);
        assert_eq!(answer(&[]), Exposure::Visible);
    }

    #[test]
    fn a_partly_covered_region_stays_visible() {
        let half = Rect::new(0, 0, 800, 1080);
        assert_eq!(answer(&[Fake::at(half)]), Exposure::Visible);
    }

    #[test]
    fn several_windows_cover_together() {
        let left = Fake::at(Rect::new(0, 0, 800, 1080));
        let right = Fake::at(Rect::new(800, 0, 1920, 1080));
        let elsewhere = Fake::at(Rect::new(1500, 900, 1900, 1000));
        assert_eq!(answer(&[left, elsewhere, right]), Exposure::Covered);
        assert_eq!(answer(&[left, elsewhere]), Exposure::Visible);
    }

    #[test]
    fn windows_that_hide_nothing_for_sure_do_not_cover() {
        let covering = Fake::at(OVER);
        let cases = [
            Fake {
                shell: true,
                ..covering
            },
            Fake {
                visible: false,
                ..covering
            },
            Fake {
                same_process: true,
                ..covering
            },
            Fake {
                minimized: true,
                ..covering
            },
            Fake {
                cloaked: true,
                ..covering
            },
            Fake {
                click_through: true,
                ..covering
            },
            Fake {
                frame: None,
                ..covering
            },
            Fake {
                frame: Some(Rect::new(500, 500, 500, 900)),
                ..covering
            },
            Fake {
                shape: Shape::Complex,
                ..covering
            },
        ];
        for case in cases {
            assert_eq!(occluder(&case), None, "{case:?}");
            assert_eq!(answer(&[case]), Exposure::Visible, "{case:?}");
        }
    }

    #[test]
    fn layered_windows_cover_only_when_clearly_opaque() {
        let covering = Fake::at(OVER);
        let layered = |layering| Fake {
            layering,
            ..covering
        };
        let opaque = Layering::Attributes {
            alpha: Some(255),
            color_key: false,
        };
        assert_eq!(occluder(&layered(opaque)), Some(OVER));
        let see_through = [
            Layering::Attributes {
                alpha: Some(254),
                color_key: false,
            },
            Layering::Attributes {
                alpha: None,
                color_key: false,
            },
            Layering::Attributes {
                alpha: Some(255),
                color_key: true,
            },
            Layering::Attributes {
                alpha: None,
                color_key: true,
            },
            Layering::PerPixel,
        ];
        for layering in see_through {
            assert_eq!(occluder(&layered(layering)), None, "{layering:?}");
        }
    }

    #[test]
    fn a_rectangular_window_region_clips_the_frame() {
        let shaped = Fake {
            shape: Shape::Rect(Rect::new(300, 200, 800, 800)),
            ..Fake::at(OVER)
        };
        assert_eq!(occluder(&shaped), Some(Rect::new(300, 200, 800, 800)));
        assert_eq!(answer(&[shaped]), Exposure::Visible);
        let outside = Fake {
            shape: Shape::Rect(Rect::new(0, 0, 100, 100)),
            ..Fake::at(OVER)
        };
        assert_eq!(occluder(&outside), None);
    }

    #[test]
    fn the_session_and_the_window_come_before_occlusion() {
        let covering = [Fake::at(OVER)];
        let cases = [
            (
                Session {
                    locked: true,
                    display_off: true,
                },
                SHOWN,
                Exposure::SessionLocked,
            ),
            (
                Session {
                    locked: false,
                    display_off: true,
                },
                Watched {
                    minimized: true,
                    ..SHOWN
                },
                Exposure::DisplayOff,
            ),
            (
                Session::default(),
                Watched {
                    shown: false,
                    minimized: true,
                    cloaked: true,
                },
                Exposure::Hidden,
            ),
            (
                Session::default(),
                Watched {
                    minimized: true,
                    cloaked: true,
                    ..SHOWN
                },
                Exposure::Minimized,
            ),
            (
                Session::default(),
                Watched {
                    cloaked: true,
                    ..SHOWN
                },
                Exposure::Cloaked,
            ),
        ];
        for (session, watched, expected) in cases {
            let found = exposure(
                session,
                watched,
                Some(REGION),
                &[DISPLAY],
                Some(&mut covering.iter().copied()),
            );
            assert_eq!(found, expected);
        }
    }

    #[test]
    fn what_cannot_be_placed_is_visible() {
        let covering = [Fake::at(OVER)];
        let not_found = exposure::<Fake>(Session::default(), SHOWN, Some(REGION), &[DISPLAY], None);
        assert_eq!(not_found, Exposure::Visible);
        let no_region = exposure(
            Session::default(),
            SHOWN,
            None,
            &[DISPLAY],
            Some(&mut covering.iter().copied()),
        );
        assert_eq!(no_region, Exposure::Visible);
        let empty_region = exposure(
            Session::default(),
            SHOWN,
            Some(Rect::new(10, 10, 10, 10)),
            &[DISPLAY],
            Some(&mut covering.iter().copied()),
        );
        assert_eq!(empty_region, Exposure::Visible);
    }

    #[test]
    fn a_region_off_every_display_is_off_screen() {
        let off = exposure::<Fake>(
            Session::default(),
            SHOWN,
            Some(Rect::new(-900, 100, -100, 500)),
            &[DISPLAY],
            Some(&mut std::iter::empty()),
        );
        assert_eq!(off, Exposure::OffScreen);
    }

    #[test]
    fn a_region_on_a_second_display_is_covered_by_a_window_there() {
        // The owner's case: the preview on a second display, left of the
        // primary, under another window.
        let second = Rect::new(-2560, -360, 0, 1080);
        let region = Rect::new(-2000, 0, -1000, 600);
        let over = [Fake::at(Rect::new(-2400, -300, -600, 900))];
        let found = exposure(
            Session::default(),
            SHOWN,
            Some(region),
            &[DISPLAY, second],
            Some(&mut over.iter().copied()),
        );
        assert_eq!(found, Exposure::Covered);
        // The window on the primary display does not cover it.
        let elsewhere = [Fake::at(Rect::new(0, 0, 1920, 1080))];
        let found = exposure(
            Session::default(),
            SHOWN,
            Some(region),
            &[DISPLAY, second],
            Some(&mut elsewhere.iter().copied()),
        );
        assert_eq!(found, Exposure::Visible);
    }

    #[test]
    fn a_region_straddling_two_displays_needs_both_parts_covered() {
        let second = Rect::new(1920, 0, 3840, 1080);
        let region = Rect::new(1700, 100, 2200, 500);
        let first_part = Fake::at(Rect::new(1600, 0, 1920, 1080));
        let second_part = Fake::at(Rect::new(1920, 0, 2300, 1080));
        let answer = |windows: &[Fake]| {
            exposure(
                Session::default(),
                SHOWN,
                Some(region),
                &[DISPLAY, second],
                Some(&mut windows.iter().copied()),
            )
        };
        assert_eq!(answer(&[first_part]), Exposure::Visible);
        assert_eq!(answer(&[first_part, second_part]), Exposure::Covered);
    }

    #[test]
    fn covering_stops_reading_the_windows_below() {
        let mut read = 0;
        let windows = [Fake::at(OVER), Fake::at(OVER), Fake::at(OVER)];
        let mut counted = windows.iter().copied().inspect(|_| read += 1);
        let found = exposure(
            Session::default(),
            SHOWN,
            Some(REGION),
            &[DISPLAY],
            Some(&mut counted),
        );
        assert_eq!(found, Exposure::Covered);
        assert_eq!(read, 1);
    }

    #[test]
    fn display_notifications_decode_off_on_and_dimmed() {
        assert_eq!(display_off(&0u32.to_ne_bytes()), Some(true));
        assert_eq!(display_off(&1u32.to_ne_bytes()), Some(false));
        assert_eq!(display_off(&2u32.to_ne_bytes()), Some(false));
        assert_eq!(display_off(&3u32.to_ne_bytes()), None);
        assert_eq!(display_off(&[0, 0]), None);
        assert_eq!(display_off(&[]), None);
    }

    #[test]
    fn session_events_decode_lock_and_unlock_only() {
        assert_eq!(session_locked(7), Some(true));
        assert_eq!(session_locked(8), Some(false));
        for other in [0, 1, 2, 5, 6, 9, 10] {
            assert_eq!(session_locked(other), None);
        }
    }
}
