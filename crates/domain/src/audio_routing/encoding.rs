//! Channel layouts and bitrates the recorded tracks can be encoded in
//! (TASK.md 6.1f, 6.1l; ADR-0022).
//!
//! Every track chooses its own layout: mono, stereo, 5.1 or 7.1. The
//! engine converts what reaches it with the default matrices (ADR-0021)
//! unless a connection carries its own map, so any layout can be mixed,
//! monitored and tapped. A *recorded* track must also be encodable: its
//! codec has to accept its channel count and its bitrate at that count.
//!
//! The limits are those of the one AAC-LC encoder this build has, the
//! Media Foundation encoder (ADR-0022): 1, 2 or 6 channels; 96, 128, 160
//! or 192 kbit/s for mono and stereo; 576, 768, 960 or 1152 kbit/s for
//! 5.1. The AAC format itself can carry 7.1, but no encoder here accepts
//! it, so a recorded 7.1 track is reported. The fragmented MP4 writer
//! takes any of these channel counts; the track count is bounded by
//! [`MAX_TRACKS`](super::limits::MAX_TRACKS).
//!
//! These checks are separate from [`validate`](super::validate::validate)
//! on purpose: a document that does not pass them still runs (its tracks
//! are mixed, metered and monitored), only a recording of it cannot
//! start. Keeping them out of `validate` also keeps every routing file
//! saved before them loadable, since a file that does not validate is set
//! aside as corrupt.

use openrecord_media_core::ChannelLayout;

use super::model::RoutingDocument;
use super::routes::{AudioCodecChoice, TrackEncoding};
use super::validate::RoutingIssue;

/// Layouts the AAC-LC encoder accepts.
const AAC_LAYOUTS: [ChannelLayout; 3] = [
    ChannelLayout::Mono,
    ChannelLayout::Stereo,
    ChannelLayout::FivePointOne,
];

/// AAC-LC bitrates for mono and stereo, in kbit/s.
const AAC_STEREO_BITRATES: [u32; 4] = [96, 128, 160, 192];

/// AAC-LC bitrates for 5.1, in kbit/s.
const AAC_SURROUND_BITRATES: [u32; 4] = [576, 768, 960, 1152];

impl AudioCodecChoice {
    /// Name shown to the user.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::AacLc => "AAC-LC",
        }
    }

    /// The layouts this codec's encoder accepts.
    #[must_use]
    pub const fn layouts(self) -> &'static [ChannelLayout] {
        match self {
            Self::AacLc => &AAC_LAYOUTS,
        }
    }

    /// Whether this codec's encoder accepts `layout`.
    #[must_use]
    pub fn accepts_layout(self, layout: ChannelLayout) -> bool {
        self.layouts().contains(&layout)
    }

    /// The bitrates, in kbit/s, this codec's encoder accepts for
    /// `layout`, in increasing order; empty when it does not accept the
    /// layout.
    #[must_use]
    pub const fn bitrates_kbps(self, layout: ChannelLayout) -> &'static [u32] {
        match (self, layout) {
            (Self::AacLc, ChannelLayout::Mono | ChannelLayout::Stereo) => &AAC_STEREO_BITRATES,
            (Self::AacLc, ChannelLayout::FivePointOne) => &AAC_SURROUND_BITRATES,
            (Self::AacLc, ChannelLayout::SevenPointOne) => &[],
        }
    }

    /// The bitrate a track of `layout` gets when its current one does
    /// not suit it: 96 kbit/s for mono, 160 for stereo (the default of a
    /// new track), 768 for 5.1. `None` when the layout is not accepted.
    #[must_use]
    pub const fn default_bitrate_kbps(self, layout: ChannelLayout) -> Option<u32> {
        match (self, layout) {
            (Self::AacLc, ChannelLayout::Mono) => Some(96),
            (Self::AacLc, ChannelLayout::Stereo) => Some(160),
            (Self::AacLc, ChannelLayout::FivePointOne) => Some(768),
            (Self::AacLc, ChannelLayout::SevenPointOne) => None,
        }
    }
}

impl TrackEncoding {
    /// Whether these settings can encode a track of `layout`.
    #[must_use]
    pub fn accepts(&self, layout: ChannelLayout) -> bool {
        self.codec
            .bitrates_kbps(layout)
            .contains(&self.bitrate_kbps)
    }

    /// These settings adapted to `layout`: unchanged when they already
    /// suit it or when the codec cannot encode it at all, otherwise with
    /// the codec's default bitrate for that layout.
    #[must_use]
    pub fn for_layout(self, layout: ChannelLayout) -> Self {
        if self.accepts(layout) {
            return self;
        }
        match self.codec.default_bitrate_kbps(layout) {
            Some(bitrate_kbps) => Self {
                bitrate_kbps,
                ..self
            },
            None => self,
        }
    }
}

/// Recorded tracks the encoders cannot take: a layout the codec does not
/// accept, or a bitrate it does not accept for the track's layout. Empty
/// when a recording of `document` can start as far as the audio encoders
/// are concerned. Tracks that are not recorded are not checked; routes to
/// missing tracks are [`validate`](super::validate::validate)'s concern.
#[must_use]
pub fn encoding_issues(document: &RoutingDocument) -> Vec<RoutingIssue> {
    let mut issues = Vec::new();
    for entry in &document.routes.recording {
        let Some(track) = document.track(entry.track) else {
            continue;
        };
        let codec = entry.encoding.codec;
        if !codec.accepts_layout(track.layout) {
            issues.push(RoutingIssue::LayoutNotEncodable {
                track: track.id,
                layout: track.layout,
                codec,
            });
        } else if !entry.encoding.accepts(track.layout) {
            issues.push(RoutingIssue::BitrateNotEncodable {
                track: track.id,
                layout: track.layout,
                codec,
                bitrate_kbps: entry.encoding.bitrate_kbps,
            });
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_routing::defaults::default_document;
    use crate::audio_routing::validate::validate;

    const ALL: [ChannelLayout; 4] = [
        ChannelLayout::Mono,
        ChannelLayout::Stereo,
        ChannelLayout::FivePointOne,
        ChannelLayout::SevenPointOne,
    ];

    #[test]
    fn aac_accepts_mono_stereo_and_five_one_only() {
        let aac = AudioCodecChoice::AacLc;
        assert_eq!(aac.name(), "AAC-LC");
        let accepted: Vec<u8> = ALL
            .into_iter()
            .filter(|l| aac.accepts_layout(*l))
            .map(ChannelLayout::channel_count)
            .collect();
        assert_eq!(accepted, [1, 2, 6]);
        assert_eq!(aac.bitrates_kbps(ChannelLayout::Mono), [96, 128, 160, 192]);
        assert_eq!(
            aac.bitrates_kbps(ChannelLayout::FivePointOne),
            [576, 768, 960, 1152]
        );
        assert_eq!(
            aac.bitrates_kbps(ChannelLayout::SevenPointOne),
            &[] as &[u32]
        );
        // Every accepted layout has a default among its bitrates, and only
        // those.
        for layout in ALL {
            match aac.default_bitrate_kbps(layout) {
                Some(bitrate) => {
                    assert!(aac.accepts_layout(layout));
                    assert!(aac.bitrates_kbps(layout).contains(&bitrate));
                }
                None => assert!(!aac.accepts_layout(layout)),
            }
        }
    }

    #[test]
    fn settings_follow_the_layout_only_when_they_must() {
        let stereo = TrackEncoding::default();
        assert!(stereo.accepts(ChannelLayout::Stereo));
        assert!(stereo.accepts(ChannelLayout::Mono));
        assert!(!stereo.accepts(ChannelLayout::FivePointOne));
        // 160 suits mono: kept.
        assert_eq!(stereo.for_layout(ChannelLayout::Mono), stereo);
        let surround = stereo.for_layout(ChannelLayout::FivePointOne);
        assert_eq!(surround.bitrate_kbps, 768);
        assert_eq!(surround.for_layout(ChannelLayout::Stereo).bitrate_kbps, 160);
        assert_eq!(surround.for_layout(ChannelLayout::Mono).bitrate_kbps, 96);
        // A chosen bitrate that suits the new layout is kept.
        let high = TrackEncoding {
            bitrate_kbps: 1152,
            ..surround
        };
        assert_eq!(high.for_layout(ChannelLayout::FivePointOne), high);
        // 7.1 cannot be encoded: nothing to adapt to.
        assert_eq!(stereo.for_layout(ChannelLayout::SevenPointOne), stereo);
    }

    #[test]
    fn recorded_tracks_must_be_encodable() {
        let mut document = default_document();
        assert_eq!(encoding_issues(&document), Vec::<RoutingIssue>::new());

        let (a, b, c) = (
            document.tracks[0].id,
            document.tracks[1].id,
            document.tracks[2].id,
        );
        document.tracks[0].layout = ChannelLayout::SevenPointOne;
        document.tracks[1].layout = ChannelLayout::FivePointOne;
        document.tracks[2].layout = ChannelLayout::Mono;
        // Still a valid document: it runs, it cannot be recorded.
        validate(&document).unwrap();
        let issues = encoding_issues(&document);
        assert_eq!(
            issues,
            [
                RoutingIssue::LayoutNotEncodable {
                    track: a,
                    layout: ChannelLayout::SevenPointOne,
                    codec: AudioCodecChoice::AacLc,
                },
                RoutingIssue::BitrateNotEncodable {
                    track: b,
                    layout: ChannelLayout::FivePointOne,
                    codec: AudioCodecChoice::AacLc,
                    bitrate_kbps: 160,
                },
            ]
        );
        assert_eq!(
            issues[0].to_string(),
            "track 1 is 7.1, which AAC-LC cannot encode"
        );
        assert_eq!(
            issues[1].to_string(),
            "track 2 is recorded at 160 kbit/s, which AAC-LC does not accept for 5.1"
        );

        // Not recorded: not checked.
        document.routes.recording.retain(|r| r.track != a);
        document.routes.default_playback = Some(b);
        for entry in &mut document.routes.recording {
            if entry.track == b {
                entry.encoding = entry.encoding.for_layout(ChannelLayout::FivePointOne);
            }
        }
        assert_eq!(encoding_issues(&document), Vec::<RoutingIssue>::new());
        assert!(document.routes.is_recorded(c));
    }
}
