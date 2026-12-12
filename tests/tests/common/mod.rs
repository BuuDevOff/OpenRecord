//! Helpers shared by the integration tests.

use std::path::Path;
use std::process::Command;

/// Whether the decode check must run (set to `1` on the Linux CI runner,
/// which installs ffmpeg).
fn ffprobe_required() -> bool {
    std::env::var("OPENRECORD_REQUIRE_FFPROBE").is_ok_and(|value| value == "1")
}

/// Ask ffprobe to decode every frame of the first video stream of `path`
/// and return its JSON report, or `None` when ffprobe is not installed and
/// not required (the skip is printed).
pub fn probe_video(path: &Path) -> Option<serde_json::Value> {
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-count_frames",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=codec_name,width,height,nb_read_frames,r_frame_rate,\
             color_space,color_primaries,color_transfer,color_range:format=duration",
            "-of",
            "json",
        ])
        .arg(path)
        .output();
    let output = match probe {
        Ok(output) => output,
        Err(error) => {
            assert!(
                !ffprobe_required(),
                "ffprobe is required but could not run: {error}"
            );
            println!("SKIPPED decode check: ffprobe is not installed ({error})");
            return None;
        }
    };
    assert!(
        output.status.success(),
        "ffprobe failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = serde_json::from_slice(&output.stdout).expect("ffprobe json");
    println!("ffprobe: {report}");
    Some(report)
}

/// Check an ffprobe report against the expected AV1 stream.
pub fn assert_decoded(
    report: &serde_json::Value,
    size: (u32, u32),
    frames: u32,
    duration_seconds: f64,
) {
    assert_decoded_codec(report, "av1", size, frames, duration_seconds);
}

/// Check an ffprobe report against the expected stream of `codec_name`
/// (ffprobe's name: `av1`, `h264`, `hevc`).
pub fn assert_decoded_codec(
    report: &serde_json::Value,
    codec_name: &str,
    (width, height): (u32, u32),
    frames: u32,
    duration_seconds: f64,
) {
    let stream = &report["streams"][0];
    assert_eq!(stream["codec_name"], codec_name);
    assert_eq!(stream["width"], width);
    assert_eq!(stream["height"], height);
    assert_eq!(stream["r_frame_rate"], "30/1");
    assert_eq!(
        stream["nb_read_frames"],
        frames.to_string(),
        "every frame decodes"
    );
    let duration: f64 = report["format"]["duration"]
        .as_str()
        .and_then(|value| value.parse().ok())
        .expect("format duration");
    assert!(
        (duration - duration_seconds).abs() < 0.05,
        "duration {duration}"
    );
}

/// Check that the stream is signalled as BT.709, limited range.
pub fn assert_bt709_limited(report: &serde_json::Value) {
    let stream = &report["streams"][0];
    assert_eq!(stream["color_space"], "bt709");
    assert_eq!(stream["color_primaries"], "bt709");
    assert_eq!(stream["color_transfer"], "bt709");
    assert_eq!(stream["color_range"], "tv");
}
