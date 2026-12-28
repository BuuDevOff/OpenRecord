//! Decoding through VA-API, on a graphics card.
//!
//! An AMD driver reached through Direct3D 12 (WSL) gets the weights of
//! `matrix` wrong, and so it does for ffmpeg.

use super::super::tests::cards;
use super::*;

#[test]
#[ignore = "needs a graphics card that decodes H.264 through VA-API"]
fn h264_is_decoded_as_ffmpeg_does_live() {
    cards::h264_is_decoded_as_ffmpeg_does(open);
}

#[test]
#[ignore = "needs a graphics card that decodes HEVC through VA-API"]
fn hevc_is_decoded_as_ffmpeg_does_live() {
    cards::hevc_is_decoded_as_ffmpeg_does(open);
}

/// Through what opens files, which takes the first decoder there is.
#[test]
#[ignore = "needs a graphics card that decodes H.264 and HEVC through VA-API"]
fn a_seek_gives_the_same_pictures_live() {
    cards::a_seek_gives_the_same_pictures();
}

/// Damaged pictures are left out, or shown damaged: the app goes on.
#[test]
#[ignore = "needs a graphics card that decodes H.264 and HEVC through VA-API"]
fn damaged_pictures_are_survived_live() {
    cards::damaged_pictures_are_survived();
}

#[test]
fn without_a_card_the_sentence_names_the_format() {
    let mut track = Track::new(Codec::H264);
    // A size no card decodes.
    track.setup = vec![1, 100, 0, 31, 0xFF, 0xE1, 0, 0, 0];
    if let Err(reason) = open(&track) {
        assert_eq!(
            reason,
            "This computer has no decoder for this video's format (H.264)."
        );
    }
}
