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
fn only_the_codecs_and_rates_the_platform_takes_are_offered() {
    let choices = loaded();
    assert_eq!(
        choices.codec_options(platform("twitch")),
        [None, Some(StreamCodec::H264)]
    );
    assert_eq!(
        choices.codec_options(&CUSTOM),
        [
            None,
            Some(StreamCodec::H264),
            Some(StreamCodec::Hevc),
            Some(StreamCodec::Av1)
        ]
    );
    // LinkedIn documents 30 fps at most.
    assert_eq!(
        choices.frame_rate_options(platform("linkedin")),
        [None, Some(24), Some(25), Some(30)]
    );
    assert_eq!(choices.frame_rate_options(&CUSTOM).len(), 7);
    // A saved choice the platform no longer takes stays offered, so its
    // refusal shows what was chosen.
    let mut saved = loaded();
    saved.profile.codec = Some(StreamCodec::Av1);
    saved.profile.frame_rate = Some(60);
    assert!(saved
        .codec_options(platform("twitch"))
        .contains(&Some(StreamCodec::Av1)));
    assert!(saved
        .frame_rate_options(platform("linkedin"))
        .contains(&Some(60)));
    assert_eq!(saved.audio_bitrate_options(), AUDIO_BITRATES_KBPS.to_vec());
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
    let (profile, resolved) = choices.check(platform("twitch"), "4500").unwrap();
    assert_eq!(profile.video_kbps, Some(4500));
    assert_eq!(resolved.unwrap().video_kbps, Some(4500));
    assert_eq!(choices.error, None);

    assert_eq!(
        choices.check(platform("twitch"), "7000").unwrap_err(),
        "Twitch takes at most 6000 kbit/s of video."
    );
    assert_eq!(
        choices.error.as_deref(),
        Some("Twitch takes at most 6000 kbit/s of video.")
    );
    assert_eq!(
        choices.check(platform("twitch"), "12").unwrap_err(),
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
        choices.check(platform("twitch"), "").unwrap_err(),
        "The canvas Mobile is turned off; turn it on in Settings > Video or pick another one."
    );

    // Before the canvases are read, the platform's rules still hold.
    let mut unread = StreamChoices::new(DestinationProfile {
        codec: Some(StreamCodec::Hevc),
        ..DestinationProfile::default()
    });
    assert_eq!(
        unread.check(platform("youtube"), "").unwrap_err(),
        "YouTube takes H.264 only; HEVC goes to a custom server only."
    );
    unread.profile.codec = None;
    assert_eq!(
        unread.check(platform("youtube"), ""),
        Ok((unread.profile, None))
    );
}

#[test]
fn the_summary_says_what_is_streamed_and_what_the_catalog_does_not_document() {
    let mut choices = loaded();
    let (_, resolved) = choices.check(platform("linkedin"), "").unwrap();
    let resolved = resolved.unwrap();
    assert_eq!(
        summary(&resolved, "PC"),
        "Streams PC at 1920x1080, 30 fps, 6000 kbit/s in the program's codec, audio 160 kbit/s \
         stereo. LinkedIn takes at most 30 frames per second, so 30 are streamed."
    );
    choices.profile.canvas = CanvasChoice::Canvas(CanvasId::from_raw(2));
    choices.profile.codec = Some(StreamCodec::H264);
    let (_, resolved) = choices.check(&CUSTOM, "3000").unwrap();
    assert_eq!(
        summary(&resolved.unwrap(), "Mobile"),
        "Streams Mobile at 1080x1920, 60 fps, 3000 kbit/s in H.264, audio 160 kbit/s stereo."
    );
}

#[test]
fn sentences_start_with_a_capital_and_end_with_a_period() {
    assert_eq!(sentence("the canvas"), "The canvas.");
    assert_eq!(sentence("Done."), "Done.");
    assert_eq!(sentence(""), ".");
}
