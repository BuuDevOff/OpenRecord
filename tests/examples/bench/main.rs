//! The benchmark harness (`TASK.md` section 15, ADR-0221): named
//! scenarios, repeated trials in fresh processes, process CPU, working set
//! and private memory sampled over a fixed duration, the media metrics of
//! each scenario, and raw JSON results with a summary (p50, p95, p99,
//! variance) and the machine they ran on.
//!
//! ```text
//! cargo run --release -p openrecord-tests --example bench -- <command>
//!
//!   list                       the scenarios, and the GPU runs left to the owner
//!   run [options]              run scenarios and write the results
//!       --scenarios a,b        names from `list` (default: every scenario this
//!                              OS runs without the hardware GPU)
//!       --hardware             also the scenarios on the hardware GPU and NVENC;
//!                              only on a machine whose GPU is idle
//!       --trials N             trials per scenario, each in a new process (default 5)
//!       --seconds N            measured seconds per trial (default 30)
//!       --warmup N             seconds before the measurement (default 5)
//!       --interval-ms N        time between resource samples (default 1000)
//!       --out DIR              results folder (default bench-results/<UTC time>)
//!   quality-source --out DIR [--frames N]
//!                              encode N frames (default 120) of the recording
//!                              scenario's source offline, one to one, and write
//!                              reference.y4m and recording.mp4
//!   quality REFERENCE.y4m DISTORTED.y4m
//!                              PSNR and SSIM of decoded frames against their
//!                              reference, as JSON
//!   quality-matrix --reference CLIP.y4m --kbps 2500,6000 --out DIR
//!                  [--encoders rav1e,x264,nvenc-h264,nvenc-hevc] [--frame N]
//!                              encode the clip at each bitrate with each encoder,
//!                              decode it with the installed ffmpeg, and write
//!                              PSNR, SSIM, VMAF (when that ffmpeg has it), the
//!                              bitrate reached and pictures to look at
//!   quality-table FILE.json    the tables of such a result again
//!   watch --pid N --application NAME --scenario S-02 --run N --out DIR
//!         [--seconds 300] [--warmup 30] [--interval-ms N]
//!                              sample another process (the app, OBS) from outside
//!   attach-log RUN.json LOG    add what the app's or OBS's log counted to a run
//!   report DIR                 the runs of `watch` side by side, as Markdown
//!   check DIR [--budgets FILE] [--baseline DIR]
//!                              check the results of `run` against the budgets of
//!                              docs/benchmarks/budgets.json
//! ```
//!
//! The Live scenarios run in the streaming harness, an example of
//! `openrecord-streaming` built beside this one (ADR-0281):
//!
//! ```text
//! cargo build --release -p openrecord-streaming --example bench_live
//! ```
//!
//! Every file is written under the results folder; the recording
//! scenarios write into a temporary folder they delete. Nothing names a
//! user, a path, a window or a device other than the CPU and GPU models.

mod audio;
mod environment;
mod preview;
mod quality;
mod quality_matrix;
mod record;
mod results;
mod sampler;
mod scenarios;
mod summary;
mod synthetic;
mod timed_encoding;
mod watch;

/// The statistics, under the name the shared timed encoder uses.
use openrecord_tests::bench as stats;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

/// Options of `run` and `trial`.
#[derive(Debug, Clone)]
struct Protocol {
    trials: u32,
    seconds: u64,
    warmup: u64,
    interval: Duration,
}

impl Default for Protocol {
    fn default() -> Self {
        Self {
            trials: 5,
            seconds: 30,
            warmup: 5,
            interval: Duration::from_millis(1000),
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("list") => {
            scenarios::print_list();
            Ok(())
        }
        Some("run") => run(&args[1..]),
        Some("trial") => trial(&args[1..]),
        Some("quality-source") => quality_source(&args[1..]),
        Some("quality") => match &args[1..] {
            [reference, distorted] => quality::compare_files(reference, distorted),
            _ => Err("quality takes REFERENCE.y4m DISTORTED.y4m".into()),
        },
        Some("quality-matrix") => quality_matrix::run(&args[1..]),
        Some("quality-table") => match &args[1..] {
            [file] => quality_matrix::table(file.as_ref()),
            _ => Err("quality-table takes a quality.json".into()),
        },
        Some("watch") => watch::watch(&args[1..]),
        Some("attach-log") => match &args[1..] {
            [run, log] => watch::attach_log(run.as_ref(), log.as_ref()),
            _ => Err("attach-log takes RUN.json LOG".into()),
        },
        Some("report") => match &args[1..] {
            [folder] => watch::report(folder.as_ref()),
            _ => Err("report takes the folder of the runs".into()),
        },
        Some("check") => watch::check(&args[1..]),
        _ => Err(
            "usage: bench list | run | quality-source | quality | quality-matrix | watch | \
             attach-log | report | check (see the source header)"
                .into(),
        ),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("bench: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The value after `flag`.
fn value<'a>(args: &mut impl Iterator<Item = &'a String>, flag: &str) -> Result<&'a str, String> {
    args.next()
        .map(String::as_str)
        .ok_or_else(|| format!("{flag} needs a value"))
}

fn number(text: &str, flag: &str) -> Result<u64, String> {
    text.parse()
        .map_err(|error| format!("{flag} {text}: {error}"))
}

/// Parse the protocol options; other flags go to `other`.
fn parse_protocol<'a>(
    args: &'a [String],
    mut other: impl FnMut(&str, &mut std::slice::Iter<'a, String>) -> Result<bool, String>,
) -> Result<Protocol, String> {
    let mut protocol = Protocol::default();
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--trials" => {
                protocol.trials = u32::try_from(number(value(&mut args, flag)?, flag)?)
                    .map_err(|error| error.to_string())?;
            }
            "--seconds" => protocol.seconds = number(value(&mut args, flag)?, flag)?,
            "--warmup" => protocol.warmup = number(value(&mut args, flag)?, flag)?,
            "--interval-ms" => {
                protocol.interval = Duration::from_millis(number(value(&mut args, flag)?, flag)?);
            }
            _ => {
                if !other(flag, &mut args)? {
                    return Err(format!("unknown option {flag}"));
                }
            }
        }
    }
    if protocol.trials == 0 || protocol.seconds == 0 || protocol.interval.is_zero() {
        return Err("trials, seconds and the interval must be above zero".into());
    }
    Ok(protocol)
}

/// `run`: every trial of every scenario in a child process, then the
/// results.
fn run(args: &[String]) -> Result<(), String> {
    let mut names: Option<Vec<String>> = None;
    let mut out: Option<PathBuf> = None;
    let mut hardware = false;
    let protocol = parse_protocol(args, |flag, rest| match flag {
        "--hardware" => {
            hardware = true;
            Ok(true)
        }
        "--scenarios" => {
            names = Some(
                value(rest, flag)?
                    .split(',')
                    .map(|name| name.trim().to_owned())
                    .collect(),
            );
            Ok(true)
        }
        "--out" => {
            out = Some(PathBuf::from(value(rest, flag)?));
            Ok(true)
        }
        _ => Ok(false),
    })?;
    let selected = match names {
        Some(names) => names
            .iter()
            .map(|name| {
                scenarios::find(name).ok_or_else(|| format!("no scenario named {name}; see list"))
            })
            .collect::<Result<Vec<_>, _>>()?,
        None => scenarios::SCENARIOS
            .iter()
            .filter(|scenario| scenario.runs_here() && (hardware || !scenario.needs_hardware()))
            .collect(),
    };
    if let Some(scenario) = selected.iter().find(|scenario| !scenario.runs_here()) {
        return Err(format!("{} does not run on this OS", scenario.name));
    }
    if let Some(scenario) = selected
        .iter()
        .find(|scenario| scenario.needs_hardware() && !hardware)
    {
        return Err(format!(
            "{} uses the hardware GPU: add --hardware, on a machine whose GPU is idle",
            scenario.name
        ));
    }
    if selected
        .iter()
        .any(|scenario| matches!(scenario.kind, scenarios::Kind::Live))
    {
        let live = live_harness()?;
        if !live.is_file() {
            return Err(format!(
                "the Live scenarios need the streaming harness at {}: cargo build --release \
                 -p openrecord-streaming --example bench_live (or leave them out with --scenarios)",
                live.display()
            ));
        }
    }
    let out = out.unwrap_or_else(|| {
        PathBuf::from("bench-results").join(environment::utc_stamp(std::time::SystemTime::now()))
    });
    std::fs::create_dir_all(&out)
        .map_err(|error| format!("cannot create the results folder: {error}"))?;
    let environment = environment::collect();
    eprintln!(
        "bench: {}",
        serde_json::to_string(&environment).unwrap_or_default()
    );
    let mut results = Vec::new();
    for scenario in selected {
        let mut trials = Vec::new();
        for index in 1..=protocol.trials {
            eprintln!(
                "bench: {} trial {index}/{} ({} s + {} s warm-up)",
                scenario.name, protocol.trials, protocol.seconds, protocol.warmup
            );
            trials.push(spawn_trial(scenario, &protocol)?);
        }
        let result = summary::scenario_result(scenario, &protocol, &environment, &trials);
        let path = out.join(format!("{}.json", scenario.name));
        let text = serde_json::to_string_pretty(&result).map_err(|error| error.to_string())?;
        std::fs::write(&path, text + "\n")
            .map_err(|error| format!("cannot write results: {error}"))?;
        results.push(result);
    }
    let markdown = summary::markdown(&environment, &protocol, &results);
    std::fs::write(out.join("summary.md"), &markdown)
        .map_err(|error| format!("cannot write the summary: {error}"))?;
    println!("{markdown}");
    eprintln!("bench: results in {}", out.display());
    Ok(())
}

/// The streaming harness, built by Cargo in the folder of this example.
fn live_harness() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    Ok(exe.with_file_name(format!("bench_live{}", std::env::consts::EXE_SUFFIX)))
}

/// Run one trial in a new process, of this executable or of the
/// streaming harness, and read its JSON.
fn spawn_trial(
    scenario: &scenarios::Scenario,
    protocol: &Protocol,
) -> Result<serde_json::Value, String> {
    let name = scenario.name;
    let exe = match scenario.kind {
        scenarios::Kind::Live => live_harness()?,
        _ => std::env::current_exe().map_err(|error| error.to_string())?,
    };
    let output = std::process::Command::new(exe)
        .args([
            "trial",
            name,
            "--seconds",
            &protocol.seconds.to_string(),
            "--warmup",
            &protocol.warmup.to_string(),
            "--interval-ms",
            &protocol.interval.as_millis().to_string(),
        ])
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|error| format!("cannot start a trial: {error}"))?;
    if !output.status.success() {
        return Err(format!("the {name} trial failed: {}", output.status));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text
        .lines()
        .rev()
        .find(|line| line.starts_with('{'))
        .ok_or_else(|| format!("the {name} trial printed no result"))?;
    serde_json::from_str(line).map_err(|error| format!("the {name} trial result: {error}"))
}

/// `trial NAME [protocol]`: run one scenario in this process and print
/// its samples and media figures as one JSON line.
fn trial(args: &[String]) -> Result<(), String> {
    let (name, rest) = args.split_first().ok_or("trial needs a scenario name")?;
    let scenario = scenarios::find(name).ok_or_else(|| format!("no scenario named {name}"))?;
    let protocol = parse_protocol(rest, |_, _| Ok(false))?;
    let result = scenarios::run_trial(scenario, &protocol)?;
    println!(
        "{}",
        serde_json::to_string(&result).map_err(|error| error.to_string())?
    );
    Ok(())
}

/// `quality-source --out DIR [--frames N]`.
fn quality_source(args: &[String]) -> Result<(), String> {
    let mut out = None;
    let mut frames = 120_u32;
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--out" => out = Some(PathBuf::from(value(&mut args, flag)?)),
            "--frames" => {
                frames = u32::try_from(number(value(&mut args, flag)?, flag)?)
                    .map_err(|error| error.to_string())?;
            }
            _ => return Err(format!("unknown option {flag}")),
        }
    }
    let out = out.ok_or("quality-source needs --out DIR")?;
    std::fs::create_dir_all(&out)
        .map_err(|error| format!("cannot create {}: {error}", out.display()))?;
    let report = record::encode_quality_source(&out, frames)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?
    );
    Ok(())
}
