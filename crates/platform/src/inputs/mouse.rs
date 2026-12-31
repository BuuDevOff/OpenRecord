//! What Raw Input says of a mouse, as it is told.

use openrecord_application::ports::input_watch::InputEvent;

/// `MOUSE_MOVE_ABSOLUTE`: the place on the screen and not how far it moved.
const ABSOLUTE: u16 = 1;
/// `RI_MOUSE_WHEEL`.
const WHEEL: u16 = 0x0400;
/// The whole of the screen, for a place.
const WHOLE: i64 = 65_535;

/// The flag of a button going down, the next one being of it going up, and
/// its number.
const BUTTONS: [(u16, u8); 5] = [
    (0x0001, 1),
    (0x0004, 2),
    (0x0010, 3),
    (0x0040, 4),
    (0x0100, 5),
];

/// What Raw Input says of a mouse.
#[derive(Clone, Copy, Default)]
pub(super) struct RawMove {
    pub(super) flags: u16,
    pub(super) buttons: u16,
    /// How far the wheel turned, up being more.
    pub(super) wheel: i16,
    pub(super) x: i32,
    pub(super) y: i32,
}

/// Remembers where a pen or a remote desktop put the pointer, to say how
/// far it moved.
#[derive(Debug, Default)]
pub(super) struct Mouse {
    place: Option<(i32, i32)>,
}

impl Mouse {
    /// What `raw` tells, on a screen of `screen` pixels, one after the other.
    pub(super) fn events(&mut self, raw: RawMove, screen: (i32, i32)) -> Vec<InputEvent> {
        let mut events = Vec::new();
        let (dx, dy) = self.moved(raw, screen);
        if (dx, dy) != (0, 0) {
            events.push(InputEvent::Move { dx, dy });
        }
        for (down, button) in BUTTONS {
            for (flag, down) in [(down, true), (down << 1, false)] {
                if raw.buttons & flag != 0 {
                    events.push(InputEvent::Button { button, down });
                }
            }
        }
        if raw.buttons & WHEEL != 0 && raw.wheel != 0 {
            events.push(InputEvent::Wheel {
                dy: -i32::from(raw.wheel),
            });
        }
        events
    }

    fn moved(&mut self, raw: RawMove, screen: (i32, i32)) -> (i32, i32) {
        if raw.flags & ABSOLUTE == 0 {
            return (raw.x, raw.y);
        }
        let on = |place: i32, size: i32| {
            i32::try_from(i64::from(place) * i64::from(size) / WHOLE).unwrap_or(0)
        };
        let now = (on(raw.x, screen.0), on(raw.y, screen.1));
        let before = self.place.replace(now).unwrap_or(now);
        (
            now.0.saturating_sub(before.0),
            now.1.saturating_sub(before.1),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: (i32, i32) = (1920, 1080);

    fn told(raw: RawMove) -> Vec<InputEvent> {
        Mouse::default().events(raw, SCREEN)
    }

    #[test]
    fn a_move_a_press_and_a_turn_of_the_wheel() {
        let raw = RawMove {
            buttons: 0x0001 | 0x0008 | WHEEL,
            wheel: 120,
            x: 3,
            y: -4,
            ..RawMove::default()
        };
        let expected = [
            InputEvent::Move { dx: 3, dy: -4 },
            InputEvent::Button {
                button: 1,
                down: true,
            },
            InputEvent::Button {
                button: 2,
                down: false,
            },
            // Turned up: less than nothing down.
            InputEvent::Wheel { dy: -120 },
        ];
        assert_eq!(told(raw), expected);
        assert_eq!(told(RawMove::default()), []);
    }

    #[test]
    fn the_buttons_have_the_numbers_of_the_protocol() {
        for (flag, button, down) in [
            (0x0010, 3, true),
            (0x0020, 3, false),
            (0x0040, 4, true),
            (0x0200, 5, false),
        ] {
            let raw = RawMove {
                buttons: flag,
                ..RawMove::default()
            };
            assert_eq!(told(raw), [InputEvent::Button { button, down }]);
        }
    }

    #[test]
    fn a_place_becomes_how_far_it_moved() {
        let mut mouse = Mouse::default();
        let at = |x, y| RawMove {
            flags: ABSOLUTE,
            x,
            y,
            ..RawMove::default()
        };
        assert_eq!(mouse.events(at(0, 0), SCREEN), [], "the first one");
        let events = mouse.events(at(65_535, 65_535), SCREEN);
        assert_eq!(events, [InputEvent::Move { dx: 1920, dy: 1080 }]);
        assert_eq!(mouse.events(at(65_535, 65_535), SCREEN), []);
    }
}
