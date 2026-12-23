//! Matroska and WebM recordings written on the program pipeline by the
//! app's launcher ([`ProgramRecorder`]) and its stamped muxer, read by
//! ffprobe and decoded by ffmpeg (TASK.md 7.5j, 7.8b): the codec, every
//! picture the recording reports, a duration within the time recorded,
//! the file's creation time, and a decode of every frame without an
//! error. Skipped when ffprobe or ffmpeg is not on `PATH`, unless
//! `OPENRECORD_REQUIRE_FFPROBE=1`.

use std::process::Command;
use std::time::SystemTime;

use super::*;
use crate::recording::stamp::stamped_muxer;

/// Whether ffprobe and ffmpeg both run; a failure when they must.
fn tools_present() -> bool {
    let runs = |tool: &str| {
        Command::new(tool)
            .arg("-version")
            .output()
            .is_ok_and(|output| output.status.success())
    };
    let present = runs("ffprobe") && runs("ffmpeg");
    let required = std::env::var("OPENRECORD_REQUIRE_FFPROBE").is_ok_and(|value| value == "1");
    assert!(present || !required, "ffprobe and ffmpeg are required");
    present
}

/// ffprobe's `entries` of `path`, one value per line.
fn probe(path: &Path, entries: &str) -> Vec<String> {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-count_packets", "-show_entries", entries])
        .args(["-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(path)
        .output()
        .expect("ffprobe runs");
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "ffprobe: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| line.trim().to_owned())
        .collect()
}

/// The days since 1970-01-01 of the date in `stamp`, an ISO 8601 time
/// such as `2026-12-22T09:00:00.000000Z`.
fn days_of(stamp: &str) -> i64 {
    let date: Vec<i64> = stamp
        .get(..10)
        .expect("a date first")
        .split('-')
        .map(|part| part.parse().expect("a number"))
        .collect();
    let (year, month, day) = (date[0], date[1], date[2]);
    // Days from civil (Howard Hinnant's algorithm).
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_cycle - 719_468
}

#[test]
fn matroska_and_webm_recordings_on_the_program_play_in_ffprobe_and_ffmpeg() {
    if !tools_present() {
        println!("SKIPPED: ffprobe or ffmpeg is not on PATH");
        return;
    }
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let rig = rig_with(TestProgram::new(&clock), Arc::new(stamped_muxer()));
    for container in [RecordingContainer::Matroska, RecordingContainer::WebM] {
        let scratch = Scratch::new(&format!("ffprobe-{container:?}"));
        let path = scratch.0.join(format!("clip.{}", container.extension()));
        let today = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("after 1970")
            .as_secs()
            / 86_400;
        let run = rig
            .recorder
            .launch_in(&path, container)
            .expect("the recording starts on the program");
        wait_for_a_picture(&path);
        std::thread::sleep(Duration::from_millis(1_200));
        let file = run.stop().expect("the recording stops");
        assert!(file.complete, "{container}: {file:?}");
        assert!(file.frames > 0, "{container}: no frame");

        // The picture alone, AV1, every frame the recording reports.
        let stream = probe(&path, "stream=codec_name,width,height,nb_read_packets");
        assert_eq!(
            stream,
            [
                "av1".to_owned(),
                SIZE.0.to_string(),
                SIZE.1.to_string(),
                file.frames.to_string()
            ],
            "{container}"
        );
        // The file lasts no longer than the time recorded, and at least
        // its frames at 30 fps but one.
        let format = probe(
            &path,
            "format=format_name,duration:format_tags=creation_time",
        );
        assert_eq!(format[0], "matroska,webm", "{container}");
        // The document type tells the two apart.
        let data = std::fs::read(&path).expect("the recording reads");
        assert_eq!(frames_read_back(&data, container), file.frames);
        let duration: f64 = format[1].parse().expect("a duration");
        let shortest =
            f64::from(u32::try_from(file.frames.saturating_sub(1)).expect("a short recording"))
                / 30.0;
        assert!(
            duration >= shortest - 0.05 && duration <= file.recorded.as_secs_f64() + 0.1,
            "{container}: {duration} s in the file, {} frames, {:?} recorded",
            file.frames,
            file.recorded
        );
        // Stamped with the day it was opened (ADR-0227); a recording
        // across midnight may be stamped the day before the check.
        let created = format.get(2).expect("a creation time");
        let day = days_of(created);
        let today = i64::try_from(today).expect("a day number");
        assert!(
            day == today || day == today - 1 || day == today + 1,
            "{container}: created {created}"
        );

        // Every frame decodes without an error.
        let decoded = Command::new("ffmpeg")
            .args(["-v", "error", "-xerror", "-i"])
            .arg(&path)
            .args(["-map", "0", "-f", "null", "-"])
            .output()
            .expect("ffmpeg runs");
        let errors = String::from_utf8_lossy(&decoded.stderr);
        assert!(
            decoded.status.success() && errors.trim().is_empty(),
            "{container}: {errors}"
        );
        println!(
            "{container}: {} frames, {duration} s, created {created}",
            file.frames
        );
    }
}
