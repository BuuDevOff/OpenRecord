//! The Stream section of the destination form (TASK.md 9.4b, ADR-0178):
//! the canvas a destination takes, its video codec, bitrate and frame
//! rate, and its audio. Go Live applies each of them: a destination that
//! asks for what its canvas's encoder does not make gets an encoder of its
//! own (ADR-0321).
//!
//! Every choice starts automatic. The choices offered are the ones the
//! platform catalog allows (H.264 only outside a custom server, frame
//! rates up to the platform's documented maximum), the protocol carries
//! and the audio encoder makes, and the form checks the whole profile
//! against the canvas set as the destination service does before saving,
//! so a refusal is said under the section. The service checks it again,
//! with the encoders of this computer, when the form is saved.

use std::rc::Rc;

use gpui::{div, prelude::*, Context, Div, Entity, SharedString};
use openrecord_application::services::encoder_settings::program_facts::ProgramFacts;
use openrecord_domain::audio_routing::{AudioCodecChoice, ChannelLayout};
use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::platform::PlatformInfo;
use openrecord_domain::stream::profile::{
    automatic_canvas, platform_takes_codec, protocol_carries_codec, AudioChannels, AudioProfile,
    CanvasChoice, DestinationProfile, ResolvedProfile, StreamCodec,
};
use openrecord_domain::stream::Protocol;

use crate::components::{choice, field, FieldMessage, OnChange, TextInput};
use crate::locale::{canvas_name, current, say, say_with, Key};
use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};
use crate::views::settings::page::{error_note, note};
use crate::views::settings::{program_facts, SettingsView};

use super::form::protocol_label;
use super::{words, Flow};

/// Whole frame rates offered, before the platform's maximum cuts them.
pub(in crate::views::settings) const FRAME_RATES: [u32; 6] = [24, 25, 30, 48, 50, 60];

/// Longest text the video bitrate field takes, in bytes.
pub(in crate::views::settings) const VIDEO_KBPS_FIELD_BYTES: usize = 12;

/// What the Stream section holds, everything but its bitrate field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::views::settings) struct StreamChoices {
    /// The choices; its `video_kbps` is read from the field when saving.
    pub profile: DestinationProfile,
    /// The profile the form opened with: saving writes a profile only
    /// when it differs.
    pub saved: DestinationProfile,
    /// The canvases, once read; `None` until then.
    pub canvases: Option<CanvasSet>,
    /// Why the section was refused at the last check.
    pub error: Option<String>,
}

impl StreamChoices {
    /// The section for the `saved` profile, before the canvases are read.
    pub fn new(saved: DestinationProfile) -> Self {
        Self {
            profile: saved,
            saved,
            canvases: None,
            error: None,
        }
    }

    /// The canvas choices: automatic, then every canvas of the set. A
    /// chosen canvas that left the set stays offered, so the refusal
    /// shows what was chosen.
    pub fn canvas_options(&self) -> Vec<CanvasChoice> {
        let mut options = vec![CanvasChoice::Automatic];
        if let Some(canvases) = &self.canvases {
            options.extend(
                canvases
                    .canvases()
                    .iter()
                    .map(|canvas| CanvasChoice::Canvas(canvas.id())),
            );
        }
        if !options.contains(&self.profile.canvas) {
            options.push(self.profile.canvas);
        }
        options
    }

    /// The label of `choice` on `platform`: the automatic choice names
    /// the canvas it takes, a turned-off canvas says so.
    pub fn canvas_label(&self, choice: CanvasChoice, platform: &PlatformInfo) -> String {
        let Some(canvases) = &self.canvases else {
            return match choice {
                CanvasChoice::Automatic => say(Key::DestAutomatic).to_owned(),
                CanvasChoice::Canvas(id) => {
                    say_with(Key::DestCanvasNumber, &[("number", &id.get().to_string())])
                }
            };
        };
        match choice {
            CanvasChoice::Automatic => canvases
                .get(automatic_canvas(platform, canvases))
                .map_or_else(
                    || say(Key::DestAutomatic).to_owned(),
                    |canvas| {
                        say_with(
                            Key::DestAutomaticCanvas,
                            &[("canvas", canvas_name(canvas.name(), current()))],
                        )
                    },
                ),
            CanvasChoice::Canvas(id) => match canvases.get(id) {
                Some(canvas) if canvas.enabled() => {
                    canvas_name(canvas.name(), current()).to_owned()
                }
                Some(canvas) => say_with(
                    Key::DestCanvasOff,
                    &[("canvas", canvas_name(canvas.name(), current()))],
                ),
                None => say(Key::DestCanvasGone).to_owned(),
            },
        }
    }

    /// The codec choices on `platform` over `protocol`: automatic, then
    /// the codecs both take, and a chosen codec one of them does not.
    pub fn codec_options(
        &self,
        platform: &PlatformInfo,
        protocol: Protocol,
    ) -> Vec<Option<StreamCodec>> {
        let mut options: Vec<Option<StreamCodec>> = vec![None];
        options.extend(
            StreamCodec::ALL
                .into_iter()
                .filter(|codec| {
                    platform_takes_codec(platform, *codec)
                        && protocol_carries_codec(protocol, *codec)
                })
                .map(Some),
        );
        if !options.contains(&self.profile.codec) {
            options.push(self.profile.codec);
        }
        options
    }

    /// The frame rate choices on `platform`: automatic, then the rates of
    /// [`FRAME_RATES`] up to its documented maximum, and a saved rate
    /// that is not among them.
    pub fn frame_rate_options(&self, platform: &PlatformInfo) -> Vec<Option<u32>> {
        let max = platform.limits.map_or(u32::MAX, |limits| limits.max_fps);
        let mut options: Vec<Option<u32>> = vec![None];
        options.extend(FRAME_RATES.into_iter().filter(|fps| *fps <= max).map(Some));
        if !options.contains(&self.profile.frame_rate) {
            options.push(self.profile.frame_rate);
        }
        options
    }

    /// The audio bitrates the encoder makes, and a saved one that is not
    /// among them.
    pub fn audio_bitrate_options(&self) -> Vec<u32> {
        let mut options = AudioCodecChoice::AacLc
            .bitrates_kbps(ChannelLayout::Stereo)
            .to_vec();
        if !options.contains(&self.profile.audio.bitrate_kbps) {
            options.push(self.profile.audio.bitrate_kbps);
        }
        options
    }

    /// The help under the bitrate field on `platform`.
    pub fn video_kbps_help(platform: &PlatformInfo) -> String {
        match platform.limits {
            Some(limits) => say_with(
                Key::DestBitrateHelpLimit,
                &[
                    ("platform", platform.name),
                    ("max", &limits.max_video_kbps.to_string()),
                ],
            ),
            None => say(Key::DestBitrateHelp).to_owned(),
        }
    }

    /// Check the section with `video_kbps` as typed, against `platform`
    /// and, once read, the canvases, as the destination service does, and
    /// the codec against `protocol`. Records the refusal and returns the
    /// profile to save.
    pub fn check(
        &mut self,
        platform: &PlatformInfo,
        protocol: Protocol,
        video_kbps: &str,
    ) -> Result<(DestinationProfile, Option<ResolvedProfile>), String> {
        let result = parse_video_kbps(video_kbps).and_then(|video_kbps| {
            let refused = |codec: &StreamCodec| !protocol_carries_codec(protocol, *codec);
            if let Some(codec) = self.profile.codec.filter(refused) {
                return Err(say_with(
                    Key::TransportCodec,
                    &[
                        ("protocol", protocol_label(protocol)),
                        ("codec", codec.name()),
                    ],
                ));
            }
            let profile = DestinationProfile {
                video_kbps,
                ..self.profile
            };
            let resolved = match &self.canvases {
                Some(canvases) => Some(profile.resolve(platform, canvases)),
                None => profile.check_for_platform(platform).err().map(Err),
            }
            .transpose()
            .map_err(|error| sentence(&words::profile_error(&error).said()))?;
            Ok((profile, resolved))
        });
        self.error = result.as_ref().err().cloned();
        result
    }
}

/// The bitrate typed in the field: empty for automatic, otherwise a whole
/// number of kbit/s.
///
/// # Errors
///
/// What to type instead.
pub(in crate::views::settings) fn parse_video_kbps(text: &str) -> Result<Option<u32>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if !text.chars().all(|c| c.is_ascii_digit()) {
        return Err(say(Key::DestBitrateWhole).to_owned());
    }
    text.parse::<u32>()
        .map(Some)
        .map_err(|_| say(Key::DestBitrateTooLarge).to_owned())
}

/// `text` as a sentence: a capital first letter and a final period.
pub(in crate::views::settings) fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    let mut out: String = chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    });
    if !out.ends_with('.') {
        out.push('.');
    }
    out
}

/// What a resolved profile streams, in one line, on the video path of
/// `facts`: the canvas at the rate streamed, made smaller for the software
/// encoder, or the primary display where the canvases are not drawn.
pub(in crate::views::settings) fn summary(
    resolved: &ResolvedProfile,
    canvas: &str,
    facts: Option<ProgramFacts>,
) -> String {
    let video = resolved.video_kbps.map_or_else(
        || say(Key::DestProgramBitrate).to_owned(),
        |kbps| say_with(Key::DestAtMost, &[("kbps", &kbps.to_string())]),
    );
    let codec = resolved
        .codec
        .map_or(say(Key::DestProgramCodec), StreamCodec::name);
    if facts.is_some_and(|facts| !facts.draws_canvases) {
        return say_with(
            Key::DestStreamsDisplay,
            &[("video", &video), ("codec", codec)],
        );
    }
    // The default is the sound as the routing encodes it.
    let audio = if resolved.audio == AudioProfile::default() {
        say(Key::DestRoutedSound).to_owned()
    } else {
        say_with(
            Key::DestSoundAt,
            &[
                ("kbps", &resolved.audio.bitrate_kbps.to_string()),
                (
                    "channels",
                    &words::channels(resolved.audio.channels).to_lowercase(),
                ),
            ],
        )
    };
    if facts.is_some_and(|facts| facts.encodes_small) {
        return say_with(
            Key::DestStreamsSmaller,
            &[
                ("canvas", canvas),
                ("video", &video),
                ("codec", codec),
                ("audio", &audio),
            ],
        );
    }
    let size = resolved.canvas_settings.size;
    let rate = resolved.frame_rate;
    let fps = if rate.den == 1 {
        rate.num.to_string()
    } else {
        format!("{:.2}", f64::from(rate.num) / f64::from(rate.den))
    };
    let mut line = say_with(
        Key::DestStreamsCanvas,
        &[
            ("canvas", canvas),
            ("width", &size.width.to_string()),
            ("height", &size.height.to_string()),
            ("fps", &fps),
            ("video", &video),
            ("codec", codec),
            ("audio", &audio),
        ],
    );
    for note in &resolved.notes {
        line.push(' ');
        line.push_str(&words::profile_note(note));
    }
    line
}

/// Sets one choice of a profile.
type SetChoice<T> = fn(&mut DestinationProfile, T);

impl SettingsView {
    /// The Stream section of the form.
    pub(super) fn stream_section(
        &mut self,
        video_kbps: Entity<TextInput>,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let Flow::Form(form) = &self.destinations.flow else {
            return div();
        };
        let platform = form.model.platform;
        let protocol = form.model.protocol;
        let attempted = form.model.attempted;
        let stream = form.model.stream.clone();
        let text = video_kbps.read(cx).text().to_owned();
        let profile = stream.profile;

        let canvases = stream.canvas_options();
        let labels = canvases
            .iter()
            .map(|choice| stream.canvas_label(*choice, &platform))
            .collect();
        let canvas = self.choice_field(
            ("stream-canvas", say(Key::DestCanvas)),
            canvases,
            labels,
            profile.canvas,
            |profile, canvas| profile.canvas = canvas,
            palette,
            cx,
        );
        let codecs = stream.codec_options(&platform, protocol);
        let labels = codecs
            .iter()
            .map(|codec| {
                codec
                    .map_or(say(Key::DestAutomatic), StreamCodec::name)
                    .to_owned()
            })
            .collect();
        let codec = self.choice_field(
            ("stream-codec", say(Key::DestVideoCodec)),
            codecs,
            labels,
            profile.codec,
            |profile, codec| profile.codec = codec,
            palette,
            cx,
        );
        let rates = stream.frame_rate_options(&platform);
        let labels = rates
            .iter()
            .map(|fps| {
                fps.map_or_else(|| say(Key::DestAutomatic).to_owned(), |fps| fps.to_string())
            })
            .collect();
        let rate = self.choice_field(
            ("stream-frame-rate", say(Key::DestFrameRate)),
            rates,
            labels,
            profile.frame_rate,
            |profile, fps| profile.frame_rate = fps,
            palette,
            cx,
        );
        let [audio, channels] = self.audio_choices(&stream, palette, cx);
        let section = div()
            .id("stream-profile")
            .flex()
            .flex_col()
            .gap(px(spacing::M))
            .child(
                div()
                    .text_size(px(font_size::BODY))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(say(Key::DestStream)),
            )
            .child(canvas)
            .child(codec)
            .child(field(
                say(Key::DestVideoBitrate),
                video_kbps,
                FieldMessage::Help(StreamChoices::video_kbps_help(&platform).into()),
                palette,
            ))
            .child(rate)
            .child(audio)
            .child(channels);
        let facts = program_facts::current(cx);
        div().child(section.child(outcome(
            &stream,
            (&platform, protocol),
            &text,
            attempted,
            facts,
            palette,
        )))
    }

    /// The bitrate and the channels of the stream's sound.
    fn audio_choices(
        &mut self,
        stream: &StreamChoices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> [Div; 2] {
        let profile = stream.profile;
        let bitrates = stream.audio_bitrate_options();
        let labels = bitrates.iter().map(ToString::to_string).collect();
        let audio = self.choice_field(
            ("stream-audio-bitrate", say(Key::DestAudioBitrate)),
            bitrates,
            labels,
            profile.audio.bitrate_kbps,
            |profile, kbps| profile.audio.bitrate_kbps = kbps,
            palette,
            cx,
        );
        let channels = self.choice_field(
            ("stream-audio-channels", say(Key::DestAudioChannels)),
            AudioChannels::ALL.to_vec(),
            AudioChannels::ALL
                .iter()
                .map(|channels| words::channels(*channels).to_owned())
                .collect(),
            profile.audio.channels,
            |profile, channels| profile.audio.channels = channels,
            palette,
            cx,
        );
        [audio, channels]
    }

    /// A labelled segmented choice of the section among `options`, which
    /// applies `set` to the form's profile.
    #[allow(clippy::too_many_arguments)]
    fn choice_field<T: Copy + PartialEq + 'static>(
        &mut self,
        (id, label): (&'static str, &'static str),
        options: Vec<T>,
        labels: Vec<String>,
        current: T,
        set: SetChoice<T>,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let labels: Vec<SharedString> = labels.into_iter().map(SharedString::from).collect();
        let selected = options
            .iter()
            .position(|option| *option == current)
            .unwrap_or_default();
        let this = cx.entity().downgrade();
        let on_select: OnChange<usize> = Rc::new(move |index, _window, cx| {
            if let Some(choice) = options.get(index).copied() {
                // The view only goes away with its window; nothing to do then.
                let _ = this.update(cx, |view, cx| {
                    view.set_stream_choice(|profile| set(profile, choice), cx);
                });
            }
        });
        let focus = self.focus.get(id, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let control =
            choice(id, &labels, selected, &focus, ringed, palette, &on_select).aria_label(label);
        field(label, control, FieldMessage::None, palette)
    }
}

/// Under the section: the refusal once the user tried to save, as the
/// other fields' errors show, or else what will be streamed.
fn outcome(
    stream: &StreamChoices,
    (platform, protocol): (&PlatformInfo, Protocol),
    video_kbps: &str,
    attempted: bool,
    facts: Option<ProgramFacts>,
    palette: &Palette,
) -> Div {
    if let Some(error) = stream.error.as_ref().filter(|_| attempted) {
        return div().child(error_note("stream-profile-error", error.clone(), palette));
    }
    let mut checked = stream.clone();
    match checked.check(platform, protocol, video_kbps) {
        Ok((_, Some(resolved))) => {
            let name = checked.canvas_label(CanvasChoice::Canvas(resolved.canvas), platform);
            note(summary(&resolved, &name, facts), palette)
        }
        _ => div(),
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod window_tests;
