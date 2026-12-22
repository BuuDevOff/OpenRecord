//! Stream profiles through the destination service, over in-memory ports.

use std::sync::Arc;

use openrecord_domain::canvas::{CanvasSet, CanvasSetup, Size};
use openrecord_domain::ids::CanvasId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::profile::{
    AudioChannels, AudioProfile, CanvasChoice, ProfileError, ProfileNote,
};
use openrecord_domain::stream::Protocol;
use openrecord_media_core::PixelFormat;

use super::*;
use crate::in_memory::{InMemoryCredentialStore, InMemoryDestinationRepository};
use crate::ports::destinations::{DestinationRepository, Secret};
use crate::ports::encoding::{BackendId, BackendKind, RateControlModeKind};
use crate::services::destinations::DestinationDraft;

struct Fixture {
    service: DestinationService,
    repository: Arc<InMemoryDestinationRepository>,
}

fn fixture() -> Fixture {
    let repository = Arc::new(InMemoryDestinationRepository::default());
    Fixture {
        service: DestinationService::new(
            repository.clone(),
            Arc::new(InMemoryCredentialStore::default()),
        ),
        repository,
    }
}

fn add(fixture: &Fixture, platform: &str) -> DestinationId {
    // Twitch documents a fixed server; the others here issue one per
    // channel, or are a custom server.
    let url = (platform != "twitch").then(|| "rtmps://127.0.0.1/live".to_owned());
    fixture
        .service
        .add(
            &DestinationDraft {
                platform: PlatformId::new(platform),
                channel: "nova_plays".into(),
                protocol: Protocol::Rtmps,
                ingest_url: url,
                enabled: true,
            },
            Some(Secret::new("live_key")),
        )
        .unwrap()
}

fn encoder(codecs: &[VideoCodec], max: (u32, u32), fps: u32) -> BackendDescriptor {
    BackendDescriptor {
        id: BackendId::new("test.encoder"),
        display_name: "Test encoder".into(),
        kind: BackendKind::Software,
        supported_video_codecs: codecs.to_vec(),
        supported_audio_codecs: Vec::new(),
        supported_pixel_formats: vec![PixelFormat::Nv12],
        rate_control_modes: vec![RateControlModeKind::Cbr],
        max_width: max.0,
        max_height: max.1,
        max_fps_num: fps,
        max_fps_den: 1,
        supports_b_frames: false,
        supports_hdr: false,
    }
}

#[test]
fn codecs_map_both_ways() {
    for codec in StreamCodec::ALL {
        assert_eq!(stream_codec(video_codec(codec)), Some(codec));
    }
    assert_eq!(stream_codec(VideoCodec::Vp8), None);
    assert_eq!(stream_codec(VideoCodec::Vp9), None);
}

#[test]
fn a_new_destination_has_an_automatic_profile_on_the_canvas_its_platform_calls_for() {
    let fixture = fixture();
    let twitch = add(&fixture, "twitch");
    let instagram = add(&fixture, "instagram");
    let canvases = CanvasSet::standard();
    assert_eq!(
        fixture.service.profile(twitch).unwrap(),
        DestinationProfile::default()
    );
    let resolved = fixture.service.resolve_profiles(&canvases).unwrap();
    let canvas_of = |id| {
        resolved
            .iter()
            .find(|(destination, _)| *destination == id)
            .map(|(_, resolved)| resolved.as_ref().unwrap().canvas)
    };
    assert_eq!(canvas_of(twitch), Some(CanvasId::from_raw(1)));
    assert_eq!(canvas_of(instagram), Some(CanvasId::from_raw(2)));
}

#[test]
fn a_profile_is_saved_with_its_destination_and_read_back() {
    let fixture = fixture();
    let id = add(&fixture, "kick");
    let profile = DestinationProfile {
        canvas: CanvasChoice::Canvas(CanvasId::from_raw(2)),
        codec: Some(StreamCodec::H264),
        video_kbps: Some(4500),
        frame_rate: Some(30),
        audio: AudioProfile {
            bitrate_kbps: 128,
            channels: AudioChannels::Mono,
        },
    };
    let resolved = fixture
        .service
        .set_profile(id, &profile, &CanvasSet::standard())
        .unwrap();
    assert_eq!(resolved.canvas, CanvasId::from_raw(2));
    assert_eq!(resolved.video_kbps, Some(4500));
    assert_eq!(resolved.frame_rate, FrameRate::FPS_30);
    assert_eq!(
        resolved.notes,
        vec![ProfileNote::VerticalNotDocumented { platform: "Kick" }]
    );
    assert_eq!(fixture.service.profile(id).unwrap(), profile);
    assert_eq!(fixture.repository.profile(id).unwrap(), Some(profile));

    // Editing the destination keeps its profile.
    fixture
        .service
        .edit(
            id,
            &DestinationDraft {
                platform: PlatformId::new("kick"),
                channel: "renamed".into(),
                protocol: Protocol::Rtmps,
                ingest_url: Some("rtmps://127.0.0.1/kick".into()),
                enabled: true,
            },
            crate::services::destinations::StreamKeyChange::Keep,
        )
        .unwrap();
    assert_eq!(fixture.service.profile(id).unwrap(), profile);

    // Back to automatic: nothing is kept.
    fixture
        .service
        .set_profile(id, &DestinationProfile::default(), &CanvasSet::standard())
        .unwrap();
    assert_eq!(fixture.repository.profile(id).unwrap(), None);
}

#[test]
fn a_refused_profile_is_not_saved_and_says_why() {
    let fixture = fixture();
    let id = add(&fixture, "twitch");
    let hevc = DestinationProfile {
        codec: Some(StreamCodec::Hevc),
        ..DestinationProfile::default()
    };
    let error = fixture
        .service
        .set_profile(id, &hevc, &CanvasSet::standard())
        .unwrap_err();
    assert!(matches!(
        error,
        DestinationError::InvalidProfile(ProfileError::CodecRefused { .. })
    ));
    assert_eq!(
        error.to_string(),
        "Twitch takes H.264 only; HEVC goes to a custom server only"
    );
    assert_eq!(fixture.repository.profile(id).unwrap(), None);

    let mut pc_only = CanvasSet::standard();
    pc_only.apply_setup(CanvasSetup::PcOnly).unwrap();
    let on_mobile = DestinationProfile {
        canvas: CanvasChoice::Canvas(CanvasId::from_raw(2)),
        ..DestinationProfile::default()
    };
    assert!(matches!(
        fixture.service.set_profile(id, &on_mobile, &pc_only),
        Err(DestinationError::InvalidProfile(
            ProfileError::CanvasOff { .. }
        ))
    ));
    assert_eq!(fixture.repository.profile(id).unwrap(), None);
    assert!(matches!(
        fixture
            .service
            .set_profile(DestinationId::from_raw(99), &on_mobile, &pc_only),
        Err(DestinationError::NotFound(_))
    ));
}

#[test]
fn removing_a_destination_forgets_its_profile_so_a_reused_identifier_starts_automatic() {
    let fixture = fixture();
    let id = add(&fixture, "custom");
    let profile = DestinationProfile {
        codec: Some(StreamCodec::Av1),
        ..DestinationProfile::default()
    };
    fixture
        .service
        .set_profile(id, &profile, &CanvasSet::standard())
        .unwrap();
    fixture.service.remove(id).unwrap();
    let again = add(&fixture, "custom");
    assert_eq!(again, id, "the identifier is used again");
    assert_eq!(
        fixture.service.profile(again).unwrap(),
        DestinationProfile::default()
    );
}

#[test]
fn profiles_are_checked_against_the_encoders_once_they_are_known() {
    let fixture = fixture();
    let id = add(&fixture, "custom");
    let hevc = DestinationProfile {
        codec: Some(StreamCodec::Hevc),
        ..DestinationProfile::default()
    };
    let canvases = CanvasSet::standard();
    // Not probed yet: the catalog and the canvases only.
    assert!(fixture.service.encoders().is_none());
    assert!(fixture.service.check_profile(id, &hevc, &canvases).is_ok());

    fixture
        .service
        .set_encoders(vec![encoder(&[VideoCodec::H264], (4096, 4096), 60)]);
    let error = fixture
        .service
        .set_profile(id, &hevc, &canvases)
        .unwrap_err();
    assert!(matches!(
        error,
        DestinationError::EncoderRefused(EncoderProblem::NoCodec(Some(StreamCodec::Hevc)))
    ));
    assert_eq!(
        error.to_string(),
        "no encoder on this computer makes HEVC; pick another codec"
    );
    assert_eq!(fixture.repository.profile(id).unwrap(), None);

    fixture.service.set_encoders(vec![
        encoder(&[VideoCodec::H264], (4096, 4096), 60),
        encoder(&[VideoCodec::Hevc], (8192, 8192), 120),
    ]);
    assert!(fixture.service.set_profile(id, &hevc, &canvases).is_ok());
}

#[test]
fn the_encoder_check_names_the_size_or_the_rate_that_stops_every_encoder() {
    let mut canvases = CanvasSet::standard();
    canvases
        .set_size(CanvasId::from_raw(1), Size::new(3840, 2160))
        .unwrap();
    let resolved = DestinationProfile::default()
        .resolve(platform::find(&PlatformId::custom()).unwrap(), &canvases)
        .unwrap();
    let small = encoder(&[VideoCodec::H264], (1920, 1080), 60);
    let slow = encoder(&[VideoCodec::H264], (4096, 2304), 30);
    assert_eq!(
        check_encoders(&resolved, std::slice::from_ref(&small)),
        Err(EncoderProblem::TooLarge {
            codec: None,
            width: 3840,
            height: 2160
        })
    );
    let too_fast = check_encoders(&resolved, &[small.clone(), slow.clone()]).unwrap_err();
    assert_eq!(
        too_fast,
        EncoderProblem::TooFast {
            codec: None,
            fps: 60
        }
    );
    assert_eq!(
        too_fast.to_string(),
        "no video encoder on this computer takes 60 frames per second at this size; pick a lower rate"
    );
    assert_eq!(
        EncoderProblem::TooLarge {
            codec: Some(StreamCodec::Av1),
            width: 3840,
            height: 2160
        }
        .to_string(),
        "no AV1 encoder on this computer takes 3840x2160; pick a smaller canvas"
    );
    assert_eq!(
        check_encoders(&resolved, &[]),
        Err(EncoderProblem::NoCodec(None))
    );
    let fast = encoder(&[VideoCodec::Av1], (4096, 2304), 60);
    assert_eq!(check_encoders(&resolved, &[small, slow, fast]), Ok(()));
}

#[test]
fn enabled_profiles_list_the_enabled_destinations_with_their_platforms() {
    let fixture = fixture();
    let twitch = add(&fixture, "twitch");
    let off = add(&fixture, "kick");
    fixture.service.set_enabled(off, false).unwrap();
    let custom = add(&fixture, "custom");
    let profile = DestinationProfile {
        video_kbps: Some(3000),
        ..DestinationProfile::default()
    };
    fixture
        .service
        .set_profile(custom, &profile, &CanvasSet::standard())
        .unwrap();
    assert_eq!(
        fixture.service.enabled_profiles().unwrap(),
        vec![
            EnabledProfile {
                destination: twitch,
                platform: PlatformId::new("twitch"),
                profile: DestinationProfile::default(),
            },
            EnabledProfile {
                destination: custom,
                platform: PlatformId::custom(),
                profile,
            },
        ]
    );
}

#[test]
fn a_profile_that_broke_since_it_was_saved_fails_alone_when_resolved() {
    let fixture = fixture();
    let healthy = add(&fixture, "twitch");
    let broken = add(&fixture, "custom");
    let on_mobile = DestinationProfile {
        canvas: CanvasChoice::Canvas(CanvasId::from_raw(2)),
        ..DestinationProfile::default()
    };
    fixture
        .service
        .set_profile(broken, &on_mobile, &CanvasSet::standard())
        .unwrap();
    // The Mobile canvas is turned off afterwards.
    let mut pc_only = CanvasSet::standard();
    pc_only.apply_setup(CanvasSetup::PcOnly).unwrap();
    let resolved = fixture.service.resolve_profiles(&pc_only).unwrap();
    assert_eq!(resolved.len(), 2);
    assert!(resolved[0].1.is_ok());
    assert_eq!(resolved[0].0, healthy);
    assert!(matches!(
        resolved[1].1,
        Err(DestinationError::InvalidProfile(
            ProfileError::CanvasOff { .. }
        ))
    ));
}

fn target(id: u64, platform: &str) -> ResolvedTarget {
    let destination = DestinationId::from_raw(id);
    (
        destination,
        Ok(PublishTarget {
            destination,
            platform: PlatformId::new(platform),
            protocol: Protocol::Rtmp,
            server_url: "rtmp://127.0.0.1/live".into(),
            stream_key: None,
            srt_passphrase: None,
        }),
    )
}

fn enabled(id: u64, platform: &str, profile: DestinationProfile) -> EnabledProfile {
    EnabledProfile {
        destination: DestinationId::from_raw(id),
        platform: PlatformId::new(platform),
        profile,
    }
}

fn layout(codec: VideoCodec) -> StreamLayout {
    StreamLayout {
        video: crate::ports::streaming::VideoTrackInfo {
            codec,
            width: 1920,
            height: 1080,
            frame_rate: FrameRate::FPS_60,
            bitrate_kbps: Some(6000),
            decoder_config: bytes::Bytes::new(),
            nal_framing: crate::ports::streaming::NalFraming::AnnexB,
        },
        audio: Vec::new(),
    }
}

#[test]
fn the_stream_bitrate_is_the_lowest_of_the_profiles_or_the_documented_limits() {
    let slow = DestinationProfile {
        video_kbps: Some(3500),
        ..DestinationProfile::default()
    };
    let profiles = StreamProfiles::new(vec![
        enabled(2, "kick", DestinationProfile::default()),
        enabled(3, "custom", slow),
    ]);
    // Twitch (no saved profile) 6000, Kick (automatic) 8000, the custom
    // server 3500.
    let all = [target(1, "twitch"), target(2, "kick"), target(3, "custom")];
    assert_eq!(profiles.bitrate_cap(&all), Some(3500));
    assert_eq!(
        profiles.bitrate_cap(&[target(1, "twitch"), target(2, "kick")]),
        Some(6000)
    );
    // A custom server without a profile names nothing.
    assert_eq!(
        StreamProfiles::default().bitrate_cap(&[target(3, "custom")]),
        None
    );
    let failed = (
        DestinationId::from_raw(3),
        Err(DestinationError::IngestUrlRequired),
    );
    assert_eq!(
        profiles.bitrate_cap(&[failed, target(2, "kick")]),
        Some(8000)
    );
}

#[test]
fn a_profile_its_platform_no_longer_allows_fails_that_destination_alone() {
    let av1 = DestinationProfile {
        codec: Some(StreamCodec::Av1),
        ..DestinationProfile::default()
    };
    // Saved on a custom server, then read for a Twitch target: refused.
    let profiles = StreamProfiles::new(vec![enabled(1, "twitch", av1), enabled(2, "custom", av1)]);
    let checked = profiles.check(vec![target(1, "twitch"), target(2, "custom")]);
    assert!(matches!(
        checked[0].1,
        Err(DestinationError::InvalidProfile(
            ProfileError::CodecRefused { .. }
        ))
    ));
    assert!(checked[1].1.is_ok());
}

#[test]
fn a_destination_naming_a_codec_takes_that_codec_only() {
    let hevc = DestinationProfile {
        codec: Some(StreamCodec::Hevc),
        ..DestinationProfile::default()
    };
    let profiles = StreamProfiles::new(vec![enabled(1, "custom", hevc)]);
    let (_, named) = target(1, "custom");
    let (_, automatic) = target(2, "custom");
    let named = named.unwrap();
    let automatic = automatic.unwrap();
    assert_eq!(
        profiles.codec_gate(&named, &layout(VideoCodec::H264)),
        Err(StreamFailure::UnsupportedCodec)
    );
    assert_eq!(
        profiles.codec_gate(&named, &layout(VideoCodec::Hevc)),
        Ok(())
    );
    for codec in [VideoCodec::H264, VideoCodec::Av1] {
        assert_eq!(profiles.codec_gate(&automatic, &layout(codec)), Ok(()));
    }
}

#[test]
fn a_new_destination_profile_is_checked_before_the_destination_exists() {
    let fixture = fixture();
    let hevc = DestinationProfile {
        codec: Some(StreamCodec::Hevc),
        ..DestinationProfile::default()
    };
    let canvases = CanvasSet::standard();
    assert!(matches!(
        fixture
            .service
            .check_new_profile(&PlatformId::new("youtube"), &hevc, &canvases),
        Err(DestinationError::InvalidProfile(
            ProfileError::CodecRefused { .. }
        ))
    ));
    assert!(fixture
        .service
        .check_new_profile(&PlatformId::custom(), &hevc, &canvases)
        .is_ok());
    assert!(matches!(
        fixture
            .service
            .check_new_profile(&PlatformId::new("gone"), &hevc, &canvases),
        Err(DestinationError::UnknownPlatform(_))
    ));
    fixture
        .service
        .set_encoders(vec![encoder(&[VideoCodec::H264], (4096, 4096), 60)]);
    assert!(matches!(
        fixture
            .service
            .check_new_profile(&PlatformId::custom(), &hevc, &canvases),
        Err(DestinationError::EncoderRefused(_))
    ));
    assert_eq!(fixture.service.list().unwrap(), Vec::<Destination>::new());
}
