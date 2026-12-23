//! Chat Global (TASK.md section 10): one history for the chats of every
//! linked channel, the filter the user picked, the title that follows from
//! it, and the channels an outgoing message goes to.
//!
//! [`ChatService`] holds the state behind one lock. It joins channels'
//! chats through [`ChatProvider`]s ([`ChatService::join`]) and merges
//! what every provider delivers into one history: messages, and the
//! providers' deletions (ADR-0214). The UI reads a [`ChatView`] (its
//! [`ChatView::lines`] are sanitized for drawing), changes the filter and
//! the outgoing selection, and sends with [`ChatService::send`], which
//! keeps each channel under its provider's rate limit. Apart from
//! [`ChatService::join`] and [`ChatService::leave`], which wait for an
//! adapter's thread to stop, every method is quick and never waits on
//! I/O, so the UI thread may call it.
//!
//! # Untrusted content
//!
//! Messages are kept as data ([`openrecord_domain::chat`]). The service
//! never logs a message, an author, a channel name or an outgoing text,
//! and its errors never repeat one.

mod channels;
mod joining;
mod lines;
pub mod pictures;
mod sign_ins;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::num::NonZeroUsize;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use openrecord_domain::alert::Moderated;
use openrecord_domain::chat::{
    ChatEntry, ChatFilter, ChatHistory, ChatMessage, ChatMessageId, ChatTarget, ChatTitle,
    LinkFilter, OutgoingError, OutgoingMessage, OutgoingSelector, RateLimiter, SelectError,
    UnixMillis,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::source::{ChatLineLook, ChatWidget};
use openrecord_domain::stream::Destination;

use crate::ports::chat::{
    ChatCapabilities, ChatError, ChatEvent, ChatProvider, ChatStatus, NoPictures, PictureFetcher,
    WidgetLine,
};
pub use channels::ChannelState;
use channels::{ChannelKey, ChannelSink, ChannelStatus, Joined};
pub use joining::JoinReport;
pub use lines::{ChatLine, DISPLAY_AUTHOR_CHARS, DISPLAY_MESSAGE_CHARS};
use pictures::ChatPictures;
pub use sign_ins::DestinationSignIns;

use crate::services::alerts::AlertService;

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
    /// The joined chats and their state, by platform and channel.
    pub channels: Vec<ChannelState>,
    /// Changes whenever the history, the filter, the outgoing selection
    /// or a channel's state changes: a view with the same revision shows
    /// the same thing.
    pub revision: u64,
}

impl ChatView {
    /// The entries ready to draw, oldest first.
    #[must_use]
    pub fn lines(&self) -> Vec<ChatLine> {
        self.entries.iter().map(ChatLine::from_entry).collect()
    }
}

/// The message a widget's line shows, and when it leaves as its lifetime
/// ends (`None`: it stays until pushed out).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineLife {
    /// The message.
    pub id: ChatMessageId,
    /// When it leaves.
    pub leaves_at: Option<UnixMillis>,
}

/// What a chat widget draws at one moment (ADR-0232).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetLines {
    /// The messages, oldest first, sanitized for drawing, in full.
    pub lines: Vec<WidgetLine>,
    /// For each of `lines`, its message and when it leaves.
    pub lives: Vec<LineLife>,
    /// The revision of the chat they were read at
    /// ([`ChatView::revision`]).
    pub revision: u64,
    /// When the drawing changes next on its own, as a message reaches
    /// the widget's lifetime; `None` when only a new revision changes
    /// it.
    pub redraw_at: Option<UnixMillis>,
}

/// What happened to an outgoing message at one target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendOutcome {
    /// The channel.
    pub target: ChatTarget,
    /// Whether the provider took the message.
    pub result: Result<(), ChatError>,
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
    statuses: BTreeMap<ChannelKey, ChannelStatus>,
    /// A number for each chat ever joined: a message keeps its chat's.
    rooms: BTreeMap<ChannelKey, u32>,
    revision: u64,
}

impl State {
    fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// What is known of `key`'s chat; an adapter may report a state before
    /// the join that started it returned.
    fn channel(&mut self, key: &ChannelKey) -> &mut ChannelStatus {
        self.statuses.entry(key.clone()).or_insert(ChannelStatus {
            status: ChatStatus::Connecting,
            readable: true,
            not_sent: None,
            signed_out: false,
        })
    }

    /// The number of `key`'s chat in the history.
    fn room(&mut self, key: &ChannelKey) -> u32 {
        let next = u32::try_from(self.rooms.len()).unwrap_or(u32::MAX);
        *self.rooms.entry(key.clone()).or_insert(next)
    }
}

/// The Chat Global state: history, filter, outgoing selection and the
/// joined chats.
pub struct ChatService {
    state: Mutex<State>,
    joined: Mutex<BTreeMap<ChannelKey, Joined>>,
    origin: Instant,
    pictures: Mutex<Arc<ChatPictures>>,
    /// Takes the alerts the providers report; without it they are
    /// dropped.
    alerts: Mutex<Option<Arc<AlertService>>>,
}

impl fmt::Debug for ChatService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.lock();
        f.debug_struct("ChatService")
            .field("messages", &state.history.len())
            .field("capacity", &state.history.capacity())
            .field("channels", &state.statuses.len())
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
                statuses: BTreeMap::new(),
                rooms: BTreeMap::new(),
                revision: 0,
            }),
            joined: Mutex::new(BTreeMap::new()),
            origin: Instant::now(),
            pictures: Mutex::new(Arc::new(ChatPictures::new(Arc::new(NoPictures)))),
            alerts: Mutex::new(None),
        }
    }

    /// Hand the alerts the providers report from now on (subscriptions,
    /// raids, cheers, paid messages) to `alerts` (ADR-0305).
    pub fn send_alerts_to(&self, alerts: Arc<AlertService>) {
        *self.alerts.lock().unwrap_or_else(PoisonError::into_inner) = Some(alerts);
    }

    /// Where the providers' alerts go, once
    /// [`ChatService::send_alerts_to`] said so.
    fn alert_service(&self) -> Option<Arc<AlertService>> {
        self.alerts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The chat's emote pictures and avatars (ADR-0280). They are read
    /// through no server until [`ChatService::read_pictures_through`]
    /// names a fetcher, and then only once the user turns them on.
    #[must_use]
    pub fn pictures(&self) -> Arc<ChatPictures> {
        Arc::clone(&self.pictures.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Read the chat's pictures through `fetcher` from now on. The
    /// pictures known before are forgotten, and both kinds are off.
    pub fn read_pictures_through(&self, fetcher: Arc<dyn PictureFetcher>) {
        *self.pictures.lock().unwrap_or_else(PoisonError::into_inner) =
            Arc::new(ChatPictures::new(fetcher));
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_joined(&self) -> MutexGuard<'_, BTreeMap<ChannelKey, Joined>> {
        self.joined.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Join `channel`'s chat through `provider`; its events then reach the
    /// history. Joining a channel already joined does nothing, unless its
    /// adapter gave up ([`ChatStatus::Failed`]), its account's sign-in
    /// stopped working, or what the provider allows there changed, as after
    /// a sign-in: it is then joined anew.
    /// Fails only when the provider refuses the channel name.
    pub fn join(
        self: &Arc<Self>,
        provider: &dyn ChatProvider,
        channel: &str,
    ) -> Result<(), ChatError> {
        let key = ChannelKey::new(provider.platform(), channel);
        let capabilities = provider.capabilities_in(channel);
        if let Some(ended) = self.take_ended(&key, capabilities) {
            ended.close();
        }
        if self.lock_joined().contains_key(&key) {
            return Ok(());
        }
        let active = Arc::new(AtomicBool::new(true));
        let sink = Arc::new(ChannelSink {
            service: Arc::downgrade(self),
            key: key.clone(),
            active: Arc::clone(&active),
        });
        let connection = provider.join(channel, sink)?;
        let joined = Joined {
            connection,
            capabilities,
            limiter: RateLimiter::new(capabilities.rate_limit),
            active,
        };
        let mut map = self.lock_joined();
        if map.contains_key(&key) {
            // Joined meanwhile by another caller: keep theirs.
            drop(map);
            joined.close();
            return Ok(());
        }
        map.insert(key.clone(), joined);
        drop(map);
        let mut state = self.lock();
        // The adapter may already have reported a later state.
        state
            .statuses
            .entry(key)
            .or_insert(ChannelStatus {
                status: ChatStatus::Connecting,
                readable: capabilities.read,
                not_sent: None,
                signed_out: false,
            })
            .readable = capabilities.read;
        state.changed();
        Ok(())
    }

    /// `key`'s chat could not be joined: list it as given up, with why.
    fn gave_up(&self, key: &ChannelKey, why: ChatError) {
        let mut state = self.lock();
        state.channel(key).status = ChatStatus::Failed(why);
        state.changed();
    }

    /// Forget `key`'s chat if its adapter gave up, lost its sign-in or was
    /// joined with other capabilities than `now`, for it to be joined anew.
    fn take_ended(&self, key: &ChannelKey, now: ChatCapabilities) -> Option<Joined> {
        let mut joined = self.lock_joined();
        let mut state = self.lock();
        let failed = state
            .statuses
            .get(key)
            .is_some_and(|known| known.signed_out || matches!(known.status, ChatStatus::Failed(_)));
        if !failed && joined.get(key)?.capabilities == now {
            return None;
        }
        state.statuses.remove(key);
        state.changed();
        joined.remove(key)
    }

    /// Leave `channel`'s chat on `platform`, waiting for its adapter to
    /// stop. The messages already received stay.
    pub fn leave(&self, platform: &PlatformId, channel: &str) {
        let key = ChannelKey::new(platform.clone(), channel);
        let joined = self.lock_joined().remove(&key);
        if let Some(joined) = joined {
            joined.close();
        }
        let mut state = self.lock();
        if state.statuses.remove(&key).is_some() {
            state.changed();
        }
    }

    /// Leave every chat.
    pub fn leave_all(&self) {
        let all = std::mem::take(&mut *self.lock_joined());
        for joined in all.into_values() {
            joined.close();
        }
        let mut state = self.lock();
        state.statuses.clear();
        state.changed();
    }

    /// The joined chats and their state, by platform and channel.
    #[must_use]
    pub fn channels(&self) -> Vec<ChannelState> {
        channel_states(&self.lock())
    }

    /// Apply what a joined channel's provider delivered.
    fn apply(&self, key: &ChannelKey, event: ChatEvent) {
        if let ChatEvent::Alert(alert) = event {
            // An adapter delivers only its own platform's alerts.
            if *alert.platform() == key.platform {
                if let Some(alerts) = self.alert_service() {
                    alerts.receive(&alert);
                }
            }
            return;
        }
        let platform = &key.platform;
        self.take_back_alerts(platform, &event);
        let mut state = self.lock();
        let room = state.room(key);
        let changed = match event {
            ChatEvent::Message(message) => {
                // An adapter delivers only its own platform's messages.
                if message.platform() != platform {
                    return;
                }
                // A chat joined anew may give its last messages again, as
                // YouTube's does. One removed since stays removed.
                let known = message.provider_id();
                if known.is_some_and(|id| state.history.holds(platform, id)) {
                    return;
                }
                state.history.push_from(message, Some(room));
                true
            }
            ChatEvent::MessageDeleted(id) => state.history.delete_message(platform, &id) > 0,
            ChatEvent::UserCleared(id) => {
                state.history.delete_by_author_in(platform, &id, room) > 0
            }
            ChatEvent::ChatCleared => state.history.delete_room(platform, room) > 0,
            ChatEvent::Alert(_) => false,
            ChatEvent::NotSent(error) => state.channel(key).not_sent.replace(error) != Some(error),
            ChatEvent::SignedIn(works) => {
                std::mem::replace(&mut state.channel(key).signed_out, !works) == works
            }
            ChatEvent::Status(status) => {
                std::mem::replace(&mut state.channel(key).status, status) != status
            }
        };
        if changed {
            state.changed();
        }
    }

    /// What a moderator removed from `platform`'s chat is removed from the
    /// alerts it told too: the audience sees those.
    fn take_back_alerts(&self, platform: &PlatformId, event: &ChatEvent) {
        let moderated = match event {
            ChatEvent::MessageDeleted(id) => Moderated::Message(id),
            ChatEvent::UserCleared(id) => Moderated::Author(id),
            ChatEvent::ChatCleared => Moderated::Everything,
            _ => return,
        };
        if let Some(alerts) = self.alert_service() {
            alerts.take_back(platform, moderated, alerts.clock());
        }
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

    /// Show only messages written by `user`; an empty name shows them
    /// all.
    pub fn set_user_filter(&self, user: &str) {
        let mut state = self.lock();
        state.filter.set_user(user);
        state.changed();
    }

    /// Show every message, only those with a link, or only those without.
    pub fn set_link_filter(&self, links: LinkFilter) {
        let mut state = self.lock();
        state.filter.set_links(links);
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
            channels: channel_states(&state),
            revision: state.revision,
        }
    }

    /// The messages `widget` draws at `now`, whatever the panel's filter:
    /// the widget has its own ([`ChatWidget::visible`]).
    #[must_use]
    pub fn widget_lines(&self, widget: &ChatWidget, now: UnixMillis) -> WidgetLines {
        let state = self.lock();
        let shown = widget.visible(state.history.iter(), now);
        WidgetLines {
            redraw_at: widget.next_expiry(&shown),
            lives: shown
                .iter()
                .map(|entry| LineLife {
                    id: entry.id(),
                    leaves_at: widget.leaves_at(entry.message()),
                })
                .collect(),
            lines: shown
                .into_iter()
                .map(|entry| {
                    let line = ChatLine::from_entry(entry);
                    WidgetLine {
                        platform: line.platform,
                        author: line.author,
                        author_rgb: line.author_color,
                        segments: line.segments,
                        look: ChatLineLook::FULL,
                    }
                })
                .collect(),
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
        self.set_targets(targets);
    }

    /// List the user's destinations as outgoing targets, as
    /// [`ChatService::sync_destinations`] does; a target can be written to
    /// when its channel's chat is joined through a provider that lets
    /// Open Record write, with a sign-in that works. The revision changes
    /// only when the targets do, so a view may call it each time it
    /// refreshes.
    pub fn sync_joined_destinations(&self, destinations: &[Destination]) {
        let writable: BTreeSet<ChannelKey> = self
            .lock_joined()
            .iter()
            .filter(|(_, joined)| joined.capabilities.write)
            .map(|(key, _)| key.clone())
            .collect();
        let signed_out: BTreeSet<ChannelKey> = self
            .lock()
            .statuses
            .iter()
            .filter(|(_, known)| known.signed_out)
            .map(|(key, _)| key.clone())
            .collect();
        let targets: Vec<ChatTarget> = destinations
            .iter()
            .map(|destination| {
                let key = ChannelKey::new(destination.platform.clone(), &destination.channel);
                ChatTarget {
                    destination: destination.id,
                    platform: destination.platform.clone(),
                    channel: destination.channel.clone(),
                    can_send: writable.contains(&key) && !signed_out.contains(&key),
                }
            })
            .collect();
        self.set_targets(targets);
    }

    fn set_targets(&self, targets: Vec<ChatTarget>) {
        let mut state = self.lock();
        let before = state.outgoing.clone();
        state.outgoing.set_targets(targets);
        if state.outgoing != before {
            state.changed();
        }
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

    /// A new message is on its way: what became of the one before is told
    /// no more.
    fn forget_not_sent(&self, key: &ChannelKey) {
        let mut state = self.lock();
        let known = state.statuses.get_mut(key);
        if known.is_some_and(|known| known.not_sent.take().is_some()) {
            state.changed();
        }
    }

    /// Send `text` to every selected target now, see
    /// [`ChatService::send_at`].
    pub fn send(&self, text: &str) -> Result<Vec<SendOutcome>, OutgoingError> {
        self.send_at(text, Instant::now())
    }

    /// Send `text` to every selected target, as of `now`. Fails as a whole
    /// when the text or the selection is not valid
    /// ([`ChatService::compose`]); otherwise reports each target in order.
    /// A target is skipped with an error when its chat is not joined, its
    /// provider does not let Open Record write, the text is longer than
    /// the provider accepts, or sending now would pass the provider's rate
    /// limit; only messages the provider took count towards that limit.
    /// The message is not added to the history: providers that echo it
    /// deliver it like any other.
    pub fn send_at(&self, text: &str, now: Instant) -> Result<Vec<SendOutcome>, OutgoingError> {
        let message = self.compose(text)?;
        let at = now.saturating_duration_since(self.origin);
        let chars = message.text().chars().count();
        let mut joined = self.lock_joined();
        let outcomes = message
            .targets()
            .iter()
            .map(|target| {
                let key = ChannelKey::new(target.platform.clone(), &target.channel);
                self.forget_not_sent(&key);
                let result = match joined.get_mut(&key) {
                    None => Err(ChatError::NotJoined),
                    Some(chat) => send_to(chat, message.text(), chars, at),
                };
                SendOutcome {
                    target: target.clone(),
                    result,
                }
            })
            .collect();
        Ok(outcomes)
    }
}

impl Drop for ChatService {
    fn drop(&mut self) {
        let all = std::mem::take(&mut *self.lock_joined());
        for joined in all.into_values() {
            joined.close();
        }
    }
}

fn send_to(
    chat: &mut Joined,
    text: &str,
    chars: usize,
    at: std::time::Duration,
) -> Result<(), ChatError> {
    if !chat.capabilities.write {
        return Err(ChatError::ReadOnly);
    }
    if chars > chat.capabilities.max_outgoing_chars {
        return Err(ChatError::TooLong {
            max: chat.capabilities.max_outgoing_chars,
        });
    }
    chat.limiter
        .check(at)
        .map_err(|retry_after| ChatError::RateLimited { retry_after })?;
    chat.connection.send(text)?;
    // Checked just above with the same time, so this records.
    let _ = chat.limiter.try_acquire(at);
    Ok(())
}

fn channel_states(state: &State) -> Vec<ChannelState> {
    state
        .statuses
        .iter()
        .map(|(key, known)| ChannelState {
            platform: key.platform.clone(),
            channel: key.channel.clone(),
            status: known.status,
            readable: known.readable,
            not_sent: known.not_sent,
            signed_out: known.signed_out,
        })
        .collect()
}

#[cfg(test)]
mod tests;
