//! The tracks of a Matroska or WebM file.

use openrecord_media_core::{Chromaticity, ContentLightLevel, HdrMetadata, MasteringDisplay};

use super::super::super::media::{Codec, Colour, Layout, Pcm, Track};
use super::super::super::sound::asc;
use super::elements::{find, id, inside, real, whole};

/// A track and how its blocks are read.
pub(super) struct Entry {
    pub(super) number: u64,
    pub(super) track: Track,
    /// To take off the time of every block, in nanoseconds.
    pub(super) delay: i64,
    /// How long one packet lasts, in nanoseconds, or 0.
    pub(super) lasts: u64,
    /// The first bytes of every packet, which the blocks leave out.
    pub(super) starts: Vec<u8>,
}

/// The track of a `TrackEntry`; `None` when it is no picture nor sound.
pub(super) fn entry(held: &[u8]) -> Option<Entry> {
    let number = whole(find(held, id::NUMBER)?);
    let kind = whole(find(held, id::TYPE)?);
    let codec = find(held, id::CODEC)?;
    let codec = std::str::from_utf8(codec).ok()?.trim_end_matches('\0');
    let private = find(held, id::PRIVATE).unwrap_or(&[]);
    let unsigned = |id| find(held, id).map_or(0, whole);
    let mut track = match kind {
        1 => {
            let mut track = Track::new(video(codec));
            let video = find(held, id::VIDEO).unwrap_or(&[]);
            let side =
                |id| find(video, id).map_or(0, |held| u32::try_from(whole(held)).unwrap_or(0));
            track.size = (side(id::WIDTH), side(id::HEIGHT));
            if let Some(held) = find(video, id::COLOUR) {
                (track.colour, track.hdr) = colour(held);
            }
            track.setup = private.to_vec();
            track.layout = match track.codec {
                Codec::H264 => Layout::Lengths((private.get(4)? & 3) + 1),
                Codec::Hevc => Layout::Lengths((private.get(21)? & 3) + 1),
                _ => Layout::Plain,
            };
            track
        }
        2 => {
            let audio = find(held, id::AUDIO).unwrap_or(&[]);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let rate = find(audio, id::RATE).map_or(8_000.0, real).clamp(0.0, 1e7) as u32;
            let channels = find(audio, id::CHANNELS).map_or(1, whole);
            let bits = find(audio, id::BITS).map_or(0, whole);
            let mut track = Track::new(sound(codec, bits));
            track.rate = rate;
            track.channels = u16::try_from(channels).ok()?;
            track.setup = private.to_vec();
            if track.codec == Codec::Aac && private.is_empty() {
                // The oldest files name the profile instead.
                track.setup = asc::low_complexity(rate, track.channels)?;
            }
            track
        }
        _ => return None,
    };
    let mut starts = Vec::new();
    if let Some(encodings) = find(held, id::ENCODINGS) {
        for (_, encoding) in inside(encodings).filter(|(name, _)| *name == id::ENCODING) {
            let compression = find(encoding, id::COMPRESSION);
            let kind = compression.map(|held| find(held, id::COMPRESSION_KIND).map_or(0, whole));
            if kind == Some(3) {
                let settings = compression.and_then(|held| find(held, id::COMPRESSION_SETTINGS));
                starts = settings.unwrap_or(&[]).to_vec();
            } else if track.codec.is_video() {
                // Encrypted, or compressed once more.
                track.codec = Codec::OtherVideo(None);
            } else {
                track.codec = Codec::OtherSound;
            }
        }
    }
    let mut lasts = unsigned(id::DEFAULT_DURATION);
    if lasts == 0 && track.rate > 0 {
        let samples = match track.codec {
            Codec::Aac => 1_024,
            Codec::Mp3 if track.rate < 32_000 => 576,
            Codec::Mp3 => 1_152,
            _ => 0,
        };
        lasts = samples * 1_000_000_000 / u64::from(track.rate);
    }
    Some(Entry {
        number,
        track,
        delay: i64::try_from(unsigned(id::CODEC_DELAY)).unwrap_or(0),
        lasts,
        starts,
    })
}

fn video(codec: &str) -> Codec {
    match codec {
        "V_MPEG4/ISO/AVC" => Codec::H264,
        "V_MPEGH/ISO/HEVC" => Codec::Hevc,
        "V_AV1" => Codec::Av1,
        "V_VP8" => Codec::OtherVideo(Some("VP8")),
        "V_VP9" => Codec::OtherVideo(Some("VP9")),
        "V_MPEG2" => Codec::OtherVideo(Some("MPEG-2")),
        "V_MPEG1" => Codec::OtherVideo(Some("MPEG-1")),
        "V_THEORA" => Codec::OtherVideo(Some("Theora")),
        "V_MJPEG" => Codec::OtherVideo(Some("Motion JPEG")),
        "V_PRORES" => Codec::OtherVideo(Some("ProRes")),
        _ if codec.starts_with("V_MPEG4/") => Codec::OtherVideo(Some("MPEG-4 Part 2")),
        _ => Codec::OtherVideo(None),
    }
}

fn sound(codec: &str, bits: u64) -> Codec {
    let bytes = u8::try_from(bits.div_ceil(8)).unwrap_or(0);
    match (codec, bytes) {
        ("A_OPUS", _) => Codec::Opus,
        ("A_FLAC", _) => Codec::Flac,
        ("A_MPEG/L3" | "A_MPEG/L2" | "A_MPEG/L1", _) => Codec::Mp3,
        ("A_PCM/INT/LIT", 1..=4) => Codec::Pcm(Pcm::Whole(bytes, true)),
        ("A_PCM/INT/BIG", 1..=4) => Codec::Pcm(Pcm::Whole(bytes, false)),
        ("A_PCM/FLOAT/IEEE", 4 | 8) => Codec::Pcm(Pcm::Float(bytes, true)),
        _ if codec == "A_AAC" || codec.starts_with("A_AAC/") => Codec::Aac,
        _ => Codec::OtherSound,
    }
}

fn colour(held: &[u8]) -> (Colour, HdrMetadata) {
    let code = |id| find(held, id).map_or(0, |held| u8::try_from(whole(held)).unwrap_or(0));
    let colour = Colour {
        primaries: code(id::PRIMARIES),
        transfer: code(id::TRANSFER),
        // 0 is a matrix here, but one no codec read here is used with.
        matrix: code(id::MATRIX),
        full: match code(id::RANGE) {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        },
    };
    let level = |id| find(held, id).map(|held| u16::try_from(whole(held)).unwrap_or(0));
    let content_light = level(id::MAX_CLL)
        .and_then(|most| ContentLightLevel::new(most, level(id::MAX_FALL).unwrap_or(0)).ok());
    let mastering_display = find(held, id::MASTERING).and_then(|held| {
        let value = |place: u32| find(held, id::RED_X + place).map(real);
        let point = |place| Some(Chromaticity::from_xy(value(place)?, value(place + 1)?));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped
        let light = |nits: f64| (nits * 10_000.0).round().clamp(0.0, 4e9) as u32;
        MasteringDisplay::new(
            [point(0)?, point(2)?, point(4)?],
            point(6)?,
            light(value(8)?),
            light(value(9)?),
        )
        .ok()
    });
    let hdr = HdrMetadata {
        mastering_display,
        content_light,
    };
    (colour, hdr)
}
