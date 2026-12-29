//! What is written for the server, field by field. The website's tests hold
//! the same shape: change both, with `docs/telemetry.md`.

use openrecord_application::ports::encoding::BackendId;
use openrecord_application::ports::performance_reports::{
    Cost, Features, Machine, Timeline, Trend,
};
use openrecord_application::ports::usage_reports::UsageTotals;
use openrecord_application::services::encoder_settings::encoder_choice::CardRefusal;
use openrecord_media_core::FrameRate;

use super::*;
use crate::test_server::{Reply, TestServer};

fn spread() -> Spread {
    Spread {
        samples: 12,
        min: Some(0.5),
        average: Some(1.234),
        p50: Some(1.0),
        p90: Some(2.0),
        max: Some(2.555),
        deviation: Some(0.1),
        ..Spread::default()
    }
}

fn report() -> PerformanceReport {
    PerformanceReport {
        id: 0xab,
        level: StatisticsLevel::Advanced,
        startup: Some(Duration::from_millis(612)),
        machine: Machine {
            cpu: Some("Intel(R) Core(TM) i9-14900K".into()),
            cores: Some(24),
            threads: Some(32),
            memory_bytes: Some(68_400_000_000),
            gpu: Some("NVIDIA GeForce RTX 3090 Ti".into()),
            gpu_memory_bytes: Some(25_500_000_000),
            driver: Some("32.0.15.6094".into()),
            gpus: Some(1),
            on_mains: Some(true),
            remote: Some(false),
            displays: Some(2),
            refresh_hz: Some(165),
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
            rate_control: RateControlModeKind::Cbr,
            preset: QualityPreset::Balanced,
            latency: LatencyMode::LowLatency,
            keyframe_frames: 120,
            b_frames: 0,
            pixel_format: PixelFormat::Nv12,
        },
        card_refused: None,
        encodes: 1,
        recording: true,
        streaming: true,
        destinations: 1,
        ended: Ended::Stopped,
        lasted: Duration::from_millis(60_900),
        samples: 12,
        scene: Some(SceneCounts {
            scenes: 3,
            items: 4,
            hidden: 1,
            filters: 2,
            sources: vec![("display", 1), ("camera", 2)],
        }),
        features: Features {
            clips: Some(true),
            delay: Some(Duration::from_secs(20)),
            plugins: None,
        },
        figures: vec![(Figure::Cpu, spread())],
        trends: vec![(
            Figure::Memory,
            Trend {
                first: 300.0,
                last: 310.0,
                per_hour: None,
            },
        )],
        counts: vec![(Count::FramesEncoded, 3600)],
        streams: vec![StreamedTo {
            protocol: Protocol::Rtmps,
            platform: Some(PlatformCategory::Gaming),
            bytes: 45_000_000,
            frames: 3590,
            frames_dropped: 1,
            congestions: 2,
            reconnects: 0,
            failed: false,
        }],
        timeline: Some(Timeline {
            every: Duration::from_secs(60),
            points: vec![
                (Figure::Cpu, vec![Some(1.234), None]),
                (Figure::Gpu, vec![None, None]),
                (Figure::Memory, vec![Some(300.0), Some(301.0)]),
                (Figure::VideoMemory, vec![None, None]),
                (Figure::Fps, vec![Some(60.0), Some(59.94)]),
            ],
        }),
        cost: Cost {
            cpu: Some(Duration::from_millis(47)),
            samples_missed: 0,
        },
    }
}

/// The least a report can hold: nothing optional was found.
fn bare() -> PerformanceReport {
    PerformanceReport {
        id: 0xac,
        level: StatisticsLevel::Standard,
        startup: None,
        machine: Machine::default(),
        video: EncodedVideo {
            bitrate_kbps: None,
            rate_control: RateControlModeKind::Cq,
            ..report().video
        },
        scene: None,
        features: Features::default(),
        figures: Vec::new(),
        trends: Vec::new(),
        counts: Vec::new(),
        streams: Vec::new(),
        timeline: None,
        cost: Cost::default(),
        ..report()
    }
}

fn usage() -> UsageReport {
    let mut totals = UsageTotals::default();
    totals.add(Used::Starts, 9);
    totals.add(Used::OpenSeconds, 3_661);
    UsageReport {
        id: 0xad,
        days: 7,
        totals,
        language: Some("fr".into()),
        dark: None,
    }
}

fn here(address: &str) -> HttpsPerformanceReports {
    HttpsPerformanceReports::at(address, "0.1.0-alpha.3", None, false)
}

/// The names of the fields of `value`, which is an object.
fn fields(value: &Value) -> Vec<&str> {
    let object = value.as_object().expect("an object");
    let mut names: Vec<_> = object.keys().map(String::as_str).collect();
    names.sort_unstable();
    names
}

#[test]
fn a_summary_holds_the_documented_fields() {
    let body = here("").body(&report());
    assert_eq!(body["event"], "performance");
    assert_eq!(body["schema"], 2);
    assert_eq!(body["id"], "000000000000000000000000000000ab");
    assert_eq!(body["level"], "advanced");
    assert_eq!(body["app"]["version"], "0.1.0-alpha.3");
    assert_eq!(body["app"]["startup_ms"], 612);
    assert_eq!(
        body["system"],
        json!({ "os": "other", "build": null, "power": "mains", "remote": false,
                "displays": 2, "refresh_hz": 165 })
    );
    assert_eq!(
        body["hardware"],
        json!({ "cpu": "Intel(R) Core(TM) i9-14900K", "cores": 24, "threads": 32,
                "memory_gib": 64, "gpu": "NVIDIA GeForce RTX 3090 Ti",
                "gpu_memory_gib": 24, "gpus": 1, "driver": "32.0.15.6094" })
    );
    assert_eq!(
        body["session"],
        json!({ "seconds": 60, "samples": 12, "sample_seconds": 5, "record": true,
                "stream": true, "ended": "stopped", "encodes": 1, "destinations": 1 })
    );
    assert_eq!(
        body["video"],
        json!({ "encoder": "nvenc", "codec": "h264", "width": 1920, "height": 1080,
                "fps": 59.94, "bitrate_kbps": 6000, "rate_control": "cbr",
                "preset": "balanced", "latency": "low", "keyframe_frames": 120,
                "b_frames": 0, "pixel_format": "nv12", "card_refused": null })
    );
    assert_eq!(body["scene"]["sources"]["camera"], 2);
    assert_eq!(body["scene"]["sources"]["text"], 0);
    assert_eq!(
        body["features"],
        json!({ "clips": true, "delay_seconds": 20, "plugins": null })
    );
    assert_eq!(
        body["metrics"]["cpu"],
        json!({ "unit": "percent_total", "min": 0.5, "avg": 1.23, "p50": 1.0, "p90": 2.0,
                "p95": null, "p99": null, "p999": null, "max": 2.56, "sd": 0.1, "samples": 12 })
    );
    assert_eq!(
        body["trends"]["memory"],
        json!({ "unit": "mib", "first": 300.0, "last": 310.0, "per_hour": null })
    );
    assert_eq!(
        body["streams"],
        json!([{ "protocol": "rtmps", "platform": "gaming", "bytes": 45_000_000,
                 "frames": 3590, "frames_dropped": 1, "congestions": 2, "reconnects": 0,
                 "failed": false }])
    );
    assert_eq!(body["timeline"]["cpu"], json!([1.23, null]));
    assert_eq!(body["cost"], json!({ "cpu_ms": 47, "samples_missed": 0 }));
}

/// The words `api.openrecord.studio` takes, each its own.
#[test]
fn why_the_card_did_not_encode_is_one_of_nine_words() {
    let words = CardRefusal::ALL.map(|why| {
        let report = PerformanceReport {
            card_refused: Some(why),
            ..report()
        };
        here("").body(&report)["video"]["card_refused"].clone()
    });
    assert_eq!(
        json!(words),
        json!([
            "not_listed",
            "no_device",
            "activate",
            "device",
            "settings",
            "types",
            "frames",
            "rate_change",
            "later"
        ])
    );
}

#[test]
fn what_was_not_measured_is_null_never_zero_nor_left_out() {
    let (full, bare) = (here("").body(&report()), here("").body(&bare()));
    assert_eq!(fields(&full), fields(&bare));
    for group in [
        "app", "system", "hardware", "features", "counts", "metrics", "trends", "cost",
    ] {
        assert_eq!(fields(&full[group]), fields(&bare[group]), "{group}");
    }
    assert_eq!(bare["counts"].as_object().unwrap().len(), Count::ALL.len());
    assert_eq!(
        bare["metrics"].as_object().unwrap().len(),
        Figure::ALL.len()
    );
    for group in ["hardware", "features", "counts", "metrics", "trends"] {
        for (name, value) in bare[group].as_object().unwrap() {
            assert!(value.is_null(), "{group}.{name} is {value}");
        }
    }
    assert!(bare["scene"].is_null() && bare["timeline"].is_null());
}

/// The documentation names every field, and the reverse is read by people.
#[test]
fn every_field_is_documented() {
    let page = include_str!("../../../docs/telemetry.md");
    let body = here("").body(&report());
    for group in [
        "system", "hardware", "session", "video", "features", "counts", "metrics", "cost",
    ] {
        for name in fields(&body[group]) {
            let named =
                page.contains(&format!("`{name}`")) || page.contains(&format!("`{group}.{name}`"));
            assert!(named, "{group}.{name} is not in docs/telemetry.md");
        }
    }
    for figure in Figure::ALL {
        assert!(
            page.contains(&format!("`{}`", figure.unit())),
            "{}",
            figure.unit()
        );
    }
}

#[test]
fn the_usage_tells_totals_alone() {
    let body = here("").usage_body(&usage());
    assert_eq!(body["schema"], 1);
    assert_eq!(body["event"], "usage");
    assert_eq!(fields(&body["app"]), ["arch", "version"]);
    assert_eq!(body["counts"].as_object().unwrap().len(), 10);
    assert_eq!(
        (&body["counts"]["starts"], &body["days"]),
        (&json!(9), &json!(7))
    );
    assert_eq!(
        body["minutes"],
        json!({ "open": 61, "recording": 0, "streaming": 0 })
    );
    assert_eq!(
        body["settings"],
        json!({ "language": "fr", "theme": "system" })
    );
}

#[test]
fn the_longest_summary_fits_in_what_the_server_takes() {
    let mut long = report();
    long.figures = Figure::ALL.map(|figure| (figure, spread())).to_vec();
    long.streams = vec![long.streams[0]; 16];
    if let Some(timeline) = &mut long.timeline {
        for (_, points) in &mut timeline.points {
            *points = vec![Some(1234.56); 720];
        }
    }
    let written = here("").written(&long);
    assert!(written.len() < 50 * 1024, "{} bytes", written.len());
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
        let to = here(&server.url(path));
        to.send(&to.written(&report()))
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
    let server = here(&address);
    for written in [
        server.written(&report()),
        server.written(&bare()),
        server.usage_written(&usage()),
        // Sent twice, it is taken once, and no error.
        server.written(&report()),
    ] {
        assert_eq!(server.send(&written), Ok(()), "{written}");
    }
    let wrong = HttpsPerformanceReports::at(&address, "not a version", None, false);
    assert_eq!(
        wrong.send(&wrong.written(&report())),
        Err(NotReceived::Refused)
    );
}
