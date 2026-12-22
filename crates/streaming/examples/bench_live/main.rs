//! The streaming harness of the benchmark (ADR-0281): the Live scenarios
//! of the `bench` example of `openrecord-tests`, which needs this crate's
//! RTMP client and loopback ingest server and cannot depend on it.
//!
//! ```text
//! cargo build --release -p openrecord-streaming --example bench_live
//! bench_live trial <scenario> [--seconds N] [--warmup N] [--interval-ms N]
//! ```
//!
//! `bench run` starts it once per trial and reads the one JSON line it
//! prints, as it does with its own trials: the same resource samples
//! (the same sampler source file) and the media figures of the scenario.
//!
//! What a trial runs: the app's program pipeline ([`ProgramOutputs`]) on
//! a synthetic 1280×720 I420 source at 30 frames a second (stamped on
//! arrival, dropped when the queue is full; no conversion), rav1e AV1
//! (speed 10, CBR 2500 kb/s with a 2 s buffer, 2 s GOP), the streaming
//! service and its RTMP transport publishing Enhanced RTMP over loopback
//! to in-process ingest servers that count the media and keep none of it,
//! and, when the scenario records, a recording from the same encoder whose
//! packets are written as they come to a file in a temporary folder.
//! Nothing leaves the machine; no stream key, path or device is printed.

mod live;

#[allow(dead_code)] // The ingest server's test-only helpers are not used here.
#[path = "../../tests/support/fake_rtmp.rs"]
mod fake_rtmp;
#[path = "../../../../tests/examples/bench/sampler.rs"]
mod sampler;
#[path = "../../../../tests/src/bench.rs"]
mod stats;
#[path = "../../../../tests/examples/bench/timed_encoding.rs"]
mod timed_encoding;

use std::process::ExitCode;
use std::time::Duration;

/// What one Live scenario runs.
#[derive(Debug, Clone, Copy)]
pub struct LiveScenario {
    pub name: &'static str,
    /// Loopback ingest servers, one destination each.
    pub destinations: usize,
    /// Whether a recording runs from the same encoder.
    pub record: bool,
}

/// The Live scenarios; `bench list` describes each.
const SCENARIOS: [LiveScenario; 3] = [
    LiveScenario {
        name: "live-rav1e-720p30-1",
        destinations: 1,
        record: false,
    },
    LiveScenario {
        name: "multistream-rav1e-720p30-3",
        destinations: 3,
        record: false,
    },
    LiveScenario {
        name: "record-and-live-rav1e-720p30",
        destinations: 1,
        record: true,
    },
];

/// Warm-up, measured time and sample interval of a trial.
#[derive(Debug, Clone, Copy)]
pub struct Protocol {
    pub seconds: u64,
    pub warmup: u64,
    pub interval: Duration,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.split_first() {
        Some((command, rest)) if command == "trial" => trial(rest),
        _ => Err(
            "usage: bench_live trial <scenario> [--seconds N] [--warmup N] \
                  [--interval-ms N]; run it through `bench run`"
                .into(),
        ),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("bench_live: {error}");
            ExitCode::FAILURE
        }
    }
}

fn parse(args: &[String]) -> Result<Protocol, String> {
    let mut protocol = Protocol {
        seconds: 30,
        warmup: 5,
        interval: Duration::from_millis(1000),
    };
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let value: u64 = args
            .next()
            .ok_or_else(|| format!("{flag} needs a value"))?
            .parse()
            .map_err(|error| format!("{flag}: {error}"))?;
        match flag.as_str() {
            "--seconds" => protocol.seconds = value,
            "--warmup" => protocol.warmup = value,
            "--interval-ms" => protocol.interval = Duration::from_millis(value),
            _ => return Err(format!("unknown option {flag}")),
        }
    }
    if protocol.seconds == 0 || protocol.interval.is_zero() {
        return Err("seconds and the interval must be above zero".into());
    }
    Ok(protocol)
}

fn trial(args: &[String]) -> Result<(), String> {
    let (name, rest) = args.split_first().ok_or("trial needs a scenario name")?;
    let scenario = SCENARIOS
        .iter()
        .find(|scenario| scenario.name == name)
        .ok_or_else(|| format!("no Live scenario named {name}"))?;
    let protocol = parse(rest)?;
    let result = live::run_trial(*scenario, protocol)?;
    println!(
        "{}",
        serde_json::to_string(&result).map_err(|error| error.to_string())?
    );
    Ok(())
}
