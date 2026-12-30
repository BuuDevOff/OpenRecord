//! The chat panel of the Production tab (TASK.md 10.2 to 10.4, ADR-0232):
//! the messages of every joined chat in one list, filters, and a field to
//! write to the channels chosen in the destination selector.
//!
//! The panel is the body of the chat drawer, in the right rail's dock or
//! pinned above it (`super::surfaces`); its header (title, pin, hide) is
//! drawn by `super::drawers`. It reads the [`ChatService`] of the
//! services: each row is a [`ChatLine`](openrecord_application::services::chat::ChatLine),
//! already sanitized for drawing, so a message is drawn as plain text
//! only. Emotes are drawn as their code, set apart in the accent colour,
//! and an author as their initial, until the user turns emote pictures or
//! avatars on with the panel's switches ([`pictures`], ADR-0280).
//!
//! [`toolbar`] draws what is over the messages, [`draw`] a message,
//! [`composer`] the card one writes in and [`picker`] the emoji
//! (ADR-0444).
//!
//! The list follows the newest message while it shows its last row. Once
//! the user scrolled up, the rows they read stay where they are: new ones
//! are listed under them, up to [`MAX_READING`] rows, and a button says how
//! many came and goes to the newest.
//!
//! Opening the drawer joins the chat of each enabled destination whose
//! platform has one of the services' chat providers, and leaves the chats
//! no destination names any more (ADR-0255). Nothing joins a chat before
//! the user opens the drawer: building the panel only reads.
//!
//! While the panel is drawn, it asks the service for its revision every
//! [`POLL`]; a new revision reads the view again and redraws. Once a
//! redraw it asked for is not drawn (the drawer is hidden), it stops
//! asking until it is drawn again. So it does while other windows cover it
//! (ADR-0431); what came meanwhile is read as soon as it can be seen.
//!
//! Nothing here logs a message, an author or a channel name, and element
//! identifiers carry indexes only.

mod composer;
mod draw;
pub mod model;
mod picker;
mod pictures;
#[cfg(test)]
mod pictures_tests;
#[cfg(test)]
mod tests;
mod toolbar;

use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, prelude::*, AnyElement, Bounds, Context, Div, Entity, EventEmitter, Focusable, FontWeight,
    Hsla, Pixels, Role, ScrollHandle, SharedString, Stateful, Subscription, Window,
};
use openrecord_application::ports::chat::{LocalClock, UnknownLocalClock};
use openrecord_application::services::chat::ChatService;
use openrecord_domain::chat::limits::MAX_OUTGOING_CHARS;
use openrecord_domain::chat::{ChatEntry, ChatFilter, ChatMessageId, ChatTitle, LinkFilter};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;

use self::model::{ChatRow, TargetRow, MAX_SHOWN};
use self::picker::EmojiPicker;
use self::pictures::PanelPictures;
use crate::components::{
    button, icon, motion, tab_stop, ButtonKind, IconName, TextInput, TextInputEvent,
};
use crate::exposure::ExposedInWindow;
use crate::locale::{fill, language, text, Key, Language};
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, icon_size, px, radius, spacing};

/// How often a panel that can be seen asks the service whether anything changed.
pub const POLL: Duration = Duration::from_millis(250);

/// Most rows listed while the user reads back: enough to scroll down
/// through what came meanwhile.
const MAX_READING: usize = 2 * MAX_SHOWN;

/// Most bytes typed in a filter field.
const FILTER_BYTES: usize = 256;

/// Widest the sentence of an empty list runs.
const EMPTY_WIDTH: f32 = 240.0;

/// The panel asks for the page where destinations are added and turned on.
pub struct OpenDestinations;

impl EventEmitter<OpenDestinations> for ChatPanel {}

/// Where the composer's card was drawn last.
type ComposerBounds = Rc<Cell<Option<Bounds<Pixels>>>>;

/// What the bar over the messages has open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Card {
    /// The search field and the filters.
    Search,
    /// The switches of the pictures.
    Pictures,
}

/// The chat panel.
pub struct ChatPanel {
    /// The revision of the view last read, if any.
    revision: Option<u64>,
    /// The chat's title for the platform filter.
    title: ChatTitle,
    /// The rows listed, oldest first.
    rows: Vec<ChatRow>,
    /// The newest message there was as the list last showed its last row.
    seen: Option<ChatMessageId>,
    /// How many came since, while the user reads back.
    unread: usize,
    /// The filter of the rows listed.
    filter: ChatFilter,
    /// What the list says when it is empty.
    empty: Option<(&'static str, &'static str)>,
    /// The platforms the filter offers, and those selected.
    platforms: Vec<PlatformId>,
    selected_platforms: BTreeSet<PlatformId>,
    links: LinkFilter,
    /// The joined chats: how many, and how many are connected.
    joined: (usize, usize),
    /// What is said of each joined chat that gave up.
    failures: Vec<String>,
    /// Whether joining the chats again may help one of them.
    can_retry: bool,
    /// What there is to know of the joined chats.
    notes: Vec<String>,
    /// The joined chats as last seen and whether each lost its sign-in, to
    /// list the targets again when they change.
    channels_seen: Vec<(PlatformId, String, bool)>,
    /// The destination selector.
    targets: Vec<TargetRow>,
    /// What the last send said, and whether every channel took it.
    outcome: Option<(Vec<String>, bool)>,
    /// The pictures of the rows listed, and the switches.
    pictures: PanelPictures,
    search: Entity<TextInput>,
    user: Entity<TextInput>,
    message: Entity<TextInput>,
    /// The emoji picker, which writes in `message`.
    picker: Entity<EmojiPicker>,
    composer_bounds: ComposerBounds,
    /// What the bar has open.
    card: Option<Card>,
    /// The field that takes the focus once drawn, as the picker's does.
    to_focus: Option<Entity<TextInput>>,
    /// The list's scroll; new messages scroll it to the bottom only when
    /// it shows its last row.
    scroll: ScrollHandle,
    /// Whether a poll is running.
    polling: bool,
    /// Whether a redraw the poll asked for has not been drawn yet.
    unseen: bool,
    /// Whether the panel is under other windows.
    exposed: ExposedInWindow,
    /// The language the fields' labels are in.
    language: Language,
    _subscriptions: Vec<Subscription>,
}

impl ChatPanel {
    /// The panel over the chat of the services, if any.
    pub fn new(cx: &mut Context<'_, Self>) -> Self {
        let language = language(cx);
        let search = cx.new(|cx| {
            let label = text(Key::ChatSearch, language);
            TextInput::plain(label, label, FILTER_BYTES, cx)
        });
        let user = cx.new(|cx| {
            let label = text(Key::ChatUser, language);
            TextInput::plain(label, label, FILTER_BYTES, cx)
        });
        let message = cx.new(|cx| {
            let label = text(Key::ChatMessage, language);
            // Room past the cap, so a long paste is refused, not cut.
            TextInput::plain(label, label, MAX_OUTGOING_CHARS * 4 + 64, cx).bare()
        });
        let composer_bounds = ComposerBounds::default();
        let picker = cx.new(|cx| EmojiPicker::new(message.clone(), composer_bounds.clone(), cx));
        let subscriptions = vec![
            cx.subscribe(&search, |panel: &mut Self, input, event, cx| {
                if matches!(event, TextInputEvent::Changed) {
                    let query = input.read(cx).text().to_owned();
                    if let Some(chat) = chat(cx) {
                        chat.set_text_filter(&query);
                    }
                    panel.refresh(cx);
                }
            }),
            cx.subscribe(&user, |panel: &mut Self, input, event, cx| {
                if matches!(event, TextInputEvent::Changed) {
                    let name = input.read(cx).text().to_owned();
                    if let Some(chat) = chat(cx) {
                        chat.set_user_filter(&name);
                    }
                    panel.refresh(cx);
                }
            }),
            cx.subscribe(&message, |panel: &mut Self, _, event, cx| match event {
                TextInputEvent::Submitted => panel.send(cx),
                TextInputEvent::Changed => {
                    // The button and the count follow what is typed.
                    panel.outcome = None;
                    cx.notify();
                }
                TextInputEvent::Cancelled => {}
            }),
            // Its button is lit while it is open.
            cx.observe(&picker, |_, _, cx| cx.notify()),
        ];
        let mut panel = Self {
            revision: None,
            title: ChatTitle::Global,
            rows: Vec::new(),
            seen: None,
            unread: 0,
            filter: ChatFilter::default(),
            empty: None,
            platforms: Vec::new(),
            selected_platforms: BTreeSet::new(),
            links: LinkFilter::Any,
            joined: (0, 0),
            failures: Vec::new(),
            can_retry: false,
            notes: Vec::new(),
            channels_seen: Vec::new(),
            targets: Vec::new(),
            outcome: None,
            pictures: PanelPictures::default(),
            search,
            user,
            message,
            picker,
            composer_bounds,
            card: None,
            to_focus: None,
            scroll: ScrollHandle::new(),
            polling: false,
            unseen: false,
            exposed: ExposedInWindow::default(),
            language,
            _subscriptions: subscriptions,
        };
        cx.on_release(|panel, cx| panel.pictures.release_all(cx))
            .detach();
        panel.refresh(cx);
        Self::reload_targets(false, cx);
        panel
    }

    /// The chat's title in `language`.
    pub fn title(&self, language: Language) -> String {
        model::title(&self.title, language)
    }

    /// The rows listed, oldest first.
    #[cfg(test)]
    pub fn rows(&self) -> &[ChatRow] {
        &self.rows
    }

    /// The destination selector's rows.
    #[cfg(test)]
    pub fn targets(&self) -> &[TargetRow] {
        &self.targets
    }

    /// What the last send said.
    #[cfg(test)]
    pub fn outcome(&self) -> Option<&(Vec<String>, bool)> {
        self.outcome.as_ref()
    }

    /// The pictures of the rows listed.
    #[cfg(test)]
    pub fn pictures(&self) -> &PanelPictures {
        &self.pictures
    }

    /// Read the chat's view again.
    pub fn refresh(&mut self, cx: &mut Context<'_, Self>) {
        let Some(chat) = chat(cx) else {
            return;
        };
        let at_bottom = self.at_bottom();
        let filter = chat.filter();
        // Rows being read stay; another filter lists other rows.
        let reading = self
            .rows
            .first()
            .map(|row| row.id)
            .filter(|_| !at_bottom && filter == self.filter);
        let mut view = chat.view(if reading.is_some() {
            usize::MAX
        } else {
            MAX_SHOWN
        });
        let caught_up = self.unread > 0 && reading.is_none();
        self.unread = match (reading, self.seen) {
            (Some(_), Some(seen)) => {
                let newer = view.entries.iter().rev();
                newer.take_while(|entry| entry.id() > seen).count()
            }
            _ => 0,
        };
        if let Some(first) = reading {
            view.entries.retain(|entry| entry.id() >= first);
            view.entries.truncate(MAX_READING);
        } else {
            self.seen = view.entries.last().map(ChatEntry::id);
        }
        self.filter.clone_from(&filter);
        let language = language(cx);
        let clock = clock(cx);
        let lines = view.lines();
        self.rows = lines
            .iter()
            .map(|line| model::row(line, clock.utc_offset_minutes(line.sent_at), language))
            .collect();
        let filtered = !filter.query().is_empty()
            || !filter.user().is_empty()
            || filter.links() != LinkFilter::Any
            || !filter.platforms().is_empty();
        self.empty = model::empty_state(&view, filtered, language);
        self.selected_platforms.clone_from(filter.platforms());
        self.platforms = model::platform_choices(&view, &self.selected_platforms);
        self.links = filter.links();
        self.title = view.title.clone();
        self.joined = (
            view.channels
                .iter()
                .filter(|channel| {
                    channel.status == openrecord_application::ports::chat::ChatStatus::Joined
                })
                .count(),
            view.channels.len(),
        );
        self.failures = model::failures(&view, language);
        self.notes = model::notes(&view, language);
        self.can_retry = model::can_retry(&view);
        // One that says "sent" is wrong once a chat refused the message.
        if view
            .channels
            .iter()
            .any(|channel| channel.not_sent.is_some())
        {
            self.outcome.take_if(|(_, ok)| *ok);
        }
        let channels: Vec<(PlatformId, String, bool)> = view
            .channels
            .iter()
            .map(|channel| {
                (
                    channel.platform.clone(),
                    channel.channel.clone(),
                    channel.signed_out,
                )
            })
            .collect();
        let changed_channels = channels != self.channels_seen;
        self.channels_seen = channels;
        let new_rows = self.revision != Some(view.revision);
        self.revision = Some(view.revision);
        if (new_rows || caught_up) && at_bottom {
            self.scroll.scroll_to_bottom();
        }
        if changed_channels {
            Self::reload_targets(false, cx);
        }
        self.pictures.read(&self.rows, &chat.pictures(), cx);
        cx.notify();
    }

    /// Turn emote pictures or avatars on or off.
    fn set_pictures(
        &mut self,
        settings: openrecord_application::services::chat::pictures::PictureSettings,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(chat) = chat(cx) {
            chat.pictures().set_settings(settings);
        }
        self.refresh(cx);
    }

    /// Go to the newest message.
    fn go_to_newest(&mut self, cx: &mut Context<'_, Self>) {
        self.rows.clear();
        self.scroll.scroll_to_bottom();
        self.refresh(cx);
    }

    /// Whether the list shows its last row; a list not laid out yet, or
    /// too short to scroll, does.
    fn at_bottom(&self) -> bool {
        let max = self.scroll.max_offset().y;
        max <= px(1.0) || -self.scroll.offset().y >= max - px(2.0)
    }

    /// The drawer opened: read the chat, join the chats of the
    /// destinations and list them again.
    pub fn opened(&mut self, cx: &mut Context<'_, Self>) {
        self.refresh(cx);
        Self::reload_targets(true, cx);
    }

    /// List the destinations again, on the background executor, as the
    /// outgoing targets; with `join`, first join their chats through the
    /// services' providers there (joining and leaving may wait for an
    /// adapter's thread).
    fn reload_targets(join: bool, cx: &mut Context<'_, Self>) {
        let Some(services) = cx.try_global::<UiServices>() else {
            return;
        };
        let repository = Arc::clone(&services.destinations);
        let chat = Arc::clone(&services.chat);
        let providers = if join {
            services.chat_providers.clone()
        } else {
            Vec::new()
        };
        let joining = Arc::clone(&chat);
        cx.spawn(async move |this, cx| {
            let listed = cx
                .background_executor()
                .spawn(async move {
                    let listed = repository.list();
                    if let (Ok(destinations), false) = (&listed, providers.is_empty()) {
                        joining.join_destinations(&providers, destinations);
                    }
                    listed
                })
                .await;
            this.update(cx, |panel, cx| {
                // A list that cannot be read keeps the targets known.
                if let Ok(destinations) = listed {
                    chat.sync_joined_destinations(&destinations);
                }
                panel.targets = model::target_rows(&chat.targets());
                if join {
                    panel.refresh(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Show only the platforms of `selected`; empty shows them all.
    fn set_platforms(&mut self, selected: BTreeSet<PlatformId>, cx: &mut Context<'_, Self>) {
        if let Some(chat) = chat(cx) {
            chat.set_platform_filter(selected);
        }
        self.refresh(cx);
    }

    fn set_links(&mut self, links: LinkFilter, cx: &mut Context<'_, Self>) {
        if let Some(chat) = chat(cx) {
            chat.set_link_filter(links);
        }
        self.refresh(cx);
    }

    /// Open or close `card`; one is open at a time.
    fn toggle_card(&mut self, card: Card, cx: &mut Context<'_, Self>) {
        self.card = (self.card != Some(card)).then_some(card);
        cx.notify();
    }

    /// Open or close the search, its field ready to type in.
    fn open_search(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.toggle_card(Card::Search, cx);
        if self.card.is_some() {
            self.to_focus = Some(self.search.clone());
        } else {
            focus_next(&self.message, window, cx);
        }
    }

    /// List every message again, whatever its words, author or links.
    fn clear_filters(&mut self, cx: &mut Context<'_, Self>) {
        for field in [&self.search, &self.user] {
            field.update(cx, |field, cx| field.set_text("", cx));
        }
        if let Some(chat) = chat(cx) {
            chat.set_text_filter("");
            chat.set_user_filter("");
        }
        self.set_links(LinkFilter::Any, cx);
    }

    /// Open or close the emoji picker, with the emotes of the rows listed.
    fn toggle_picker(&mut self, cx: &mut Context<'_, Self>) {
        let emotes = picker::emotes_of(&self.rows);
        self.picker.update(cx, |picker, cx| {
            if picker.is_open() {
                picker.close(cx);
            } else {
                picker.open(emotes, cx);
            }
        });
        cx.notify();
    }

    /// Write to `author`: their name in the message, ready to go on.
    fn mention(&mut self, author: &str, window: &mut Window, cx: &mut Context<'_, Self>) {
        let name = author.trim_start_matches('@');
        self.message.update(cx, |field, cx| {
            field.insert_word(&format!("@{name}"), window, cx);
        });
        focus_next(&self.message, window, cx);
    }

    fn toggle_target(&mut self, destination: DestinationId, cx: &mut Context<'_, Self>) {
        let Some(chat) = chat(cx) else {
            return;
        };
        let selected = self
            .targets
            .iter()
            .any(|target| target.destination == destination && target.selected);
        if selected {
            chat.deselect_target(destination);
        } else if chat.select_target(destination).is_err() {
            // Not listed any more, or cannot be written to: list again.
            Self::reload_targets(false, cx);
            return;
        }
        self.targets = model::target_rows(&chat.targets());
        cx.notify();
    }

    /// Send what is typed to the chosen channels. The field is emptied
    /// once at least one channel took it.
    pub fn send(&mut self, cx: &mut Context<'_, Self>) {
        let Some(chat) = chat(cx) else {
            return;
        };
        self.picker.update(cx, EmojiPicker::close);
        let language = language(cx);
        let typed = self.message.read(cx).text().to_owned();
        self.outcome = Some(match chat.send(&typed) {
            Ok(outcomes) => {
                if outcomes.iter().any(|outcome| outcome.result.is_ok()) {
                    self.message.update(cx, |field, cx| field.set_text("", cx));
                }
                model::outcome(&outcomes, language)
            }
            Err(error) => (vec![model::refusal(error, language)], false),
        });
        cx.notify();
    }

    /// Ask the service for its revision every [`POLL`] while drawn and not
    /// under other windows.
    fn keep_polling(&mut self, cx: &mut Context<'_, Self>) {
        self.unseen = false;
        if self.polling || !self.exposed.is_seen(cx) {
            return;
        }
        self.polling = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(POLL).await;
            let going = this.update(cx, Self::tick).unwrap_or(false);
            if !going {
                break;
            }
        })
        .detach();
    }

    /// One poll: redraw on a new revision; stop once a redraw asked for
    /// was not drawn.
    fn tick(&mut self, cx: &mut Context<'_, Self>) -> bool {
        if self.unseen || !self.exposed.is_seen(cx) {
            self.polling = false;
            return false;
        }
        let Some(chat) = chat(cx) else {
            self.polling = false;
            return false;
        };
        let caught_up = self.unread > 0 && self.at_bottom();
        if Some(chat.revision()) != self.revision
            || caught_up
            || self.pictures.changed(&chat.pictures())
        {
            self.refresh(cx);
            self.unseen = true;
        }
        true
    }

    /// The panel went under other windows, or came back: what came meanwhile
    /// is read at once, and the redraw starts the polls again.
    fn exposure_changed(&mut self, cx: &mut Context<'_, Self>) {
        if !self.polling {
            self.tick(cx);
        }
        cx.notify();
    }

    /// Give the fields their labels in `language`, once it changed.
    fn relabel(&mut self, language: Language, cx: &mut Context<'_, Self>) {
        if language == self.language {
            return;
        }
        self.language = language;
        for (field, key) in [
            (&self.search, Key::ChatSearch),
            (&self.user, Key::ChatUser),
            (&self.message, Key::ChatMessage),
        ] {
            let label = text(key, language);
            field.update(cx, |field, cx| field.set_labels(label, label, cx));
        }
        self.refresh(cx);
    }

    /// What is wrong, in one card with the button that tries again, then
    /// what there is to know.
    fn states(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let line = |glyph: IconName, color: Hsla, words: String| {
            div()
                .flex()
                .gap(px(6.0))
                .text_size(px(font_size::CAPTION))
                .text_color(color)
                .child(icon(glyph, icon_size::SM, color).mt(px(2.0)))
                .child(div().flex_1().min_w(px(0.0)).child(words))
        };
        let mut states = Vec::new();
        if !self.failures.is_empty() {
            let retry = self.can_retry.then(|| {
                let label = text(Key::ChatTryAgain, language);
                let retry = button("chat-retry", label, ButtonKind::Secondary, false, palette)
                    .debug_selector(|| "chat-retry".to_owned())
                    .on_click(cx.listener(|_, _, _, cx| Self::reload_targets(true, cx)));
                let retry = tab_stop(retry, "chat-retry", radius::MD, palette, window, cx);
                div().flex().child(retry)
            });
            let color = palette.error_text;
            states.push(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(6.0))
                    .p(px(spacing::S))
                    .rounded(px(radius::MD))
                    .border_1()
                    .border_color(Hsla { a: 0.4, ..color })
                    .children(self.failures.iter().enumerate().map(|(index, failure)| {
                        div()
                            .id(("chat-failure", index))
                            .debug_selector(move || format!("chat-failure-{index}"))
                            .role(Role::Alert)
                            .aria_label(SharedString::from(failure.clone()))
                            .child(line(IconName::Warning, color, failure.clone()))
                    }))
                    .children(retry)
                    .into_any_element(),
            );
        }
        for note in &self.notes {
            states.push(
                line(IconName::Info, palette.text_muted, note.clone())
                    .flex_none()
                    .into_any_element(),
            );
        }
        states
    }

    /// What the list says when it is empty, with the way to a first chat
    /// when none is connected.
    fn nothing(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let (title, body) = self.empty?;
        let accent = palette.accent_text;
        let filtered = self.joined.1 > 0 && body.is_empty();
        let open = (self.joined.1 == 0 && !body.is_empty()).then(|| {
            let label = text(Key::ChatOpenDestinations, language);
            let open = button(
                "chat-destinations",
                label,
                ButtonKind::Secondary,
                false,
                palette,
            )
            .debug_selector(|| "chat-destinations".to_owned())
            .on_click(cx.listener(|_, _, _, cx| cx.emit(OpenDestinations)));
            let id = "chat-destinations";
            let open = tab_stop(open, id, radius::MD, palette, window, cx);
            div().mt(px(spacing::S)).child(open)
        });
        Some(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .p(px(spacing::M))
                .text_center()
                .child(
                    div()
                        .size(px(44.0))
                        .mb(px(spacing::XS))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(Hsla { a: 0.14, ..accent })
                        .child(icon(
                            if filtered {
                                IconName::Search
                            } else {
                                IconName::Chat
                            },
                            20.0,
                            accent,
                        )),
                )
                .child(
                    div()
                        .max_w(px(EMPTY_WIDTH))
                        .text_size(px(font_size::BODY))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.text)
                        .child(title),
                )
                .when(!body.is_empty(), |list| {
                    list.child(
                        div()
                            .max_w(px(EMPTY_WIDTH))
                            .text_size(px(font_size::LABEL))
                            .text_color(palette.text_muted)
                            .child(body),
                    )
                })
                .children(open),
        )
    }

    /// The messages, or why there is none.
    fn messages(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let nothing = self.nothing(language, palette, window, cx);
        let showing = (self.unread == 0 && self.rows.len() >= MAX_SHOWN).then(|| {
            let count = self.rows.len().to_string();
            div()
                .flex_none()
                .pb(px(spacing::XS))
                .text_center()
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_faint)
                .child(fill(Key::ChatShowingLast, language, &[("count", &count)]))
        });
        let mut rows: Vec<Stateful<Div>> = Vec::with_capacity(self.rows.len());
        for (index, row) in self.rows.iter().enumerate() {
            let before = index.checked_sub(1).and_then(|at| self.rows.get(at));
            let follows = before.is_some_and(|before| model::follows(before, row));
            rows.push(self.row(index, row, follows, palette, cx));
        }
        div()
            .id("chat-messages")
            .debug_selector(|| "chat-messages".to_owned())
            .role(Role::List)
            .aria_label(SharedString::from(self.title(language)))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .children(nothing)
            .children(showing)
            .children(rows)
    }

    /// Over the end of the list while it is read back: how many came, and
    /// the way to them.
    fn newer(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<impl IntoElement> {
        (self.unread > 0).then(|| {
            let count = self.unread.to_string();
            let label = fill(Key::ChatNewMessages, language, &[("count", &count)]);
            let newer = button("chat-newest", label, ButtonKind::Primary, false, palette)
                .debug_selector(|| "chat-newest".to_owned())
                .occlude()
                .on_click(cx.listener(|panel, _, _, cx| panel.go_to_newest(cx)));
            let newer = tab_stop(newer, "chat-newest", radius::MD, palette, window, cx);
            div()
                .absolute()
                .bottom(px(spacing::S))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(motion::enter(div().child(newer), "chat-newest-in"))
        })
    }
}

impl Render for ChatPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let language = language(cx);
        self.relabel(language, cx);
        if let Some(field) = self.to_focus.take() {
            focus_next(&field, window, cx);
        }
        let probe = self.exposed.probe(window, cx, Self::exposure_changed);
        self.keep_polling(cx);
        // At its end, the list stays there whatever takes room beside it: a
        // card that opens, a hint of the composer, another width.
        if self.scroll.max_offset().y + self.scroll.offset().y < px(0.5) {
            self.scroll.scroll_to_bottom();
        }
        let palette = cx.global::<Appearance>().settings.palette();
        let toolbar = self.toolbar(language, &palette, window, cx);
        let states = self.states(language, &palette, window, cx);
        let messages = self.messages(language, &palette, window, cx);
        let newer = self.newer(language, &palette, window, cx);
        let composer = self.composer(language, &palette, window, cx);
        div()
            .id("chat-panel")
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(toolbar)
            .children(states)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(0.0))
                    .child(messages)
                    .children(newer)
                    .child(self.picker.clone()),
            )
            .child(composer)
            .child(probe)
    }
}

/// Give the focus to `field` once the press that asks for it is done with:
/// what was pressed takes it until then.
fn focus_next(field: &Entity<TextInput>, window: &mut Window, cx: &mut gpui::App) {
    let focus = field.focus_handle(cx);
    window.defer(cx, move |window, cx| window.focus(&focus, cx));
}

/// The chat of the services, if the services are there.
fn chat(cx: &gpui::App) -> Option<Arc<ChatService>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.chat))
}

/// The local clock of the services, or one that knows no time zone.
fn clock(cx: &gpui::App) -> Arc<dyn LocalClock> {
    cx.try_global::<UiServices>().map_or_else(
        || Arc::new(UnknownLocalClock) as Arc<dyn LocalClock>,
        |services| Arc::clone(&services.local_clock),
    )
}
