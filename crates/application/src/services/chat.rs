//! Chat Global (TASK.md section 10): one history for the chats of every
//! linked channel, the filter the user picked, the title that follows from
//! it, and the channels an outgoing message goes to.
//!
//! [`ChatService`] holds the state behind one lock. Provider adapters (not
//! written yet) call [`ChatService::receive`] from their own threads; the
//! UI reads a [`ChatView`] and changes the filter and the outgoing
//! selection. Every method is quick and never waits on I/O, so the UI
//! thread may call it.
//!
//! # Untrusted content
//!
//! Messages are kept as data ([`openrecord_domain::chat`]). The service
//! never logs a message, an author or an outgoing text, and its errors
//! never repeat one.

use std::collections::BTreeSet;
use std::fmt;
use std::num::NonZeroUsize;
use std::sync::{Mutex, MutexGuard, PoisonError};

use openrecord_domain::chat::{
    ChatEntry, ChatFilter, ChatHistory, ChatMessage, ChatMessageId, ChatTarget, ChatTitle,
    OutgoingError, OutgoingMessage, OutgoingSelector, SelectError,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Destination;

/// Messages a history holds when the caller has no preference.
pub const DEFAULT_CAPACITY: NonZeroUsize = match NonZeroUsize::new(1000) {
    Some(capacity) => capacity,
    None => unreachable!(),
};

/// What the chat shows at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatView {
    /// The chat's title for the current platform selection.
    pub title: ChatTitle,
    /// The newest messages the filter accepts, oldest first.
    pub entries: Vec<ChatEntry>,
    /// Messages dropped from the history to make room, since it started.
    pub dropped: u64,
    /// Changes whenever the history, the filter or the outgoing selection
    /// changes: a view with the same revision shows the same thing.
    pub revision: u64,
}

/// An outgoing target and whether it is selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetChoice {
    /// The channel.
    pub target: ChatTarget,
    /// Whether outgoing messages go to it.
    pub selected: bool,
}

struct State {
    history: ChatHistory,
    filter: ChatFilter,
    outgoing: OutgoingSelector,
    revision: u64,
}

impl State {
    fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
}

/// The Chat Global state: history, filter and outgoing selection.
pub struct ChatService {
    state: Mutex<State>,
}

impl fmt::Debug for ChatService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.lock();
        f.debug_struct("ChatService")
            .field("messages", &state.history.len())
            .field("capacity", &state.history.capacity())
            .field("revision", &state.revision)
            .finish_non_exhaustive()
    }
}

impl Default for ChatService {
    fn default() -> Self {
        Self::new(DEFAULT_CAPACITY)
    }
}

impl ChatService {
    /// An empty chat keeping at most `capacity` messages, showing every
    /// platform, with no outgoing target.
    #[must_use]
    pub fn new(capacity: NonZeroUsize) -> Self {
        Self {
            state: Mutex::new(State {
                history: ChatHistory::new(capacity),
                filter: ChatFilter::default(),
                outgoing: OutgoingSelector::default(),
                revision: 0,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Add a message received from a provider, dropping the oldest one if
    /// the history is full.
    pub fn receive(&self, message: ChatMessage) -> ChatMessageId {
        let mut state = self.lock();
        let id = state.history.push(message);
        state.changed();
        id
    }

    /// Drop every message.
    pub fn clear_history(&self) {
        let mut state = self.lock();
        state.history.clear();
        state.changed();
    }

    /// Show only `platforms`; an empty set shows them all.
    pub fn set_platform_filter(&self, platforms: impl IntoIterator<Item = PlatformId>) {
        let mut state = self.lock();
        state.filter.set_platforms(platforms);
        state.changed();
    }

    /// Show only messages containing `query`; an empty query shows them
    /// all.
    pub fn set_text_filter(&self, query: &str) {
        let mut state = self.lock();
        state.filter.set_query(query);
        state.changed();
    }

    /// The current filter.
    #[must_use]
    pub fn filter(&self) -> ChatFilter {
        self.lock().filter.clone()
    }

    /// The chat's title for the current platform selection.
    #[must_use]
    pub fn title(&self) -> ChatTitle {
        self.lock().filter.title()
    }

    /// The newest `max` messages the filter accepts, with the title.
    #[must_use]
    pub fn view(&self, max: usize) -> ChatView {
        let state = self.lock();
        ChatView {
            title: state.filter.title(),
            entries: state
                .history
                .newest(&state.filter, max)
                .into_iter()
                .cloned()
                .collect(),
            dropped: state.history.dropped(),
            revision: state.revision,
        }
    }

    /// The current revision, see [`ChatView::revision`].
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.lock().revision
    }

    /// List the user's destinations as outgoing targets, in their order.
    /// `can_send` tells whether a platform's chat can be written to; a
    /// target that cannot is listed but never selected. Selections of
    /// destinations still listed with the same platform and channel are
    /// kept; a new destination starts unselected.
    pub fn sync_destinations(
        &self,
        destinations: &[Destination],
        can_send: impl Fn(&PlatformId) -> bool,
    ) {
        let targets: Vec<ChatTarget> = destinations
            .iter()
            .map(|destination| ChatTarget {
                destination: destination.id,
                platform: destination.platform.clone(),
                channel: destination.channel.clone(),
                can_send: can_send(&destination.platform),
            })
            .collect();
        let mut state = self.lock();
        state.outgoing.set_targets(targets);
        state.changed();
    }

    /// Every outgoing target, in order, with its selection.
    #[must_use]
    pub fn targets(&self) -> Vec<TargetChoice> {
        let state = self.lock();
        state
            .outgoing
            .targets()
            .iter()
            .map(|target| TargetChoice {
                target: target.clone(),
                selected: state.outgoing.is_selected(target.destination),
            })
            .collect()
    }

    /// Send outgoing messages to `destination` too.
    pub fn select_target(&self, destination: DestinationId) -> Result<(), SelectError> {
        let mut state = self.lock();
        state.outgoing.select(destination)?;
        state.changed();
        Ok(())
    }

    /// Stop sending outgoing messages to `destination`.
    pub fn deselect_target(&self, destination: DestinationId) {
        let mut state = self.lock();
        state.outgoing.deselect(destination);
        state.changed();
    }

    /// Send outgoing messages to every target that accepts them.
    pub fn select_all_targets(&self) {
        let mut state = self.lock();
        state.outgoing.select_all();
        state.changed();
    }

    /// The platforms of the selected targets.
    #[must_use]
    pub fn selected_platforms(&self) -> BTreeSet<PlatformId> {
        self.lock()
            .outgoing
            .selected()
            .map(|target| target.platform.clone())
            .collect()
    }

    /// Check `text` and pair it with the selected targets, for the
    /// provider adapters to send.
    pub fn compose(&self, text: &str) -> Result<OutgoingMessage, OutgoingError> {
        self.lock().outgoing.compose(text)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;

    use openrecord_domain::chat::{ChatAuthor, Segment, UnixMillis, GLOBAL_TITLE};
    use openrecord_domain::stream::Protocol;

    use super::*;

    fn capacity(value: usize) -> NonZeroUsize {
        NonZeroUsize::new(value).expect("non-zero")
    }

    fn message(platform: &str, body: &str) -> ChatMessage {
        ChatMessage::new(
            PlatformId::new(platform),
            UnixMillis::from_millis(1_700_000_000_000),
            ChatAuthor::new("viewer"),
            [Segment::Text(body.to_owned())],
        )
    }

    fn destination(id: u64, platform: &str) -> Destination {
        Destination {
            id: DestinationId::from_raw(id),
            platform: PlatformId::new(platform),
            channel: format!("channel-{id}"),
            protocol: Protocol::Rtmps,
            ingest_url: None,
            enabled: true,
        }
    }

    fn bodies(view: &ChatView) -> Vec<String> {
        view.entries
            .iter()
            .map(|e| e.message().plain_text())
            .collect()
    }

    #[test]
    fn messages_from_several_providers_share_one_history() {
        let chat = ChatService::new(capacity(10));
        chat.receive(message("twitch", "a"));
        chat.receive(message("youtube", "b"));
        chat.receive(message("kick", "c"));
        let view = chat.view(usize::MAX);
        assert_eq!(bodies(&view), ["a", "b", "c"]);
        let platforms: Vec<&str> = view
            .entries
            .iter()
            .map(|e| e.message().platform().as_str())
            .collect();
        assert_eq!(platforms, ["twitch", "youtube", "kick"]);
        assert_eq!(view.title, ChatTitle::Global);
    }

    #[test]
    fn the_history_is_bounded() {
        let chat = ChatService::new(capacity(2));
        for body in ["a", "b", "c"] {
            chat.receive(message("twitch", body));
        }
        let view = chat.view(usize::MAX);
        assert_eq!(bodies(&view), ["b", "c"]);
        assert_eq!(view.dropped, 1);
    }

    #[test]
    fn the_view_keeps_the_newest_matches() {
        let chat = ChatService::default();
        for body in ["a", "b", "c"] {
            chat.receive(message("twitch", body));
        }
        assert_eq!(bodies(&chat.view(2)), ["b", "c"]);
    }

    #[test]
    fn the_title_follows_the_platform_filter() {
        let chat = ChatService::default();
        chat.receive(message("twitch", "a"));
        chat.receive(message("youtube", "b"));

        chat.set_platform_filter([PlatformId::new("youtube")]);
        let view = chat.view(usize::MAX);
        assert_eq!(view.title.label(), "YouTube Chat");
        assert_eq!(bodies(&view), ["b"]);

        chat.set_platform_filter([PlatformId::new("youtube"), PlatformId::new("twitch")]);
        assert_eq!(chat.title().label(), GLOBAL_TITLE);

        chat.set_platform_filter([]);
        assert_eq!(chat.title(), ChatTitle::Global);
        assert_eq!(bodies(&chat.view(usize::MAX)), ["a", "b"]);
    }

    #[test]
    fn the_text_filter_applies_to_the_view() {
        let chat = ChatService::default();
        chat.receive(message("twitch", "GG well played"));
        chat.receive(message("youtube", "hello"));
        chat.set_text_filter("gg");
        assert_eq!(bodies(&chat.view(usize::MAX)), ["GG well played"]);
        assert_eq!(chat.filter().query(), "gg");
        chat.set_text_filter("");
        assert_eq!(chat.view(usize::MAX).entries.len(), 2);
    }

    #[test]
    fn the_revision_changes_with_every_change() {
        let chat = ChatService::default();
        let start = chat.revision();
        chat.receive(message("twitch", "a"));
        let after_receive = chat.revision();
        assert_ne!(after_receive, start);
        assert_eq!(chat.view(1).revision, after_receive);
        chat.set_text_filter("x");
        assert_ne!(chat.revision(), after_receive);
    }

    #[test]
    fn outgoing_targets_come_from_the_destinations() {
        let chat = ChatService::default();
        chat.sync_destinations(
            &[
                destination(1, "twitch"),
                destination(2, "youtube"),
                destination(3, "custom"),
            ],
            |platform| platform.as_str() != "custom",
        );
        let targets = chat.targets();
        assert_eq!(targets.len(), 3);
        assert!(targets.iter().all(|choice| !choice.selected));
        assert!(!targets[2].target.can_send);
        assert_eq!(chat.compose("hi"), Err(OutgoingError::NoTarget));

        chat.select_all_targets();
        let message = chat.compose("hi").expect("two targets");
        let ids: Vec<u64> = message
            .targets()
            .iter()
            .map(|t| t.destination.get())
            .collect();
        assert_eq!(ids, [1, 2]);
        assert_eq!(
            chat.selected_platforms(),
            [PlatformId::new("twitch"), PlatformId::new("youtube")].into()
        );
    }

    #[test]
    fn a_removed_destination_leaves_the_outgoing_selection() {
        let chat = ChatService::default();
        chat.sync_destinations(
            &[destination(1, "twitch"), destination(2, "youtube")],
            |_| true,
        );
        chat.select_target(DestinationId::from_raw(1))
            .expect("listed");
        chat.select_target(DestinationId::from_raw(2))
            .expect("listed");
        chat.sync_destinations(&[destination(2, "youtube")], |_| true);
        let ids: Vec<u64> = chat
            .compose("hi")
            .expect("one target")
            .targets()
            .iter()
            .map(|t| t.destination.get())
            .collect();
        assert_eq!(ids, [2]);
        chat.deselect_target(DestinationId::from_raw(2));
        assert_eq!(chat.compose("hi"), Err(OutgoingError::NoTarget));
    }

    #[test]
    fn a_reused_destination_identifier_is_not_selected() {
        let chat = ChatService::default();
        chat.sync_destinations(&[destination(1, "twitch")], |_| true);
        chat.select_target(DestinationId::from_raw(1))
            .expect("listed");
        // Removed, then another Twitch channel added under the same id.
        let mut other = destination(1, "twitch");
        other.channel = "another-channel".to_owned();
        chat.sync_destinations(&[other], |_| true);
        assert!(chat.targets().iter().all(|choice| !choice.selected));
        assert_eq!(chat.compose("hi"), Err(OutgoingError::NoTarget));
    }

    #[test]
    fn selecting_an_unknown_or_read_only_target_fails() {
        let chat = ChatService::default();
        chat.sync_destinations(&[destination(1, "twitch")], |_| false);
        assert_eq!(
            chat.select_target(DestinationId::from_raw(1)),
            Err(SelectError::CannotSend)
        );
        assert_eq!(
            chat.select_target(DestinationId::from_raw(7)),
            Err(SelectError::UnknownTarget)
        );
    }

    #[test]
    fn clear_history_empties_the_view() {
        let chat = ChatService::default();
        chat.receive(message("twitch", "a"));
        chat.clear_history();
        assert_eq!(chat.view(usize::MAX).entries.len(), 0);
    }

    #[test]
    fn adapters_on_several_threads_feed_one_history() {
        let chat = Arc::new(ChatService::new(capacity(1000)));
        let handles: Vec<_> = ["twitch", "youtube", "kick"]
            .into_iter()
            .map(|platform| {
                let chat = Arc::clone(&chat);
                thread::spawn(move || {
                    for index in 0..100 {
                        chat.receive(message(platform, &index.to_string()));
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().expect("adapter thread");
        }
        let view = chat.view(usize::MAX);
        assert_eq!(view.entries.len(), 300);
        let ids: Vec<u64> = view.entries.iter().map(|e| e.id().get()).collect();
        assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn debug_output_shows_no_content() {
        let chat = ChatService::default();
        chat.receive(message("twitch", "private words"));
        let debug = format!("{chat:?}");
        assert!(!debug.contains("private"), "{debug}");
    }
}
