//! The bounded message history.

use std::collections::VecDeque;
use std::num::NonZeroUsize;

use super::filter::ChatFilter;
use super::limits::MAX_HISTORY_CAPACITY;
use super::message::{ChatMessage, ChatMessageId, ProviderId};
use crate::platform::PlatformId;

/// A message in a history, with the identifier the history gave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatEntry {
    id: ChatMessageId,
    message: ChatMessage,
    /// The joined chat it came through, when the caller tells several of
    /// one platform apart.
    room: Option<u32>,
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

    /// Whether it came through the chat `room` of `platform`, or from an
    /// unknown chat of it.
    fn is_in(&self, platform: &PlatformId, room: u32) -> bool {
        self.message.platform() == platform && self.room.is_none_or(|from| from == room)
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
        self.push_from(message, None)
    }

    /// [`ChatHistory::push`] a message that came through the joined chat
    /// `room`, a number of the caller's: what a moderator removes in one
    /// chat stays in the platform's others.
    pub fn push_from(&mut self, message: ChatMessage, room: Option<u32>) -> ChatMessageId {
        if self.entries.len() == self.capacity {
            self.entries.pop_front();
            self.dropped += 1;
        }
        let id = ChatMessageId::from_raw(self.next_id);
        self.next_id += 1;
        self.entries.push_back(ChatEntry { id, message, room });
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

    /// Whether a message from `platform` with the provider identifier `id`
    /// is held, deleted or not.
    #[must_use]
    pub fn holds(&self, platform: &PlatformId, id: &ProviderId) -> bool {
        // Newest first: a message sent again is mostly a recent one.
        self.entries.iter().rev().any(|entry| {
            entry.message.provider_id() == Some(id) && entry.message.platform() == platform
        })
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

    /// Apply a provider's deletion of one message: the message from
    /// `platform` with the provider identifier `id` loses its content and
    /// is marked deleted. Returns how many messages were newly deleted.
    pub fn delete_message(&mut self, platform: &PlatformId, id: &ProviderId) -> usize {
        self.delete_where(|entry| {
            entry.message.platform() == platform && entry.message.provider_id() == Some(id)
        })
    }

    /// Apply a provider's removal of a user's messages (a timeout or a
    /// ban): every message from `platform` whose author has the provider
    /// identifier `author` is deleted. Returns how many were newly
    /// deleted.
    pub fn delete_by_author(&mut self, platform: &PlatformId, author: &ProviderId) -> usize {
        self.delete_where(|entry| {
            entry.message.platform() == platform && entry.message.author().id() == Some(author)
        })
    }

    /// The same in the joined chat `room` of `platform` only
    /// ([`ChatHistory::push_from`]).
    pub fn delete_by_author_in(
        &mut self,
        platform: &PlatformId,
        author: &ProviderId,
        room: u32,
    ) -> usize {
        self.delete_where(|entry| {
            entry.is_in(platform, room) && entry.message.author().id() == Some(author)
        })
    }

    /// Apply a provider's clearing of its whole chat: every message from
    /// `platform` is deleted. Returns how many were newly deleted.
    pub fn delete_platform(&mut self, platform: &PlatformId) -> usize {
        self.delete_where(|entry| entry.message.platform() == platform)
    }

    /// The same for the joined chat `room` of `platform` only.
    pub fn delete_room(&mut self, platform: &PlatformId, room: u32) -> usize {
        self.delete_where(|entry| entry.is_in(platform, room))
    }

    fn delete_where(&mut self, matches: impl Fn(&ChatEntry) -> bool) -> usize {
        self.entries
            .iter_mut()
            .filter(|entry| matches(entry))
            .map(|entry| usize::from(entry.message.delete()))
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{ChatAuthor, Segment, UnixMillis};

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

    fn id(value: &str) -> ProviderId {
        ProviderId::new(value).expect("valid identifier")
    }

    fn by(platform: &str, user: &str, message_id: &str, body: &str) -> ChatMessage {
        ChatMessage::new(
            PlatformId::new(platform),
            UnixMillis::from_millis(0),
            ChatAuthor::new(user).with_id(id(user)),
            [Segment::Text(body.to_owned())],
        )
        .with_provider_id(id(message_id))
    }

    fn deleted(history: &ChatHistory) -> Vec<bool> {
        history.iter().map(|e| e.message().is_deleted()).collect()
    }

    #[test]
    fn a_deleted_message_stays_in_place_without_content() {
        let mut history = ChatHistory::new(capacity(10));
        history.push(by("twitch", "u1", "m1", "a"));
        history.push(by("twitch", "u1", "m2", "b"));
        let twitch = PlatformId::new("twitch");
        assert_eq!(history.delete_message(&twitch, &id("m1")), 1);
        assert_eq!(deleted(&history), [true, false]);
        assert_eq!(bodies(&history), ["", "b"]);
        assert_eq!(history.len(), 2);
        // Deleting again changes nothing.
        assert_eq!(history.delete_message(&twitch, &id("m1")), 0);
    }

    #[test]
    fn a_deletion_applies_to_its_own_platform_only() {
        let mut history = ChatHistory::new(capacity(10));
        history.push(by("twitch", "u1", "same", "a"));
        history.push(by("kick", "u1", "same", "b"));
        assert_eq!(
            history.delete_message(&PlatformId::new("twitch"), &id("same")),
            1
        );
        assert_eq!(deleted(&history), [true, false]);
        assert_eq!(
            history.delete_by_author(&PlatformId::new("youtube"), &id("u1")),
            0
        );
    }

    #[test]
    fn deleting_an_unknown_message_changes_nothing() {
        let mut history = ChatHistory::new(capacity(10));
        history.push(by("twitch", "u1", "m1", "a"));
        history.push(message("twitch", "no identifiers"));
        let twitch = PlatformId::new("twitch");
        assert_eq!(history.delete_message(&twitch, &id("m9")), 0);
        assert_eq!(history.delete_by_author(&twitch, &id("u9")), 0);
        assert_eq!(deleted(&history), [false, false]);
    }

    #[test]
    fn a_timeout_deletes_every_message_of_that_user() {
        let mut history = ChatHistory::new(capacity(10));
        history.push(by("twitch", "u1", "m1", "a"));
        history.push(by("twitch", "u2", "m2", "b"));
        history.push(by("twitch", "u1", "m3", "c"));
        assert_eq!(
            history.delete_by_author(&PlatformId::new("twitch"), &id("u1")),
            2
        );
        assert_eq!(deleted(&history), [true, false, true]);
    }

    #[test]
    fn what_is_removed_in_one_chat_stays_in_the_platforms_others() {
        let twitch = PlatformId::new("twitch");
        let mut history = ChatHistory::new(capacity(10));
        history.push_from(by("twitch", "u1", "m1", "a"), Some(0));
        history.push_from(by("twitch", "u1", "m2", "b"), Some(1));
        history.push_from(by("youtube", "u1", "m3", "c"), Some(0));
        history.push(by("twitch", "u1", "m4", "d"));
        assert_eq!(history.delete_by_author_in(&twitch, &id("u1"), 1), 2);
        assert_eq!(deleted(&history), [false, true, false, true]);
        assert_eq!(history.delete_room(&twitch, 0), 1);
        assert_eq!(deleted(&history), [true, true, false, true]);
    }

    #[test]
    fn clearing_a_platform_leaves_the_others() {
        let mut history = ChatHistory::new(capacity(10));
        history.push(by("twitch", "u1", "m1", "a"));
        history.push(by("youtube", "u2", "m2", "b"));
        history.push(message("twitch", "c"));
        assert_eq!(history.delete_platform(&PlatformId::new("twitch")), 2);
        assert_eq!(deleted(&history), [true, false, true]);
        assert_eq!(bodies(&history), ["", "b", ""]);
    }
}
