//! The codec of recordings in the Output section of the Recording page
//! (ADR-0343): the usual one, or VP9 where the format chosen takes it and
//! the computer has an encoder for it. Where it has none the page says so
//! and does not offer it. Which encoders there are is looked for off the
//! page, the first time a format that takes VP9 is shown, never at launch.

use std::time::Duration;

use gpui::{div, prelude::*, Context, Div, SharedString, WeakEntity};
use openrecord_application::ports::encoding::VideoCodec;
use openrecord_application::ports::muxing::Codec;
use openrecord_application::ports::recorder::{RecordingCodec, RecordingContainer};

use super::output::{chooser, labelled, OutputChoice, OutputChoices};
use crate::components::segmented;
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views::settings) struct Shown {
    /// The two codecs can be chosen from.
    pub(in crate::views::settings) choice: bool,
    /// What is said under it.
    pub(in crate::views::settings) said: Option<Key>,
}

/// Whether recordings in `container` can be in VP9.
fn takes_vp9(container: RecordingContainer) -> bool {
    RecordingCodec::Vp9.in_container(container) == RecordingCodec::Vp9
}

/// What is shown for recordings in `container` with `codec` saved, on a
/// computer that has a VP9 encoder or not; `None` while that is not known.
pub(in crate::views::settings) fn shown(
    container: RecordingContainer,
    codec: RecordingCodec,
    has_encoder: Option<bool>,
) -> Shown {
    let chosen = codec == RecordingCodec::Vp9;
    if !takes_vp9(container) {
        return Shown {
            choice: false,
            said: None,
        };
    }
    Shown {
        // A choice already made can always be taken back.
        choice: chosen || has_encoder == Some(true),
        said: match has_encoder {
            Some(false) => Some(Key::OutputCodecNoVp9),
            _ => chosen.then_some(Key::OutputCodecVp9Help),
        },
    }
}

impl OutputChoices {
    /// Whether the next recordings are asked for in VP9.
    pub(super) fn in_vp9(self) -> bool {
        self.codec.in_container(self.container) == RecordingCodec::Vp9
    }
}

/// What the choice of `codec` is called.
fn label(codec: RecordingCodec, language: Language) -> &'static str {
    match codec {
        RecordingCodec::Usual => text(Key::OutputCodecUsual, language),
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
        if !takes_vp9(choices.container) {
            return None;
        }
        let has_encoder = cx
            .try_global::<UiServices>()
            .and_then(|services| services.output_encoder.records_vp9());
        if has_encoder.is_none() {
            self.wait_for_vp9(cx);
        }
        let shown = shown(choices.container, choices.codec, has_encoder);
        let said = shown.said.map(|key| {
            note(text(key, language), palette)
                .debug_selector(|| "recording-output-codec-note".to_owned())
        });
        if !shown.choice {
            return said.map(|said| div().child(said));
        }
        let labels =
            RecordingCodec::ALL.map(|codec| SharedString::new_static(label(codec, language)));
        let selected = RecordingCodec::ALL
            .iter()
            .position(|codec| *codec == choices.codec)
            .unwrap_or_default();
        let on_select = chooser(view, |index| {
            RecordingCodec::ALL
                .get(index)
                .copied()
                .map(OutputChoice::Codec)
        });
        let focus = self.focus.get(CODEC_FOCUS, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let title = text(Key::OutputCodecLabel, language);
        let control = segmented(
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
    fn wait_for_vp9(&mut self, cx: &mut Context<'_, Self>) {
        if std::mem::replace(&mut self.recording.output.waits_for_vp9, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            for _ in 0..MOST_ASKED {
                cx.background_executor().timer(ASK_EVERY).await;
                let known = this.update(cx, |_, cx| {
                    let known = cx
                        .try_global::<UiServices>()
                        .is_none_or(|services| services.output_encoder.records_vp9().is_some());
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
