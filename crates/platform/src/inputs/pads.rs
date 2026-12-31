//! What changed on a gamepad between two reads.

use openrecord_application::ports::input_watch::InputEvent;

/// The least an axis has to move to be told: 1 % of its way. A stick at
/// rest is never quite still.
const STEP: i32 = 328;
const MOST: i16 = 32_767;

/// The buttons of XInput and their names in the protocol. It does not give
/// the one in the middle, `guide`.
const BUTTONS: [(u16, &str); 14] = [
    (0x1000, "south"),
    (0x2000, "east"),
    (0x4000, "west"),
    (0x8000, "north"),
    (0x0100, "l1"),
    (0x0200, "r1"),
    (0x0040, "l3"),
    (0x0080, "r3"),
    (0x0020, "select"),
    (0x0010, "start"),
    (0x0001, "up"),
    (0x0002, "down"),
    (0x0004, "left"),
    (0x0008, "right"),
];

const AXES: [&str; 6] = ["lx", "ly", "rx", "ry", "l2", "r2"];

/// A gamepad at one moment, or as it was last told.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Pad {
    buttons: u16,
    /// In the order of [`AXES`].
    axes: [i16; 6],
}

impl Pad {
    /// From what XInput gives: the sticks up being more, the triggers 0 to
    /// 255.
    pub(super) fn new(
        buttons: u16,
        left: (i16, i16),
        right: (i16, i16),
        triggers: [u8; 2],
    ) -> Self {
        let along = |value: i16| value.max(-MOST);
        let down = |value: i16| -along(value);
        let pulled =
            |value: u8| i16::try_from(i32::from(value) * i32::from(MOST) / 255).unwrap_or(MOST);
        Self {
            buttons,
            axes: [
                along(left.0),
                down(left.1),
                along(right.0),
                down(right.1),
                pulled(triggers[0]),
                pulled(triggers[1]),
            ],
        }
    }

    /// What to tell of gamepad `pad` now that it is as `now`; `self` becomes
    /// what was told.
    pub(super) fn follow(&mut self, pad: u8, now: Self) -> Vec<InputEvent> {
        let mut events = Vec::new();
        for (flag, button) in BUTTONS {
            if (self.buttons ^ now.buttons) & flag != 0 {
                events.push(InputEvent::PadButton {
                    pad,
                    button,
                    down: now.buttons & flag != 0,
                });
            }
        }
        self.buttons = now.buttons;
        for ((told, value), axis) in self.axes.iter_mut().zip(now.axes).zip(AXES) {
            let far = (i32::from(value) - i32::from(*told)).abs() >= STEP;
            let at_an_end = matches!(value, 0 | MOST) || value == -MOST;
            if *told != value && (far || at_an_end) {
                *told = value;
                events.push(InputEvent::PadAxis { pad, axis, value });
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(buttons: u16, x: i16, y: i16) -> Pad {
        Pad::new(buttons, (x, y), (0, 0), [0, 0])
    }

    #[test]
    fn only_what_changed_is_told() {
        let mut told = Pad::default();
        let events = told.follow(1, pad(0x1000 | 0x0001, 0, 0));
        let expected =
            [("south", true), ("up", true)].map(|(button, down)| InputEvent::PadButton {
                pad: 1,
                button,
                down,
            });
        assert_eq!(events, expected);
        assert_eq!(told.follow(1, pad(0x1001, 0, 0)), []);
        let events = told.follow(1, pad(0x0001, 0, 0));
        let up = InputEvent::PadButton {
            pad: 1,
            button: "south",
            down: false,
        };
        assert_eq!(events, [up]);
    }

    #[test]
    fn down_is_more_and_a_trigger_goes_all_the_way() {
        let now = Pad::new(0, (i16::MIN, i16::MIN), (0, 100), [255, 0]);
        assert_eq!(now.axes, [-32_767, 32_767, 0, -100, 32_767, 0]);
    }

    #[test]
    fn a_stick_that_trembles_is_not_told() {
        let mut told = Pad::default();
        assert_eq!(told.follow(0, pad(0, 300, 0)), []);
        assert_eq!(told.follow(0, pad(0, 400, 0)).len(), 1);
        assert_eq!(told.follow(0, pad(0, 200, 0)), []);
        // Back at rest is always told.
        assert_eq!(told.follow(0, pad(0, 0, 0)).len(), 1);
    }

    #[test]
    fn a_gamepad_that_goes_lets_go_of_everything() {
        let mut told = Pad::default();
        told.follow(0, pad(0x1000, 20_000, 0));
        assert_eq!(told.follow(0, Pad::default()).len(), 2);
        assert!(told == Pad::default());
    }
}
