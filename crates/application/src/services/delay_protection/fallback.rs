//! The fail-closed fallback order (`TASK.md` 17.6b, ADR-0089 § 7,
//! `docs/architecture/instant-delay.md` § 8.2).
//!
//! When a protected cursor meets a fault, [`decide`] picks what its lane
//! plays, in this order:
//!
//! 1. the delayed data, if it is still valid;
//! 2. a flashback, if the profile and the user allow one and one is
//!    available in the connection's epoch;
//! 3. the emergency slate with silent audio, if it is ready for the
//!    connection (its codec configuration matches the one the connection
//!    sent, or it carries its own sequence header and the open question
//!    of ADR-0089 § 2 was settled to allow that);
//! 4. suspend the destination.
//!
//! [`FallbackAction`] has no live variant: a return to live cannot come
//! out of this function, whatever the inputs. It is the user's act,
//! through the controller and [`super::guard::LeakGuard::lower`].
//!
//! [`Fault`] names every fault of § 8.2 and of 17.6d, and maps the errors
//! the store, the splice rules, the timeline and the guard give onto
//! them. Pure: no clock, no thread, no I/O.

use crate::ports::packet_store::MediumError;
use crate::services::delay_timeline::splice::KeyframeChoice;
use crate::services::delay_timeline::TimelineError;
use crate::services::packet_store::StoreError;

use super::guard::RefusalReason;

/// A fault that makes the delayed data of a cursor unusable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fault {
    /// The hand-off from the fan-out was full: the store holds a gap.
    HandOffFull,
    /// The disk of the ring file is full.
    DiskFull,
    /// The disk of the ring file was removed or stopped answering.
    DiskLost,
    /// Reads did not keep up with the cursor's release time.
    SlowRead,
    /// A record or block failed its checksum.
    CorruptRecord,
    /// The writer went past the cursor: its content is no longer held.
    Overrun,
    /// The store's writer or reader thread stopped.
    WorkerCrashed,
    /// The store reached its memory cap.
    MemoryCapExceeded,
    /// The codec configuration changed (a new epoch) behind the cursor.
    ProfileChanged,
    /// No stored keyframe of the connection's epoch to resume or
    /// reconnect at.
    NoStoredKeyframe,
    /// A stored packet the timeline refused (out of order, unknown
    /// track, a timestamp it cannot place).
    InvalidPacket,
    /// The leak guard refused a packet.
    GuardRefused,
}

impl Fault {
    /// Every fault, for tests and reports.
    pub const ALL: [Self; 12] = [
        Self::HandOffFull,
        Self::DiskFull,
        Self::DiskLost,
        Self::SlowRead,
        Self::CorruptRecord,
        Self::Overrun,
        Self::WorkerCrashed,
        Self::MemoryCapExceeded,
        Self::ProfileChanged,
        Self::NoStoredKeyframe,
        Self::InvalidPacket,
        Self::GuardRefused,
    ];

    /// The fault behind an error a cursor got from the store. A failed
    /// medium is a lost disk: the medium port does not say more, and
    /// that is the case that keeps it failing.
    #[must_use]
    pub const fn of_store_error(error: &StoreError) -> Self {
        match error {
            StoreError::Overrun { .. } => Self::Overrun,
            StoreError::Corrupt { .. } => Self::CorruptRecord,
            StoreError::Medium(MediumError::Failed(_)) => Self::DiskLost,
            StoreError::Medium(MediumError::TooLong { .. })
            | StoreError::Settings(_)
            | StoreError::NoEpoch
            | StoreError::Track(_)
            | StoreError::Time
            | StoreError::TooLarge { .. }
            | StoreError::NoCursor => Self::WorkerCrashed,
        }
    }

    /// The fault when the splice rules found no keyframe: `None` when they
    /// found one.
    #[must_use]
    pub const fn of_keyframe_choice(choice: KeyframeChoice) -> Option<Self> {
        match choice {
            KeyframeChoice::At { .. } => None,
            KeyframeChoice::OtherEpochOnly => Some(Self::ProfileChanged),
            KeyframeChoice::NotFound => Some(Self::NoStoredKeyframe),
        }
    }

    /// The fault behind an error of the output timeline.
    #[must_use]
    pub const fn of_timeline_error(error: TimelineError) -> Self {
        match error {
            TimelineError::EpochMismatch { .. } => Self::ProfileChanged,
            TimelineError::InvalidTiming
            | TimelineError::UnitOverflow
            | TimelineError::TimeBase
            | TimelineError::Overflow
            | TimelineError::NotAVideoKeyframe
            | TimelineError::MissingKeyframe
            | TimelineError::NoSegment
            | TimelineError::OutOfOrder
            | TimelineError::UnknownTrack => Self::InvalidPacket,
        }
    }

    /// The fault of a guard refusal.
    #[must_use]
    pub const fn of_refusal(_reason: RefusalReason) -> Self {
        Self::GuardRefused
    }
}

/// The state of the cursor's delayed data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DelayedData {
    /// The next record is valid and of the connection's epoch.
    Valid,
    /// It cannot be used.
    Unusable(Fault),
}

/// Whether a flashback can fill in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Flashback {
    /// The profile or the user does not allow flashbacks.
    NotAllowed,
    /// Allowed, but no stored segment qualifies (too little history, or
    /// none clears the leak guard).
    NoneAvailable,
    /// Allowed, but the segments that qualify are of another epoch than
    /// the connection's.
    OtherEpochOnly,
    /// Allowed and a segment of the connection's epoch qualifies.
    Available,
}

/// The emergency slate against the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlateState {
    /// Not prepared for the stream profile (or its preparation failed).
    NotPrepared,
    /// Prepared with the codec configuration the connection sent.
    Matching,
    /// Prepared with the profile's settings, but its sequence header
    /// differs from the one the connection sent: playing it means sending
    /// new sequence headers mid-connection.
    OwnSequenceHeader,
    /// Prepared for another profile (codec, size, rate or audio format).
    Mismatch,
}

/// Choices settled outside the cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct FallbackPolicy {
    /// Whether a new sequence header may be sent mid-connection for the
    /// slate (ADR-0089 open questions 1 and 2, to settle in 17.1a). Off
    /// until the owner accepts it.
    pub own_sequence_header_allowed: bool,
}

/// What the cursor's lane plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FallbackAction {
    /// Keep playing the delayed data.
    ContinueDelayed,
    /// Play a flashback.
    PlayFlashback,
    /// Play the emergency slate with silent audio.
    PlaySlate {
        /// Send the slate's own sequence headers first.
        send_sequence_header: bool,
    },
    /// Send nothing to the destination until the user acts.
    Suspend,
}

/// What [`decide`] chose and the fault that led there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FallbackDecision {
    /// What the lane plays.
    pub action: FallbackAction,
    /// The fault, `None` when the delayed data is valid.
    pub fault: Option<Fault>,
}

/// The first usable choice of the fallback order; see the module
/// documentation.
#[must_use]
pub const fn decide(
    delayed: DelayedData,
    flashback: Flashback,
    slate: SlateState,
    policy: FallbackPolicy,
) -> FallbackDecision {
    let fault = match delayed {
        DelayedData::Valid => {
            return FallbackDecision {
                action: FallbackAction::ContinueDelayed,
                fault: None,
            }
        }
        DelayedData::Unusable(fault) => Some(fault),
    };
    let action = match (flashback, slate) {
        (Flashback::Available, _) => FallbackAction::PlayFlashback,
        (_, SlateState::Matching) => FallbackAction::PlaySlate {
            send_sequence_header: false,
        },
        (_, SlateState::OwnSequenceHeader) if policy.own_sequence_header_allowed => {
            FallbackAction::PlaySlate {
                send_sequence_header: true,
            }
        }
        _ => FallbackAction::Suspend,
    };
    FallbackDecision { action, fault }
}
