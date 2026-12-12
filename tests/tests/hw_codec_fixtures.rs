//! The committed NVENC clips (`tests/fixtures/nvenc`) are complete
//! fragmented MP4 files that a decoder other than Windows' own reads
//! (ADR-0018).
//!
//! `nvenc_clips_live::write_fixtures` wrote them on an RTX 3090 Ti: 10
//! frames of 256x144 at 30 FPS, H.264 High and HEVC Main, BT.709 limited
//! range. Media Foundation decoded them there. This test needs no GPU: it
//! scans the files on every platform, and ffprobe decodes every frame where
//! it is installed (required on the Linux CI runner).

#[allow(dead_code)]
mod common;

use std::path::{Path, PathBuf};

use openrecord_muxing::scan_fragmented_mp4;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/nvenc")
        .join(name)
}

fn check(name: &str, codec_name: &str) {
    let path = fixture(name);
    let bytes = std::fs::read(&path).unwrap_or_else(|error| panic!("{name}: {error}"));
    let scan = scan_fragmented_mp4(&bytes).expect("a fragmented MP4 file");
    assert_eq!(scan.readable_len, bytes.len() as u64, "{scan:?}");
    assert_eq!(scan.samples, 10, "{scan:?}");
    if let Some(report) = common::probe_video(&path) {
        common::assert_decoded_codec(&report, codec_name, (256, 144), 10, 10.0 / 30.0);
        common::assert_bt709_limited(&report);
    }
}

#[test]
fn the_h264_fixture_decodes() {
    check("h264_256x144_10f.mp4", "h264");
}

#[test]
fn the_hevc_fixture_decodes() {
    check("hevc_256x144_10f.mp4", "hevc");
}
