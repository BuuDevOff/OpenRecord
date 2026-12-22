//! The codec of each recorded track (ADR-0226, ADR-0310): its choice on
//! the Audio page, and what the Recording page says of tracks in Opus.
//!
//! Four codecs are offered: AAC, Opus, and FLAC and PCM in 24-bit
//! samples. A track an imported routing records in another sample format
//! shows as its codec and keeps its format until another codec is picked.
//! A new codec keeps the track's bitrate when it takes it, and starts at
//! its usual one otherwise.
//!
//! A track recorded for the first time is in AAC, or in Opus when it is
//! 7.1, which the AAC encoder does not take.

use std::rc::Rc;

use gpui::{prelude::*, AnyElement, Context, SharedString};
use openrecord_application::ports::muxing::Codec;
use openrecord_application::ports::recorder::RecordedTracks;
use openrecord_application::services::recording_audio::port_codec;
use openrecord_domain::audio_routing::{
    AudioCodecChoice, ChannelLayout, Routes, RoutingDocument, TrackEncoding,
};
use openrecord_domain::ids::AudioTrackId;

use super::audio_settings::{AudioEdit, TrackRow};
use super::SettingsView;
use crate::components::{segmented, OnChange};
use crate::locale::{self, fill, Key, Language};
use crate::theme::Palette;

/// The focus name of a track's codec choice.
pub(super) const CODEC_FOCUS: &str = "audio-codec";

/// The codecs offered, in order.
pub(super) const CODECS: [AudioCodecChoice; 4] = [
    AudioCodecChoice::AacLc,
    AudioCodecChoice::Opus,
    AudioCodecChoice::Flac24,
    AudioCodecChoice::Pcm24,
];

/// The name of `codec` without its sample format: the codec's own, the
/// same in every language.
fn codec_label(codec: AudioCodecChoice) -> &'static str {
    port_codec(codec).map_or(codec.name(), |codec| Codec::Audio(codec).name())
}

/// Which of [`CODECS`] `codec` is, whatever its sample format.
pub(super) fn codec_index(codec: AudioCodecChoice) -> Option<usize> {
    CODECS
        .iter()
        .position(|offered| port_codec(*offered) == port_codec(codec))
}

/// What a track of `layout` is recorded in when its recording is turned
/// on: AAC at its usual bitrate, or Opus when the AAC encoder does not
/// take the layout.
pub(super) fn first_encoding(layout: ChannelLayout) -> TrackEncoding {
    let usual = TrackEncoding::default();
    let codec = if usual.codec.accepts_layout(layout) {
        usual.codec
    } else {
        AudioCodecChoice::Opus
    };
    TrackEncoding {
        codec,
        bitrate_kbps: codec
            .default_bitrate_kbps(layout)
            .unwrap_or(usual.bitrate_kbps),
    }
}

/// The routes of `document` with `track` recorded in `codec`; `None` when
/// the track is not recorded or already is in that codec.
pub(super) fn edited(
    document: &RoutingDocument,
    track: AudioTrackId,
    codec: AudioCodecChoice,
) -> Option<Routes> {
    let layout = document.track(track)?.layout;
    let mut routes = document.routes.clone();
    let entry = routes
        .recording
        .iter_mut()
        .find(|entry| entry.track == track)?;
    if codec_index(entry.encoding.codec) == codec_index(codec) {
        return None;
    }
    entry.encoding = entry.encoding.with_codec(codec, layout);
    Some(routes)
}

/// What the Recording page says of the tracks `kept` records in Opus:
/// their names and what it means for the file. `None` without one.
pub(in crate::views::settings) fn opus_note(
    document: &RoutingDocument,
    kept: &RecordedTracks,
    language: Language,
) -> Option<String> {
    let names: Vec<&str> = document
        .routes
        .recording
        .iter()
        .filter(|entry| entry.encoding.codec == AudioCodecChoice::Opus && kept.keeps(entry.track))
        .filter_map(|entry| document.track(entry.track))
        .map(|track| track.name.as_str())
        .collect();
    (!names.is_empty()).then(|| {
        fill(
            Key::RecordingOpusNote,
            language,
            &[("tracks", &names.join(", "))],
        )
    })
}

impl SettingsView {
    /// The codec choice of `row`; `None` for a track that is not recorded.
    pub(super) fn codec_choice(
        &mut self,
        row: &TrackRow,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let selected = codec_index(row.codec).filter(|_| row.recorded())?;
        let language = locale::language(cx);
        let track = row.id;
        let labels = CODECS.map(|codec| SharedString::new_static(codec_label(codec)));
        let view = cx.entity().downgrade();
        let on_select: OnChange<usize> = Rc::new(move |index: usize, _, cx| {
            if let Some(codec) = CODECS.get(index).copied() {
                // The view only goes away with its window.
                let _ = view.update(cx, |view, cx| {
                    view.edit_audio(AudioEdit::Codec { track, codec }, cx);
                });
            }
        });
        let key = track.get();
        let focus = self.focus.get(CODEC_FOCUS, key, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let choice = segmented(
            SharedString::from(format!("{CODEC_FOCUS}-{key}")),
            &labels,
            selected,
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(SharedString::from(fill(
            Key::AudioCodecName,
            language,
            &[("track", row.name.as_ref())],
        )));
        Some(choice.into_any_element())
    }
}
