use super::*;
use crate::canvas::CanvasSetup;
use crate::platform::{self, PlatformId, CUSTOM};

fn platform(id: &str) -> &'static PlatformInfo {
    platform::find(&PlatformId::new(id)).unwrap()
}

fn pc() -> CanvasId {
    CanvasId::from_raw(1)
}

fn mobile() -> CanvasId {
    CanvasId::from_raw(2)
}

#[test]
fn a_new_profile_is_automatic_with_stereo_aac_at_160() {
    let profile = DestinationProfile::default();
    assert_eq!(profile.canvas, CanvasChoice::Automatic);
    assert_eq!(profile.codec, None);
    assert_eq!(profile.video_kbps, None);
    assert_eq!(profile.frame_rate, None);
    assert_eq!(profile.audio.bitrate_kbps, 160);
    assert_eq!(profile.audio.channels, AudioChannels::Stereo);
    assert!(AUDIO_BITRATES_KBPS.contains(&DEFAULT_AUDIO_KBPS));
}

#[test]
fn vertical_platforms_take_the_mobile_canvas_by_default_and_the_others_the_pc_one() {
    let set = CanvasSet::standard();
    assert!(is_vertical_platform(platform("instagram")));
    assert_eq!(automatic_canvas(platform("instagram"), &set), mobile());
    for id in [
        "twitch",
        "youtube",
        "tiktok",
        "kick",
        "amazon-ivs",
        "custom",
    ] {
        assert!(!is_vertical_platform(platform(id)), "{id}");
        assert_eq!(automatic_canvas(platform(id), &set), pc(), "{id}");
    }
    let resolved = DestinationProfile::default()
        .resolve(platform("instagram"), &set)
        .unwrap();
    assert_eq!(resolved.canvas, mobile());
    assert_eq!(resolved.canvas_settings.size, Size::new(1080, 1920));
}

#[test]
fn a_portrait_only_platform_is_vertical() {
    let portrait = PlatformInfo {
        orientation: Orientation::Portrait,
        ..CUSTOM
    };
    assert!(is_vertical_platform(&portrait));
    assert_eq!(
        automatic_canvas(&portrait, &CanvasSet::standard()),
        mobile()
    );
}

#[test]
fn without_the_preferred_canvas_the_first_enabled_one_is_taken() {
    let mut pc_only = CanvasSet::standard();
    pc_only.apply_setup(CanvasSetup::PcOnly).unwrap();
    assert_eq!(automatic_canvas(platform("instagram"), &pc_only), pc());

    let mut mobile_only = CanvasSet::standard();
    mobile_only.apply_setup(CanvasSetup::MobileOnly).unwrap();
    assert_eq!(automatic_canvas(platform("twitch"), &mobile_only), mobile());
    // A disabled Mobile canvas is never taken.
    let resolved = DestinationProfile::default()
        .resolve(platform("instagram"), &pc_only)
        .unwrap();
    assert_eq!(resolved.canvas, pc());
}

#[test]
fn a_chosen_canvas_must_exist_and_be_on() {
    let mut set = CanvasSet::standard();
    set.apply_setup(CanvasSetup::PcOnly).unwrap();
    let on_mobile = DestinationProfile {
        canvas: CanvasChoice::Canvas(mobile()),
        ..DestinationProfile::default()
    };
    let refused = on_mobile.resolve(platform("tiktok"), &set).unwrap_err();
    assert_eq!(
        refused,
        ProfileError::CanvasOff {
            canvas: mobile(),
            name: "Mobile".into()
        }
    );
    assert_eq!(
        refused.to_string(),
        "the canvas Mobile is turned off; turn it on in Settings > Video or pick another one"
    );
    let gone = DestinationProfile {
        canvas: CanvasChoice::Canvas(CanvasId::from_raw(9)),
        ..DestinationProfile::default()
    };
    assert_eq!(
        gone.resolve(platform("tiktok"), &set),
        Err(ProfileError::CanvasMissing(CanvasId::from_raw(9)))
    );
    // On a set with both on, the chosen canvas is taken whatever the
    // platform's orientation.
    let resolved = on_mobile
        .resolve(platform("tiktok"), &CanvasSet::standard())
        .unwrap();
    assert_eq!(resolved.canvas, mobile());
}

#[test]
fn only_a_custom_server_takes_another_codec_than_h264() {
    let set = CanvasSet::standard();
    for codec in StreamCodec::ALL {
        let profile = DestinationProfile {
            codec: Some(codec),
            ..DestinationProfile::default()
        };
        assert!(profile.resolve(&CUSTOM, &set).is_ok(), "{codec}");
        let twitch = profile.resolve(platform("twitch"), &set);
        if codec == StreamCodec::H264 {
            assert_eq!(twitch.unwrap().codec, Some(StreamCodec::H264));
        } else {
            let error = twitch.unwrap_err();
            assert_eq!(
                error,
                ProfileError::CodecRefused {
                    platform: "Twitch",
                    codec
                }
            );
            assert_eq!(
                error.to_string(),
                format!("Twitch takes H.264 only; {codec} goes to a custom server only")
            );
        }
    }
}

#[test]
fn the_video_bitrate_stays_within_the_bounds_and_the_platform_maximum() {
    let set = CanvasSet::standard();
    let with = |kbps| DestinationProfile {
        video_kbps: Some(kbps),
        ..DestinationProfile::default()
    };
    assert_eq!(
        with(6000)
            .resolve(platform("twitch"), &set)
            .unwrap()
            .video_kbps,
        Some(6000)
    );
    assert_eq!(
        with(2500)
            .resolve(platform("twitch"), &set)
            .unwrap()
            .video_kbps,
        Some(2500)
    );
    let above = with(6001).resolve(platform("twitch"), &set).unwrap_err();
    assert_eq!(
        above,
        ProfileError::VideoBitrateAbovePlatform {
            platform: "Twitch",
            kbps: 6001,
            max_kbps: 6000
        }
    );
    assert_eq!(
        above.to_string(),
        "Twitch takes at most 6000 kbit/s of video"
    );
    for kbps in [0, MIN_VIDEO_KBPS - 1, MAX_VIDEO_KBPS + 1] {
        assert_eq!(
            with(kbps).resolve(&CUSTOM, &set),
            Err(ProfileError::VideoBitrateOutOfRange(kbps))
        );
    }
    for kbps in [MIN_VIDEO_KBPS, MAX_VIDEO_KBPS] {
        assert_eq!(
            with(kbps).resolve(&CUSTOM, &set).unwrap().video_kbps,
            Some(kbps)
        );
    }
}

#[test]
fn an_automatic_bitrate_is_the_platform_maximum_or_none() {
    let set = CanvasSet::standard();
    let automatic = DestinationProfile::default();
    assert_eq!(
        automatic
            .resolve(platform("twitch"), &set)
            .unwrap()
            .video_kbps,
        Some(6000)
    );
    assert_eq!(
        automatic
            .resolve(platform("sinaweibo"), &set)
            .unwrap()
            .video_kbps,
        Some(2500)
    );
    assert_eq!(automatic.resolve(&CUSTOM, &set).unwrap().video_kbps, None);
    assert_eq!(
        automatic
            .resolve(platform("tiktok"), &set)
            .unwrap()
            .video_kbps,
        None
    );
}

#[test]
fn a_frame_rate_stays_within_the_platform_and_the_canvas() {
    let set = CanvasSet::standard();
    let with = |fps| DestinationProfile {
        frame_rate: Some(fps),
        ..DestinationProfile::default()
    };
    assert_eq!(
        with(30)
            .resolve(platform("linkedin"), &set)
            .unwrap()
            .frame_rate,
        FrameRate::FPS_30
    );
    assert_eq!(
        with(60).resolve(platform("linkedin"), &set),
        Err(ProfileError::FrameRateAbovePlatform {
            platform: "LinkedIn",
            fps: 60,
            max_fps: 30
        })
    );
    for fps in [0, MAX_STREAM_FPS + 1] {
        assert_eq!(
            with(fps).resolve(&CUSTOM, &set),
            Err(ProfileError::FrameRateOutOfRange(fps))
        );
    }
    let mut slow = CanvasSet::standard();
    slow.set_frame_rate(pc(), FrameRate::FPS_30).unwrap();
    let error = with(48).resolve(&CUSTOM, &slow).unwrap_err();
    assert_eq!(
        error,
        ProfileError::FrameRateAboveCanvas {
            name: "PC".into(),
            fps: 48,
            canvas_fps: 30
        }
    );
    assert_eq!(
        error.to_string(),
        "the canvas PC draws 30 frames per second; pick that rate or a lower one"
    );
    assert_eq!(
        with(24).resolve(&CUSTOM, &slow).unwrap().frame_rate,
        FrameRate { num: 24, den: 1 }
    );
}

#[test]
fn an_automatic_frame_rate_is_the_canvas_one_lowered_to_the_platform_maximum() {
    let set = CanvasSet::standard();
    let automatic = DestinationProfile::default();
    let twitch = automatic.resolve(platform("twitch"), &set).unwrap();
    assert_eq!(twitch.frame_rate, FrameRate::FPS_60);
    assert!(twitch.notes.is_empty(), "{:?}", twitch.notes);

    let linkedin = automatic.resolve(platform("linkedin"), &set).unwrap();
    assert_eq!(linkedin.frame_rate, FrameRate::FPS_30);
    assert_eq!(
        linkedin.notes,
        vec![ProfileNote::FrameRateLowered {
            platform: "LinkedIn",
            fps: 30
        }]
    );
    assert_eq!(
        linkedin.notes[0].to_string(),
        "LinkedIn takes at most 30 frames per second, so 30 are streamed"
    );

    let mut film = CanvasSet::standard();
    film.set_frame_rate(pc(), FrameRate::FILM).unwrap();
    assert_eq!(
        automatic.resolve(&CUSTOM, &film).unwrap().frame_rate,
        FrameRate::FILM
    );
}

#[test]
fn the_audio_bitrate_is_one_of_the_aac_rates() {
    let set = CanvasSet::standard();
    for kbps in AUDIO_BITRATES_KBPS {
        for channels in AudioChannels::ALL {
            let profile = DestinationProfile {
                audio: AudioProfile {
                    bitrate_kbps: kbps,
                    channels,
                },
                ..DestinationProfile::default()
            };
            let resolved = profile.resolve(platform("youtube"), &set).unwrap();
            assert_eq!(resolved.audio, profile.audio);
        }
    }
    for kbps in [0, 100, 384] {
        let profile = DestinationProfile {
            audio: AudioProfile {
                bitrate_kbps: kbps,
                channels: AudioChannels::Stereo,
            },
            ..DestinationProfile::default()
        };
        assert_eq!(
            profile.resolve(platform("youtube"), &set),
            Err(ProfileError::AudioBitrateRefused(kbps))
        );
    }
    assert_eq!(AudioChannels::Mono.count(), 1);
    assert_eq!(AudioChannels::Stereo.count(), 2);
}

#[test]
fn what_the_catalog_does_not_document_is_noted_not_refused() {
    let set = CanvasSet::standard();
    let vertical = DestinationProfile {
        canvas: CanvasChoice::Canvas(mobile()),
        ..DestinationProfile::default()
    };
    let twitch = vertical.resolve(platform("twitch"), &set).unwrap();
    // 1080x1920 fits the documented 1920x1080 turned: only the
    // orientation is noted.
    assert_eq!(
        twitch.notes,
        vec![ProfileNote::VerticalNotDocumented { platform: "Twitch" }]
    );
    assert_eq!(
        twitch.notes[0].to_string(),
        "Twitch documents landscape video only"
    );
    let mut large = CanvasSet::standard();
    large.set_size(pc(), Size::new(2560, 1440)).unwrap();
    let kick = DestinationProfile::default()
        .resolve(platform("kick"), &large)
        .unwrap();
    assert_eq!(
        kick.notes,
        vec![ProfileNote::LargerThanDocumented {
            platform: "Kick",
            documented: Size::new(1920, 1080),
            canvas: Size::new(2560, 1440),
        }]
    );
    assert_eq!(
        kick.notes[0].to_string(),
        "Kick documents up to 1920x1080; this canvas is 2560x1440"
    );

    // Instagram documents 720x1280: the standard Mobile canvas is larger,
    // but a vertical canvas is documented.
    let instagram = DestinationProfile::default()
        .resolve(platform("instagram"), &set)
        .unwrap();
    assert_eq!(
        instagram.notes,
        vec![ProfileNote::LargerThanDocumented {
            platform: "Instagram",
            documented: Size::new(720, 1280),
            canvas: Size::new(1080, 1920),
        }]
    );

    // A 720p canvas fits Instagram's frame turned either way.
    let mut small = CanvasSet::standard();
    small.set_size(mobile(), Size::new(720, 1280)).unwrap();
    let fits = DestinationProfile::default()
        .resolve(platform("instagram"), &small)
        .unwrap();
    assert!(fits.notes.is_empty(), "{:?}", fits.notes);

    let youtube = DestinationProfile::default()
        .resolve(platform("youtube"), &large)
        .unwrap();
    assert!(youtube.notes.is_empty(), "{:?}", youtube.notes);
}

#[test]
fn refusals_name_no_channel_url_or_key() {
    let errors = [
        ProfileError::CanvasMissing(mobile()),
        ProfileError::VideoBitrateOutOfRange(1),
        ProfileError::FrameRateOutOfRange(0),
        ProfileError::AudioBitrateRefused(1),
    ];
    for error in errors {
        let text = error.to_string();
        assert_ne!(text, "");
        assert!(!text.contains("://"), "{text}");
    }
}

#[test]
fn the_platform_rules_are_checked_without_a_canvas_set() {
    let twitch = platform("twitch");
    assert_eq!(
        DestinationProfile::default().check_for_platform(twitch),
        Ok(())
    );
    let hevc = DestinationProfile {
        codec: Some(StreamCodec::Hevc),
        ..DestinationProfile::default()
    };
    assert_eq!(
        hevc.check_for_platform(twitch),
        Err(ProfileError::CodecRefused {
            platform: "Twitch",
            codec: StreamCodec::Hevc
        })
    );
    assert_eq!(hevc.check_for_platform(&CUSTOM), Ok(()));
    let fast = DestinationProfile {
        frame_rate: Some(120),
        ..DestinationProfile::default()
    };
    assert_eq!(
        fast.check_for_platform(twitch),
        Err(ProfileError::FrameRateAbovePlatform {
            platform: "Twitch",
            fps: 120,
            max_fps: 60
        })
    );
    // A canvas rate is not known here: 120 passes on a custom server.
    assert_eq!(fast.check_for_platform(&CUSTOM), Ok(()));
    let loud = DestinationProfile {
        video_kbps: Some(7000),
        ..DestinationProfile::default()
    };
    assert!(matches!(
        loud.check_for_platform(twitch),
        Err(ProfileError::VideoBitrateAbovePlatform { .. })
    ));
}
