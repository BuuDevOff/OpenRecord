//! Performance reports over HTTPS (ADR-0368), sent the way the fault
//! reports are: one request, no cookie, no identifier of the user or of
//! the computer, no redirect followed.

use std::fmt;
use std::time::Duration;

use openrecord_application::ports::encoding::VideoCodec;
use openrecord_application::ports::fault_reports::NotReceived;
use openrecord_application::ports::performance_reports::{
    Gauge, PerformanceReport, PerformanceReports, Timing,
};
use openrecord_application::ports::system_capabilities::OsVersion;
use serde_json::{json, Map, Value};
use ureq::Agent;

use crate::fault_reports::{post, system_name};
use crate::oauth::https_agent;

/// The most characters of a part's name, as the server counts.
const MOST_NAME: usize = 80;
/// What a part's name may hold besides letters and digits.
const NAME_SIGNS: &str = " ()@.,+/_-";
const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// [`PerformanceReports`] sent to one address.
pub struct HttpsPerformanceReports {
    agent: Agent,
    address: String,
    version: &'static str,
    os: &'static str,
}

impl fmt::Debug for HttpsPerformanceReports {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpsPerformanceReports")
            .finish_non_exhaustive()
    }
}

impl HttpsPerformanceReports {
    /// Reports of Open Record `version` to `address`, an `https` address,
    /// from a computer that runs `os`. Connects to nothing.
    #[must_use]
    pub fn new(address: &str, version: &'static str, os: Option<OsVersion>) -> Self {
        Self::at(address, version, os, true)
    }

    fn at(address: &str, version: &'static str, os: Option<OsVersion>, https_only: bool) -> Self {
        Self {
            agent: https_agent(https_only),
            address: address.to_owned(),
            version,
            os: system_name(os),
        }
    }

    fn body(&self, report: &PerformanceReport) -> Value {
        let machine = &report.machine;
        let video = &report.video;
        let mut body = json!({
            "event": "performance",
            "version": self.version,
            "os": self.os,
            "encoder": match video.backend.as_str() {
                "hardware.nvenc" => "nvenc",
                "hardware.media-foundation" => "windows-hardware",
                "software.media-foundation" => "windows-software",
                "software.rav1e" => "rav1e",
                _ => "other",
            },
            "codec": match video.codec {
                VideoCodec::H264 => "h264",
                VideoCodec::Hevc => "hevc",
                VideoCodec::Av1 => "av1",
                VideoCodec::Vp8 => "vp8",
                VideoCodec::Vp9 => "vp9",
            },
            "width": video.width,
            "height": video.height,
            "fps": tenths(f64::from(video.frame_rate.num) / f64::from(video.frame_rate.den.max(1))),
            "encodes": report.encodes,
            "destinations": report.destinations,
            "record": report.recording,
            "stream": report.streaming,
            "seconds": report.lasted.as_secs(),
            "samples": report.samples,
            "lost": {
                "capture": report.drops.capture,
                "canvas": report.drops.canvas,
                "encoder": report.drops.encoder,
                "network": report.drops.network,
            },
            "audio_gaps": report.audio_gaps,
            "gauges": report.gauges.iter().map(|(gauge, spread)| {
                let figures = [spread.average, spread.p95, spread.peak].map(tenths);
                (gauge_name(*gauge).to_owned(), json!(figures))
            }).collect::<Map<_, _>>(),
            "timings": report.timings.iter().map(|(timing, found)| {
                let figures = [found.p50, found.p95, found.p99].map(|at| at.map(millis));
                (timing_name(*timing).to_owned(), json!(figures))
            }).collect::<Map<_, _>>(),
        });
        // What was not found is left out, never guessed.
        let mut tell = |name: &str, value: Option<Value>| {
            if let (Some(value), Some(body)) = (value, body.as_object_mut()) {
                body.insert(name.to_owned(), value);
            }
        };
        tell("bitrate", video.bitrate_kbps.map(Value::from));
        tell("frames", report.frames.map(Value::from));
        tell("cpu", machine.cpu.as_deref().and_then(part_name));
        tell("threads", machine.threads.map(Value::from));
        tell("memory", machine.memory_bytes.and_then(gibibytes));
        tell("gpu", machine.gpu.as_deref().and_then(part_name));
        tell("gpus", machine.gpus.map(Value::from));
        tell("gpu_memory", machine.gpu_memory_bytes.and_then(gibibytes));
        tell("driver", machine.driver.as_deref().map(Value::from));
        body
    }
}

impl PerformanceReports for HttpsPerformanceReports {
    fn send(&self, report: &PerformanceReport) -> Result<(), NotReceived> {
        post(&self.agent, &self.address, &self.body(report))
    }
}

fn gauge_name(gauge: Gauge) -> &'static str {
    match gauge {
        Gauge::Cpu => "cpu",
        Gauge::SystemCpu => "system_cpu",
        Gauge::Memory => "memory",
        Gauge::Resident => "resident",
        Gauge::Gpu => "gpu",
        Gauge::SystemGpu => "system_gpu",
        Gauge::GpuThreeD => "gpu_3d",
        Gauge::GpuCopy => "gpu_copy",
        Gauge::GpuEncode => "gpu_encode",
        Gauge::GpuDecode => "gpu_decode",
        Gauge::VideoMemory => "video_memory",
        Gauge::Upload => "upload",
    }
}

fn timing_name(timing: Timing) -> &'static str {
    match timing {
        Timing::Compose => "compose",
        Timing::CaptureToOutput => "capture_to_output",
        Timing::Encode => "encode",
    }
}

fn tenths(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn millis(time: Duration) -> f64 {
    (time.as_secs_f64() * 100_000.0).round() / 100.0
}

/// Whole gibibytes: enough for a benchmark, and less telling of one
/// computer than the exact number of bytes. `None` under one half.
fn gibibytes(bytes: u64) -> Option<Value> {
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    #[allow(clippy::cast_sign_loss)]
    let whole = (bytes as f64 / GIB).round() as u64;
    (whole > 0).then(|| whole.into())
}

/// A part's name with only what the server takes.
fn part_name(name: &str) -> Option<Value> {
    let kept: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || NAME_SIGNS.contains(c) {
                c
            } else {
                ' '
            }
        })
        .collect();
    let words = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let start = words.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
    let cut = start[..start.len().min(MOST_NAME)].trim_end();
    (cut.len() > 1).then(|| cut.into())
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::encoding::BackendId;
    use openrecord_application::ports::performance_reports::{
        EncodedVideo, Machine, Percentiles, Spread,
    };
    use openrecord_application::ports::resources::FrameDrops;
    use openrecord_media_core::FrameRate;

    use super::*;
    use crate::test_server::{Reply, TestServer};

    fn report() -> PerformanceReport {
        PerformanceReport {
            machine: Machine {
                cpu: Some("Intel(R) Core(TM) i9-14900K".into()),
                threads: Some(32),
                memory_bytes: Some(68_400_000_000),
                gpu: Some("NVIDIA GeForce RTX 3090 Ti".into()),
                gpu_memory_bytes: Some(25_500_000_000),
                driver: Some("32.0.15.6094".into()),
                gpus: Some(1),
            },
            video: EncodedVideo {
                backend: BackendId::new("hardware.nvenc"),
                codec: VideoCodec::H264,
                width: 1920,
                height: 1080,
                frame_rate: FrameRate {
                    num: 60_000,
                    den: 1001,
                },
                bitrate_kbps: Some(6000),
            },
            encodes: 1,
            recording: true,
            streaming: false,
            destinations: 0,
            lasted: Duration::from_millis(60_900),
            samples: 12,
            gauges: vec![(
                Gauge::Cpu,
                Spread {
                    average: 1.234,
                    p95: 2.0,
                    peak: 2.55,
                },
            )],
            timings: vec![(
                Timing::Encode,
                Percentiles {
                    p50: Some(Duration::from_micros(4000)),
                    p95: Some(Duration::from_micros(6250)),
                    p99: None,
                },
            )],
            frames: Some(3600),
            drops: FrameDrops::default(),
            audio_gaps: 0,
        }
    }

    #[test]
    fn the_body_holds_parts_and_figures_and_nothing_else() {
        let body = HttpsPerformanceReports::at("", "0.1.0-alpha.3", None, false).body(&report());
        assert_eq!(
            body,
            json!({
                "event": "performance", "version": "0.1.0-alpha.3", "os": "other",
                "cpu": "Intel(R) Core(TM) i9-14900K", "threads": 32, "memory": 64,
                "gpu": "NVIDIA GeForce RTX 3090 Ti", "gpu_memory": 24, "gpus": 1,
                "driver": "32.0.15.6094", "encoder": "nvenc", "codec": "h264",
                "width": 1920, "height": 1080, "fps": 59.9, "bitrate": 6000,
                "encodes": 1, "destinations": 0, "record": true, "stream": false,
                "seconds": 60, "samples": 12, "frames": 3600, "audio_gaps": 0,
                "lost": { "capture": 0, "canvas": 0, "encoder": 0, "network": 0 },
                "gauges": { "cpu": [1.2, 2.0, 2.6] },
                "timings": { "encode": [4.0, 6.25, null] },
            })
        );
    }

    #[test]
    fn what_was_not_found_is_left_out() {
        let mut bare = report();
        bare.machine = Machine::default();
        bare.video.bitrate_kbps = None;
        bare.frames = None;
        let body = HttpsPerformanceReports::at("", "1.0.0", None, false).body(&bare);
        for name in [
            "cpu",
            "threads",
            "memory",
            "gpu",
            "gpus",
            "gpu_memory",
            "driver",
            "bitrate",
            "frames",
        ] {
            assert!(body.get(name).is_none(), "{name}");
        }
    }

    #[test]
    fn a_part_name_is_made_of_what_the_server_takes() {
        assert_eq!(part_name("Radeon™  RX é"), Some("Radeon RX".into()));
        assert_eq!(part_name("=cmd|x"), Some("cmd x".into()));
        assert_eq!(part_name("™"), None);
        let long = part_name(&"A1 ".repeat(60)).unwrap();
        assert!(long.as_str().unwrap().len() <= MOST_NAME);
    }

    #[test]
    fn the_answer_is_read() {
        let server = TestServer::start(vec![Reply::status("/ok", 204), Reply::status("/bad", 400)]);
        let send = |path: &str| {
            HttpsPerformanceReports::at(&server.url(path), "1.0.0", None, false).send(&report())
        };
        assert_eq!(send("/ok"), Ok(()));
        assert_eq!(send("/bad"), Err(NotReceived::Refused));
    }

    /// Against a real server, by hand:
    /// `OPENRECORD_REPORTS_URL=http://127.0.0.1:8787/api/telemetry`.
    #[test]
    #[ignore = "needs the website's server on this computer"]
    fn the_real_server_takes_a_report() {
        let address = std::env::var("OPENRECORD_REPORTS_URL").expect("an address");
        let server = HttpsPerformanceReports::at(&address, "0.1.0-alpha.3", None, false);
        assert_eq!(server.send(&report()), Ok(()));
        let mut bare = report();
        bare.machine = Machine::default();
        bare.video.bitrate_kbps = None;
        bare.frames = None;
        bare.gauges.clear();
        bare.timings.clear();
        assert_eq!(server.send(&bare), Ok(()));
        let wrong = HttpsPerformanceReports::at(&address, "not a version", None, false);
        assert_eq!(wrong.send(&report()), Err(NotReceived::Refused));
    }
}
