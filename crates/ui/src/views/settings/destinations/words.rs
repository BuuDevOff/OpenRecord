//! What the domain and the services say about destinations, in the
//! language of the interface (ADR-0294): the platforms' own notes by their
//! catalog identifier, and why a destination, a stream profile or a title
//! was refused by the variant of the error. The English is the services'
//! own, which the log keeps; tests here hold the catalog to it.

use openrecord_application::services::destinations::{
    DestinationError, EncoderProblem, MetadataApi, MetadataFormProblem,
};
use openrecord_domain::canvas::Size;
use openrecord_domain::platform::PlatformInfo;
use openrecord_domain::stream::metadata::{MetadataProblem, CATEGORY_MAX_CHARS, TITLE_MAX_CHARS};
use openrecord_domain::stream::profile::{
    AudioChannels, ProfileError, ProfileNote, StreamCodec, MAX_STREAM_FPS, MAX_VIDEO_KBPS,
    MIN_VIDEO_KBPS,
};
use openrecord_domain::stream::simultaneous::Terms;

use super::form::protocol_label;
use crate::locale::{say, Key, Language, Reason, Sentence};

/// The key of what `platform` asks for, if the catalog of strings has it.
fn restrictions_key(platform: &str) -> Option<Key> {
    Some(match platform {
        "twitch" => Key::PlatformTwitch,
        "youtube" => Key::PlatformYoutube,
        "tiktok" => Key::PlatformTiktok,
        "instagram" => Key::PlatformInstagram,
        "kick" => Key::PlatformKick,
        "facebook" => Key::PlatformFacebook,
        "x" => Key::PlatformX,
        "linkedin" => Key::PlatformLinkedin,
        "steam" => Key::PlatformSteam,
        "vimeo" => Key::PlatformVimeo,
        "dailymotion" => Key::PlatformDailymotion,
        "mixcloud" => Key::PlatformMixcloud,
        "telegram" => Key::PlatformTelegram,
        "huya" => Key::PlatformHuya,
        "douyu" => Key::PlatformDouyu,
        "sinaweibo" => Key::PlatformSinaweibo,
        "niconico" => Key::PlatformNiconico,
        "odnoklassniki" => Key::PlatformOdnoklassniki,
        "restream" => Key::PlatformRestream,
        "amazon-ivs" => Key::PlatformAmazonIvs,
        "amazon-ivs-real-time" => Key::PlatformAmazonIvsRealTime,
        "cloudflare" => Key::PlatformCloudflare,
        "owncast" => Key::PlatformOwncast,
        _ => return None,
    })
}

/// What `platform` asks for, or an empty text when it asks for nothing.
pub(super) fn restrictions(platform: &PlatformInfo) -> &'static str {
    restrictions_key(platform.id).map_or(platform.restrictions, say)
}

/// The region of a documented endpoint; the names of places are the
/// platform's own.
pub(super) fn region(name: &'static str) -> &'static str {
    match name {
        "Per account" => say(Key::DestRegionAccount),
        "Global" => say(Key::DestRegionGlobal),
        "Per stream" => say(Key::DestRegionStream),
        place => place,
    }
}

/// What the category field of `api` holds.
pub(super) fn category_hint(api: &MetadataApi) -> &'static str {
    match api.platform {
        "twitch" => say(Key::DestCategoryTwitch),
        "youtube" => say(Key::DestCategoryYoutube),
        "kick" => say(Key::DestCategoryKick),
        "x" => say(Key::DestCategoryX),
        _ => api.category_hint,
    }
}

/// Why a title and category are not in the form a platform's API takes.
pub(super) fn form_problem(problem: MetadataFormProblem) -> Sentence {
    match problem {
        MetadataFormProblem::CategoryNotANumber => Key::DestCategoryNotANumber.into(),
        MetadataFormProblem::BothNeeded => Key::DestTitleBothNeeded.into(),
        MetadataFormProblem::TitleTooLong(max) => {
            Sentence::new(Key::DestTitlePlatformMax).with("max", max.to_string())
        }
        MetadataFormProblem::TitleRefuses(characters) => {
            Sentence::new(Key::DestTitleRefuses).with("characters", characters)
        }
    }
}

/// The key of what the pages read say about streaming elsewhere while
/// live on `platform` ([`Terms::detail`]), `None` without an entry.
fn terms_key(platform: &str) -> Option<Key> {
    Some(match platform {
        "twitch" => Key::DestTermsTwitch,
        "youtube" => Key::DestTermsYoutube,
        "kick" => Key::DestTermsKick,
        "tiktok" => Key::DestTermsTiktok,
        "instagram" => Key::DestTermsInstagram,
        "facebook" => Key::DestTermsFacebook,
        "x" => Key::DestTermsX,
        "linkedin" => Key::DestTermsLinkedin,
        "steam" => Key::DestTermsSteam,
        "vimeo" => Key::DestTermsVimeo,
        "dailymotion" => Key::DestTermsDailymotion,
        "mixcloud" => Key::DestTermsMixcloud,
        "telegram" => Key::DestTermsTelegram,
        "huya" => Key::DestTermsHuya,
        "douyu" => Key::DestTermsDouyu,
        "sinaweibo" => Key::DestTermsWeibo,
        "niconico" => Key::DestTermsNiconico,
        "odnoklassniki" => Key::DestTermsOk,
        "restream" => Key::DestTermsRestream,
        "cloudflare" => Key::DestTermsCloudflare,
        "owncast" => Key::DestTermsOwncast,
        _ => return None,
    })
}

/// What the pages read say in `terms`, in the language of the interface.
pub(super) fn terms_detail(terms: &Terms) -> &'static str {
    terms_key(terms.platform).map_or(terms.detail, say)
}

/// Why a title or a category was refused, as a clause.
pub(super) fn metadata_problem(problem: MetadataProblem) -> Sentence {
    let max = |key, max: usize| Sentence::new(key).with("max", max.to_string());
    match problem {
        MetadataProblem::TitleTooLong => max(Key::DestTitleTooLong, TITLE_MAX_CHARS),
        MetadataProblem::CategoryTooLong => max(Key::DestCategoryTooLong, CATEGORY_MAX_CHARS),
        MetadataProblem::TitleControl => Key::DestTitleControl.into(),
        MetadataProblem::CategoryControl => Key::DestCategoryControl.into(),
    }
}

/// `size` as the messages write it: `1920x1080`.
fn dimensions(size: Size) -> String {
    format!("{}x{}", size.width, size.height)
}

/// Why a stream profile was refused, as a clause.
pub(super) fn profile_error(error: &ProfileError) -> Sentence {
    let of = |key: Key, platform: &str, max: u32| {
        Sentence::new(key)
            .with("platform", platform)
            .with("max", max.to_string())
    };
    match error {
        ProfileError::CanvasMissing(_) => Key::DestWhyCanvasMissing.into(),
        ProfileError::CanvasOff { name, .. } => {
            Sentence::new(Key::DestWhyCanvasOff).with("name", name)
        }
        ProfileError::CodecRefused { platform, codec } => Sentence::new(Key::DestWhyCodec)
            .with("platform", *platform)
            .with("codec", codec.name()),
        ProfileError::VideoBitrateOutOfRange(_) => Sentence::new(Key::DestWhyBitrateRange)
            .with("min", MIN_VIDEO_KBPS.to_string())
            .with("max", MAX_VIDEO_KBPS.to_string()),
        ProfileError::VideoBitrateAbovePlatform {
            platform, max_kbps, ..
        } => of(Key::DestWhyBitratePlatform, platform, *max_kbps),
        ProfileError::FrameRateOutOfRange(_) => {
            Sentence::new(Key::DestWhyRateRange).with("max", MAX_STREAM_FPS.to_string())
        }
        ProfileError::FrameRateAbovePlatform {
            platform, max_fps, ..
        } => of(Key::DestWhyRatePlatform, platform, *max_fps),
        ProfileError::FrameRateAboveCanvas {
            name, canvas_fps, ..
        } => Sentence::new(Key::DestWhyRateCanvas)
            .with("name", name)
            .with("fps", canvas_fps.to_string()),
        ProfileError::AudioBitrateRefused(_) => Key::DestWhyAudioBitrate.into(),
    }
}

/// What a resolved profile notes about the platform, as a sentence.
pub(super) fn profile_note(note: &ProfileNote) -> String {
    match note {
        ProfileNote::VerticalNotDocumented { platform } => {
            Sentence::new(Key::DestLandscapeOnly).with("platform", *platform)
        }
        ProfileNote::LargerThanDocumented {
            platform,
            documented,
            canvas,
        } => Sentence::new(Key::DestLargerThanDocumented)
            .with("platform", *platform)
            .with("limit", dimensions(*documented))
            .with("size", dimensions(*canvas)),
        ProfileNote::FrameRateLowered { platform, fps } => Sentence::new(Key::DestLowerRate)
            .with("platform", *platform)
            .with("max", fps.to_string()),
    }
    .said()
}

/// The sound a destination is sent, "Mono" or "Stereo".
pub(super) fn channels(channels: AudioChannels) -> &'static str {
    say(match channels {
        AudioChannels::Mono => Key::AudioMono,
        AudioChannels::Stereo => Key::AudioStereo,
    })
}

/// Why this computer's encoders refuse a profile, as a clause.
fn encoder_problem(problem: &EncoderProblem) -> Sentence {
    let with_codec = |key: Key, codec: &Option<StreamCodec>| match codec {
        Some(codec) => Sentence::new(key).with("codec", codec.name()),
        None => Sentence::new(key).with_said("codec", Key::DestWhyVideo),
    };
    match problem {
        EncoderProblem::NoCodec(None) => Key::DestWhyNoEncoder.into(),
        EncoderProblem::NoCodec(codec) => with_codec(Key::DestWhyNoCodec, codec),
        EncoderProblem::TooLarge {
            codec,
            width,
            height,
        } => with_codec(Key::DestWhyTooLarge, codec).with("size", format!("{width}x{height}")),
        EncoderProblem::TooFast { codec, fps } => {
            with_codec(Key::DestWhyTooFast, codec).with("fps", fps.to_string())
        }
    }
}

/// Why the destination service refused a change.
pub(super) fn refusal(error: &DestinationError) -> Reason {
    let said = match error {
        DestinationError::NotFound(_) => Key::DestWhyGone.into(),
        DestinationError::UnknownPlatform(_) => Key::DestWhyPlatform.into(),
        DestinationError::InvalidChannel(_) => Key::DestWhyChannel.into(),
        DestinationError::UnsupportedProtocol { platform, protocol } => {
            Sentence::new(Key::DestWhyProtocol)
                .with("platform", platform.to_string())
                .with("protocol", protocol_label(*protocol))
        }
        DestinationError::InvalidIngestUrl(_) => Key::DestWhyUrl.into(),
        DestinationError::IngestUrlRequired => Key::DestWhyUrlNeeded.into(),
        DestinationError::InvalidStreamKey(_) => Key::DestWhyKey.into(),
        DestinationError::InvalidSrtPassphrase(_) => Key::DestWhyPassphrase.into(),
        DestinationError::SrtPassphraseNeedsSrt => Key::DestWhyPassphraseSrt.into(),
        DestinationError::OAuthRequired => Key::DestWhyOauth.into(),
        DestinationError::MissingStreamKey(_) => Key::DestWhyNoKey.into(),
        DestinationError::InvalidProfile(error) => profile_error(error),
        DestinationError::EncoderRefused(problem) => encoder_problem(problem),
        DestinationError::Storage(error) => {
            Sentence::new(Key::DestWhyStorage).with_reason("error", error)
        }
    };
    let mut own = error.to_string();
    if let DestinationError::Storage(stored) = error {
        // What a store said, without the layer it came from.
        let words = Reason::from(stored).said_in(Language::English);
        own = own.replacen(&stored.to_string(), &words, 1);
    }
    Reason::new(own, said)
}

#[cfg(test)]
mod tests {
    use openrecord_application::services::destinations::METADATA_APIS;
    use openrecord_application::ApplicationError;
    use openrecord_domain::platform::PLATFORMS;
    use openrecord_domain::stream::simultaneous::DOCUMENTED;

    use super::*;
    use crate::locale::text;

    #[test]
    fn every_platform_note_is_in_both_languages_and_its_english_is_the_catalog_s() {
        for platform in PLATFORMS {
            let Some(key) = restrictions_key(platform.id) else {
                assert_eq!(platform.restrictions, "", "{} has no key", platform.id);
                continue;
            };
            assert_eq!(text(key, Language::English), platform.restrictions);
            for endpoint in platform.ingest {
                assert_eq!(region(endpoint.region), endpoint.region);
            }
        }
        for api in METADATA_APIS {
            assert_eq!(category_hint(api), api.category_hint);
        }
        for terms in DOCUMENTED {
            let key = terms_key(terms.platform).expect(terms.platform);
            assert_eq!(text(key, Language::English), terms.detail);
            assert_ne!(text(key, Language::French), terms.detail);
        }
    }

    #[test]
    fn the_english_of_a_refusal_is_the_service_s_and_the_french_is_not() {
        let errors = [
            DestinationError::OAuthRequired,
            DestinationError::IngestUrlRequired,
            DestinationError::SrtPassphraseNeedsSrt,
            DestinationError::InvalidProfile(ProfileError::AudioBitrateRefused(1)),
            DestinationError::InvalidProfile(ProfileError::VideoBitrateAbovePlatform {
                platform: "Twitch",
                kbps: 9000,
                max_kbps: 6000,
            }),
            DestinationError::InvalidProfile(ProfileError::FrameRateAboveCanvas {
                name: "PC".to_owned(),
                fps: 60,
                canvas_fps: 30,
            }),
            DestinationError::EncoderRefused(EncoderProblem::NoCodec(None)),
            DestinationError::EncoderRefused(EncoderProblem::TooFast {
                codec: Some(StreamCodec::H264),
                fps: 60,
            }),
        ];
        for error in errors {
            let reason = refusal(&error);
            assert_eq!(reason.said_in(Language::English), error.to_string());
            assert_ne!(
                reason.said_in(Language::French),
                error.to_string(),
                "{error:?}"
            );
        }
        let stored = DestinationError::Storage(ApplicationError::Adapter("disk full".to_owned()));
        assert_eq!(
            refusal(&stored).said_in(Language::English),
            "storage failed: disk full"
        );
        assert_eq!(
            refusal(&stored).said_in(Language::French),
            "l’enregistrement a échoué\u{a0}: le disque est plein"
        );
    }

    #[test]
    fn problems_of_a_title_and_a_profile_keep_the_domain_s_english() {
        for problem in [
            MetadataProblem::TitleTooLong,
            MetadataProblem::CategoryTooLong,
            MetadataProblem::TitleControl,
            MetadataProblem::CategoryControl,
        ] {
            assert_eq!(metadata_problem(problem).said(), problem.to_string());
        }
        for problem in [
            MetadataFormProblem::CategoryNotANumber,
            MetadataFormProblem::BothNeeded,
            MetadataFormProblem::TitleTooLong(100),
            MetadataFormProblem::TitleRefuses("<>"),
        ] {
            assert_eq!(form_problem(problem).said(), problem.to_string());
        }
    }
}
