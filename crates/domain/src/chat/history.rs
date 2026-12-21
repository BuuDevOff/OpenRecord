//! The bounded message history.

use std::collections::VecDeque;
use std::num::NonZeroUsize;

use super::filter::ChatFilter;
use super::limits::MAX_HISTORY_CAPACITY;
use super::message::{ChatMessage, ChatMessageId};

/// A message in a history, with the identifier the history gave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatEntry {
    id: ChatMessageId,
    message: ChatMessage,
}

impl ChatEntry {
    /// The message's identifier in its history.
    #[must_use]
    pub fn id(&self) -> ChatMessageId {
        self.id
    }

    /// The message.
    #[must_use]
    pub fn message(&self) -> &ChatMessage {
        &self.message
    }
}

/// The last messages received, oldest first, at most
/// [`ChatHistory::capacity`] of them: adding one at capacity drops the
/// oldest.
#[derive(Debug, Clone)]
pub struct ChatHistory {
    capacity: usize,
    entries: VecDeque<ChatEntry>,
    next_id: u64,
    dropped: u64,
}

impl ChatHistory {
    /// An empty history holding at most `capacity` messages, itself capped
    /// at [`MAX_HISTORY_CAPACITY`].
    #[must_use]
    pub fn new(capacity: NonZeroUsize) -> Self {
        let capacity = capacity.get().min(MAX_HISTORY_CAPACITY);
        Self {
            capacity,
            entries: VecDeque::with_capacity(capacity),
            next_id: 0,
            dropped: 0,
        }
    }

    /// Add `message` as the newest one, dropping the oldest if the history
    /// is full, and return its identifier.
    pub fn push(&mut self, message: ChatMessage) -> ChatMessageId {
        if self.entries.len() == self.capacity {
            self.entries.pop_front();
            self.dropped += 1;
        }
        let id = ChatMessageId::from_raw(self.next_id);
        self.next_id += 1;
        self.entries.push_back(ChatEntry { id, message });
        id
    }

    /// Most messages held.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Messages held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no message is held.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Messages dropped to make room since the history was created.
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// The message with identifier `id`, if it is still held.
    #[must_use]
    pub fn get(&self, id: ChatMessageId) -> Option<&ChatEntry> {
        // Identifiers are consecutive, so the position is a subtraction.
        let first = self.entries.front()?.id.get();
        let index = usize::try_from(id.get().checked_sub(first)?).ok()?;
        self.entries.get(index)
    }

    /// Every message held, oldest first.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &ChatEntry> + '_ {
        self.entries.iter()
    }

    /// The messages `filter` accepts, oldest first.
    pub fn filtered<'a>(
        &'a self,
        filter: &'a ChatFilter,
    ) -> impl DoubleEndedIterator<Item = &'a ChatEntry> + 'a {
        self.entries
            .iter()
            .filter(move |entry| filter.accepts(&entry.message))
    }

    /// The newest `max` messages `filter` accepts, oldest first.
    #[must_use]
    pub fn newest<'a>(&'a self, filter: &ChatFilter, max: usize) -> Vec<&'a ChatEntry> {
        let mut newest: Vec<&ChatEntry> = self
            .entries
            .iter()
            .rev()
            .filter(|entry| filter.accepts(&entry.message))
            .take(max)
            .collect();
        newest.reverse();
        newest
    }

    /// Drop every message. Identifiers keep increasing.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{ChatAuthor, Segment, UnixMillis};
    use crate::platform::PlatformId;

    fn capacity(value: usize) -> NonZeroUsize {
        NonZeroUsize::new(value).expect("non-zero")
    }

    fn message(platform: &str, body: &str) -> ChatMessage {
        ChatMessage::new(
            PlatformId::new(platform),
            UnixMillis::from_millis(0),
            ChatAuthor::new("author"),
            [Segment::Text(body.to_owned())],
        )
    }

    fn bodies(history: &ChatHistory) -> Vec<String> {
        history.iter().map(|e| e.message().plain_text()).collect()
    }

    #[test]
    fn fills_up_to_capacity_without_dropping() {
        let mut history = ChatHistory::new(capacity(3));
        for body in ["a", "b", "c"] {
            history.push(message("twitch", body));
        }
        assert_eq!(history.len(), 3);
        assert_eq!(history.dropped(), 0);
        assert_eq!(bodies(&history), ["a", "b", "c"]);
    }

    #[test]
    fn one_past_capacity_drops_the_oldest() {
        let mut history = ChatHistory::new(capacity(3));
        for body in ["a", "b", "c", "d"] {
            history.push(message("twitch", body));
        }
        assert_eq!(history.len(), 3);
        assert_eq!(history.dropped(), 1);
        assert_eq!(bodies(&history), ["b", "c", "d"]);
    }

    #[test]
    fn capacity_one_keeps_only_the_newest() {
        let mut history = ChatHistory::new(capacity(1));
        for body in ["a", "b", "c"] {
            history.push(message("twitch", body));
        }
        assert_eq!(bodies(&history), ["c"]);
        assert_eq!(history.dropped(), 2);
    }

    #[test]
    fn capacity_is_capped() {
        let history = ChatHistory::new(capacity(usize::MAX));
        assert_eq!(history.capacity(), MAX_HISTORY_CAPACITY);
    }

    #[test]
    fn identifiers_increase_and_find_held_messages_only() {
        let mut history = ChatHistory::new(capacity(2));
        let a = history.push(message("twitch", "a"));
        let b = history.push(message("twitch", "b"));
        let c = history.push(message("twitch", "c"));
        assert!(a < b && b < c);
        assert!(history.get(a).is_none(), "dropped");
        assert_eq!(
            history.get(b).map(|e| e.message().plain_text()),
            Some("b".to_owned())
        );
        assert_eq!(history.get(c).map(ChatEntry::id), Some(c));
        assert!(history.get(ChatMessageId::from_raw(99)).is_none());
    }

    #[test]
    fn clear_keeps_identifiers_increasing() {
        let mut history = ChatHistory::new(capacity(2));
        let a = history.push(message("twitch", "a"));
        history.clear();
        assert!(history.is_empty());
        let b = history.push(message("twitch", "b"));
        assert!(b > a);
        assert!(history.get(a).is_none());
    }

    #[test]
    fn filtering_reads_without_changing_the_history() {
        let mut history = ChatHistory::new(capacity(10));
        history.push(message("twitch", "a"));
        history.push(message("youtube", "b"));
        history.push(message("twitch", "c"));
        let filter = ChatFilter::default().with_platforms([PlatformId::new("twitch")]);
        let picked: Vec<String> = history
            .filtered(&filter)
            .map(|e| e.message().plain_text())
            .collect();
        assert_eq!(picked, ["a", "c"]);
        assert_eq!(history.len(), 3);
    }

    #[test]
    fn newest_keeps_the_last_matches_in_order() {
        let mut history = ChatHistory::new(capacity(10));
        for body in ["a", "b", "c", "d"] {
            history.push(message("twitch", body));
        }
        let newest: Vec<String> = history
            .newest(&ChatFilter::default(), 2)
            .into_iter()
            .map(|e| e.message().plain_text())
            .collect();
        assert_eq!(newest, ["c", "d"]);
        assert_eq!(history.newest(&ChatFilter::default(), 0).len(), 0);
    }
}
