//! What the composition root's own services say reaches a French user in
//! French (ADR-0294). The ports carry a reason as an English sentence,
//! which the log keeps; the interface looks its words up in its catalog.
//! These are the sentences this crate makes, as it makes them.

use openrecord_application::ports::live::{LiveError, LiveStatus};
use openrecord_application::ports::oauth::OAuthError;
use openrecord_application::ports::recorder::{RecorderError, RecorderStatus};
use openrecord_application::ports::startup_recovery::RecoveryActionError;
use openrecord_ui::service_sentence;

use super::*;
use crate::sound::NoSound;

/// `said` in French; it must have words of its own there.
fn french(said: &str) -> String {
    let french =
        service_sentence(said, "fr").unwrap_or_else(|| panic!("{said:?} has no French words"));
    assert_ne!(french, said);
    assert_eq!(
        french.ends_with('.'),
        said.ends_with('.'),
        "{said:?} / {french:?}"
    );
    french
}

#[test]
fn what_the_in_memory_services_lack_is_said_in_french() {
    let services = UiServices::in_memory();
    let RecorderStatus::Unavailable { reason } = services.recorder.status() else {
        panic!("the in-memory recorder records nothing");
    };
    assert_eq!(
        french(&reason),
        "L’enregistrement n’est pas disponible dans cette version."
    );
    let LiveStatus::Unavailable { reason } = services.live.status() else {
        panic!("the in-memory services go nowhere live");
    };
    assert_eq!(
        french(&reason),
        "La diffusion n’est pas disponible dans cette version."
    );
    french(&services.audio.unavailable);
    let reason = services
        .settings_archive
        .unavailable_reason()
        .expect("no settings folder");
    french(reason);
}

#[test]
fn a_recording_without_sound_says_why_in_french() {
    for reason in NoSound::ALL {
        let said = french(reason.sentence());
        assert!(said.starts_with("Enregistrement sans son"), "{said}");
    }
}

/// After a crash, the recovery report says why a step failed and what a
/// damaged recording holds: in French to a French user.
#[test]
fn what_the_recovery_report_finds_is_said_in_french() {
    use std::io::ErrorKind;

    use openrecord_application::ports::recovery::{
        Defect, RecoveryError, RecoveryProblem, SessionStatus, UnrecoverableReason,
    };

    let name = || "clip.mp4".to_owned();
    let lost = SessionStatus::Unrecoverable(UnrecoverableReason::NoCompleteFragment);
    for error in [
        RecoveryError::DirectoryUnreadable {
            name: name(),
            kind: ErrorKind::PermissionDenied,
        },
        RecoveryError::NotRepairable {
            name: name(),
            status: lost,
        },
        RecoveryError::NothingConfirmed { name: name() },
        RecoveryError::ChangedSinceScan { name: name() },
        RecoveryError::InsufficientSpace {
            needed: 5_000_000_000,
            available: 12_000_000,
        },
        RecoveryError::FreeSpaceUnknown {
            name: name(),
            kind: ErrorKind::PermissionDenied,
        },
        RecoveryError::NoOutputName { name: name() },
        RecoveryError::Cancelled,
        RecoveryError::NotAnOutput { name: name() },
        RecoveryError::CopyCheckFailed { name: name() },
        RecoveryError::NotValidated { name: name() },
        RecoveryError::ChangedSinceValidation { name: name() },
        RecoveryError::RecentlyModified { name: name() },
        RecoveryError::NotDismissable {
            name: name(),
            status: SessionStatus::Recoverable,
        },
        RecoveryError::DismissUnsupported,
        RecoveryError::Io {
            name: name(),
            kind: ErrorKind::PermissionDenied,
        },
        RecoveryError::Io {
            name: name(),
            kind: ErrorKind::ResourceBusy,
        },
        RecoveryError::Io {
            name: name(),
            kind: ErrorKind::NotFound,
        },
        RecoveryError::Io {
            name: name(),
            kind: ErrorKind::StorageFull,
        },
    ] {
        let said = french(&error.to_string());
        assert!(!said.contains("permission denied"), "{said}");
        assert!(!said.contains("recovered"), "{said}");
    }
    let duration = Duration::from_secs(4);
    for problem in [
        RecoveryProblem::MediaUnreadable {
            kind: ErrorKind::ResourceBusy,
        },
        RecoveryProblem::Damaged {
            fragment: 3,
            defect: Defect::Checksum,
            bytes: 9_000,
        },
        RecoveryProblem::Unwritten { bytes: 9_000 },
        RecoveryProblem::TimelineGap {
            track_id: 1,
            fragment: 3,
            gap: duration,
        },
        RecoveryProblem::TimelineOverlap {
            track_id: 1,
            fragment: 3,
            overlap: duration,
        },
        RecoveryProblem::MoreTimelineChanges { count: 7 },
    ] {
        let said = french(&problem.to_string());
        assert!(!said.contains("checksum"), "{said}");
    }
    for defect in [
        Defect::BoxSize,
        Defect::UnexpectedBox,
        Defect::TooLarge,
        Defect::OutOfSequence,
        Defect::UnknownTrack,
        Defect::MalformedHeader,
        Defect::DataLayout,
        Defect::Checksum,
    ] {
        french(&defect.to_string());
    }
}

/// The status line of the Record control names why the folder cannot take
/// a recording: every reason is said in French, inside its sentence too.
#[test]
fn a_recording_refused_by_its_folder_says_why_in_french() {
    use openrecord_application::ports::recordings_folder::FolderProblem;

    for problem in [
        FolderProblem::NoFolder,
        FolderProblem::SettingUnreadable,
        FolderProblem::Unavailable,
        FolderProblem::NotAFolder,
        FolderProblem::Denied,
        FolderProblem::ReadOnly,
        FolderProblem::Full,
        FolderProblem::NotMade,
        FolderProblem::NotWritable,
    ] {
        let reason = french(&problem.to_string());
        let error = RecorderError::Folder(problem.to_string());
        let status = french(&format!("Could not start recording: {error}"));
        assert!(status.ends_with(&reason), "{problem:?}: {status}");
        assert!(!status.contains(&problem.to_string()), "{status}");
    }
}

#[test]
fn the_steps_a_service_refuses_are_said_in_french() {
    for refused in [
        RecorderError::Busy.to_string(),
        RecorderError::NotRecording.to_string(),
        LiveError::Busy.to_string(),
        LiveError::NotLive.to_string(),
        LiveError::NoDestination.to_string(),
        LiveError::NoScene.to_string(),
        LiveError::NotFailed.to_string(),
        RecoveryActionError::Busy.to_string(),
        RecoveryActionError::UnknownRecording.to_string(),
        RecoveryActionError::NotRepairable.to_string(),
        RecoveryActionError::AlreadyRepaired.to_string(),
        RecoveryActionError::NotRepaired.to_string(),
        RecoveryActionError::ConfirmationOutdated.to_string(),
        RecoveryActionError::InProgress.to_string(),
        RecoveryActionError::NotWhole.to_string(),
        RecoveryActionError::AlreadyKept.to_string(),
        RecoveryActionError::NotDismissable.to_string(),
        RecoveryActionError::NoConfirmedPart.to_string(),
        RecoveryActionError::Unsupported.to_string(),
        OAuthError::ListenerUnavailable.to_string(),
        OAuthError::TimedOut.to_string(),
        OAuthError::Cancelled.to_string(),
        OAuthError::StateMismatch.to_string(),
        OAuthError::MissingCode.to_string(),
        OAuthError::Server(503).to_string(),
        OAuthError::MalformedResponse.to_string(),
        OAuthError::Network.to_string(),
        OAuthError::Unavailable.to_string(),
        OAuthError::NotLinked.to_string(),
        OAuthError::RelinkRequired.to_string(),
        OAuthError::NotRenewable.to_string(),
        OAuthError::Storage.to_string(),
        OAuthError::Entropy.to_string(),
    ] {
        french(&refused);
    }
}
