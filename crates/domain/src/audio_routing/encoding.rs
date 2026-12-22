//! Channel layouts and bitrates the recorded tracks can be encoded in
//! (TASK.md 6.1f, 6.1l; ADR-0022).
//!
//! Every track chooses its own layout: mono, stereo, 5.1 or 7.1. The
//! engine converts what reaches it with the default matrices (ADR-0021)
//! unless a connection carries its own map, so any layout can be mixed,
//! monitored and tapped. A *recorded* track must also be encodable: its
//! codec has to accept its channel count and its bitrate at that count.
//!
//! The AAC-LC limits are those of the one AAC-LC encoder this build has,
//! the Media Foundation encoder (ADR-0022): 1, 2 or 6 channels; 96, 128,
//! 160 or 192 kbit/s for mono and stereo; 576, 768, 960 or 1152 kbit/s
//! for 5.1. The AAC format itself can carry 7.1, but no encoder here
//! accepts it, so a recorded 7.1 track is reported. The fragmented MP4
//! writer takes any of these channel counts; the track count is bounded
//! by [`MAX_TRACKS`](super::limits::MAX_TRACKS).
//!
//! Opus (ADR-0310) takes every layout: its encoder is built into the
//! application on every system. The bitrates offered are a choice of ours
//! inside what it accepts, 6 to 255 kbit/s per channel.
//!
//! The lossless codecs, FLAC and PCM (ADR-0080, ADR-0226), take every
//! layout. Their one bitrate is the PCM rate of the track at the engine's
//! 48 kHz in their sample format (2304 kbit/s for 24-bit stereo): exact
//! for PCM, an upper bound for FLAC, which compresses it. Which container
//! takes them is the recording's concern (ADR-0070): Matroska only.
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

/// Opus bitrates for mono, stereo, 5.1 and 7.1, in kbit/s.
const OPUS_BITRATES: [&[u32]; 4] = [
    &[64, 96, 128, 160],
    &[96, 128, 160, 192, 256],
    &[256, 384, 512, 768],
    &[384, 512, 768, 1024],
];

/// The Opus bitrate a track of each of those layouts starts with.
const OPUS_DEFAULT_BITRATES: [u32; 4] = [96, 160, 384, 512];

/// Every layout: what Opus and the lossless codecs accept.
const ALL_LAYOUTS: [ChannelLayout; 4] = [
    ChannelLayout::Mono,
    ChannelLayout::Stereo,
    ChannelLayout::FivePointOne,
    ChannelLayout::SevenPointOne,
];

/// The PCM rate at 48 kHz, in kbit/s, of 16, 24 and 32-bit samples for
/// mono, stereo, 5.1 and 7.1: 48 x bits x channels.
const PCM_16_BITRATES: [[u32; 1]; 4] = [[768], [1536], [4608], [6144]];
const PCM_24_BITRATES: [[u32; 1]; 4] = [[1152], [2304], [6912], [9216]];
const PCM_32_BITRATES: [[u32; 1]; 4] = [[1536], [3072], [9216], [12_288]];

/// The row of an Opus or lossless bitrate table for `layout`.
const fn layout_row(layout: ChannelLayout) -> usize {
    match layout {
        ChannelLayout::Mono => 0,
        ChannelLayout::Stereo => 1,
        ChannelLayout::FivePointOne => 2,
        ChannelLayout::SevenPointOne => 3,
    }
}

impl AudioCodecChoice {
    /// Every codec, in the order they are offered.
    pub const ALL: [Self; 7] = [
        Self::AacLc,
        Self::Opus,
        Self::Flac16,
        Self::Flac24,
        Self::Pcm16,
        Self::Pcm24,
        Self::PcmF32,
    ];

    /// Name shown to the user.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::AacLc => "AAC-LC",
            Self::Flac16 => "FLAC 16-bit",
            Self::Flac24 => "FLAC 24-bit",
            Self::Pcm16 => "PCM 16-bit",
            Self::Pcm24 => "PCM 24-bit",
            Self::PcmF32 => "PCM 32-bit float",
            Self::Opus => "Opus",
        }
    }

    /// Bits of a sample of the lossless codecs, FLAC and PCM, which keep
    /// every sample as the engine delivered it within their format;
    /// `None` for AAC-LC and Opus.
    #[must_use]
    pub const fn sample_bits(self) -> Option<u32> {
        match self {
            Self::AacLc | Self::Opus => None,
            Self::Flac16 | Self::Pcm16 => Some(16),
            Self::Flac24 | Self::Pcm24 => Some(24),
            Self::PcmF32 => Some(32),
        }
    }

    /// The layouts this codec's encoder accepts.
    #[must_use]
    pub const fn layouts(self) -> &'static [ChannelLayout] {
        match self {
            Self::AacLc => &AAC_LAYOUTS,
            Self::Opus | Self::Flac16 | Self::Flac24 | Self::Pcm16 | Self::Pcm24 | Self::PcmF32 => {
                &ALL_LAYOUTS
            }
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
            (Self::Opus, layout) => OPUS_BITRATES[layout_row(layout)],
            (Self::Flac16 | Self::Pcm16, layout) => &PCM_16_BITRATES[layout_row(layout)],
            (Self::Flac24 | Self::Pcm24, layout) => &PCM_24_BITRATES[layout_row(layout)],
            (Self::PcmF32, layout) => &PCM_32_BITRATES[layout_row(layout)],
        }
    }

    /// The bitrate a track of `layout` gets when its current one does
    /// not suit it: in AAC-LC 96 kbit/s for mono, 160 for stereo (the
    /// default of a new track), 768 for 5.1; in Opus 96, 160, 384 for 5.1
    /// and 512 for 7.1; the one bitrate of a lossless codec. `None` when the layout is not accepted.
    #[must_use]
    pub const fn default_bitrate_kbps(self, layout: ChannelLayout) -> Option<u32> {
        match (self, layout) {
            (Self::AacLc, ChannelLayout::Mono) => Some(96),
            (Self::AacLc, ChannelLayout::Stereo) => Some(160),
            (Self::AacLc, ChannelLayout::FivePointOne) => Some(768),
            (Self::AacLc, ChannelLayout::SevenPointOne) => None,
            (Self::Opus, layout) => Some(OPUS_DEFAULT_BITRATES[layout_row(layout)]),
            (Self::Flac16 | Self::Pcm16, layout) => Some(PCM_16_BITRATES[layout_row(layout)][0]),
            (Self::Flac24 | Self::Pcm24, layout) => Some(PCM_24_BITRATES[layout_row(layout)][0]),
            (Self::PcmF32, layout) => Some(PCM_32_BITRATES[layout_row(layout)][0]),
        }
    }
}

impl TrackEncoding {
    /// These settings with `codec` instead, for a track of `layout`: the
    /// bitrate is kept when the new codec takes it for that layout.
    #[must_use]
    pub fn with_codec(self, codec: AudioCodecChoice, layout: ChannelLayout) -> Self {
        Self { codec, ..self }.for_layout(layout)
    }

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
    fn lossless_codecs_take_every_layout_at_their_pcm_rate() {
        let lossless = [
            AudioCodecChoice::Flac16,
            AudioCodecChoice::Flac24,
            AudioCodecChoice::Pcm16,
            AudioCodecChoice::Pcm24,
            AudioCodecChoice::PcmF32,
        ];
        assert_eq!(AudioCodecChoice::AacLc.sample_bits(), None);
        for codec in lossless {
            let bits = codec.sample_bits().unwrap();
            for layout in ALL {
                assert!(codec.accepts_layout(layout), "{codec:?} {layout:?}");
                let rate = 48 * bits * u32::from(layout.channel_count());
                assert_eq!(codec.bitrates_kbps(layout), [rate], "{codec:?} {layout:?}");
                assert_eq!(codec.default_bitrate_kbps(layout), Some(rate));
                let encoding = TrackEncoding {
                    codec,
                    bitrate_kbps: 160,
                };
                assert!(!encoding.accepts(layout));
                assert_eq!(encoding.for_layout(layout).bitrate_kbps, rate);
            }
        }
        assert_eq!(AudioCodecChoice::Flac24.name(), "FLAC 24-bit");
        assert_eq!(AudioCodecChoice::PcmF32.name(), "PCM 32-bit float");
    }

    #[test]
    fn opus_takes_every_layout_at_bitrates_its_encoder_accepts() {
        let opus = AudioCodecChoice::Opus;
        assert_eq!((opus.name(), opus.sample_bits()), ("Opus", None));
        for layout in ALL {
            assert!(opus.accepts_layout(layout));
            let rates = opus.bitrates_kbps(layout);
            assert!(rates.is_sorted(), "{rates:?}");
            assert!(rates.contains(&opus.default_bitrate_kbps(layout).unwrap()));
            // What the encoder takes: 6 to 255 kbit/s per channel.
            let channels = u32::from(layout.channel_count());
            for rate in rates {
                assert!((6 * channels..=255 * channels).contains(rate), "{layout:?}");
            }
        }
    }

    #[test]
    fn a_new_codec_keeps_the_bitrate_it_takes() {
        let stereo = ChannelLayout::Stereo;
        let aac = TrackEncoding {
            codec: AudioCodecChoice::AacLc,
            bitrate_kbps: 192,
        };
        let opus = aac.with_codec(AudioCodecChoice::Opus, stereo);
        assert_eq!(opus.codec, AudioCodecChoice::Opus);
        assert_eq!(opus.bitrate_kbps, 192);
        let flac = opus.with_codec(AudioCodecChoice::Flac24, stereo);
        assert_eq!(flac.bitrate_kbps, 2304);
        let back = flac.with_codec(AudioCodecChoice::AacLc, stereo);
        assert_eq!(back, TrackEncoding::default());
        // Every codec is offered once, AAC first.
        assert_eq!(AudioCodecChoice::ALL[0], AudioCodecChoice::AacLc);
        for (index, codec) in AudioCodecChoice::ALL.into_iter().enumerate() {
            assert!(!AudioCodecChoice::ALL[..index].contains(&codec));
            assert!(aac.with_codec(codec, stereo).accepts(stereo), "{codec:?}");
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
