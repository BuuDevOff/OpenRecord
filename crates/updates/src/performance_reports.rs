//! Performance and usage reports over HTTPS (ADR-0368, ADR-0369), sent the
//! way the fault reports are: one request, no cookie, no identifier of the
//! user or of the computer, no redirect followed. `docs/telemetry.md`
//! describes every field; keep both the same.
//!
//! What was not measured is `null`, never zero and never left out.

use std::fmt;
use std::time::Duration;

use openrecord_application::ports::encoding::{
    LatencyMode, QualityPreset, RateControlModeKind, VideoCodec,
};
use openrecord_application::ports::fault_reports::NotReceived;
use openrecord_application::ports::performance_reports::{
    Count, EncodedVideo, Ended, Figure, PerformanceReport, PerformanceReports, SceneCounts, Spread,
    StatisticsLevel, StreamedTo,
};
use openrecord_application::ports::system_capabilities::{OsFamily, OsVersion};
use openrecord_application::ports::usage_reports::{UsageReport, Used};
use openrecord_application::services::encoder_settings::encoder_choice::CardRefusal;
use openrecord_domain::platform::PlatformCategory;
use openrecord_domain::stream::Protocol;
use openrecord_media_core::PixelFormat;
use serde_json::{json, Value};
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
    build: Option<u32>,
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
            build: os
                .filter(|os| os.family == OsFamily::Windows && os.build > 0)
                .map(|os| os.build),
        }
    }

    fn header(&self, event: &str, schema: u32, id: u128, startup: Option<Duration>) -> Value {
        json!({
            "event": event,
            "schema": schema,
            "id": format!("{id:032x}"),
            "app": {
                "version": self.version,
                "arch": match std::env::consts::ARCH {
                    known @ ("x86_64" | "aarch64") => known,
                    _ => "other",
                },
                "startup_ms": startup.map(whole_millis),
            },
        })
    }

    fn body(&self, report: &PerformanceReport) -> Value {
        let machine = &report.machine;
        let mut body = self.header("performance", 2, report.id, report.startup);
        body["level"] = match report.level {
            StatisticsLevel::Standard => "standard",
            StatisticsLevel::Advanced => "advanced",
            StatisticsLevel::Diagnostic => "diagnostic",
        }
        .into();
        body["system"] = json!({
            "os": self.os,
            "build": self.build,
            "power": machine.on_mains.map(|mains| if mains { "mains" } else { "battery" }),
            "remote": machine.remote,
            "displays": machine.displays,
            "refresh_hz": machine.refresh_hz,
        });
        body["hardware"] = json!({
            "cpu": machine.cpu.as_deref().and_then(part_name),
            "cores": machine.cores,
            "threads": machine.threads,
            "memory_gib": machine.memory_bytes.and_then(gibibytes),
            "gpu": machine.gpu.as_deref().and_then(part_name),
            "gpu_memory_gib": machine.gpu_memory_bytes.and_then(gibibytes),
            "gpus": machine.gpus,
            "driver": machine.driver,
        });
        body["session"] = json!({
            "seconds": report.lasted.as_secs(),
            "samples": report.samples,
            "sample_seconds": report.level.sample_period().as_secs(),
            "record": report.recording,
            "stream": report.streaming,
            "ended": match report.ended {
                Ended::Stopped => "stopped",
                Ended::Changed => "changed",
                Ended::Split => "split",
                Ended::Closed => "closed",
            },
            "encodes": report.encodes,
            "destinations": report.destinations,
        });
        body["video"] = video(&report.video);
        body["video"]["card_refused"] = json!(report.card_refused.map(CardRefusal::name));
        body["scene"] = report.scene.as_ref().map_or(Value::Null, |scene| {
            json!({
                "scenes": scene.scenes,
                "items": scene.items,
                "hidden": scene.hidden,
                "filters": scene.filters,
                "sources": all_of(&SceneCounts::KINDS, |kind| {
                    let of_kind = scene.sources.iter().filter(|(known, _)| known == kind);
                    (*kind, of_kind.map(|(_, count)| count).sum::<u32>().into())
                }),
            })
        });
        body["features"] = json!({
            "clips": report.features.clips,
            "delay_seconds": report.features.delay.map(|delay| delay.as_secs()),
            "plugins": report.features.plugins,
        });
        body["counts"] = all_of(&Count::ALL, |count| {
            (count.name(), found(&report.counts, *count).into())
        });
        body["metrics"] = all_of(&Figure::ALL, |figure| {
            let spread = found(&report.figures, *figure);
            (
                figure.name(),
                spread.map_or(Value::Null, |of| metric(figure.unit(), &of)),
            )
        });
        body["trends"] = all_of(&Figure::TRENDS, |figure| {
            let trend = found(&report.trends, *figure);
            let told = trend.map_or(Value::Null, |trend| {
                json!({
                    "unit": figure.unit(),
                    "first": rounded(trend.first),
                    "last": rounded(trend.last),
                    "per_hour": trend.per_hour.map(rounded),
                })
            });
            (figure.name(), told)
        });
        body["streams"] = report.streams.iter().map(stream).collect();
        body["timeline"] = report.timeline.as_ref().map_or(Value::Null, |timeline| {
            let mut told = json!({ "every_seconds": timeline.every.as_secs() });
            for (figure, points) in &timeline.points {
                let points = points.iter().map(|point| point.map(rounded));
                told[figure.name()] = points.collect::<Vec<_>>().into();
            }
            told
        });
        body["cost"] = json!({
            "cpu_ms": report.cost.cpu.map(whole_millis),
            "samples_missed": report.cost.samples_missed,
        });
        body
    }

    fn usage_body(&self, report: &UsageReport) -> Value {
        let mut body = self.header("usage", 1, report.id, None);
        if let Some(app) = body["app"].as_object_mut() {
            app.remove("startup_ms");
        }
        let minutes = |used| report.totals.get(used) / 60;
        body["system"] = json!({ "os": self.os });
        body["days"] = report.days.into();
        body["counts"] = all_of(&Used::ALL[..10], |used| {
            (used.name(), report.totals.get(*used).into())
        });
        body["minutes"] = json!({
            "open": minutes(Used::OpenSeconds),
            "recording": minutes(Used::RecordingSeconds),
            "streaming": minutes(Used::StreamingSeconds),
        });
        body["settings"] = json!({
            // Two languages today; another one says nothing yet.
            "language": match report.language.as_deref() {
                Some("fr") => "fr",
                Some("en") => "en",
                _ => "system",
            },
            "theme": match report.dark {
                Some(true) => "dark",
                Some(false) => "light",
                None => "system",
            },
        });
        body
    }
}

impl PerformanceReports for HttpsPerformanceReports {
    fn written(&self, report: &PerformanceReport) -> String {
        self.body(report).to_string()
    }

    fn usage_written(&self, report: &UsageReport) -> String {
        self.usage_body(report).to_string()
    }

    fn send(&self, written: &str) -> Result<(), NotReceived> {
        post(&self.agent, &self.address, written.to_owned())
    }
}

/// An object with a field for each of `of`, those nothing was found for
/// included.
fn all_of<T>(of: &[T], tell: impl Fn(&T) -> (&'static str, Value)) -> Value {
    let fields = of.iter().map(tell);
    Value::Object(
        fields
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

fn found<K: PartialEq + Copy, V: Copy>(in_these: &[(K, V)], wanted: K) -> Option<V> {
    let mut all = in_these.iter();
    all.find(|(key, _)| *key == wanted).map(|(_, value)| *value)
}

fn video(video: &EncodedVideo) -> Value {
    json!({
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
        "fps": rounded(f64::from(video.frame_rate.num) / f64::from(video.frame_rate.den.max(1))),
        "bitrate_kbps": video.bitrate_kbps,
        "rate_control": match video.rate_control {
            RateControlModeKind::Cbr => "cbr",
            RateControlModeKind::Vbr => "vbr",
            RateControlModeKind::Cq => "cq",
            RateControlModeKind::Cqp => "cqp",
        },
        "preset": match video.preset {
            QualityPreset::UltraFast => "fastest",
            QualityPreset::Fast => "fast",
            QualityPreset::Balanced => "balanced",
            QualityPreset::HighQuality => "quality",
            QualityPreset::Placebo => "slowest",
        },
        "latency": match video.latency {
            LatencyMode::ZeroLatency => "zero",
            LatencyMode::LowLatency => "low",
            LatencyMode::Balanced => "balanced",
            LatencyMode::HighQuality => "quality",
        },
        "keyframe_frames": video.keyframe_frames,
        "b_frames": video.b_frames,
        "pixel_format": match video.pixel_format {
            PixelFormat::Nv12 => "nv12",
            PixelFormat::P010 => "p010",
            _ => "other",
        },
    })
}

fn metric(unit: &str, spread: &Spread) -> Value {
    json!({
        "unit": unit,
        "min": spread.min.map(rounded),
        "avg": spread.average.map(rounded),
        "p50": spread.p50.map(rounded),
        "p90": spread.p90.map(rounded),
        "p95": spread.p95.map(rounded),
        "p99": spread.p99.map(rounded),
        "p999": spread.p999.map(rounded),
        "max": spread.max.map(rounded),
        "sd": spread.deviation.map(rounded),
        "samples": spread.samples,
    })
}

/// A destination: how it is reached and how it went, never which it is.
fn stream(to: &StreamedTo) -> Value {
    json!({
        "protocol": match to.protocol {
            Protocol::Rtmp => "rtmp",
            Protocol::Rtmps => "rtmps",
            Protocol::Srt => "srt",
            Protocol::Whip => "whip",
            Protocol::Plugin => "plugin",
        },
        "platform": match to.platform {
            Some(PlatformCategory::Gaming) => "gaming",
            Some(PlatformCategory::Social) => "social",
            Some(PlatformCategory::Video) => "video",
            Some(PlatformCategory::Regional) => "regional",
            Some(PlatformCategory::Professional) => "professional",
            Some(PlatformCategory::SelfHosted) => "self-hosted",
            None => "other",
        },
        "bytes": to.bytes,
        "frames": to.frames,
        "frames_dropped": to.frames_dropped,
        "congestions": to.congestions,
        "reconnects": to.reconnects,
        "failed": to.failed,
    })
}

/// Two decimals: finer than anything measured here.
fn rounded(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn whole_millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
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
#[path = "performance_reports_tests.rs"]
mod tests;
