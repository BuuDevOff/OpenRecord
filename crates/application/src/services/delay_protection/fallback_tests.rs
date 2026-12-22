//! Tests of the fallback order (`TASK.md` 17.6b): every combination of
//! inputs against the flowchart of `docs/architecture/instant-delay.md`
//! § 8.2, each step of the order by name, and the faults the store, the
//! splice rules, the timeline and the guard map to.

use openrecord_domain::stream::delay::StreamDelay;

use super::fallback::{
    decide, DelayedData, FallbackAction, FallbackDecision, FallbackPolicy, Fault, Flashback,
    SlateState,
};
use super::guard::RefusalReason;
use crate::ports::packet_store::MediumError;
use crate::services::delay_timeline::splice::KeyframeChoice;
use crate::services::delay_timeline::TimelineError;
use crate::services::packet_store::StoreError;

const FLASHBACKS: [Flashback; 4] = [
    Flashback::NotAllowed,
    Flashback::NoneAvailable,
    Flashback::OtherEpochOnly,
    Flashback::Available,
];

const SLATES: [SlateState; 4] = [
    SlateState::NotPrepared,
    SlateState::Matching,
    SlateState::OwnSequenceHeader,
    SlateState::Mismatch,
];

const POLICIES: [FallbackPolicy; 2] = [
    FallbackPolicy {
        own_sequence_header_allowed: false,
    },
    FallbackPolicy {
        own_sequence_header_allowed: true,
    },
];

fn every_delayed_state() -> impl Iterator<Item = DelayedData> {
    std::iter::once(DelayedData::Valid).chain(Fault::ALL.into_iter().map(DelayedData::Unusable))
}

/// The flowchart of § 8.2, read box by box.
fn flowchart(
    delayed: DelayedData,
    flashback: Flashback,
    slate: SlateState,
    policy: FallbackPolicy,
) -> FallbackAction {
    if delayed == DelayedData::Valid {
        return FallbackAction::ContinueDelayed;
    }
    if flashback == Flashback::Available {
        return FallbackAction::PlayFlashback;
    }
    let slate_ready = slate == SlateState::Matching
        || (slate == SlateState::OwnSequenceHeader && policy.own_sequence_header_allowed);
    if slate_ready {
        return FallbackAction::PlaySlate {
            send_sequence_header: slate == SlateState::OwnSequenceHeader,
        };
    }
    FallbackAction::Suspend
}

#[test]
fn every_combination_follows_the_flowchart() {
    let mut cases = 0;
    for delayed in every_delayed_state() {
        for flashback in FLASHBACKS {
            for slate in SLATES {
                for policy in POLICIES {
                    let decision = decide(delayed, flashback, slate, policy);
                    assert_eq!(
                        decision.action,
                        flowchart(delayed, flashback, slate, policy),
                        "{delayed:?}, {flashback:?}, {slate:?}, {policy:?}"
                    );
                    let fault = match delayed {
                        DelayedData::Valid => None,
                        DelayedData::Unusable(fault) => Some(fault),
                    };
                    assert_eq!(decision.fault, fault);
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 13 * 4 * 4 * 2);
}

#[test]
fn delayed_content_plays_only_while_its_data_is_valid() {
    for delayed in every_delayed_state() {
        for flashback in FLASHBACKS {
            for slate in SLATES {
                for policy in POLICIES {
                    let continues = decide(delayed, flashback, slate, policy).action
                        == FallbackAction::ContinueDelayed;
                    assert_eq!(continues, delayed == DelayedData::Valid);
                }
            }
        }
    }
}

#[test]
fn valid_delayed_data_comes_first() {
    assert_eq!(
        decide(
            DelayedData::Valid,
            Flashback::Available,
            SlateState::Matching,
            FallbackPolicy::default()
        ),
        FallbackDecision {
            action: FallbackAction::ContinueDelayed,
            fault: None,
        }
    );
}

#[test]
fn an_allowed_flashback_comes_before_the_slate() {
    let decision = decide(
        DelayedData::Unusable(Fault::DiskLost),
        Flashback::Available,
        SlateState::Matching,
        FallbackPolicy::default(),
    );
    assert_eq!(decision.action, FallbackAction::PlayFlashback);
    assert_eq!(decision.fault, Some(Fault::DiskLost));
}

#[test]
fn a_flashback_not_allowed_or_of_another_epoch_falls_to_the_slate() {
    for flashback in [
        Flashback::NotAllowed,
        Flashback::NoneAvailable,
        Flashback::OtherEpochOnly,
    ] {
        assert_eq!(
            decide(
                DelayedData::Unusable(Fault::CorruptRecord),
                flashback,
                SlateState::Matching,
                FallbackPolicy::default()
            )
            .action,
            FallbackAction::PlaySlate {
                send_sequence_header: false
            }
        );
    }
}

#[test]
fn a_slate_with_its_own_header_plays_only_when_the_policy_allows_it() {
    let at = |allowed| {
        decide(
            DelayedData::Unusable(Fault::ProfileChanged),
            Flashback::NotAllowed,
            SlateState::OwnSequenceHeader,
            FallbackPolicy {
                own_sequence_header_allowed: allowed,
            },
        )
        .action
    };
    assert_eq!(at(false), FallbackAction::Suspend);
    assert_eq!(
        at(true),
        FallbackAction::PlaySlate {
            send_sequence_header: true
        }
    );
}

#[test]
fn with_nothing_left_the_destination_is_suspended_not_sent_live() {
    for slate in [SlateState::NotPrepared, SlateState::Mismatch] {
        for policy in POLICIES {
            for fault in Fault::ALL {
                assert_eq!(
                    decide(
                        DelayedData::Unusable(fault),
                        Flashback::NoneAvailable,
                        slate,
                        policy
                    ),
                    FallbackDecision {
                        action: FallbackAction::Suspend,
                        fault: Some(fault),
                    }
                );
            }
        }
    }
}

#[test]
fn the_faults_are_distinct() {
    for (index, fault) in Fault::ALL.iter().enumerate() {
        assert!(!Fault::ALL[..index].contains(fault), "{fault:?} twice");
    }
}

#[test]
fn store_errors_map_to_their_faults() {
    assert_eq!(
        Fault::of_store_error(&StoreError::Overrun {
            position: 10,
            oldest: 20
        }),
        Fault::Overrun
    );
    assert_eq!(
        Fault::of_store_error(&StoreError::Corrupt { position: 4 }),
        Fault::CorruptRecord
    );
    assert_eq!(
        Fault::of_store_error(&StoreError::Medium(MediumError::Failed("gone".into()))),
        Fault::DiskLost
    );
    for broken in [
        StoreError::Medium(MediumError::TooLong {
            length: 2,
            capacity: 1,
        }),
        StoreError::Settings("capacity"),
        StoreError::NoEpoch,
        StoreError::Time,
        StoreError::TooLarge {
            size: 2,
            capacity: 1,
        },
        StoreError::NoCursor,
    ] {
        assert_eq!(Fault::of_store_error(&broken), Fault::WorkerCrashed);
    }
}

#[test]
fn a_missing_keyframe_maps_to_its_fault() {
    assert_eq!(
        Fault::of_keyframe_choice(KeyframeChoice::At {
            index: 0,
            capture_ns: 0
        }),
        None
    );
    assert_eq!(
        Fault::of_keyframe_choice(KeyframeChoice::OtherEpochOnly),
        Some(Fault::ProfileChanged)
    );
    assert_eq!(
        Fault::of_keyframe_choice(KeyframeChoice::NotFound),
        Some(Fault::NoStoredKeyframe)
    );
}

#[test]
fn timeline_errors_map_to_their_faults() {
    assert_eq!(
        Fault::of_timeline_error(TimelineError::EpochMismatch {
            connection: 1,
            packet: 2
        }),
        Fault::ProfileChanged
    );
    for error in [
        TimelineError::InvalidTiming,
        TimelineError::UnitOverflow,
        TimelineError::TimeBase,
        TimelineError::Overflow,
        TimelineError::NotAVideoKeyframe,
        TimelineError::MissingKeyframe,
        TimelineError::NoSegment,
        TimelineError::OutOfOrder,
        TimelineError::UnknownTrack,
    ] {
        assert_eq!(Fault::of_timeline_error(error), Fault::InvalidPacket);
    }
}

#[test]
fn a_guard_refusal_is_a_fault_of_its_own() {
    let reason = RefusalReason::TooEarly {
        capture_ns: 1,
        delay: StreamDelay::MAX,
    };
    assert_eq!(Fault::of_refusal(reason), Fault::GuardRefused);
    assert_eq!(
        Fault::of_refusal(RefusalReason::ClockOutOfRange { now_ns: 0 }),
        Fault::GuardRefused
    );
}
