//! The codec of recordings in the Output section of the Recording page
//! (ADR-0343): AV1 where it costs the least without a choice (ADR-0435),
//! the usual one, or VP9 or AV1 (ADR-0360) where the format
//! chosen takes it and the computer has an encoder for it. Where it has
//! none for VP9 the page says so and does not offer it; most graphics cards
//! have none for AV1, which is said only once it was chosen. Which encoders there are is looked for off the
//! page, the first time a format that takes them is shown, never at launch.

use std::time::Duration;

use gpui::{div, prelude::*, Context, Div, SharedString, WeakEntity};
use openrecord_application::ports::encoding::VideoCodec;
use openrecord_application::ports::muxing::Codec;
use openrecord_application::ports::recorder::{RecordingCodec, RecordingContainer};

use super::output::{chooser, labelled, OutputChoice, OutputChoices};
use crate::components::choice;
use crate::locale::{text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::views::settings::page::note;
use crate::views::settings::SettingsView;

/// The focus name of the codec's choice.
pub(in crate::views::settings) const CODEC_FOCUS: &str = "recording-output-codec";

/// How often the page asks whether the encoders were listed.
const ASK_EVERY: Duration = Duration::from_millis(250);

/// How many times it asks before it stops: 30 seconds.
const MOST_ASKED: usize = 120;

/// What the page shows of the codec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::views::settings) struct Shown {
    /// The codecs to choose from; empty where all give the usual one.
    pub(in crate::views::settings) choices: Vec<RecordingCodec>,
    /// What is said under it.
    pub(in crate::views::settings) said: Option<Key>,
}

/// The encoders of the computer for the codecs of recordings alone;
/// `None` while it is not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(in crate::views::settings) struct Found {
    pub(in crate::views::settings) av1: Option<bool>,
    pub(in crate::views::settings) vp9: Option<bool>,
}

impl Found {
    /// What `services` say of the codecs `container` takes; nothing is
    /// asked of the others, which are given as missing.
    fn asked(services: Option<&UiServices>, container: RecordingContainer) -> Self {
        let ask = |codec, has: fn(&UiServices) -> Option<bool>| {
            if takes(container, codec) {
                has(services?)
            } else {
                Some(false)
            }
        };
        Self {
            av1: ask(RecordingCodec::Av1, |services| {
                services.output_encoder.records_av1()
            }),
            vp9: ask(RecordingCodec::Vp9, |services| {
                services.output_encoder.records_vp9()
            }),
        }
    }

    /// Whether there is an encoder for `codec`.
    const fn has(self, codec: RecordingCodec) -> Option<bool> {
        match codec {
            RecordingCodec::Automatic => Some(true),
            // Without AV1 the automatic choice is always the usual codec.
            RecordingCodec::Usual | RecordingCodec::Av1 => self.av1,
            RecordingCodec::Vp9 => self.vp9,
        }
    }

    const fn is_known(self) -> bool {
        self.av1.is_some() && self.vp9.is_some()
    }
}

/// Whether recordings in `container` can be in `codec`.
fn takes(container: RecordingContainer, codec: RecordingCodec) -> bool {
    codec.in_container(container) == codec
}

/// What is shown for recordings in `container` with `codec` saved, on a
/// computer that has the encoders of `found`.
pub(in crate::views::settings) fn shown(
    container: RecordingContainer,
    codec: RecordingCodec,
    found: Found,
) -> Shown {
    let codec = codec.in_container(container);
    // A choice already made can always be taken back.
    let mut choices = RecordingCodec::ALL.to_vec();
    choices.retain(|choice| {
        takes(container, *choice) && (*choice == codec || found.has(*choice) == Some(true))
    });
    if found.av1 != Some(true)
        && (choices == [RecordingCodec::Automatic]
            || choices == [RecordingCodec::Automatic, RecordingCodec::Usual])
    {
        choices.clear();
    }
    let no_vp9 = takes(container, RecordingCodec::Vp9) && found.vp9 == Some(false);
    let said = match codec {
        RecordingCodec::Av1 if found.av1 == Some(false) => Some(Key::OutputCodecNoAv1),
        RecordingCodec::Av1 => Some(Key::OutputCodecAv1Help),
        RecordingCodec::Usual | RecordingCodec::Vp9 if no_vp9 => Some(Key::OutputCodecNoVp9),
        RecordingCodec::Automatic if no_vp9 && found.av1 != Some(true) => {
            Some(Key::OutputCodecNoVp9)
        }
        RecordingCodec::Vp9 => Some(Key::OutputCodecVp9Help),
        RecordingCodec::Automatic if found.av1 == Some(true) => Some(Key::OutputCodecAutomaticHelp),
        RecordingCodec::Automatic | RecordingCodec::Usual => None,
    };
    Shown { choices, said }
}

impl OutputChoices {
    /// Whether the next recordings, alone, are in a codec of their own,
    /// apart from the encoder Go Live streams from, on a computer whose
    /// card encodes AV1 when `av1` holds. The automatic choice shares that
    /// encoder while the clips run on it.
    pub(super) fn in_own_codec(self, av1: bool) -> bool {
        match self.codec.in_container(self.container) {
            RecordingCodec::Usual => false,
            RecordingCodec::Automatic => av1 && !self.clips,
            RecordingCodec::Av1 | RecordingCodec::Vp9 => true,
        }
    }

    /// Whether the next recordings are asked for in VP9.
    pub(super) fn in_vp9(self) -> bool {
        self.codec.in_container(self.container) == RecordingCodec::Vp9
    }
}

/// What the choice of `codec` is called.
fn label(codec: RecordingCodec, language: Language) -> &'static str {
    match codec {
        RecordingCodec::Automatic => text(Key::OutputCodecAutomatic, language),
        RecordingCodec::Usual => text(Key::OutputCodecUsual, language),
        RecordingCodec::Av1 => Codec::Video(VideoCodec::Av1).name(),
        RecordingCodec::Vp9 => Codec::Video(VideoCodec::Vp9).name(),
    }
}

impl SettingsView {
    /// The codec of the next recordings, nothing where `choices` name a
    /// format that leaves no choice.
    pub(super) fn recording_codec_choice(
        &mut self,
        choices: OutputChoices,
        view: &WeakEntity<Self>,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let found = Found::asked(cx.try_global::<UiServices>(), choices.container);
        if !found.is_known() {
            self.wait_for_encoders(cx);
        }
        let shown = shown(choices.container, choices.codec, found);
        let said = shown.said.map(|key| {
            note(text(key, language), palette)
                .debug_selector(|| "recording-output-codec-note".to_owned())
        });
        if shown.choices.is_empty() {
            return said.map(|said| div().child(said));
        }
        let labels: Vec<SharedString> = shown
            .choices
            .iter()
            .map(|codec| SharedString::new_static(label(*codec, language)))
            .collect();
        let selected = shown
            .choices
            .iter()
            .position(|codec| *codec == choices.codec)
            .unwrap_or_default();
        let on_select = chooser(view, move |index| {
            shown.choices.get(index).copied().map(OutputChoice::Codec)
        });
        let focus = self.focus.get(CODEC_FOCUS, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let title = text(Key::OutputCodecLabel, language);
        let control = choice(
            "recording-codec",
            &labels,
            selected,
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(title);
        Some(labelled(title, control).children(said))
    }

    /// Draw the page again once the encoders were listed.
    fn wait_for_encoders(&mut self, cx: &mut Context<'_, Self>) {
        if std::mem::replace(&mut self.recording.output.waits_for_encoders, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            for _ in 0..MOST_ASKED {
                cx.background_executor().timer(ASK_EVERY).await;
                let known = this.update(cx, |this, cx| {
                    let known = cx.try_global::<UiServices>().is_none_or(|services| {
                        this.recording.output.shown().is_none_or(|choices| {
                            Found::asked(Some(services), choices.container).is_known()
                        })
                    });
                    if known {
                        cx.notify();
                    }
                    known
                });
                // Known, or the window is gone.
                if known.unwrap_or(true) {
                    return;
                }
            }
        })
        .detach();
    }
}
