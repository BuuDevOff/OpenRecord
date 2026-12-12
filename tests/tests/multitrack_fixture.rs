//! The committed six-track fixture (`tests/fixtures/audio/
//! six_track_av1_aac.mp4`, written by `six_track_mf_local.rs` from
//! synthetic tones and synthetic video): read back with the test demuxer
//! everywhere, and decoded with ffprobe and ffmpeg where they are
//! installed. `OPENRECORD_REQUIRE_FFPROBE=1` (set on the Linux CI runner)
//! makes the decode check mandatory.

use std::path::PathBuf;
use std::process::Command;

use openrecord_tests::fmp4;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("audio")
        .join("six_track_av1_aac.mp4")
}

fn ffprobe_required() -> bool {
    std::env::var("OPENRECORD_REQUIRE_FFPROBE").is_ok_and(|value| value == "1")
}

#[test]
fn the_fixture_holds_a_video_track_and_six_aac_tracks() {
    let file = std::fs::read(fixture()).expect("the committed fixture");
    assert!(file.len() < 16 * 1024, "{} bytes", file.len());
    let movie = fmp4::read(&file).unwrap();
    print!("{}", fmp4::describe(&movie));
    assert_eq!(movie.tracks.len(), 7);
    assert_eq!(&movie.tracks[0].handler, b"vide");
    assert_eq!(&movie.tracks[0].entry, b"av01");
    let audio: Vec<_> = movie.audio().collect();
    assert_eq!(audio.len(), 6);
    for (index, track) in audio.iter().enumerate() {
        assert_eq!(track.name, format!("Track {}", index + 1));
        assert_eq!(&track.entry, b"mp4a");
        assert_eq!(
            (track.timescale, track.sample_rate, track.channels),
            (48_000, 48_000, 1)
        );
        // AAC-LC, 48 kHz, mono.
        assert_eq!(track.codec_config, [0x11, 0x88]);
        assert!(!track.samples.is_empty());
        let priming = track.edit_media_time.unwrap_or(0);
        assert_eq!(
            i64::try_from(track.samples[0].decode_time).unwrap() - priming,
            0,
            "audio starts with the video"
        );
    }
}

#[test]
fn ffprobe_finds_and_decodes_six_audio_streams() {
    let path = fixture();
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-count_frames",
            "-show_entries",
            "stream=index,codec_type,codec_name,sample_rate,channels,nb_read_frames,\
             start_time:stream_disposition=default:stream_tags=language,handler_name",
            "-of",
            "json",
        ])
        .arg(&path)
        .output();
    let output = match probe {
        Ok(output) => output,
        Err(error) => {
            assert!(
                !ffprobe_required(),
                "ffprobe is required but could not run: {error}"
            );
            println!("SKIPPED decode check: ffprobe is not installed ({error})");
            return;
        }
    };
    assert!(
        output.status.success(),
        "ffprobe failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    println!("ffprobe: {report}");
    let streams = report["streams"].as_array().expect("streams");
    assert_eq!(streams.len(), 7);
    assert_eq!(streams[0]["codec_type"], "video");
    assert_eq!(streams[0]["codec_name"], "av1");
    let audio: Vec<_> = streams
        .iter()
        .filter(|stream| stream["codec_type"] == "audio")
        .collect();
    assert_eq!(audio.len(), 6, "six audio streams");
    for stream in &audio {
        assert_eq!(stream["codec_name"], "aac");
        assert_eq!(stream["sample_rate"], "48000");
        assert_eq!(stream["channels"], 1);
        let frames: u64 = stream["nb_read_frames"]
            .as_str()
            .and_then(|value| value.parse().ok())
            .expect("frame count");
        assert!(frames > 0, "every audio stream decodes");
        // Reported, not asserted: how ffprobe reads the disposition,
        // names and start times.
        println!(
            "stream {}: default {}, language {}, handler {}, start {}",
            stream["index"],
            stream["disposition"]["default"],
            stream["tags"]["language"],
            stream["tags"]["handler_name"],
            stream["start_time"]
        );
    }

    let decode = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&path)
        .args(["-map", "0:a", "-f", "null", "-"])
        .output();
    match decode {
        Ok(output) => {
            let messages = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "ffmpeg decode failed: {messages}");
            if !messages.is_empty() {
                println!("ffmpeg reported: {messages}");
            }
        }
        Err(error) => {
            assert!(!ffprobe_required(), "ffmpeg could not run: {error}");
            println!("SKIPPED ffmpeg decode: {error}");
        }
    }
}
