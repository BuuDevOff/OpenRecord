//! ffmpeg as a local RTMP receiver and ffprobe as the judge of what it
//! wrote (ADR-0023).
//!
//! The receiver tests need the `ffmpeg` binary itself, not only ffprobe,
//! so they have their own gate, `OPENRECORD_REQUIRE_FFMPEG` ([`Gate`]):
//!
//! - `1` (the Linux CI job, which installs ffmpeg): a missing tool fails
//!   the test.
//! - `0` (the other CI jobs): the test prints a SKIPPED line and passes
//!   without looking for the tools, so it runs on Linux CI only even when
//!   a runner image happens to ship ffmpeg.
//! - Unset or any other value (a developer machine): the test runs when
//!   both tools are installed, and is skipped otherwise.
//!
//! This file is independent of the workspace `tests/` crate's ffprobe
//! helper, and is compiled only by `receiver_e2e.rs`.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The variable that selects the [`Gate`].
pub const REQUIRE_FFMPEG: &str = "OPENRECORD_REQUIRE_FFMPEG";

/// What the receiver tests do about ffmpeg and ffprobe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// `1`: run, and fail when a tool cannot run.
    Required,
    /// `0`: skip without looking for the tools.
    Disabled,
    /// Unset or another value: run when both tools are installed.
    IfInstalled,
}

/// The gate a value of [`REQUIRE_FFMPEG`] selects.
pub fn gate(value: Option<&str>) -> Gate {
    match value {
        Some("1") => Gate::Required,
        Some("0") => Gate::Disabled,
        _ => Gate::IfInstalled,
    }
}

/// Whether `ffmpeg` and `ffprobe` both run and the gate lets `test` use
/// them. When the gate is [`Gate::Disabled`], or a tool does not run and
/// the gate is not [`Gate::Required`], `test` is reported as skipped; a
/// missing tool fails a required test.
pub fn available(test: &str) -> bool {
    let gate = gate(std::env::var(REQUIRE_FFMPEG).ok().as_deref());
    if gate == Gate::Disabled {
        println!("SKIPPED {test}: {REQUIRE_FFMPEG}=0");
        return false;
    }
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
            gate != Gate::Required,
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
    /// and copy what arrives to `output`, which must not exist yet:
    /// ffmpeg's default choice, one video and one audio stream.
    pub fn listen(url: &str, output: &Path) -> Self {
        Self::spawn(url, output, &[])
    }

    /// [`Self::listen`], copying every stream that arrives, each audio
    /// track of a multitrack stream included (ADR-0181).
    pub fn listen_every_stream(url: &str, output: &Path) -> Self {
        Self::spawn(url, output, &["-map", "0"])
    }

    fn spawn(url: &str, output: &Path, output_options: &[&str]) -> Self {
        // Act as the server, and give up after 30 s without a publisher
        // (`timeout` is in seconds for RTMP).
        let input = ["-listen", "1", "-timeout", "30", "-i", url];
        Self::spawn_input(&input, output, output_options)
    }

    /// Copy what `input`, ffmpeg's options up to its `-i`, receives.
    pub fn spawn_input(input: &[&str], output: &Path, output_options: &[&str]) -> Self {
        assert!(!output.exists(), "{} is left over", output.display());
        let mut child = Command::new("ffmpeg")
            .args(["-hide_banner", "-nostdin", "-y", "-loglevel", "warning"])
            .args(input)
            .args(output_options)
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

/// The `(major, minor)` version `ffmpeg -version` prints on its first
/// line ("ffmpeg version 7.1.1-..." or "ffmpeg version n7.1"), or `None`
/// for a build without a release number.
pub fn version() -> Option<(u32, u32)> {
    let output = Command::new("ffmpeg")
        .arg("-version")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    parse_version(&String::from_utf8_lossy(&output.stdout))
}

fn parse_version(text: &str) -> Option<(u32, u32)> {
    let word = text.lines().next()?.split_whitespace().nth(2)?;
    let mut numbers = word
        .trim_start_matches('n')
        .split(|c: char| !c.is_ascii_digit())
        .map(str::parse::<u32>);
    let major = numbers.next()?.ok()?;
    let minor = numbers.next().and_then(Result::ok).unwrap_or(0);
    Some((major, minor))
}

/// Every stream of `codec_type` ("video" or "audio"), in file order.
pub fn streams<'a>(report: &'a serde_json::Value, codec_type: &str) -> Vec<&'a serde_json::Value> {
    report["streams"]
        .as_array()
        .expect("a streams array")
        .iter()
        .filter(|stream| stream["codec_type"] == codec_type)
        .collect()
}

/// The only stream of `codec_type` ("video" or "audio").
pub fn stream<'a>(report: &'a serde_json::Value, codec_type: &str) -> &'a serde_json::Value {
    let streams = streams(report, codec_type);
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
    fn one_requires_zero_disables_and_anything_else_runs_if_installed() {
        assert_eq!(gate(Some("1")), Gate::Required);
        assert_eq!(gate(Some("0")), Gate::Disabled);
        for value in [None, Some(""), Some("true"), Some("yes"), Some("01")] {
            assert_eq!(gate(value), Gate::IfInstalled, "{value:?}");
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
    fn versions_are_read_from_the_first_line() {
        let read = |line: &str| parse_version(&format!("{line}\nbuilt with gcc"));
        assert_eq!(
            read("ffmpeg version 9.1-full_build-www.gyan.dev Copyright"),
            Some((9, 1))
        );
        assert_eq!(
            read("ffmpeg version 6.1.1-3ubuntu5 Copyright"),
            Some((6, 1))
        );
        assert_eq!(read("ffmpeg version n7.1 Copyright"), Some((7, 1)));
        assert_eq!(read("ffmpeg version 8 Copyright"), Some((8, 0)));
        assert_eq!(read("ffmpeg version N-118000-gabcdef Copyright"), None);
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn streams_are_selected_by_type() {
        let report = serde_json::json!({"streams": [
            {"codec_type": "audio", "codec_name": "aac"},
            {"codec_type": "video", "codec_name": "h264"},
        ]});
        assert_eq!(stream(&report, "video")["codec_name"], "h264");
        assert_eq!(stream(&report, "audio")["codec_name"], "aac");
        assert_eq!(streams(&report, "audio").len(), 1);
        assert_eq!(streams(&report, "data").len(), 0);
    }
}
