//! ffmpeg as a local RTMP receiver and ffprobe as the judge of what it
//! wrote (ADR-0023).
//!
//! The receiver tests need the `ffmpeg` binary itself, not only ffprobe,
//! so they have their own gate: with `OPENRECORD_REQUIRE_FFMPEG=1` (set
//! on the Linux CI job, which installs ffmpeg) a missing tool fails the
//! test; otherwise the test prints a SKIPPED line and passes. This file is
//! independent of the workspace `tests/` crate's ffprobe helper, and is
//! compiled only by `receiver_e2e.rs`.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The variable that makes the receiver tests mandatory.
pub const REQUIRE_FFMPEG: &str = "OPENRECORD_REQUIRE_FFMPEG";

/// Whether a value of [`REQUIRE_FFMPEG`] makes the tools mandatory.
pub fn is_required(value: Option<&str>) -> bool {
    value == Some("1")
}

fn required() -> bool {
    is_required(std::env::var(REQUIRE_FFMPEG).ok().as_deref())
}

/// Whether `ffmpeg` and `ffprobe` both run. When one does not, `test`
/// fails if the tools are required, and is reported as skipped
/// otherwise.
pub fn available(test: &str) -> bool {
    for tool in ["ffmpeg", "ffprobe"] {
        let run = Command::new(tool)
            .arg("-version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let problem = match run {
            Ok(status) if status.success() => continue,
            Ok(status) => format!("`{tool} -version` exited with {status}"),
            Err(error) => format!("{tool} could not run ({error})"),
        };
        assert!(
            !required(),
            "ffmpeg is required ({REQUIRE_FFMPEG}=1) but {problem}"
        );
        println!("SKIPPED {test}: {problem}; set {REQUIRE_FFMPEG}=1 to require it");
        return false;
    }
    true
}

/// `ffmpeg -listen 1` receiving one RTMP stream and copying it to a file.
/// Killed and reaped when dropped, so a failing test leaves no process.
#[derive(Debug)]
pub struct Receiver {
    child: Child,
    stderr: Option<JoinHandle<String>>,
}

impl Receiver {
    /// Listen on `url` (`rtmp://127.0.0.1:<port>/<app>/<stream name>`)
    /// and copy what arrives to `output`, which must not exist yet.
    pub fn listen(url: &str, output: &Path) -> Self {
        assert!(!output.exists(), "{} is left over", output.display());
        let mut child = Command::new("ffmpeg")
            .args(["-hide_banner", "-nostdin", "-y", "-loglevel", "warning"])
            // Input options: act as the server, and give up after 30 s
            // without a publisher (`timeout` is in seconds for RTMP).
            .args(["-listen", "1", "-timeout", "30", "-i", url])
            .args(["-c", "copy"])
            .arg(output)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("ffmpeg starts");
        let mut pipe = child.stderr.take().expect("stderr is piped");
        let stderr = std::thread::spawn(move || {
            let mut text = String::new();
            let _ = pipe.read_to_string(&mut text);
            text
        });
        Self {
            child,
            stderr: Some(stderr),
        }
    }

    /// Fail with ffmpeg's own words if it has already exited, for
    /// example because it refused an option.
    pub fn assert_running(&mut self) {
        if let Some(status) = self.child.try_wait().expect("ffmpeg status") {
            panic!(
                "ffmpeg exited early with {status}:\n{}",
                self.collect_stderr()
            );
        }
    }

    /// Wait for ffmpeg to exit and return its status and stderr; after
    /// `timeout`, kill it and fail with what it printed.
    pub fn wait(mut self, timeout: Duration) -> (ExitStatus, String) {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = self.child.try_wait().expect("ffmpeg status") {
                return (status, self.collect_stderr());
            }
            if Instant::now() >= deadline {
                let _ = self.child.kill();
                let _ = self.child.wait();
                panic!(
                    "ffmpeg did not exit within {timeout:?}:\n{}",
                    self.collect_stderr()
                );
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn collect_stderr(&mut self) -> String {
        self.stderr
            .take()
            .map_or_default(|reader| reader.join().unwrap_or_default())
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
        // The pipe closed with the process, so the reader ends.
        let _ = self.collect_stderr();
    }
}

/// What ffprobe reported about a file.
#[derive(Debug)]
pub struct Probe {
    pub report: serde_json::Value,
    /// ffprobe's errors; decoding problems land here.
    pub stderr: String,
}

/// Decode every frame of every stream of `path` and report codec, size,
/// sample format and frame counts.
pub fn probe(path: &Path) -> Probe {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-count_frames", "-show_entries"])
        .arg(
            "stream=codec_type,codec_name,width,height,pix_fmt,nb_read_frames,\
             sample_rate,channels:format=duration",
        )
        .args(["-of", "json"])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .expect("ffprobe runs");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "ffprobe failed with {}: {stderr}",
        output.status
    );
    let report = serde_json::from_slice(&output.stdout).expect("ffprobe prints JSON");
    Probe { report, stderr }
}

/// The only stream of `codec_type` ("video" or "audio").
pub fn stream<'a>(report: &'a serde_json::Value, codec_type: &str) -> &'a serde_json::Value {
    let streams: Vec<&serde_json::Value> = report["streams"]
        .as_array()
        .expect("a streams array")
        .iter()
        .filter(|stream| stream["codec_type"] == codec_type)
        .collect();
    assert_eq!(streams.len(), 1, "one {codec_type} stream in {report}");
    streams[0]
}

/// A field ffprobe prints either as a JSON number or as a numeric string.
pub fn number(value: &serde_json::Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_value_1_makes_ffmpeg_mandatory() {
        assert!(is_required(Some("1")));
        for value in [None, Some("0"), Some(""), Some("true"), Some("yes")] {
            assert!(!is_required(value), "{value:?}");
        }
    }

    #[test]
    fn numbers_are_read_from_numbers_and_numeric_strings() {
        let report = serde_json::json!({"a": 60, "b": "48000", "c": "2.005000", "d": "N/A"});
        assert_eq!(number(&report["a"]), Some(60.0));
        assert_eq!(number(&report["b"]), Some(48_000.0));
        assert_eq!(number(&report["c"]), Some(2.005));
        assert_eq!(number(&report["d"]), None);
        assert_eq!(number(&report["missing"]), None);
    }

    #[test]
    fn streams_are_selected_by_type() {
        let report = serde_json::json!({"streams": [
            {"codec_type": "audio", "codec_name": "aac"},
            {"codec_type": "video", "codec_name": "h264"},
        ]});
        assert_eq!(stream(&report, "video")["codec_name"], "h264");
        assert_eq!(stream(&report, "audio")["codec_name"], "aac");
    }
}
