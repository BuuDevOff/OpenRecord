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
//! and avatars are not drawn, until the user turns emote pictures or
//! avatars on with the panel's switches ([`pictures`], ADR-0280).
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

pub mod model;
mod pictures;
#[cfg(test)]
mod pictures_tests;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, prelude::*, Context, Div, Entity, FontWeight, Role, ScrollHandle, SharedString, Stateful,
    Subscription, Toggled, Window,
};
use openrecord_application::ports::chat::{LocalClock, UnknownLocalClock};
use openrecord_application::services::chat::ChatService;
use openrecord_domain::chat::limits::MAX_OUTGOING_CHARS;
use openrecord_domain::chat::{
    AuthorBadge, ChatEntry, ChatFilter, ChatMessageId, ChatTitle, LinkFilter, Segment,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::{self, PlatformId};

use self::model::{ChatRow, TargetRow, MAX_SHOWN};
use self::pictures::PanelPictures;
use crate::components::{
    button, empty_state, ghost_button, platform_badge, tab_stop, ButtonKind, TextInput,
    TextInputEvent,
};
use crate::exposure::ExposedInWindow;
use crate::locale::{fill, language, text, Key, Language};
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, px, radius, spacing, with_alpha};

/// How often a panel that can be seen asks the service whether anything changed.
pub const POLL: Duration = Duration::from_millis(250);

/// Most rows listed while the user reads back: enough to scroll down
/// through what came meanwhile.
const MAX_READING: usize = 2 * MAX_SHOWN;

/// Most bytes typed in a filter field.
const FILTER_BYTES: usize = 256;

/// Side of a message's platform badge.
const BADGE: f32 = 16.0;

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
            TextInput::plain(label, label, MAX_OUTGOING_CHARS * 4 + 64, cx)
        });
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
                    if panel.outcome.take().is_some() {
                        cx.notify();
                    }
                }
                TextInputEvent::Cancelled => {}
            }),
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

    fn filters(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let all = self.selected_platforms.is_empty();
        let every = chip("chat-platform-all", all, palette)
            .debug_selector(|| "chat-platform-all".to_owned())
            .aria_label(text(Key::ChatAllPlatforms, language))
            .on_click(cx.listener(|panel, _, _, cx| panel.set_platforms(BTreeSet::new(), cx)))
            .child(text(Key::ChatAllPlatforms, language));
        let every = tab_stop(every, "chat-platform-all", radius::SM, palette, window, cx);
        let mut chips = div().flex().flex_wrap().gap(px(spacing::XS)).child(every);
        for (index, platform) in self.platforms.iter().enumerate() {
            let on = self.selected_platforms.contains(platform);
            let name = model::platform_name(platform);
            let next = model::toggled(&self.selected_platforms, platform);
            let one = chip(("chat-platform", index), on, palette)
                .debug_selector(move || format!("chat-platform-{index}"))
                .aria_label(SharedString::from(name.clone()))
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.set_platforms(next.clone(), cx);
                }))
                .child(badge(platform, BADGE - 2.0))
                .child(name);
            chips = chips.child(tab_stop(
                one,
                ("chat-platform", index),
                radius::SM,
                palette,
                window,
                cx,
            ));
        }
        let links = [
            (LinkFilter::Any, Key::ChatLinksAny, "chat-links-any"),
            (LinkFilter::OnlyLinks, Key::ChatLinksOnly, "chat-links-only"),
            (LinkFilter::NoLinks, Key::ChatLinksNone, "chat-links-none"),
        ]
        .into_iter()
        .fold(
            div().flex().flex_wrap().gap(px(spacing::XS)),
            |row, (links, key, id)| {
                let one = chip(id, self.links == links, palette)
                    .debug_selector(move || id.to_owned())
                    .aria_label(text(key, language))
                    .on_click(cx.listener(move |panel, _, _, cx| panel.set_links(links, cx)))
                    .child(text(key, language));
                row.child(tab_stop(one, id, radius::SM, palette, window, cx))
            },
        );
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(spacing::XS))
            .child(chips)
            .child(
                div()
                    .flex()
                    .gap(px(spacing::XS))
                    .child(div().flex_1().min_w(px(0.0)).child(self.search.clone()))
                    .child(div().flex_1().min_w(px(0.0)).child(self.user.clone())),
            )
            .child(links)
            .child(pictures::switches(
                self.pictures.settings(),
                language,
                palette,
                |id, on| chip(id, on, palette),
                |switch, id, next| {
                    let switch = switch.on_click(cx.listener(move |panel, _, _, cx| {
                        panel.set_pictures(next, cx);
                    }));
                    tab_stop(switch, id, radius::SM, palette, window, cx)
                },
            ))
    }

    fn row(&self, index: usize, row: &ChatRow, palette: &Palette) -> Stateful<Div> {
        let author = row
            .author_rgb
            .map_or(palette.text, |rgb| with_alpha(rgb, 1.0));
        let mut content = div()
            .flex()
            .flex_wrap()
            .items_baseline()
            .gap_x(px(spacing::XS))
            .child(
                div()
                    .text_size(px(font_size::CAPTION))
                    .text_color(palette.text_faint)
                    .child(row.time.clone()),
            )
            .children(self.pictures.avatar(row))
            .children(
                row.badges
                    .iter()
                    .map(|&badge| author_badge(badge, self.language, palette)),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(author)
                    .child(row.author.clone()),
            );
        if row.removed {
            content = content.child(
                div()
                    .italic()
                    .text_color(palette.text_muted)
                    .child(text(Key::ChatRemoved, self.language)),
            );
        } else {
            content = content.child(row.segments.iter().enumerate().fold(
                div().max_w_full().flex().flex_wrap().items_baseline(),
                |line, (at, segment)| {
                    line.child(match segment {
                        // No wider than the row, or it is cut and not wrapped.
                        Segment::Text(text) => {
                            div().max_w_full().child(text.clone()).into_any_element()
                        }
                        Segment::Emote { code, image } => self
                            .pictures
                            .emote(index, at, code, image.as_ref(), palette.accent_text)
                            .unwrap_or_else(|| {
                                div()
                                    .text_color(palette.accent_text)
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(code.clone())
                                    .into_any_element()
                            }),
                    })
                },
            ));
        }
        div()
            .id(("chat-row", index))
            .debug_selector(move || format!("chat-row-{index}"))
            .role(Role::ListItem)
            .aria_label(SharedString::from(row.label.clone()))
            .flex()
            .gap(px(spacing::XS))
            .text_size(px(font_size::BODY))
            .text_color(palette.text)
            .child(badge(&row.platform, BADGE).mt(px(1.0)))
            .child(content.flex_1().min_w(px(0.0)))
    }

    fn composer(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let mut selector = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing::XS))
            .child(
                div()
                    .text_size(px(font_size::CAPTION))
                    .text_color(palette.text_muted)
                    .child(text(Key::ChatSendTo, language)),
            );
        if self.targets.is_empty() {
            selector = selector.child(
                div()
                    .text_size(px(font_size::CAPTION))
                    .text_color(palette.text_faint)
                    .child(text(Key::ChatNoTargets, language)),
            );
        }
        for (index, target) in self.targets.iter().enumerate() {
            let destination = target.destination;
            let label = if target.can_send {
                target.label.clone()
            } else {
                format!("{} · {}", target.label, text(Key::ChatReadOnly, language))
            };
            let mut button = ghost_button(
                ("chat-target", index),
                target.selected,
                !target.can_send,
                palette,
            )
            .debug_selector(move || format!("chat-target-{index}"))
            .role(Role::Button)
            .aria_label(SharedString::from(label.clone()))
            .aria_toggled(if target.selected {
                Toggled::True
            } else {
                Toggled::False
            })
            .px(px(spacing::S))
            .text_size(px(font_size::CAPTION))
            .child(label);
            if target.can_send {
                button = button.on_click(
                    cx.listener(move |panel, _, _, cx| panel.toggle_target(destination, cx)),
                );
                button = tab_stop(
                    button,
                    ("chat-target", index),
                    radius::SM,
                    palette,
                    window,
                    cx,
                );
            }
            selector = selector.child(button);
        }
        let outcome = self.outcome.as_ref().map(|(lines, ok)| {
            div()
                .id("chat-outcome")
                .debug_selector(|| "chat-outcome".to_owned())
                .role(Role::Status)
                .aria_label(SharedString::from(lines.join(" ")))
                .text_size(px(font_size::CAPTION))
                .text_color(if *ok {
                    palette.text_muted
                } else {
                    palette.error_text
                })
                .children(lines.iter().map(|line| div().child(line.clone())))
        });
        let send = button(
            "chat-send",
            text(Key::ChatSend, language),
            ButtonKind::Primary,
            false,
            palette,
        )
        .debug_selector(|| "chat-send".to_owned())
        .on_click(cx.listener(|panel, _, _, cx| panel.send(cx)));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(spacing::XS))
            .child(selector)
            .child(
                div()
                    .flex()
                    .gap(px(spacing::XS))
                    .child(div().flex_1().min_w(px(0.0)).child(self.message.clone()))
                    .child(tab_stop(send, "chat-send", radius::MD, palette, window, cx)),
            )
            .children(outcome)
    }
}

impl Render for ChatPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let language = language(cx);
        self.relabel(language, cx);
        let probe = self.exposed.probe(window, cx, Self::exposure_changed);
        self.keep_polling(cx);
        let palette = cx.global::<Appearance>().settings.palette();
        let filters = self.filters(language, &palette, window, cx);
        let composer = self.composer(language, &palette, window, cx);
        let status = (self.joined.1 > 0).then(|| {
            fill(
                Key::ChatChannelsJoined,
                language,
                &[
                    ("joined", &self.joined.0.to_string()),
                    ("total", &self.joined.1.to_string()),
                ],
            )
        });
        let showing = (self.unread == 0 && self.rows.len() >= MAX_SHOWN).then(|| {
            fill(
                Key::ChatShowingLast,
                language,
                &[("count", &self.rows.len().to_string())],
            )
        });
        let caption = |line: String| {
            div()
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_faint)
                .child(line)
        };
        let rows: Vec<Stateful<Div>> = self
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| self.row(index, row, &palette))
            .collect();
        let retry = self.can_retry.then(|| {
            let label = text(Key::ChatTryAgain, language);
            let retry = button("chat-retry", label, ButtonKind::Secondary, false, &palette)
                .debug_selector(|| "chat-retry".to_owned())
                .on_click(cx.listener(|_, _, _, cx| Self::reload_targets(true, cx)));
            let retry = tab_stop(retry, "chat-retry", radius::MD, &palette, window, cx);
            div().flex().flex_none().child(retry)
        });
        let newer = (self.unread > 0).then(|| {
            let count = self.unread.to_string();
            let label = fill(Key::ChatNewMessages, language, &[("count", &count)]);
            let newer = button("chat-newest", label, ButtonKind::Secondary, false, &palette)
                .debug_selector(|| "chat-newest".to_owned())
                .on_click(cx.listener(|panel, _, _, cx| panel.go_to_newest(cx)));
            let newer = tab_stop(newer, "chat-newest", radius::MD, &palette, window, cx);
            div().flex().flex_none().justify_center().child(newer)
        });
        let empty = self
            .empty
            .map(|(title, body)| empty_state(title, body, &palette));
        div()
            .id("chat-panel")
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(filters)
            .children(status.map(caption))
            .children(self.failures.iter().enumerate().map(|(index, failure)| {
                div()
                    .id(("chat-failure", index))
                    .debug_selector(move || format!("chat-failure-{index}"))
                    .role(Role::Alert)
                    .aria_label(SharedString::from(failure.clone()))
                    .text_size(px(font_size::CAPTION))
                    .text_color(palette.error_text)
                    .child(failure.clone())
            }))
            .children(retry)
            .children(self.notes.iter().cloned().map(caption))
            .children(showing.map(caption))
            .child(
                div()
                    .id("chat-messages")
                    .debug_selector(|| "chat-messages".to_owned())
                    .role(Role::List)
                    .aria_label(SharedString::from(self.title(language)))
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .gap(px(spacing::XS))
                    .children(empty)
                    .children(rows),
            )
            .children(newer)
            .child(composer)
            .child(probe)
    }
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

/// A small toggle in a row of filters.
fn chip(id: impl Into<gpui::ElementId>, on: bool, palette: &Palette) -> Stateful<Div> {
    ghost_button(id, on, false, palette)
        .role(Role::Button)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .flex()
        .items_center()
        .gap(px(spacing::XS))
        .px(px(spacing::S))
        .text_size(px(font_size::CAPTION))
}

/// An author's badge as a small tag. The row's label says it in words.
fn author_badge(badge: AuthorBadge, language: Language, palette: &Palette) -> Div {
    let own = badge == AuthorBadge::Broadcaster;
    div()
        .flex_none()
        .self_center()
        .px(px(spacing::XS))
        .rounded(px(4.0))
        .border_1()
        .border_color(if own {
            palette.accent_text
        } else {
            palette.text_faint
        })
        .text_size(px(font_size::CAPTION - 2.0))
        .font_weight(FontWeight::BOLD)
        .text_color(if own {
            palette.accent_text
        } else {
            palette.text_muted
        })
        .child(model::badge_name(badge, language))
}

/// The badge of `platform`: the catalog's, or a grey tile with its
/// initial for a platform the catalog does not know.
fn badge(platform: &PlatformId, size: f32) -> Div {
    if let Some(info) = platform::find(platform) {
        platform_badge(info, size)
    } else {
        let initial: String = platform
            .as_str()
            .chars()
            .find(|c| c.is_alphanumeric())
            .map_or_else(String::new, |c| c.to_uppercase().collect());
        div()
            .flex_none()
            .size(px(size))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px((size * 0.28).round()))
            .bg(with_alpha(platform::UNBRANDED_RGB, 1.0))
            .text_size(px((size * 0.5).round()))
            .font_weight(FontWeight::BOLD)
            .text_color(with_alpha(0x00FF_FFFF, 0.92))
            .child(initial)
    }
}
