//! The Stream section's model, without a window.

use openrecord_domain::canvas::{CanvasSet, CanvasSetup};
use openrecord_domain::ids::CanvasId;
use openrecord_domain::platform::{self, PlatformId, CUSTOM};

use super::*;

fn platform(id: &str) -> &'static PlatformInfo {
    platform::find(&PlatformId::new(id)).unwrap()
}

fn loaded() -> StreamChoices {
    let mut choices = StreamChoices::new(DestinationProfile::default());
    choices.canvases = Some(CanvasSet::standard());
    choices
}

#[test]
fn the_canvas_choices_name_the_canvas_automatic_takes() {
    let choices = loaded();
    assert_eq!(
        choices.canvas_options(),
        [
            CanvasChoice::Automatic,
            CanvasChoice::Canvas(CanvasId::from_raw(1)),
            CanvasChoice::Canvas(CanvasId::from_raw(2)),
        ]
    );
    assert_eq!(
        choices.canvas_label(CanvasChoice::Automatic, platform("instagram")),
        "Automatic: Mobile"
    );
    assert_eq!(
        choices.canvas_label(CanvasChoice::Automatic, platform("twitch")),
        "Automatic: PC"
    );
    let mut pc_only = loaded();
    pc_only
        .canvases
        .as_mut()
        .unwrap()
        .apply_setup(CanvasSetup::PcOnly)
        .unwrap();
    assert_eq!(
        pc_only.canvas_label(CanvasChoice::Canvas(CanvasId::from_raw(2)), &CUSTOM),
        "Mobile (off)"
    );
    // Before the canvases are read, only the automatic choice is offered.
    let unread = StreamChoices::new(DestinationProfile::default());
    assert_eq!(unread.canvas_options(), [CanvasChoice::Automatic]);
    assert_eq!(
        unread.canvas_label(CanvasChoice::Automatic, platform("twitch")),
        "Automatic"
    );
    // A saved canvas that left the set stays offered.
    let mut gone = loaded();
    gone.profile.canvas = CanvasChoice::Canvas(CanvasId::from_raw(7));
    assert_eq!(gone.canvas_options().len(), 4);
    assert_eq!(
        gone.canvas_label(CanvasChoice::Canvas(CanvasId::from_raw(7)), &CUSTOM),
        "Removed canvas"
    );
}

#[test]
fn only_the_codecs_the_platform_takes_are_offered() {
    let choices = loaded();
    assert_eq!(
        choices.codec_options(platform("twitch"), Protocol::Rtmps),
        [None, Some(StreamCodec::H264)]
    );
    assert_eq!(
        choices.codec_options(&CUSTOM, Protocol::Rtmps),
        [
            None,
            Some(StreamCodec::H264),
            Some(StreamCodec::Hevc),
            Some(StreamCodec::Av1)
        ]
    );
    // A saved choice the platform no longer takes stays offered, so its
    // refusal shows what was chosen.
    let mut saved = loaded();
    saved.profile.codec = Some(StreamCodec::Av1);
    assert!(saved
        .codec_options(platform("twitch"), Protocol::Rtmps)
        .contains(&Some(StreamCodec::Av1)));
}

#[test]
fn a_codec_the_protocol_does_not_carry_is_not_offered_nor_saved() {
    let mut choices = loaded();
    let offered = |choices: &StreamChoices, protocol| choices.codec_options(&CUSTOM, protocol);
    assert_eq!(
        offered(&choices, Protocol::Srt),
        [None, Some(StreamCodec::H264), Some(StreamCodec::Hevc)]
    );
    assert_eq!(
        offered(&choices, Protocol::Whip),
        [None, Some(StreamCodec::H264)]
    );
    // Chosen for RTMP, then the protocol changed: said, not saved to fail
    // at every Go Live.
    choices.profile.codec = Some(StreamCodec::Hevc);
    assert!(choices.check(&CUSTOM, Protocol::Srt, "").is_ok());
    let error = choices.check(&CUSTOM, Protocol::Whip, "").unwrap_err();
    assert_eq!(
        error,
        "WHIP does not carry HEVC video. Choose another video codec."
    );
    assert_eq!(choices.error.as_ref(), Some(&error));
    assert!(offered(&choices, Protocol::Whip).contains(&Some(StreamCodec::Hevc)));
    choices.profile.codec = None;
    assert!(choices.check(&CUSTOM, Protocol::Whip, "").is_ok());
}

#[test]
fn the_rates_the_platform_takes_and_the_audio_the_encoder_makes_are_offered() {
    let choices = loaded();
    // LinkedIn documents 30 fps at most.
    assert_eq!(
        choices.frame_rate_options(platform("linkedin")),
        [None, Some(24), Some(25), Some(30)]
    );
    assert_eq!(choices.frame_rate_options(&CUSTOM).len(), 7);
    assert_eq!(choices.audio_bitrate_options(), [96, 128, 160, 192]);
    // A saved choice that is not offered any more stays, as it was chosen.
    let saved = DestinationProfile {
        frame_rate: Some(60),
        audio: AudioProfile {
            bitrate_kbps: 64,
            channels: AudioChannels::Mono,
        },
        ..DestinationProfile::default()
    };
    let choices = StreamChoices::new(saved);
    assert_eq!((choices.profile, choices.saved), (saved, saved));
    assert!(choices
        .frame_rate_options(platform("linkedin"))
        .contains(&Some(60)));
    assert_eq!(choices.audio_bitrate_options(), [96, 128, 160, 192, 64]);
}

#[test]
fn the_bitrate_is_empty_for_automatic_or_whole_kbits() {
    assert_eq!(parse_video_kbps(""), Ok(None));
    assert_eq!(parse_video_kbps("  "), Ok(None));
    assert_eq!(parse_video_kbps(" 4500 "), Ok(Some(4500)));
    for typed in ["4.5", "-1", "4500k", "fast"] {
        assert_eq!(
            parse_video_kbps(typed),
            Err("Type the bitrate in whole kbit/s, or leave it empty.".to_owned()),
            "{typed}"
        );
    }
    assert_eq!(
        parse_video_kbps("99999999999"),
        Err("The bitrate is too large.".to_owned())
    );
}

#[test]
fn a_check_refuses_as_the_service_does_and_says_it_as_a_sentence() {
    let mut choices = loaded();
    let (profile, resolved) = choices
        .check(platform("twitch"), Protocol::Rtmps, "4500")
        .unwrap();
    assert_eq!(profile.video_kbps, Some(4500));
    assert_eq!(resolved.unwrap().video_kbps, Some(4500));
    assert_eq!(choices.error, None);

    assert_eq!(
        choices
            .check(platform("twitch"), Protocol::Rtmps, "7000")
            .unwrap_err(),
        "Twitch takes at most 6000 kbit/s of video."
    );
    assert_eq!(
        choices.error.as_deref(),
        Some("Twitch takes at most 6000 kbit/s of video.")
    );
    assert_eq!(
        choices
            .check(platform("twitch"), Protocol::Rtmps, "12")
            .unwrap_err(),
        "The video bitrate must be from 250 to 200000 kbit/s."
    );

    choices.profile.canvas = CanvasChoice::Canvas(CanvasId::from_raw(2));
    choices
        .canvases
        .as_mut()
        .unwrap()
        .apply_setup(CanvasSetup::PcOnly)
        .unwrap();
    assert_eq!(
        choices
            .check(platform("twitch"), Protocol::Rtmps, "")
            .unwrap_err(),
        "The canvas Mobile is turned off; turn it on in Settings > Video or pick another one."
    );

    // Before the canvases are read, the platform's rules still hold.
    let mut unread = StreamChoices::new(DestinationProfile {
        codec: Some(StreamCodec::Hevc),
        ..DestinationProfile::default()
    });
    assert_eq!(
        unread
            .check(platform("youtube"), Protocol::Rtmps, "")
            .unwrap_err(),
        "YouTube takes H.264 only; HEVC goes to a custom server only."
    );
    unread.profile.codec = None;
    assert_eq!(
        unread.check(platform("youtube"), Protocol::Rtmps, ""),
        Ok((unread.profile, None))
    );
}

#[test]
fn the_summary_says_what_is_streamed_and_what_the_catalog_does_not_document() {
    let mut choices = loaded();
    let (_, resolved) = choices
        .check(platform("linkedin"), Protocol::Rtmps, "")
        .unwrap();
    let resolved = resolved.unwrap();
    assert_eq!(
        summary(&resolved, "PC", None),
        "Streams PC at 1920x1080, 30 fps, at most 6000 kbit/s in the program's codec, the routed \
         sound. LinkedIn takes at most 30 frames per second, so 30 are streamed."
    );
    // Without NVENC no canvas is drawn, and the line says so.
    let path = |whole| {
        Some(ProgramFacts {
            draws_canvases: whole,
            encodes_small: false,
            shares_encoder: whole,
        })
    };
    assert_eq!(
        summary(&resolved, "PC", path(false)),
        "Streams the primary display, at most 6000 kbit/s in the program's codec: the software \
         encoder of this computer does not draw the canvases."
    );
    assert_eq!(
        summary(&resolved, "PC", path(true)),
        summary(&resolved, "PC", None)
    );
    let small = path(true).map(|facts| ProgramFacts {
        encodes_small: true,
        ..facts
    });
    assert_eq!(
        summary(&resolved, "PC", small),
        "Streams PC made smaller by the software encoder of this computer (640x360 for a \
         1920x1080 canvas, 30 fps at most), at most 6000 kbit/s in the program's codec, the routed \
         sound."
    );
    choices.profile.canvas = CanvasChoice::Canvas(CanvasId::from_raw(2));
    choices.profile.codec = Some(StreamCodec::H264);
    choices.profile.frame_rate = Some(24);
    choices.profile.audio.channels = AudioChannels::Mono;
    let (_, resolved) = choices.check(&CUSTOM, Protocol::Rtmps, "3000").unwrap();
    assert_eq!(
        summary(&resolved.unwrap(), "Mobile", None),
        "Streams Mobile at 1080x1920, 24 fps, at most 3000 kbit/s in H.264, sound at 160 kbit/s \
         in mono."
    );
}

#[test]
fn sentences_start_with_a_capital_and_end_with_a_period() {
    assert_eq!(sentence("the canvas"), "The canvas.");
    assert_eq!(sentence("Done."), "Done.");
    assert_eq!(sentence(""), ".");
}
