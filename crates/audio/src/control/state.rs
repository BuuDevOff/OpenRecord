//! Pure state machine of the control thread: which source to open, when
//! to follow a new default endpoint, when to reopen after a loss
//! (ADR-0019).
//!
//! It performs no I/O and reads no clock: the caller passes the time and
//! executes the returned actions, then reports their outcome. Tests can
//! therefore drive hours of hotplug in microseconds.
//!
//! Rules:
//!
//! - a source following a default endpoint switches when the console
//!   default of its flow changes; the new stream opens before the old one
//!   closes;
//! - a lost stream (device removed, disabled, invalidated) waits and
//!   retries with a backoff of 0.25, 0.5, 1, 2 then 5 s, and never more
//!   than 1 s for an application, a network source or a plugin
//!   (ADR-0323, ADR-0342): no notification says that one started to
//!   play;
//! - any endpoint that appears or becomes active retries the waiting
//!   sources at once;
//! - a format change of the endpoint in use reopens the stream;
//! - a failed switch keeps the stream that is running and is retried
//!   with the same backoff until it succeeds or is no longer needed.

use std::collections::BTreeMap;
use std::time::Duration;

use openrecord_application::ports::audio::{
    is_application_endpoint, is_network_endpoint, is_plugin_endpoint, AudioDeviceEvent,
    AudioEndpointId, AudioFlow, DeviceRole, EndpointSelector, EndpointState, StreamEnd, StreamMode,
};
use openrecord_application::ports::audio_engine::SourceKey;

/// Delays between reopen attempts; the last one repeats.
pub const BACKOFF: [Duration; 5] = [
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
];

/// Longest delay between two attempts to open an application or a network
/// source.
pub const APPLICATION_RETRY: Duration = Duration::from_secs(1);

/// Delay before attempt number `attempt` (0-based).
#[must_use]
pub fn backoff(attempt: u32) -> Duration {
    BACKOFF[(attempt as usize).min(BACKOFF.len() - 1)]
}

/// Where a source stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    /// An open was requested; its outcome is pending.
    Starting,
    /// Streaming from `endpoint`.
    Running {
        /// The endpoint in use.
        endpoint: AudioEndpointId,
    },
    /// No stream; the next attempt is due at `retry_at`.
    Waiting {
        /// Attempts made since the source was last running.
        attempt: u32,
        /// Engine time of the next attempt.
        retry_at: Duration,
    },
}

/// Something the control thread observed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// A source entered the plan, or its endpoint or mode changed.
    Upsert {
        /// The source.
        key: SourceKey,
        /// Endpoint wanted.
        selector: EndpointSelector,
        /// Stream mode.
        mode: StreamMode,
    },
    /// A source left the plan.
    Remove {
        /// The source.
        key: SourceKey,
    },
    /// A device notification.
    Device(AudioDeviceEvent),
    /// Notifications were lost; the defaults were read again.
    Rescan {
        /// Current console default render endpoint.
        render_default: Option<AudioEndpointId>,
        /// Current console default capture endpoint.
        capture_default: Option<AudioEndpointId>,
    },
    /// The stream of a source ended on its own.
    StreamEnded {
        /// The source.
        key: SourceKey,
        /// Why.
        end: StreamEnd,
    },
    /// An open requested by [`Action::Open`] succeeded.
    Opened {
        /// The source.
        key: SourceKey,
        /// The endpoint now in use.
        endpoint: AudioEndpointId,
    },
    /// An open requested by [`Action::Open`] failed.
    OpenFailed {
        /// The source.
        key: SourceKey,
    },
    /// Time passed.
    Tick,
}

/// Something the caller must do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Resolve the source's selector and open a stream; if one is
    /// running, switch to the new one only once it has started.
    Open(SourceKey),
    /// Stop the stream of the source, if any. The source stays in the
    /// mix and outputs silence.
    Close(SourceKey),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Source {
    selector: EndpointSelector,
    mode: StreamMode,
    phase: Phase,
    /// A switch that failed while the old stream kept running: attempts
    /// so far and when to try again.
    switch_retry: Option<(u32, Duration)>,
}

impl Source {
    /// Delay before attempt number `attempt` to open this source.
    fn retry_in(&self, attempt: u32) -> Duration {
        let delay = backoff(attempt);
        match &self.selector {
            EndpointSelector::Device(device)
                if is_application_endpoint(&device.id)
                    || is_network_endpoint(&device.id)
                    || is_plugin_endpoint(&device.id) =>
            {
                delay.min(APPLICATION_RETRY)
            }
            _ => delay,
        }
    }
}

/// The state machine.
#[derive(Debug, Default)]
pub struct ControlState {
    sources: BTreeMap<SourceKey, Source>,
}

impl ControlState {
    /// An empty state.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Phase of `key`.
    #[must_use]
    pub fn phase(&self, key: SourceKey) -> Option<&Phase> {
        self.sources.get(&key).map(|s| &s.phase)
    }

    /// Selector and mode of `key`.
    #[must_use]
    pub fn target(&self, key: SourceKey) -> Option<(&EndpointSelector, StreamMode)> {
        self.sources.get(&key).map(|s| (&s.selector, s.mode))
    }

    /// Feed one input observed at engine time `now`.
    pub fn handle(&mut self, now: Duration, input: Input) -> Vec<Action> {
        let mut actions = Vec::new();
        match input {
            Input::Upsert {
                key,
                selector,
                mode,
            } => {
                let changed = self
                    .sources
                    .get(&key)
                    .is_none_or(|s| s.selector != selector || s.mode != mode);
                if changed {
                    let phase = match self.sources.get(&key).map(|s| &s.phase) {
                        // Keep a running stream until its replacement starts.
                        Some(running @ Phase::Running { .. }) => running.clone(),
                        _ => Phase::Starting,
                    };
                    self.sources.insert(
                        key,
                        Source {
                            selector,
                            mode,
                            phase,
                            switch_retry: None,
                        },
                    );
                    actions.push(Action::Open(key));
                }
            }
            Input::Remove { key } => {
                if self.sources.remove(&key).is_some() {
                    actions.push(Action::Close(key));
                }
            }
            Input::Opened { key, endpoint } => {
                if let Some(source) = self.sources.get_mut(&key) {
                    source.phase = Phase::Running { endpoint };
                    source.switch_retry = None;
                }
            }
            Input::OpenFailed { key } => {
                if let Some(source) = self.sources.get_mut(&key) {
                    if matches!(source.phase, Phase::Running { .. }) {
                        let attempt = source.switch_retry.map_or(0, |(a, _)| a + 1);
                        source.switch_retry = Some((attempt, now + source.retry_in(attempt)));
                    }
                    source.phase = match source.phase {
                        Phase::Running { .. } => source.phase.clone(),
                        Phase::Waiting { attempt, .. } => Phase::Waiting {
                            attempt: attempt + 1,
                            retry_at: now + source.retry_in(attempt + 1),
                        },
                        Phase::Starting => lost(now),
                    };
                }
            }
            Input::StreamEnded { key, end } => {
                if end != StreamEnd::Stopped {
                    if let Some(source) = self.sources.get_mut(&key) {
                        if matches!(source.phase, Phase::Running { .. }) {
                            source.phase = lost(now);
                            source.switch_retry = None;
                            actions.push(Action::Close(key));
                        }
                    }
                }
            }
            Input::Device(event) => self.on_device(now, &event, &mut actions),
            Input::Rescan {
                render_default,
                capture_default,
            } => {
                for (flow, id) in [
                    (AudioFlow::Render, render_default),
                    (AudioFlow::Capture, capture_default),
                ] {
                    self.on_default_changed(flow, id.as_ref(), &mut actions);
                }
                self.retry_waiting(&mut actions);
            }
            Input::Tick => {
                for (key, source) in &mut self.sources {
                    let due = match (&source.phase, source.switch_retry) {
                        (Phase::Waiting { retry_at, .. }, _) => *retry_at <= now,
                        (Phase::Running { .. }, Some((_, retry_at))) => retry_at <= now,
                        _ => false,
                    };
                    if due {
                        actions.push(Action::Open(*key));
                    }
                }
            }
        }
        actions
    }

    fn on_device(&mut self, now: Duration, event: &AudioDeviceEvent, actions: &mut Vec<Action>) {
        match event {
            AudioDeviceEvent::DefaultChanged { flow, role, id } => {
                if *role == DeviceRole::Console {
                    self.on_default_changed(*flow, id.as_ref(), actions);
                }
            }
            AudioDeviceEvent::Removed(id) => self.on_gone(now, id, actions),
            AudioDeviceEvent::StateChanged { id, state } if *state != EndpointState::Active => {
                self.on_gone(now, id, actions);
            }
            AudioDeviceEvent::Added(_) | AudioDeviceEvent::StateChanged { .. } => {
                self.retry_waiting(actions);
            }
            AudioDeviceEvent::FormatChanged(id) => {
                for (key, source) in &self.sources {
                    if matches!(&source.phase, Phase::Running { endpoint } if endpoint == id) {
                        actions.push(Action::Open(*key));
                    }
                }
            }
        }
    }

    fn on_default_changed(
        &mut self,
        flow: AudioFlow,
        id: Option<&AudioEndpointId>,
        actions: &mut Vec<Action>,
    ) {
        let Some(id) = id else {
            // No default any more: the running stream ends on its own if
            // its device went away.
            return;
        };
        for (key, source) in &mut self.sources {
            if source.selector != EndpointSelector::Default(flow) {
                continue;
            }
            match &source.phase {
                // Back on the endpoint in use: a pending switch is moot.
                Phase::Running { endpoint } if endpoint == id => source.switch_retry = None,
                Phase::Running { .. } => actions.push(Action::Open(*key)),
                Phase::Waiting { .. } => {
                    source.phase = Phase::Starting;
                    actions.push(Action::Open(*key));
                }
                Phase::Starting => {}
            }
        }
    }

    fn on_gone(&mut self, now: Duration, id: &AudioEndpointId, actions: &mut Vec<Action>) {
        for (key, source) in &mut self.sources {
            if matches!(&source.phase, Phase::Running { endpoint } if endpoint == id) {
                source.phase = lost(now);
                source.switch_retry = None;
                actions.push(Action::Close(*key));
            }
        }
    }

    fn retry_waiting(&mut self, actions: &mut Vec<Action>) {
        for (key, source) in &mut self.sources {
            if matches!(source.phase, Phase::Waiting { .. }) {
                source.phase = Phase::Starting;
                actions.push(Action::Open(*key));
            }
        }
    }
}

fn lost(now: Duration) -> Phase {
    Phase::Waiting {
        attempt: 0,
        retry_at: now + backoff(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openrecord_application::ports::audio::DeviceRef;

    const KEY: SourceKey = SourceKey(1);

    fn id(s: &str) -> AudioEndpointId {
        AudioEndpointId::new(s)
    }

    fn assert_none(actions: &[Action]) {
        assert_eq!(actions, &[] as &[Action]);
    }

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    fn desktop(state: &mut ControlState) {
        let actions = state.handle(
            ms(0),
            Input::Upsert {
                key: KEY,
                selector: EndpointSelector::Default(AudioFlow::Render),
                mode: StreamMode::Loopback,
            },
        );
        assert_eq!(actions, vec![Action::Open(KEY)]);
        state.handle(
            ms(0),
            Input::Opened {
                key: KEY,
                endpoint: id("speakers"),
            },
        );
    }

    #[test]
    fn an_application_that_stays_away_is_tried_every_second() {
        let mut state = ControlState::new();
        state.handle(
            ms(0),
            Input::Upsert {
                key: KEY,
                selector: EndpointSelector::Device(
                    openrecord_application::ports::audio::application_device("game.exe"),
                ),
                mode: StreamMode::Capture,
            },
        );
        let mut now = ms(0);
        for _ in 0..12 {
            state.handle(now, Input::OpenFailed { key: KEY });
            let Some(Phase::Waiting { retry_at, .. }) = state.phase(KEY) else {
                panic!("it waits");
            };
            let due = *retry_at;
            assert!(due <= now + APPLICATION_RETRY, "{due:?} after {now:?}");
            assert_eq!(state.handle(due, Input::Tick), vec![Action::Open(KEY)]);
            now = due;
        }
    }

    #[test]
    fn follows_the_console_default_only() {
        let mut state = ControlState::new();
        desktop(&mut state);
        let event = |role, endpoint: &str| {
            Input::Device(AudioDeviceEvent::DefaultChanged {
                flow: AudioFlow::Render,
                role,
                id: Some(id(endpoint)),
            })
        };
        assert_none(&state.handle(ms(1), event(DeviceRole::Communications, "headset")));
        assert_none(&state.handle(ms(1), event(DeviceRole::Console, "speakers")));
        assert_eq!(
            state.handle(ms(1), event(DeviceRole::Console, "headset")),
            vec![Action::Open(KEY)]
        );
        // Until the switch succeeds the old stream is still the one running.
        assert_eq!(
            state.phase(KEY),
            Some(&Phase::Running {
                endpoint: id("speakers")
            })
        );
        state.handle(
            ms(2),
            Input::Opened {
                key: KEY,
                endpoint: id("headset"),
            },
        );
        // A capture default change does not concern a render source.
        assert_none(&state.handle(
            ms(3),
            Input::Device(AudioDeviceEvent::DefaultChanged {
                flow: AudioFlow::Capture,
                role: DeviceRole::Console,
                id: Some(id("mic")),
            }),
        ));
    }

    #[test]
    fn a_removed_device_waits_with_backoff_and_returns_when_re_added() {
        let mut state = ControlState::new();
        desktop(&mut state);
        assert_eq!(
            state.handle(
                ms(100),
                Input::Device(AudioDeviceEvent::Removed(id("speakers")))
            ),
            vec![Action::Close(KEY)]
        );
        assert_none(&state.handle(ms(300), Input::Tick));
        assert_eq!(state.handle(ms(350), Input::Tick), vec![Action::Open(KEY)]);
        // Nothing to open: the backoff grows.
        state.handle(ms(350), Input::OpenFailed { key: KEY });
        assert_eq!(
            state.phase(KEY),
            Some(&Phase::Waiting {
                attempt: 1,
                retry_at: ms(850)
            })
        );
        state.handle(ms(850), Input::OpenFailed { key: KEY });
        state.handle(ms(850), Input::OpenFailed { key: KEY });
        state.handle(ms(850), Input::OpenFailed { key: KEY });
        state.handle(ms(850), Input::OpenFailed { key: KEY });
        assert_eq!(
            state.phase(KEY),
            Some(&Phase::Waiting {
                attempt: 5,
                retry_at: ms(5_850)
            })
        );
        // The device comes back: retried at once.
        assert_eq!(
            state.handle(
                ms(900),
                Input::Device(AudioDeviceEvent::Added(id("speakers")))
            ),
            vec![Action::Open(KEY)]
        );
        state.handle(
            ms(900),
            Input::Opened {
                key: KEY,
                endpoint: id("speakers"),
            },
        );
        assert!(matches!(state.phase(KEY), Some(Phase::Running { .. })));
    }

    #[test]
    fn an_invalidated_stream_is_reopened() {
        let mut state = ControlState::new();
        desktop(&mut state);
        assert_none(&state.handle(
            ms(5),
            Input::StreamEnded {
                key: KEY,
                end: StreamEnd::Stopped,
            },
        ));
        assert_eq!(
            state.handle(
                ms(5),
                Input::StreamEnded {
                    key: KEY,
                    end: StreamEnd::DeviceLost
                }
            ),
            vec![Action::Close(KEY)]
        );
        assert_eq!(state.handle(ms(255), Input::Tick), vec![Action::Open(KEY)]);
    }

    #[test]
    fn a_format_change_reopens_and_a_failed_switch_keeps_the_stream() {
        let mut state = ControlState::new();
        desktop(&mut state);
        assert_none(&state.handle(
            ms(1),
            Input::Device(AudioDeviceEvent::FormatChanged(id("other"))),
        ));
        assert_eq!(
            state.handle(
                ms(1),
                Input::Device(AudioDeviceEvent::FormatChanged(id("speakers")))
            ),
            vec![Action::Open(KEY)]
        );
        state.handle(ms(2), Input::OpenFailed { key: KEY });
        assert_eq!(
            state.phase(KEY),
            Some(&Phase::Running {
                endpoint: id("speakers")
            })
        );
    }

    #[test]
    fn a_failed_switch_is_retried_with_backoff_until_it_succeeds() {
        let mut state = ControlState::new();
        desktop(&mut state);
        let to_headset = Input::Device(AudioDeviceEvent::DefaultChanged {
            flow: AudioFlow::Render,
            role: DeviceRole::Console,
            id: Some(id("headset")),
        });
        assert_eq!(state.handle(ms(0), to_headset), vec![Action::Open(KEY)]);
        state.handle(ms(0), Input::OpenFailed { key: KEY });
        assert_none(&state.handle(ms(200), Input::Tick));
        assert_eq!(state.handle(ms(250), Input::Tick), vec![Action::Open(KEY)]);
        state.handle(ms(250), Input::OpenFailed { key: KEY });
        assert_none(&state.handle(ms(700), Input::Tick));
        assert_eq!(state.handle(ms(750), Input::Tick), vec![Action::Open(KEY)]);
        state.handle(
            ms(750),
            Input::Opened {
                key: KEY,
                endpoint: id("headset"),
            },
        );
        assert_none(&state.handle(ms(10_000), Input::Tick));

        // A switch that becomes moot is not retried.
        let back = Input::Device(AudioDeviceEvent::DefaultChanged {
            flow: AudioFlow::Render,
            role: DeviceRole::Console,
            id: Some(id("speakers")),
        });
        assert_eq!(state.handle(ms(11_000), back), vec![Action::Open(KEY)]);
        state.handle(ms(11_000), Input::OpenFailed { key: KEY });
        let again = Input::Device(AudioDeviceEvent::DefaultChanged {
            flow: AudioFlow::Render,
            role: DeviceRole::Console,
            id: Some(id("headset")),
        });
        assert_none(&state.handle(ms(11_100), again));
        assert_none(&state.handle(ms(20_000), Input::Tick));
    }

    #[test]
    fn specific_devices_do_not_follow_defaults_and_rescans_catch_up() {
        let mut state = ControlState::new();
        let selector = EndpointSelector::Device(DeviceRef {
            flow: AudioFlow::Render,
            id: id("hdmi"),
            name_hint: None,
        });
        state.handle(
            ms(0),
            Input::Upsert {
                key: SourceKey(2),
                selector: selector.clone(),
                mode: StreamMode::Loopback,
            },
        );
        state.handle(
            ms(0),
            Input::Opened {
                key: SourceKey(2),
                endpoint: id("hdmi"),
            },
        );
        desktop(&mut state);
        let actions = state.handle(
            ms(1),
            Input::Rescan {
                render_default: Some(id("hdmi")),
                capture_default: None,
            },
        );
        assert_eq!(actions, vec![Action::Open(KEY)]);
        // Upserting the same target again changes nothing.
        assert_none(&state.handle(
            ms(2),
            Input::Upsert {
                key: SourceKey(2),
                selector,
                mode: StreamMode::Loopback,
            },
        ));
        assert_eq!(
            state.handle(ms(3), Input::Remove { key: SourceKey(2) }),
            vec![Action::Close(SourceKey(2))]
        );
        assert!(state.phase(SourceKey(2)).is_none());
    }

    #[test]
    fn backoff_caps_at_five_seconds() {
        assert_eq!(backoff(0), ms(250));
        assert_eq!(backoff(3), ms(2_000));
        assert_eq!(backoff(4), ms(5_000));
        assert_eq!(backoff(40), ms(5_000));
    }
}
