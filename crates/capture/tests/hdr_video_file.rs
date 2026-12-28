//! HDR10 video files are read as 10-bit pictures and tone mapped to SDR
//! (TASK.md 4.8b, ADR-0303).
//!
//! The clips hold four bars of known Y'CbCr codes
//! (`tests/fixtures/hdr/README.md`). Each bar must come out as
//! `HdrConversion`, the reference the compositor's HDR passes are tested
//! against, says, within two codes. Read as 8-bit SDR, as they were before,
//! the reference white bar would be a mid gray and the bright one hardly
//! lighter.
//!
//! The HEVC, VP9 and AV1 decoders are Windows extensions: where one is
//! missing, its test checks that the refusal names the format and says it
//! skipped the rest.

#![cfg(windows)]

use std::path::Path;

use openrecord_application::ports::program::VideoFileReader;
use openrecord_capture::video_file::MediaFoundationVideoFiles;
use openrecord_media_core::hdr::{HdrConversion, HdrOptions};
use openrecord_media_core::{ColorSpace, PixelFormat, VideoFrame};

/// The Y'CbCr codes of the bars, left to right.
const BARS: [[u16; 3]; 4] = [
    [64, 512, 512],
    [573, 512, 512],
    [674, 512, 512],
    [400, 400, 450],
];

/// The centre pixel of bar `index`, as red, green and blue.
fn bar(frame: &VideoFrame, index: usize) -> [u8; 3] {
    let VideoFrame::Cpu {
        format,
        width,
        height,
        stride,
        data,
        ..
    } = frame
    else {
        panic!("a CPU frame");
    };
    assert_eq!((*format, *width, *height), (PixelFormat::Bgra8, 256, 64));
    let at = 32 * *stride as usize + (index * 64 + 32) * 4;
    assert_eq!(data[at + 3], 255, "opaque");
    [data[at + 2], data[at + 1], data[at]]
}

/// What a bar must look like with a PQ peak of `peak_nits`.
fn wanted([y, cb, cr]: [u16; 3], peak_nits: f64) -> [f64; 3] {
    let options = HdrOptions {
        pq_source_peak_nits: peak_nits,
        ..HdrOptions::default()
    };
    let conversion = HdrConversion::decode(ColorSpace::BT2020_HDR10, options).unwrap();
    let q = conversion.quantizer;
    conversion
        .decode_pixel([q.luma_value(y), q.chroma_value(cb), q.chroma_value(cr)])
        .map(|c| c * 255.0)
}

/// Read the clip `name`, encoded as `format`, and check its three pictures.
fn check(name: &str, format: &str, peak_nits: f64) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/hdr")
        .join(name);
    let mut stream = match MediaFoundationVideoFiles::new().open(&path) {
        Ok(stream) => stream,
        Err(why) => {
            assert_eq!(
                why,
                format!("This system has no decoder for this video's format ({format}).")
            );
            println!("skipped: {why}");
            return;
        }
    };
    let mut pictures = 0;
    while let Some(picture) = stream.next_picture().expect("a picture") {
        for (index, codes) in BARS.into_iter().enumerate() {
            let got = bar(&picture.frame, index);
            let want = wanted(codes, peak_nits);
            assert!(
                got.iter()
                    .zip(want)
                    .all(|(&got, want)| (f64::from(got) - want).abs() <= 2.0),
                "{name}, picture {pictures}, bar {index}: {got:?}, not {want:?}"
            );
        }
        pictures += 1;
    }
    assert_eq!(pictures, 3);
}

#[test]
fn an_hdr10_hevc_file_is_tone_mapped_from_the_peak_it_states() {
    // 600 cd/m² is the brightest pixel the file says it has: SDR white.
    assert!(wanted(BARS[2], 600.0).iter().all(|&c| c > 253.0));
    check("hdr10_hevc.mp4", "HEVC", 600.0);
}

#[test]
fn an_hdr10_vp9_file_without_light_levels_uses_the_common_peak() {
    check("hdr10_vp9.webm", "VP9", 1000.0);
}

#[test]
fn an_hdr10_av1_file_without_light_levels_uses_the_common_peak() {
    check("hdr10_av1.mp4", "AV1", 1000.0);
}
