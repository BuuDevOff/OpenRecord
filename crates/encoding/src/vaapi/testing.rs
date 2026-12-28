//! What the header tests share: ffmpeg reading a stream written here.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

/// Whether ffmpeg runs; prints `SKIPPED` for `test` otherwise.
pub fn ffmpeg_present(test: &str) -> bool {
    let present = Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok_and(|output| output.status.success());
    if !present {
        println!("SKIPPED {test}: ffmpeg is not on PATH");
    }
    present
}

struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn written(stream: &[u8]) -> TempFile {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let name = format!(
        "openrecord-vaapi-{}-{}.bin",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let path = std::env::temp_dir().join(name);
    std::fs::write(&path, stream).unwrap();
    TempFile(path)
}

/// The pictures of `stream` as ffmpeg decodes them, in I420, any error in
/// the stream failing the test.
pub fn decoded(format: &str, stream: &[u8]) -> Vec<u8> {
    let file = written(stream);
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-xerror", "-err_detect", "explode"])
        .args(["-f", format, "-i"])
        .arg(&file.0)
        .args(["-fps_mode", "passthrough", "-pix_fmt", "yuv420p"])
        .args(["-f", "rawvideo", "-"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && said.is_empty(), "ffmpeg: {said}");
    output.stdout
}

/// Every header field of `stream` as ffmpeg's `trace_headers` reads it, in
/// order: names and values.
pub fn traced(format: &str, stream: &[u8]) -> Vec<(String, i64)> {
    let file = written(stream);
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "info", "-f", format, "-i"])
        .arg(&file.0)
        .args(["-c", "copy", "-bsf:v", "trace_headers", "-f", "null", "-"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "ffmpeg: {said}");
    for word in ["out of range", "Invalid", "Failed", "invalid"] {
        assert!(!said.contains(word), "ffmpeg refuses a header: {said}");
    }
    said.lines()
        .filter_map(|line| {
            let (_, field) = line.split_once("] ")?;
            let (left, value) = field.rsplit_once(" = ")?;
            let mut words = left.split_whitespace();
            words.next()?.parse::<u32>().ok()?;
            Some((words.next()?.to_owned(), value.trim().parse().ok()?))
        })
        .collect()
}

/// The values the field `name` has in `fields`, in order.
pub fn values(fields: &[(String, i64)], name: &str) -> Vec<i64> {
    fields
        .iter()
        .filter(|(field, _)| field == name)
        .map(|&(_, value)| value)
        .collect()
}
