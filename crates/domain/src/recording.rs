//! Recording lifecycle (TASK.md 2.7b.2).
//!
//! [`RecordingState::apply`] is the complete transition table; anything
//! not listed there is rejected. [`RecordingSession`] adds the recorded
//! duration, which excludes paused spans and is measured on the media
//! clock.

use std::time::Duration;

use openrecord_media_core::Timestamp;

use crate::errors::DomainError;
use crate::ids::RecordingSessionId;

/// The lifecycle state of a recording session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecordingState {
    /// Created, not started.
    Idle,
    /// Outputs are being opened.
    Starting,
    /// Frames are being written.
    Recording,
    /// Writing is suspended; resuming continues the same recording.
    Paused,
    /// Outputs are being flushed and finalized.
    Stopping,
    /// Finished and finalized. Terminal.
    Stopped,
    /// Ended by an unrecoverable error. Terminal.
    Failed,
}

/// What can happen to a recording session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecordingCommand {
    /// The user asked to start.
    Start,
    /// Every output is open and the first frame was written.
    Started,
    /// The user asked to pause.
    Pause,
    /// The user asked to resume.
    Resume,
    /// The user (or a policy such as low disk space) asked to stop.
    Stop,
    /// Every output is finalized.
    Finalized,
    /// An unrecoverable error occurred.
    Fail,
}

impl RecordingState {
    /// Every state, for exhaustive tests and UI listings.
    pub const ALL: [Self; 7] = [
        Self::Idle,
        Self::Starting,
        Self::Recording,
        Self::Paused,
        Self::Stopping,
        Self::Stopped,
        Self::Failed,
    ];

    /// Whether no command can leave this state.
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Stopped | Self::Failed)
    }

    /// The state reached by applying `command`, or an error if the
    /// transition is not allowed.
    pub fn apply(self, command: RecordingCommand) -> Result<Self, DomainError> {
        use RecordingCommand as C;
        use RecordingState as S;
        let next = match (self, command) {
            (S::Idle, C::Start) => S::Starting,
            (S::Starting, C::Started) | (S::Paused, C::Resume) => S::Recording,
            (S::Recording, C::Pause) => S::Paused,
            (S::Starting | S::Recording | S::Paused, C::Stop) => S::Stopping,
            (S::Stopping, C::Finalized) => S::Stopped,
            (state, C::Fail) if !state.is_terminal() => S::Failed,
            (state, command) => {
                return Err(DomainError::InvalidStateTransition(format!(
                    "recording cannot handle {command:?} while {state:?}"
                )))
            }
        };
        Ok(next)
    }
}

/// A recording session: its lifecycle state and recorded duration.
#[derive(Debug, Clone)]
pub struct RecordingSession {
    id: RecordingSessionId,
    title: String,
    state: RecordingState,
    /// Media time at which the current recording span began.
    active_since: Option<Timestamp>,
    /// Recorded time of the spans that already ended.
    accumulated: Duration,
}

impl RecordingSession {
    /// A new, idle session.
    #[must_use]
    pub fn new(id: RecordingSessionId, title: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            state: RecordingState::Idle,
            active_since: None,
            accumulated: Duration::ZERO,
        }
    }

    /// Identifier.
    #[must_use]
    pub fn id(&self) -> RecordingSessionId {
        self.id
    }

    /// User-facing title.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Current lifecycle state.
    #[must_use]
    pub fn state(&self) -> RecordingState {
        self.state
    }

    /// Apply `command` at media time `now` and return the new state.
    /// The recorded duration only advances while in
    /// [`RecordingState::Recording`].
    pub fn apply(
        &mut self,
        command: RecordingCommand,
        now: Timestamp,
    ) -> Result<RecordingState, DomainError> {
        let next = self.state.apply(command)?;
        let was_recording = self.state == RecordingState::Recording;
        let is_recording = next == RecordingState::Recording;
        if was_recording && !is_recording {
            self.accumulated += self.current_span(now)?;
            self.active_since = None;
        } else if !was_recording && is_recording {
            self.active_since = Some(now);
        }
        self.state = next;
        Ok(next)
    }

    /// Time actually recorded up to media time `now`, pauses excluded.
    pub fn recorded_duration(&self, now: Timestamp) -> Result<Duration, DomainError> {
        Ok(self.accumulated + self.current_span(now)?)
    }

    fn current_span(&self, now: Timestamp) -> Result<Duration, DomainError> {
        let Some(since) = self.active_since else {
            return Ok(Duration::ZERO);
        };
        let elapsed = nanos(now)? - nanos(since)?;
        let elapsed = u64::try_from(elapsed).map_err(|_| {
            DomainError::InvariantViolated(format!(
                "media time went backwards: {now} is before {since}"
            ))
        })?;
        Ok(Duration::from_nanos(elapsed))
    }
}

fn nanos(at: Timestamp) -> Result<i64, DomainError> {
    at.as_nanos()
        .map_err(|error| DomainError::InvariantViolated(format!("timestamp {at}: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use RecordingCommand as C;
    use RecordingState as S;

    const ALL_COMMANDS: [RecordingCommand; 7] = [
        C::Start,
        C::Started,
        C::Pause,
        C::Resume,
        C::Stop,
        C::Finalized,
        C::Fail,
    ];

    /// The full table: every (state, command) pair that is allowed.
    fn expected(state: RecordingState, command: RecordingCommand) -> Option<RecordingState> {
        match (state, command) {
            (S::Idle, C::Start) => Some(S::Starting),
            (S::Starting, C::Started) | (S::Paused, C::Resume) => Some(S::Recording),
            (S::Recording, C::Pause) => Some(S::Paused),
            (S::Starting | S::Recording | S::Paused, C::Stop) => Some(S::Stopping),
            (S::Stopping, C::Finalized) => Some(S::Stopped),
            (S::Idle | S::Starting | S::Recording | S::Paused | S::Stopping, C::Fail) => {
                Some(S::Failed)
            }
            _ => None,
        }
    }

    #[test]
    fn the_transition_table_is_exactly_the_expected_one() {
        for state in S::ALL {
            for command in ALL_COMMANDS {
                assert_eq!(
                    state.apply(command).ok(),
                    expected(state, command),
                    "{state:?} + {command:?}"
                );
            }
        }
    }

    #[test]
    fn terminal_states_accept_nothing() {
        for state in [S::Stopped, S::Failed] {
            assert!(state.is_terminal());
            for command in ALL_COMMANDS {
                assert!(matches!(
                    state.apply(command),
                    Err(DomainError::InvalidStateTransition(_))
                ));
            }
        }
    }

    fn at_ms(millis: i64) -> Timestamp {
        Timestamp::from_nanos(millis * 1_000_000)
    }

    #[test]
    fn recorded_duration_excludes_pauses() {
        let mut session = RecordingSession::new(RecordingSessionId::from_raw(1), "demo");
        session.apply(C::Start, at_ms(0)).unwrap();
        session.apply(C::Started, at_ms(100)).unwrap();
        assert_eq!(
            session.recorded_duration(at_ms(1_100)),
            Ok(Duration::from_millis(1_000))
        );
        session.apply(C::Pause, at_ms(1_100)).unwrap();
        // Paused for 5 s: the duration does not move.
        assert_eq!(
            session.recorded_duration(at_ms(6_100)),
            Ok(Duration::from_millis(1_000))
        );
        session.apply(C::Resume, at_ms(6_100)).unwrap();
        session.apply(C::Stop, at_ms(8_100)).unwrap();
        session.apply(C::Finalized, at_ms(9_000)).unwrap();
        assert_eq!(session.state(), S::Stopped);
        assert_eq!(
            session.recorded_duration(at_ms(20_000)),
            Ok(Duration::from_millis(3_000))
        );
    }

    #[test]
    fn durations_work_across_time_bases() {
        let mut session = RecordingSession::new(RecordingSessionId::from_raw(2), "film");
        session.apply(C::Start, Timestamp::new(0, 24_000)).unwrap();
        session
            .apply(C::Started, Timestamp::new(0, 24_000))
            .unwrap();
        // 24 frames at 24000/1001 fps.
        assert_eq!(
            session.recorded_duration(Timestamp::new(24 * 1_001, 24_000)),
            Ok(Duration::from_millis(1_001))
        );
    }

    #[test]
    fn rejected_commands_leave_the_session_unchanged() {
        let mut session = RecordingSession::new(RecordingSessionId::from_raw(3), "x");
        assert!(session.apply(C::Pause, at_ms(0)).is_err());
        assert_eq!(session.state(), S::Idle);
        assert_eq!(session.title(), "x");
    }

    #[test]
    fn time_going_backwards_is_reported() {
        let mut session = RecordingSession::new(RecordingSessionId::from_raw(4), "y");
        session.apply(C::Start, at_ms(0)).unwrap();
        session.apply(C::Started, at_ms(500)).unwrap();
        assert!(matches!(
            session.recorded_duration(at_ms(100)),
            Err(DomainError::InvariantViolated(_))
        ));
    }
}
