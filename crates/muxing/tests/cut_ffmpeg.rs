//! A part cut out of real files, H.264 with B-frames and AAC from FFmpeg, in
//! every container: FFmpeg decodes it without a complaint, and its pictures
//! are those of the source from the keyframe on. Skipped where there is no
//! `ffmpeg`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::remux::Remuxer;
use openrecord_muxing::FileRemuxer;

fn ffmpeg(arguments: &[&str], files: &[&Path]) -> Option<(String, String)> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-y", "-v", "error"])
        .args(
            files
                .iter()
                .take(1)
                .flat_map(|input| [Path::new("-i"), input]),
        )
        .args(arguments)
        .args(files.iter().skip(1))
        .output()
        .ok()?;
    let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    Some((said(&output.stdout), said(&output.stderr)))
}

/// The hash of each decoded picture, in the order shown.
fn pictures(file: &Path) -> Vec<String> {
    let (hashes, complaints) =
        ffmpeg(&["-map", "0:v", "-f", "framemd5", "-"], &[file]).expect("ffmpeg ran before");
    assert_eq!(complaints, "", "{}", file.display());
    hashes
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.rsplit(',').next())
        .map(|hash| hash.trim().to_owned())
        .collect()
}

/// How many samples of sound are heard.
fn sound(file: &Path) -> usize {
    let raw = file.with_extension("s16");
    let (_, complaints) =
        ffmpeg(&["-map", "0:a", "-ac", "1", "-f", "s16le"], &[file, &raw]).expect("ffmpeg");
    assert_eq!(complaints, "", "{}", file.display());
    let len = std::fs::metadata(&raw).unwrap().len();
    usize::try_from(len / 2).unwrap()
}

#[test]
fn a_part_of_a_real_file_decodes_as_that_part() {
    let dir = std::env::temp_dir().join(format!("openrecord-cut-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let made = |name: &str, more: &[&str]| -> Option<PathBuf> {
        let path = dir.join(name);
        let mut arguments = vec!["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=6"];
        arguments.extend(["-f", "lavfi", "-i", "sine=440:r=48000:d=6"]);
        arguments.extend(["-c:v", "libx264", "-g", "60", "-bf", "3", "-c:a", "aac"]);
        arguments.extend(more);
        arguments.push(path.to_str()?);
        let (_, complaints) = ffmpeg(&arguments, &[])?;
        path.exists().then_some(path).or_else(|| {
            println!("{complaints}");
            None
        })
    };
    let fragments = "frag_keyframe+empty_moov+default_base_moof+delay_moov";
    let files = [
        made("classic.mp4", &[]),
        made("quicktime.mov", &[]),
        made("fragmented.mp4", &["-movflags", fragments]),
        made("matroska.mkv", &[]),
    ];
    let (_keep, cancel) = cancellation_pair();
    for file in files {
        let Some(file) = file else {
            println!("SKIPPED: no ffmpeg with libx264 on the PATH");
            continue;
        };
        let whole = pictures(&file);
        assert_eq!(whole.len(), 180, "{}", file.display());
        // From 3.1 s to 5 s: the keyframe before is at 2 s.
        let (start, end) = (Duration::from_millis(3_100), Duration::from_secs(5));
        let plan = FileRemuxer.plan_cut(&file, start, end).unwrap();
        let near = |time: Duration, seconds: f64| (time.as_secs_f64() - seconds).abs() < 0.002;
        assert!(near(plan.start, 2.0), "{plan:?}");
        assert!((5.0..5.11).contains(&plan.end.as_secs_f64()), "{plan:?}");
        let part = FileRemuxer.cut(&plan, &cancel).unwrap().output;
        let shown = pictures(&part);
        assert!((90..=93).contains(&shown.len()), "{} pictures", shown.len());
        assert_eq!(shown[..90], whole[60..150], "{}", file.display());
        let heard = sound(&part);
        let expected = shown.len() * 1_600;
        assert!(
            heard.abs_diff(expected) <= 1_024 + 48,
            "{}: {heard} samples for {expected}",
            file.display()
        );
        println!(
            "{}: {} pictures, {heard} samples",
            file.display(),
            shown.len()
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
