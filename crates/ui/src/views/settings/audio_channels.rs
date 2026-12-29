//! The VOD track and the mix of each channel on the Audio page (TASK.md
//! 6.1i, 6.1j; ADR-0136, ADR-0181).
//!
//! A channel carries the stream mix unless the user gives it a bus, a
//! track or a mix of its own: the routing's inputs, each heard or not and
//! at a level of its own after its fader. The VOD track is a mono or
//! stereo track sent beside the live sound where the platform keeps one.
//!
//! The changes are routes of the routing document like the page's others
//! (`audio_settings.rs`): one undo step each, stored and applied at once,
//! refused while a recording or a stream runs. The channels' names come
//! from the destinations port, read on the background executor each time
//! the page is opened.

use crate::views::settings::page::section_title;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, Role, SharedString};
use openrecord_domain::audio_routing::{
    CustomMixEntry, DestinationMix, InputId, MixRef, Routes, RoutingDocument, TapPoint,
};
use openrecord_domain::ids::{AudioTrackId, DestinationId};

use super::audio_settings::{stream_mixes, AudioEdit};
use super::page::{error_note, note, row};
use super::SettingsView;
use crate::components::{button, choice, toggle, ButtonKind, OnChange, SWITCH_RADIUS};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{line_height, px, radius, spacing};
use crate::views::routing_matrix::{gain_text, step_gain};

/// The most channels an audio track sent to a platform has.
const STREAMED_CHANNELS: u8 = 2;

/// What a channel carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MixChoice {
    /// The stream mix, as every channel without a choice.
    Stream,
    /// A bus or a track.
    Follow(MixRef),
    /// A mix of the inputs of its own.
    Own,
}

/// One change of the VOD track or of a channel's mix.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum ChannelEdit {
    /// Keep this track for the video on demand, or none.
    Vod(Option<AudioTrackId>),
    /// Give a channel this mix.
    Mix {
        /// The channel.
        channel: DestinationId,
        /// What it carries.
        choice: MixChoice,
    },
    /// Hear an input in a channel's own mix, or leave it out.
    Heard {
        /// The channel.
        channel: DestinationId,
        /// The input.
        input: InputId,
        /// Whether the mix has it.
        heard: bool,
    },
    /// Move the level of an input of a channel's own mix by this many
    /// decibels.
    Level {
        /// The channel.
        channel: DestinationId,
        /// The input.
        input: InputId,
        /// The decibels.
        step_db: f32,
    },
}

/// The tracks that can be the VOD track, each with its name: the mono
/// and stereo ones, which streams can carry.
pub(super) fn vod_choices(document: &RoutingDocument) -> Vec<(AudioTrackId, String)> {
    document
        .tracks
        .iter()
        .filter(|track| track.layout.channel_count() <= STREAMED_CHANNELS)
        .map(|track| (track.id, track.name.clone()))
        .collect()
}

/// What `channel` carries.
pub(super) fn choice_of(document: &RoutingDocument, channel: DestinationId) -> MixChoice {
    match document.routes.destination_mix(channel) {
        None => MixChoice::Stream,
        Some(DestinationMix::Follow(mix)) => MixChoice::Follow(*mix),
        Some(DestinationMix::Custom(_)) => MixChoice::Own,
    }
}

/// Everything a channel can carry, each with its name: the stream mix,
/// the buses and tracks streams can carry, then a mix of its own.
pub(super) fn mix_choices(
    document: &RoutingDocument,
    language: Language,
) -> Vec<(MixChoice, String)> {
    let stream = text(Key::AudioMixStream, language).to_owned();
    let own = text(Key::AudioMixOwn, language).to_owned();
    let mut choices = vec![(MixChoice::Stream, stream)];
    choices.extend(
        stream_mixes(document)
            .into_iter()
            .map(|(mix, name)| (MixChoice::Follow(mix), name)),
    );
    choices.push((MixChoice::Own, own));
    choices
}

/// The level of `input` in `channel`'s own mix, or `None` when the mix
/// leaves it out.
pub(super) fn own_level(
    document: &RoutingDocument,
    channel: DestinationId,
    input: InputId,
) -> Option<f32> {
    let Some(DestinationMix::Custom(entries)) = document.routes.destination_mix(channel) else {
        return None;
    };
    entries
        .iter()
        .find(|entry| entry.input == input && !entry.muted)
        .map(|entry| entry.gain)
}

/// `input` as a new entry of a mix: at unity, after its fader and mute.
fn at_unity(input: InputId) -> CustomMixEntry {
    CustomMixEntry {
        input,
        gain: 1.0,
        muted: false,
        tap: TapPoint::PostFader,
    }
}

/// The routes of `document` with `edit` made, or `None` when it changes
/// nothing or is not offered: a track or a mix streams cannot carry, an
/// input the routing does not have, a level of a channel without a mix of
/// its own.
pub(super) fn edited(document: &RoutingDocument, edit: ChannelEdit) -> Option<Routes> {
    let mut routes = document.routes.clone();
    match edit {
        ChannelEdit::Vod(track) => {
            let offered =
                track.is_none_or(|track| vod_choices(document).iter().any(|(id, _)| *id == track));
            if !offered || routes.vod == track {
                return None;
            }
            routes.vod = track;
        }
        ChannelEdit::Mix { channel, choice } => {
            if choice_of(document, channel) == choice {
                return None;
            }
            let mix = match choice {
                MixChoice::Stream => None,
                MixChoice::Follow(mix) => {
                    if !stream_mixes(document)
                        .iter()
                        .any(|(found, _)| *found == mix)
                    {
                        return None;
                    }
                    Some(DestinationMix::Follow(mix))
                }
                // It starts with every input at its fader.
                MixChoice::Own => Some(DestinationMix::Custom(
                    document.inputs.iter().map(|i| at_unity(i.id)).collect(),
                )),
            };
            routes.destination_mixes.retain(|(id, _)| *id != channel);
            routes
                .destination_mixes
                .extend(mix.map(|mix| (channel, mix)));
        }
        ChannelEdit::Heard {
            channel,
            input,
            heard,
        } => {
            document.input(input)?;
            let entries = own_entries(&mut routes, channel)?;
            match entries.iter_mut().find(|entry| entry.input == input) {
                // Its level is kept for when it is heard again.
                Some(entry) if entry.muted == heard => entry.muted = !heard,
                None if heard => entries.push(at_unity(input)),
                _ => return None,
            }
        }
        ChannelEdit::Level {
            channel,
            input,
            step_db,
        } => {
            let entry = own_entries(&mut routes, channel)?
                .iter_mut()
                .find(|entry| entry.input == input && !entry.muted)?;
            let gain = step_gain(entry.gain, step_db);
            if gain.to_bits() == entry.gain.to_bits() {
                return None;
            }
            entry.gain = gain;
        }
    }
    Some(routes)
}

/// The entries of `channel`'s own mix in `routes`.
fn own_entries(routes: &mut Routes, channel: DestinationId) -> Option<&mut Vec<CustomMixEntry>> {
    routes
        .destination_mixes
        .iter_mut()
        .find(|(id, _)| *id == channel)
        .and_then(|(_, mix)| match mix {
            DestinationMix::Custom(entries) => Some(entries),
            DestinationMix::Follow(_) => None,
        })
}

/// The line under a channel's name: what it carries, or that the mix
/// chosen has more channels than a stream takes.
pub(super) fn mix_caption(
    document: &RoutingDocument,
    channel: DestinationId,
    language: Language,
) -> String {
    let (name, channels) = match choice_of(document, channel) {
        MixChoice::Own => return text(Key::AudioMixCarriesOwn, language).to_owned(),
        MixChoice::Stream => (text(Key::AudioMixStream, language).to_owned(), 0),
        MixChoice::Follow(MixRef::Bus(id)) => document.bus(id).map_or_else(
            || (id.to_string(), 0),
            |bus| (bus.name.clone(), bus.layout.channel_count()),
        ),
        MixChoice::Follow(MixRef::Track(id)) => document.track(id).map_or_else(
            || (id.get().to_string(), 0),
            |track| (track.name.clone(), track.layout.channel_count()),
        ),
    };
    let key = if channels > STREAMED_CHANNELS {
        Key::AudioMixTooWide
    } else {
        Key::AudioMixCarries
    };
    fill(key, language, &[("mix", &name)])
}

/// A channel of the panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Channel {
    /// The destination.
    pub(super) id: DestinationId,
    /// What the user called it.
    pub(super) name: String,
}

/// The saved channels, as the panel lists them.
#[derive(Debug, Default)]
pub(super) struct ChannelsSection {
    /// The channels, or why they could not be read; `None` until read.
    read: Option<Result<Vec<Channel>, String>>,
    /// A read is running.
    reading: bool,
}

impl ChannelsSection {
    /// Read the channels again when the page is next drawn.
    pub(super) fn forget(&mut self) {
        self.read = None;
    }
}

/// Names a control of an input in a channel's own mix, for its focus.
fn own_index(channel: DestinationId, input: InputId) -> u64 {
    (channel.get() << 32) ^ input.get()
}

/// The names of `choices`, as options.
fn labels<T>(choices: &[(T, String)]) -> Vec<SharedString> {
    choices
        .iter()
        .map(|(_, name)| SharedString::from(name.clone()))
        .collect()
}

impl SettingsView {
    /// Read the saved channels on the background executor, once.
    fn read_audio_channels(&mut self, cx: &mut Context<'_, Self>) {
        if self.audio_channels.read.is_some() || self.audio_channels.reading {
            return;
        }
        let Some(destinations) = cx
            .try_global::<UiServices>()
            .map(|services| Arc::clone(&services.destinations))
        else {
            return;
        };
        self.audio_channels.reading = true;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    destinations
                        .list()
                        .map(|list| {
                            list.into_iter()
                                .map(|destination| Channel {
                                    id: destination.id,
                                    name: destination.channel,
                                })
                                .collect()
                        })
                        .map_err(|error| error.to_string())
                })
                .await;
            // The view only goes away with its window.
            this.update(cx, |view, cx| {
                view.audio_channels.reading = false;
                view.audio_channels.read = Some(read);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// What each channel sends and the VOD track, added to the panel of
    /// the stream mix.
    pub(super) fn channels(
        &mut self,
        panel: Div,
        document: &RoutingDocument,
        locked: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        self.read_audio_channels(cx);
        let language = locale::language(cx);
        let mut panel = panel
            .child(div().h(px(1.0)).flex_none().bg(palette.border))
            .child(section_title(
                text(Key::AudioChannelsTitle, language),
                None,
                palette,
            ))
            .child(note(text(Key::AudioChannelsCaption, language), palette))
            .child(self.vod_row(document, locked, palette, cx));
        let channels = match &self.audio_channels.read {
            None => return panel,
            Some(Err(reason)) => {
                return panel.child(error_note(
                    "audio-channels-error",
                    fill(Key::AudioChannelsNotRead, language, &[("reason", reason)]),
                    palette,
                ));
            }
            Some(Ok(channels)) => channels.clone(),
        };
        if channels.is_empty() {
            return panel.child(note(text(Key::AudioChannelsNone, language), palette));
        }
        for channel in &channels {
            let caption = mix_caption(document, channel.id, language);
            panel = panel.child(row(channel.name.clone(), caption, None, palette));
            if locked {
                continue;
            }
            panel = panel.child(self.mix_choice(document, channel, palette, cx));
            if choice_of(document, channel.id) == MixChoice::Own {
                panel = panel.children(self.own_mix(document, channel, palette, cx));
            }
        }
        panel
    }

    /// The choice of the VOD track.
    fn vod_row(
        &mut self,
        document: &RoutingDocument,
        locked: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let mut choices = vec![(None, text(Key::AudioVodNone, language).to_owned())];
        choices.extend(
            vod_choices(document)
                .into_iter()
                .map(|(id, name)| (Some(id), name)),
        );
        let title = text(Key::AudioVodTrack, language);
        let row = row(title, text(Key::AudioVodCaption, language), None, palette);
        // A track made wider than stereo since it was chosen is not among
        // the choices: it is not sent, as when there is none.
        let current = document.routes.vod;
        let selected = choices
            .iter()
            .position(|(track, _)| *track == current)
            .unwrap_or(0);
        let labels = labels(&choices);
        let panel = div().flex().flex_col().child(row);
        if locked {
            return panel.child(div().child(labels[selected].clone()));
        }
        let tracks: Vec<Option<AudioTrackId>> = choices.iter().map(|(track, _)| *track).collect();
        let on_select = Self::on_channel_choice(
            move |index| tracks.get(index).copied().map(ChannelEdit::Vod),
            cx,
        );
        let focus = self.focus.get("audio-vod", 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        panel.child(
            div().flex().flex_wrap().child(
                choice(
                    "audio-vod",
                    &labels,
                    selected,
                    &focus,
                    ringed,
                    palette,
                    &on_select,
                )
                .aria_label(title),
            ),
        )
    }

    /// The choice of what `channel` carries.
    fn mix_choice(
        &mut self,
        document: &RoutingDocument,
        channel: &Channel,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let language = locale::language(cx);
        let id = channel.id;
        let choices = mix_choices(document, language);
        let current = choice_of(document, id);
        // A monitoring bus is not among the choices: nothing is chosen
        // then, and the page's warning says what it feeds.
        let selected = choices
            .iter()
            .position(|(choice, _)| *choice == current)
            .unwrap_or(choices.len());
        let labels = labels(&choices);
        let offered: Vec<MixChoice> = choices.iter().map(|(choice, _)| *choice).collect();
        let on_select = Self::on_channel_choice(
            move |index| {
                offered.get(index).copied().map(|choice| ChannelEdit::Mix {
                    channel: id,
                    choice,
                })
            },
            cx,
        );
        let focus = self.focus.get("audio-channel-mix", id.get(), cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        div()
            .flex()
            .flex_wrap()
            .child(
                choice(
                    SharedString::from(format!("audio-channel-mix-{}", id.get())),
                    &labels,
                    selected,
                    &focus,
                    ringed,
                    palette,
                    &on_select,
                )
                .aria_label(SharedString::from(fill(
                    Key::AudioMixName,
                    language,
                    &[("channel", &channel.name)],
                ))),
            )
            .into_any_element()
    }

    /// What a choice of the panel calls: the edit that `edit` makes of
    /// the option's index.
    fn on_channel_choice(
        edit: impl Fn(usize) -> Option<ChannelEdit> + 'static,
        cx: &mut Context<'_, Self>,
    ) -> OnChange<usize> {
        let view = cx.entity().downgrade();
        Rc::new(move |index: usize, _, cx| {
            if let Some(edit) = edit(index) {
                // The view only goes away with its window.
                let _ = view.update(cx, |view, cx| {
                    view.edit_audio(AudioEdit::Channel(edit), cx);
                });
            }
        })
    }

    /// The rows of `channel`'s own mix: each input, whether it is heard
    /// and at what level.
    fn own_mix(
        &mut self,
        document: &RoutingDocument,
        channel: &Channel,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<Div> {
        document
            .inputs
            .iter()
            .map(|input| {
                let level = own_level(document, channel.id, input.id);
                self.own_row(channel, (input.id, &input.name), level, palette, cx)
            })
            .collect()
    }

    /// One input of a channel's own mix.
    fn own_row(
        &mut self,
        channel: &Channel,
        (input, name): (InputId, &str),
        level: Option<f32>,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let id = channel.id;
        let index = own_index(id, input);
        let names = [("input", name), ("channel", channel.name.as_str())];
        let shown = level.map_or_else(
            || text(Key::AudioOwnLeftOut, language).to_owned(),
            gain_text,
        );
        let mut controls = div().flex().items_center().gap(px(spacing::S));
        if level.is_some() {
            for (kind, sign, key, step_db) in [
                ("audio-own-lower", "\u{2212}", Key::AudioOwnLower, -1.0),
                ("audio-own-raise", "+", Key::AudioOwnRaise, 1.0),
            ] {
                let focus = self.focus.get(kind, index, cx);
                let edit = ChannelEdit::Level {
                    channel: id,
                    input,
                    step_db,
                };
                controls = controls.child(
                    self.focusable(
                        button(
                            SharedString::from(format!("{kind}-{index}")),
                            sign,
                            ButtonKind::Secondary,
                            false,
                            palette,
                        )
                        .role(Role::Button)
                        .aria_label(fill(key, language, &names)),
                        &focus,
                        radius::MD,
                        palette,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.edit_audio(AudioEdit::Channel(edit), cx);
                    })),
                );
            }
        }
        let heard = level.is_some();
        let edit = ChannelEdit::Heard {
            channel: id,
            input,
            heard: !heard,
        };
        let focus = self.focus.get("audio-own-heard", index, cx);
        let switch = toggle(
            SharedString::from(format!("audio-own-heard-{index}")),
            heard,
            palette,
        )
        .aria_label(fill(Key::AudioOwnHeard, language, &names));
        controls = controls.child(
            self.focusable(switch, &focus, SWITCH_RADIUS, palette)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.edit_audio(AudioEdit::Channel(edit), cx);
                })),
        );
        div()
            .flex()
            .items_center()
            .gap(px(spacing::L))
            .pl(px(spacing::L))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::MEDIUM)
                    .line_height(px(line_height::BODY))
                    .child(name.to_owned()),
            )
            .child(div().text_color(palette.text_faint).child(shown))
            .child(controls)
    }
}

#[cfg(test)]
#[path = "audio_channels_tests.rs"]
mod tests;
