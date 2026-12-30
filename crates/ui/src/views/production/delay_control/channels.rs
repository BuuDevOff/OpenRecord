//! Which stream channels the panel's delay is for: all of them, or one at a
//! time, each listed with its platform and the delay it plays. Without a
//! channel it says so, with the way to add one; a relay has one delay for
//! all its channels.

use std::rc::Rc;

use gpui::{
    div, prelude::*, ClickEvent, Context, Div, KeyDownEvent, Role, SharedString, Stateful, Toggled,
    Window,
};
use openrecord_application::ports::instant_delay::ChannelDelayReadout;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform;
use openrecord_domain::stream::Destination;

use super::draw::{caption, in_view, on_keyboard, Look};
use super::{AddChannel, Channel, QuickDelay};
use crate::components::{
    button, field, focus_ring, kept_focus, platform_badge, segmented, ButtonKind, FieldMessage,
    OnChange,
};
use crate::locale::{text, Key, Language};
use crate::tokens::{control, font_size, px, radius, spacing};

/// Side of a platform's badge.
const BADGE: f32 = 20.0;
/// Side of the dot that tells the channel chosen.
const DOT: f32 = 14.0;

impl Channel {
    /// `destination` as the panel names it; `unnamed` when it has no name.
    pub(super) fn of(destination: &Destination, unnamed: &str) -> Self {
        let name = destination.channel.trim();
        Self {
            id: destination.id,
            name: if name.is_empty() { unnamed } else { name }.to_owned(),
            platform: platform::find(&destination.platform),
        }
    }

    /// Its platform's name, or a neutral stand-in.
    pub(super) fn platform_name(&self, language: Language) -> &'static str {
        self.platform.map_or_else(
            || text(Key::PlatformUnknown, language),
            |platform| crate::locale::platform_name(platform, language),
        )
    }

    /// Its name and its platform: two channels may share either.
    pub(super) fn full_name(&self, language: Language) -> String {
        format!("{} ({})", self.name, self.platform_name(language))
    }
}

impl QuickDelay {
    /// The user's channels with their delay, in the user's order.
    pub(super) fn listed(&self) -> Vec<(&Channel, &ChannelDelayReadout)> {
        let known = self.channels.as_deref().unwrap_or_default();
        self.delays
            .channels
            .iter()
            .filter_map(|delay| {
                let channel = known.iter().find(|one| one.id == delay.destination)?;
                Some((channel, delay))
            })
            .collect()
    }

    /// Whether the user can choose one channel: a relay has one delay for
    /// all of them.
    pub(super) fn offers_one(&self) -> bool {
        !self.delays.relayed && !self.listed().is_empty()
    }

    /// The channel the delay is for, while it is for one: the one chosen,
    /// or the first that streams or will.
    pub(super) fn one(&self) -> Option<(&Channel, &ChannelDelayReadout)> {
        if !self.panel.apart || !self.offers_one() {
            return None;
        }
        let listed = self.listed();
        let first = |pick: fn(&ChannelDelayReadout) -> bool| {
            listed.iter().find(|(_, delay)| pick(delay)).copied()
        };
        listed
            .iter()
            .find(|(channel, _)| Some(channel.id) == self.panel.chosen)
            .copied()
            .or_else(|| first(|delay| delay.in_stream))
            .or_else(|| first(|delay| delay.enabled))
            .or_else(|| first(|_| true))
    }

    /// Which channel the delay is for; `None` for all of them.
    pub(super) fn one_id(&self) -> Option<DestinationId> {
        self.one().map(|(channel, _)| channel.id)
    }

    /// The channels or their delays were read again, the panel being for
    /// `was_for` before: a delay being chosen for a channel that is gone is
    /// never sent to another one, or to all.
    pub(super) fn forget_draft_of(
        &mut self,
        was_for: Option<DestinationId>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.panel.is_open() && self.one_id() != was_for && self.is_drafting(cx) {
            self.put_back(cx);
        }
    }

    /// Show the delay of one channel, or of all.
    pub(super) fn set_apart(&mut self, apart: bool, cx: &mut Context<'_, Self>) {
        self.panel.apart = apart;
        self.notice = None;
        self.put_back(cx);
    }

    /// Show the delay of the channel at `at` of the list.
    pub(super) fn choose_channel(&mut self, at: usize, cx: &mut Context<'_, Self>) {
        let Some(id) = self.listed().get(at).map(|(channel, _)| channel.id) else {
            return;
        };
        self.panel.chosen = Some(id);
        self.notice = None;
        self.put_back(cx);
    }

    /// Whether the delay is for all the channels or for one, and for which.
    pub(super) fn apply_to(
        &self,
        look: Look<'_>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let part = div().flex_none().flex().flex_col().gap(px(spacing::S));
        if self.channels.as_ref().is_some_and(Vec::is_empty) {
            return part.child(self.no_channel(look, window, cx));
        }
        if self.delays.relayed {
            return part.child(caption(
                text(Key::DelayPanelRelay, look.language),
                look.palette,
            ));
        }
        if !self.offers_one() {
            return part;
        }
        let name = text(Key::DelayPanelApplyTo, look.language);
        let labels = [Key::DelayPanelAll, Key::DelayPanelOne]
            .map(|key| SharedString::from(text(key, look.language)));
        let control = cx.weak_entity();
        let on_select: OnChange<usize> = Rc::new(move |index, _, cx| {
            let _ = control.update(cx, |control, cx| control.set_apart(index == 1, cx));
        });
        let focus = &self.panel.focus.target;
        let ringed = on_keyboard(focus, window);
        let choice = segmented(
            "delay-target",
            &labels,
            usize::from(self.panel.apart),
            focus,
            ringed,
            look.palette,
            &on_select,
        )
        .aria_label(name);
        part.child(
            field(name, choice, FieldMessage::None, look.palette)
                .relative()
                .debug_selector(|| "delay-target".to_owned())
                .children(ringed.then(|| in_view(&self.panel.scroll))),
        )
        .children(
            self.panel
                .apart
                .then(|| self.channel_list(look, window, cx)),
        )
    }

    /// No channel yet, with the way to add one.
    fn no_channel(&self, look: Look<'_>, window: &mut Window, cx: &mut Context<'_, Self>) -> Div {
        let focus = kept_focus("delay-add-channel-focus", window, cx);
        let add = button(
            "delay-add-channel",
            text(Key::DestAdd, look.language),
            ButtonKind::Secondary,
            false,
            look.palette,
        )
        .debug_selector(|| "delay-add-channel".to_owned())
        .on_click(cx.listener(|control, _: &ClickEvent, window, cx| {
            control.close_panel(window, cx);
            cx.emit(AddChannel);
        }));
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(spacing::S))
            .child(caption(
                text(Key::DelayPanelNoChannel, look.language),
                look.palette,
            ))
            .child(self.stop(add, &focus, radius::MD, look, window))
    }

    /// The channels, each with its platform and its delay: one Tab stop,
    /// the arrows inside.
    fn channel_list(
        &self,
        look: Look<'_>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let focus = &self.panel.focus.channels;
        let listed = self.listed();
        let count = listed.len();
        let chosen = self
            .one()
            .and_then(|(one, _)| listed.iter().position(|(channel, _)| channel.id == one.id))
            .unwrap_or_default();
        let ringed = on_keyboard(focus, window);
        let mut list = div()
            .id("delay-channels")
            .debug_selector(|| "delay-channels".to_owned())
            .role(Role::RadioGroup)
            .aria_label(text(Key::PanelChannels, look.language))
            .track_focus(focus)
            .relative()
            .rounded(px(radius::MD))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .on_key_down(cx.listener(move |control, event: &KeyDownEvent, _, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let next = match event.keystroke.key.as_str() {
                    "up" | "left" => chosen.saturating_sub(1),
                    "down" | "right" => (chosen + 1).min(count.saturating_sub(1)),
                    "home" => 0,
                    "end" => count.saturating_sub(1),
                    _ => return,
                };
                cx.stop_propagation();
                control.choose_channel(next, cx);
            }));
        for (at, (channel, readout)) in listed.into_iter().enumerate() {
            let row = self
                .channel_row(at, channel, readout, at == chosen, look, cx)
                .aria_position_in_set(at + 1)
                .aria_size_of_set(count);
            list = list.child(if at == chosen {
                row.aria_active_descendant()
                    .children(ringed.then(|| in_view(&self.panel.scroll)))
            } else {
                row
            });
        }
        list.children(ringed.then(|| focus_ring(radius::MD, 0.0, look.palette)))
    }

    fn channel_row(
        &self,
        at: usize,
        channel: &Channel,
        readout: &ChannelDelayReadout,
        chosen: bool,
        look: Look<'_>,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let Look { palette, language } = look;
        let (played, _, _) = self.played(readout);
        let delay = if played.is_off() {
            text(Key::DelayPanelNoDelay, language).to_owned()
        } else {
            self.words_of(played, language)
        };
        let mut platform = channel.platform_name(language).to_owned();
        if !readout.enabled {
            platform = format!("{platform} · {}", text(Key::DelayPanelChannelOff, language));
        }
        let dot = div()
            .flex_none()
            .size(px(DOT))
            .rounded_full()
            .border_1()
            .border_color(if chosen {
                palette.lit_edge
            } else {
                palette.control_border
            })
            .flex()
            .items_center()
            .justify_center()
            .children(chosen.then(|| {
                div()
                    .size(px(DOT / 2.0))
                    .rounded_full()
                    .bg(palette.accent_text)
            }));
        let hover = palette.raised;
        div()
            .id(("delay-channel", at))
            .debug_selector(move || format!("delay-channel-{at}"))
            .role(Role::RadioButton)
            .aria_label(format!("{}, {platform}, {delay}", channel.name))
            .aria_toggled(if chosen {
                Toggled::True
            } else {
                Toggled::False
            })
            .relative()
            .flex()
            .items_center()
            .gap(px(spacing::S))
            .h(px(control::LG))
            .px(px(spacing::S))
            .rounded(px(radius::SM))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .on_click(cx.listener(move |control, _: &ClickEvent, _, cx| {
                control.choose_channel(at, cx);
            }))
            .child(dot)
            .children(channel.platform.map(|one| platform_badge(one, BADGE)))
            .child(
                div()
                    .min_w(px(0.0))
                    .truncate()
                    .text_size(px(font_size::BODY))
                    .child(channel.name.clone()),
            )
            .child(caption(platform, palette).flex_none())
            .child(
                caption(delay, palette)
                    .flex_none()
                    .ml_auto()
                    .when(!played.is_off(), |delay| {
                        delay.text_color(palette.accent_text)
                    }),
            )
    }
}
