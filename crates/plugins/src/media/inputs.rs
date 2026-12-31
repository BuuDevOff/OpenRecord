//! What one plugin is told of the keyboard, the mouse and the gamepads
//! (ADR-0461). What may be told is decided in
//! [`InputShare`](openrecord_application::services::input_share::InputShare).

use std::time::{Duration, Instant};

use openrecord_application::ports::input_watch::{InputEvent, InputKinds};
use openrecord_application::services::input_share::Round;

use super::{send, PluginMedia, Wire};
use crate::protocol::{HostMessage, Input};

/// How long after a source was last drawn it still counts as shown: a few
/// frames of the slowest canvas.
const SHOWN_FOR: Duration = Duration::from_millis(500);

#[derive(Debug, Default)]
pub(super) struct Inputs {
    /// What the process that runs asked for.
    asked: Option<InputKinds>,
    /// The time last asked a picture of, and when it was.
    drawn: Option<(Duration, Instant)>,
    /// The process was told that nothing is told.
    paused: bool,
    /// Something did not fit in its queue: what it holds is let go before
    /// it is told more.
    lost: bool,
}

impl Inputs {
    /// A source that shows the plugin asked for the picture of `time`.
    pub(super) fn drawn(&mut self, time: Duration, now: Instant) {
        self.drawn = Some((time, now));
    }

    fn is_shown(&self, now: Instant) -> bool {
        let recent = |(_, at)| now.saturating_duration_since(at) <= SHOWN_FOR;
        self.drawn.is_some_and(recent)
    }

    /// `now` on the clock of the pictures.
    fn clock(&self, now: Instant) -> u64 {
        self.drawn.map_or(0, |(time, at)| {
            let time = time + now.saturating_duration_since(at);
            u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
        })
    }

    /// Say whether anything is told, unless the process knows.
    fn say(&mut self, wire: &Wire, paused: bool) -> bool {
        if self.paused != paused {
            let said = send(&wire.outbound, HostMessage::InputsPaused { paused }.into());
            if said.is_err() {
                return false;
            }
            self.paused = paused;
        }
        true
    }

    fn tell(&mut self, wire: &Wire, round: &Round, now: Instant) {
        let Some(kinds) = self.asked else {
            return;
        };
        if self.lost {
            if !self.say(wire, true) {
                return;
            }
            self.lost = false;
        }
        let open = round.open && kinds.any() && self.is_shown(now);
        if !self.say(wire, !open) {
            self.lost = true;
            return;
        }
        if !open {
            return;
        }
        let events = round.events.iter().filter(|event| kinds.has(event));
        let events: Vec<Input> = events.map(written).collect();
        if events.is_empty() {
            return;
        }
        let time_us = self.clock(now);
        let message = HostMessage::Inputs { time_us, events };
        self.lost = send(&wire.outbound, message.into()).is_err();
    }

    /// The process changed.
    pub(super) fn clear(&mut self) {
        *self = Self {
            drawn: self.drawn,
            ..Self::default()
        };
    }
}

/// `event` as a plugin is told it.
fn written(event: &InputEvent) -> Input {
    match *event {
        InputEvent::Key { code, down } => Input::Key {
            code: code.to_owned(),
            down,
        },
        InputEvent::Button { button, down } => Input::Button { button, down },
        InputEvent::Move { dx, dy } => Input::Move { dx, dy },
        InputEvent::Wheel { dy } => Input::Wheel { dy },
        InputEvent::PadButton { pad, button, down } => Input::PadButton {
            pad,
            button: button.to_owned(),
            down,
        },
        InputEvent::PadAxis { pad, axis, value } => Input::PadAxis {
            pad,
            axis: axis.to_owned(),
            value,
        },
    }
}

impl PluginMedia {
    /// The process asked to be told of `kinds`; none stops it. Its
    /// permission was checked by its supervisor.
    pub(crate) fn watch_inputs(&self, kinds: InputKinds) {
        self.state().inputs.asked = Some(kinds);
    }

    /// What the process that runs asked to be told of, and whether a source
    /// of it is shown at `now`; `None` when it asked for nothing.
    #[must_use]
    pub fn inputs_asked(&self, now: Instant) -> Option<(InputKinds, bool)> {
        let state = self.state();
        state.wire.as_ref()?;
        let kinds = state.inputs.asked.filter(|kinds| kinds.any())?;
        Some((kinds, state.inputs.is_shown(now)))
    }

    /// Tell the process `round`, as far as it asked and is shown.
    pub fn tell_inputs(&self, round: &Round, now: Instant) {
        let mut state = self.state();
        let super::State { inputs, wire, .. } = &mut *state;
        if let Some(wire) = wire {
            inputs.tell(wire, round, now);
        }
    }
}

#[cfg(test)]
#[path = "inputs_tests.rs"]
mod tests;
