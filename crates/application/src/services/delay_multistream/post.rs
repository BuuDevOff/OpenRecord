//! A plan's changes posted to the destinations' controllers (`TASK.md`
//! 17.8a, ADR-0235).
//!
//! Each destination has its own Instant Delay controller and mailbox
//! (17.5a). A change of the plan (the global delay moved, a destination's
//! own delay changed, Competitive Protection switched) becomes one
//! [`TargetCommand`] per destination whose delay changes. In the
//! synchronized mode a change must reach every destination or none: one
//! destination waiting for the user's confirmation of a large drop while
//! the others already went lower would break the step. So
//! [`post_changes`] checks every change first and posts nothing when one
//! needs a confirmation it does not carry.
//!
//! The check reads the change's own `from` (the plan in force), not what
//! the controller applied, which only the controller knows. The mailbox
//! checks again against what it applied; a post it refuses then is
//! reported with the destinations already posted to.

use openrecord_domain::ids::DestinationId;

use super::plan::TargetChange;
use crate::services::delay_controller::{DelayMailbox, Lowering, PostError, TargetCommand};

/// Why a plan's changes were not all posted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PostChangesError {
    /// No mailbox for this destination; nothing was posted.
    UnknownDestination(DestinationId),
    /// These large drops need the user's confirmation; nothing was
    /// posted.
    NeedsConfirmation(Vec<TargetChange>),
    /// The controllers' mailboxes refused these posts; the others were
    /// posted.
    Refused {
        /// The destinations posted to.
        posted: Vec<DestinationId>,
        /// The destinations refused, and why.
        refused: Vec<(DestinationId, PostError)>,
    },
}

/// Post each of `changes` to its destination's mailbox, from
/// `mailboxes`, reaching a lower delay by `lowering`, confirmed by the
/// user if `confirmed`. Returns how many were posted.
///
/// # Errors
///
/// See [`PostChangesError`]: a missing mailbox or an unconfirmed large
/// drop posts nothing.
pub fn post_changes<'a>(
    changes: &[TargetChange],
    mailboxes: impl Fn(DestinationId) -> Option<&'a DelayMailbox>,
    lowering: Lowering,
    confirmed: bool,
) -> Result<usize, PostChangesError> {
    let mut found = Vec::with_capacity(changes.len());
    for change in changes {
        let mailbox = mailboxes(change.destination)
            .ok_or(PostChangesError::UnknownDestination(change.destination))?;
        found.push((change, mailbox));
    }
    if !confirmed {
        let unconfirmed: Vec<TargetChange> = found
            .iter()
            .filter(|(change, mailbox)| change.large_drop && mailbox.confirms_large_drop())
            .map(|(change, _)| **change)
            .collect();
        if !unconfirmed.is_empty() {
            return Err(PostChangesError::NeedsConfirmation(unconfirmed));
        }
    }
    let mut posted = Vec::with_capacity(found.len());
    let mut refused = Vec::new();
    for (change, mailbox) in found {
        let mut command = TargetCommand::to(change.to).by(lowering);
        if confirmed {
            command = command.confirmed();
        }
        match mailbox.post_target(command) {
            Ok(()) => posted.push(change.destination),
            Err(error) => refused.push((change.destination, error)),
        }
    }
    if refused.is_empty() {
        Ok(posted.len())
    } else {
        Err(PostChangesError::Refused { posted, refused })
    }
}
