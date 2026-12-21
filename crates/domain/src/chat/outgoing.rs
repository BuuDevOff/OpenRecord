//! Where an outgoing message goes.

use std::collections::BTreeSet;
use std::fmt;

use thiserror::Error;

use super::limits::MAX_OUTGOING_CHARS;
use crate::ids::DestinationId;
use crate::platform::PlatformId;

/// A linked channel whose chat a message could be sent to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatTarget {
    /// The channel, as a destination.
    pub destination: DestinationId,
    /// Its platform.
    pub platform: PlatformId,
    /// The channel name or handle, as configured on the destination.
    pub channel: String,
    /// Whether its provider lets Open Record write to the chat. A target
    /// that cannot be written to is listed but never selected.
    pub can_send: bool,
}

/// Why a target could not be selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SelectError {
    /// No target has this destination.
    #[error("this channel is not linked")]
    UnknownTarget,
    /// The provider does not let Open Record write to this chat.
    #[error("this channel's chat cannot be written to")]
    CannotSend,
}

/// Why a message could not be composed. The messages never repeat the
/// text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum OutgoingError {
    /// The message is empty or only whitespace.
    #[error("the message is empty")]
    Empty,
    /// The message is longer than [`MAX_OUTGOING_CHARS`].
    #[error("the message is longer than {max} characters")]
    TooLong {
        /// The cap, in characters.
        max: usize,
    },
    /// No channel is selected.
    #[error("no channel is selected")]
    NoTarget,
}

/// A message ready for the provider adapters: its text, unchanged, and the
/// selected targets in the order they are listed.
#[derive(Clone, PartialEq, Eq)]
pub struct OutgoingMessage {
    text: String,
    targets: Vec<ChatTarget>,
}

impl OutgoingMessage {
    /// The text, as typed.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Where it goes.
    #[must_use]
    pub fn targets(&self) -> &[ChatTarget] {
        &self.targets
    }
}

impl fmt::Debug for OutgoingMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutgoingMessage")
            .field("chars", &self.text.chars().count())
            .field("targets", &self.targets)
            .finish()
    }
}

/// The channels listed for outgoing messages and the ones selected.
///
/// Invariant: every selected destination is listed and can be written to.
/// Destination identifiers are reused after a destination is removed
/// (`DestinationService`), so [`OutgoingSelector::set_targets`] keeps a
/// selection only for a target listed again with the same platform and
/// the same channel, and a newly listed target starts unselected: a
/// message never goes to a channel the user did not pick.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutgoingSelector {
    targets: Vec<ChatTarget>,
    selected: BTreeSet<DestinationId>,
}

impl OutgoingSelector {
    /// Replace the listed targets, in display order. A destination listed
    /// twice keeps its first entry. The selection keeps the targets still
    /// listed with the same platform and channel that can still be
    /// written to.
    pub fn set_targets(&mut self, targets: impl IntoIterator<Item = ChatTarget>) {
        let mut listed = BTreeSet::new();
        let new: Vec<ChatTarget> = targets
            .into_iter()
            .filter(|target| listed.insert(target.destination))
            .collect();
        let old = std::mem::replace(&mut self.targets, new);
        self.selected.retain(|id| {
            let before = old.iter().find(|t| t.destination == *id);
            let now = self.targets.iter().find(|t| t.destination == *id);
            matches!(
                (before, now),
                (Some(before), Some(now))
                    if before.platform == now.platform
                        && before.channel == now.channel
                        && now.can_send
            )
        });
    }

    /// The listed targets, in display order.
    #[must_use]
    pub fn targets(&self) -> &[ChatTarget] {
        &self.targets
    }

    /// Whether `destination` is selected.
    #[must_use]
    pub fn is_selected(&self, destination: DestinationId) -> bool {
        self.selected.contains(&destination)
    }

    /// The selected targets, in display order.
    pub fn selected(&self) -> impl Iterator<Item = &ChatTarget> + '_ {
        self.targets
            .iter()
            .filter(|target| self.selected.contains(&target.destination))
    }

    /// Select `destination`.
    pub fn select(&mut self, destination: DestinationId) -> Result<(), SelectError> {
        let target = self
            .targets
            .iter()
            .find(|t| t.destination == destination)
            .ok_or(SelectError::UnknownTarget)?;
        if !target.can_send {
            return Err(SelectError::CannotSend);
        }
        self.selected.insert(destination);
        Ok(())
    }

    /// Deselect `destination`; nothing happens if it was not selected.
    pub fn deselect(&mut self, destination: DestinationId) {
        self.selected.remove(&destination);
    }

    /// Select every target that can be written to.
    pub fn select_all(&mut self) {
        self.selected = self
            .targets
            .iter()
            .filter(|t| t.can_send)
            .map(|t| t.destination)
            .collect();
    }

    /// Deselect every target.
    pub fn clear(&mut self) {
        self.selected.clear();
    }

    /// Check `text` and pair it with the selected targets. The text is
    /// kept as typed: it is only checked for emptiness (ignoring
    /// whitespace) and length.
    pub fn compose(&self, text: &str) -> Result<OutgoingMessage, OutgoingError> {
        if text.trim().is_empty() {
            return Err(OutgoingError::Empty);
        }
        if text.chars().nth(MAX_OUTGOING_CHARS).is_some() {
            return Err(OutgoingError::TooLong {
                max: MAX_OUTGOING_CHARS,
            });
        }
        let targets: Vec<ChatTarget> = self.selected().cloned().collect();
        if targets.is_empty() {
            return Err(OutgoingError::NoTarget);
        }
        Ok(OutgoingMessage {
            text: text.to_owned(),
            targets,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(id: u64, platform: &str, can_send: bool) -> ChatTarget {
        ChatTarget {
            destination: DestinationId::from_raw(id),
            platform: PlatformId::new(platform),
            channel: format!("{platform}-{id}"),
            can_send,
        }
    }

    fn id(raw: u64) -> DestinationId {
        DestinationId::from_raw(raw)
    }

    fn selector() -> OutgoingSelector {
        let mut selector = OutgoingSelector::default();
        selector.set_targets([
            target(1, "twitch", true),
            target(2, "youtube", true),
            target(3, "kick", false),
        ]);
        selector
    }

    fn selected_ids(selector: &OutgoingSelector) -> Vec<u64> {
        selector.selected().map(|t| t.destination.get()).collect()
    }

    #[test]
    fn new_targets_start_unselected() {
        let selector = selector();
        assert_eq!(selector.targets().len(), 3);
        assert_eq!(selected_ids(&selector), Vec::<u64>::new());
        assert_eq!(selector.compose("hi"), Err(OutgoingError::NoTarget));
    }

    #[test]
    fn selecting_checks_the_target() {
        let mut selector = selector();
        assert_eq!(selector.select(id(1)), Ok(()));
        assert_eq!(selector.select(id(3)), Err(SelectError::CannotSend));
        assert_eq!(selector.select(id(9)), Err(SelectError::UnknownTarget));
        assert_eq!(selected_ids(&selector), [1]);
        selector.deselect(id(1));
        selector.deselect(id(1));
        assert_eq!(selected_ids(&selector), Vec::<u64>::new());
    }

    #[test]
    fn select_all_skips_read_only_chats() {
        let mut selector = selector();
        selector.select_all();
        assert_eq!(selected_ids(&selector), [1, 2]);
        selector.clear();
        assert_eq!(selected_ids(&selector), Vec::<u64>::new());
    }

    #[test]
    fn a_removed_target_leaves_the_selection() {
        let mut selector = selector();
        selector.select_all();
        selector.set_targets([target(2, "youtube", true)]);
        assert_eq!(selected_ids(&selector), [2]);
        assert!(!selector.is_selected(id(1)));
        // Listed again: it comes back unselected.
        selector.set_targets([target(1, "twitch", true), target(2, "youtube", true)]);
        assert_eq!(selected_ids(&selector), [2]);
    }

    #[test]
    fn a_reused_identifier_on_another_platform_is_not_selected() {
        let mut selector = selector();
        selector.select(id(1)).expect("sendable");
        selector.set_targets([target(1, "kick", true)]);
        assert!(!selector.is_selected(id(1)));
    }

    #[test]
    fn a_reused_identifier_for_another_channel_is_not_selected() {
        let mut selector = selector();
        selector.select(id(1)).expect("sendable");
        let mut other = target(1, "twitch", true);
        other.channel = "someone-else".to_owned();
        selector.set_targets([other]);
        assert!(!selector.is_selected(id(1)));
    }

    #[test]
    fn a_target_that_stops_accepting_messages_is_deselected() {
        let mut selector = selector();
        selector.select(id(2)).expect("sendable");
        selector.set_targets([target(2, "youtube", false)]);
        assert!(!selector.is_selected(id(2)));
    }

    #[test]
    fn a_destination_listed_twice_keeps_its_first_entry() {
        let mut selector = OutgoingSelector::default();
        selector.set_targets([target(1, "twitch", true), target(1, "youtube", true)]);
        assert_eq!(selector.targets(), &[target(1, "twitch", true)]);
    }

    #[test]
    fn compose_keeps_the_text_and_lists_the_selected_targets_in_order() {
        let mut selector = selector();
        selector.select(id(2)).expect("sendable");
        selector.select(id(1)).expect("sendable");
        let text = "  <b>{0}</b> \u{202e} gg  ";
        let message = selector.compose(text).expect("valid");
        assert_eq!(message.text(), text);
        assert_eq!(
            message.targets(),
            &[target(1, "twitch", true), target(2, "youtube", true)]
        );
    }

    #[test]
    fn compose_refuses_empty_and_long_messages() {
        let mut selector = selector();
        selector.select(id(1)).expect("sendable");
        assert_eq!(selector.compose(""), Err(OutgoingError::Empty));
        assert_eq!(selector.compose(" \n\t "), Err(OutgoingError::Empty));
        let at_cap = "\u{e9}".repeat(MAX_OUTGOING_CHARS);
        assert!(selector.compose(&at_cap).is_ok());
        let over = "\u{e9}".repeat(MAX_OUTGOING_CHARS + 1);
        assert_eq!(
            selector.compose(&over),
            Err(OutgoingError::TooLong {
                max: MAX_OUTGOING_CHARS
            })
        );
    }

    #[test]
    fn errors_and_debug_never_repeat_the_text() {
        let mut selector = selector();
        selector.select(id(1)).expect("sendable");
        let message = selector.compose("secret words").expect("valid");
        assert!(!format!("{message:?}").contains("secret"));
        for error in [
            OutgoingError::Empty,
            OutgoingError::TooLong { max: 1 },
            OutgoingError::NoTarget,
        ] {
            assert_ne!(error.to_string(), "");
        }
    }
}
